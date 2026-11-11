use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, params};
use serde::Serialize;
use uuid::Uuid;

const DATABASE_ERROR: &str = "无法读取或保存配音历史记录，请检查磁盘空间和目录权限";
const DIRECTORY_ERROR: &str = "无法访问应用音频目录，请检查目录权限";

#[derive(Clone)]
pub struct HistoryStore {
    database_path: PathBuf,
    audio_dir: PathBuf,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechRecord {
    pub id: String,
    pub title: String,
    pub created_at: i64,
    pub text: Option<String>,
    pub model: Option<String>,
    pub voice: Option<String>,
    pub style: Option<String>,
    pub path: String,
    pub file_name: String,
    pub file_exists: bool,
}

impl HistoryStore {
    pub fn new(data_dir: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(&data_dir).map_err(|_| DIRECTORY_ERROR.to_owned())?;
        let data_dir = fs::canonicalize(data_dir).map_err(|_| DIRECTORY_ERROR.to_owned())?;
        let audio_dir = data_dir.join("audio");
        fs::create_dir_all(&audio_dir).map_err(|_| DIRECTORY_ERROR.to_owned())?;
        let directory_metadata =
            fs::symlink_metadata(&audio_dir).map_err(|_| DIRECTORY_ERROR.to_owned())?;
        if !directory_metadata.is_dir() || directory_metadata.file_type().is_symlink() {
            return Err("应用音频目录不能是符号链接".to_owned());
        }

        let store = Self {
            database_path: data_dir.join("history.sqlite3"),
            audio_dir,
        };
        let mut connection = store.connect()?;
        connection
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS speech_history (
                    id TEXT PRIMARY KEY NOT NULL,
                    title TEXT NOT NULL,
                    created_at INTEGER NOT NULL,
                    text TEXT,
                    model TEXT,
                    voice TEXT,
                    style TEXT,
                    file_name TEXT NOT NULL UNIQUE
                );",
            )
            .map_err(|_| DATABASE_ERROR.to_owned())?;
        store.import_legacy(&mut connection)?;
        Ok(store)
    }

    pub fn save(
        &self,
        audio: &[u8],
        text: &str,
        voice: &str,
        style: &str,
    ) -> Result<SpeechRecord, String> {
        let connection = self.connect()?;
        let id = Uuid::new_v4().to_string();
        let file_name = format!("speech-{id}.wav");
        let path = self.audio_dir.join(&file_name);
        let text = text.trim();
        let record = SpeechRecord {
            id,
            title: speech_title(text),
            created_at: epoch_millis(SystemTime::now())?,
            text: Some(text.to_owned()),
            model: Some("mimo-v2.5-tts".to_owned()),
            voice: Some(voice.to_owned()),
            style: Some(style.trim().to_owned()),
            path: path.to_string_lossy().into_owned(),
            file_name,
            file_exists: true,
        };
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|_| "无法创建音频文件，请检查磁盘空间和目录权限".to_owned())?;
        let written = file
            .write_all(audio)
            .and_then(|()| file.sync_all())
            .map_err(|_| "音频写入失败，请检查磁盘空间和目录权限".to_owned());
        drop(file);
        let saved = written.and_then(|()| {
            connection
                .execute(
                    "INSERT INTO speech_history
                        (id, title, created_at, text, model, voice, style, file_name)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        record.id,
                        record.title,
                        record.created_at,
                        record.text,
                        record.model,
                        record.voice,
                        record.style,
                        record.file_name,
                    ],
                )
                .map(|_| ())
                .map_err(|_| DATABASE_ERROR.to_owned())
        });
        if let Err(error) = saved {
            if fs::remove_file(&path).is_err() {
                return Err("保存失败且无法清理新音频文件，请检查目录权限".to_owned());
            }
            return Err(error);
        }
        Ok(record)
    }

    pub fn list(&self) -> Result<Vec<SpeechRecord>, String> {
        let connection = self.connect()?;
        let mut statement = connection
            .prepare(
                "SELECT id, title, created_at, text, model, voice, style, file_name
                 FROM speech_history ORDER BY created_at DESC, id DESC",
            )
            .map_err(|_| DATABASE_ERROR.to_owned())?;
        let records = statement
            .query_map([], |row| {
                let file_name: String = row.get(7)?;
                let path = self.audio_dir.join(&file_name);
                let file_exists = fs::symlink_metadata(&path)
                    .is_ok_and(|metadata| metadata.is_file() && !metadata.file_type().is_symlink());
                Ok(SpeechRecord {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    created_at: row.get(2)?,
                    text: row.get(3)?,
                    model: row.get(4)?,
                    voice: row.get(5)?,
                    style: row.get(6)?,
                    path: path.to_string_lossy().into_owned(),
                    file_name,
                    file_exists,
                })
            })
            .map_err(|_| DATABASE_ERROR.to_owned())?;
        records
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| DATABASE_ERROR.to_owned())
    }

    fn connect(&self) -> Result<Connection, String> {
        Connection::open(&self.database_path).map_err(|_| DATABASE_ERROR.to_owned())
    }

    fn import_legacy(&self, connection: &mut Connection) -> Result<(), String> {
        let entries = fs::read_dir(&self.audio_dir).map_err(|_| DIRECTORY_ERROR.to_owned())?;
        let transaction = connection
            .transaction()
            .map_err(|_| DATABASE_ERROR.to_owned())?;
        {
            let mut insert = transaction
                .prepare(
                    "INSERT OR IGNORE INTO speech_history
                        (id, title, created_at, file_name) VALUES (?1, ?2, ?3, ?4)",
                )
                .map_err(|_| DATABASE_ERROR.to_owned())?;
            for entry in entries {
                let entry = entry.map_err(|_| DIRECTORY_ERROR.to_owned())?;
                let file_type = entry.file_type().map_err(|_| DIRECTORY_ERROR.to_owned())?;
                if !file_type.is_file() || file_type.is_symlink() {
                    continue;
                }
                let path = entry.path();
                if !path
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("wav"))
                {
                    continue;
                }
                let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                let Some(title) = path.file_stem().and_then(|name| name.to_str()) else {
                    continue;
                };
                let metadata = entry.metadata().map_err(|_| DIRECTORY_ERROR.to_owned())?;
                let created_at = metadata
                    .created()
                    .or_else(|_| metadata.modified())
                    .map_err(|_| "无法读取现有音频文件的时间".to_owned())?;
                insert
                    .execute(params![
                        Uuid::new_v4().to_string(),
                        title,
                        epoch_millis(created_at)?,
                        file_name,
                    ])
                    .map_err(|_| DATABASE_ERROR.to_owned())?;
            }
        }
        transaction
            .commit()
            .map_err(|_| DATABASE_ERROR.to_owned())
    }
}

fn epoch_millis(time: SystemTime) -> Result<i64, String> {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => i64::try_from(duration.as_millis()),
        Err(error) => i64::try_from(error.duration().as_millis()).map(|millis| -millis),
    }
    .map_err(|_| "音频文件时间超出支持范围".to_owned())
}

fn speech_title(text: &str) -> String {
    let mut title = String::with_capacity(text.len().min(128));
    let mut count = 0;
    let mut space_pending = false;
    for character in text.chars() {
        if character.is_whitespace() {
            space_pending = !title.is_empty();
            continue;
        }
        if space_pending {
            title.push(' ');
            count += 1;
            if count == 32 {
                break;
            }
            space_pending = false;
        }
        title.push(character);
        count += 1;
        if count == 32 {
            break;
        }
    }
    title
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_roundtrip_reports_missing_audio() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let store = HistoryStore::new(directory.path().to_owned()).expect("history store");
        let text = " \n你好\t世界  12345678901234567890123456789012345\n ";
        let saved = store
            .save(b"RIFF-test-WAVE", text, "mimo_default", "  轻声朗读 \n")
            .expect("save speech");
        assert_eq!(saved.title, "你好 世界 12345678901234567890123456");
        assert_eq!(saved.title.chars().count(), 32);
        assert_eq!(saved.text.as_deref(), Some(text.trim()));
        assert_eq!(saved.style.as_deref(), Some("轻声朗读"));
        assert_eq!(saved.voice.as_deref(), Some("mimo_default"));
        assert_eq!(saved.model.as_deref(), Some("mimo-v2.5-tts"));
        assert!(saved.created_at > 0);
        assert!(PathBuf::from(&saved.path).is_absolute());
        assert_eq!(fs::read(&saved.path).expect("saved audio"), b"RIFF-test-WAVE");
        drop(store);

        let reopened = HistoryStore::new(directory.path().to_owned()).expect("reopen history");
        assert_eq!(reopened.list().expect("saved records"), vec![saved]);
        let mut records = reopened.list().expect("saved records");
        fs::remove_file(&records[0].path).expect("remove audio only");
        records[0].file_exists = false;
        assert_eq!(reopened.list().expect("missing audio record"), records);
    }

    #[test]
    fn legacy_import_is_idempotent_and_preserves_known_metadata() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let audio_dir = directory.path().join("audio");
        fs::create_dir(&audio_dir).expect("audio directory");
        let legacy_path = audio_dir.join("existing-audio.WaV");
        fs::write(&legacy_path, b"existing recording").expect("legacy audio");
        fs::write(audio_dir.join("ignored.mp3"), b"not a wav").expect("ignored audio");
        fs::create_dir(audio_dir.join("directory.wav")).expect("ignored directory");

        let store = HistoryStore::new(directory.path().to_owned()).expect("history store");
        let imported = store.list().expect("legacy records");
        assert_eq!(imported.len(), 1);
        let legacy = &imported[0];
        assert_eq!(legacy.title, "existing-audio");
        assert_eq!(legacy.file_name, "existing-audio.WaV");
        assert!(legacy.text.is_none());
        assert!(legacy.model.is_none());
        assert!(legacy.voice.is_none());
        assert!(legacy.style.is_none());
        assert!(legacy.file_exists);
        let metadata = fs::metadata(&legacy_path).expect("legacy metadata");
        let timestamp = metadata
            .created()
            .or_else(|_| metadata.modified())
            .expect("legacy timestamp");
        assert_eq!(legacy.created_at, epoch_millis(timestamp).expect("timestamp"));
        let saved = store
            .save(b"new audio", "保留真实文字", "mimo_default", "轻声")
            .expect("save known metadata");
        let expected = store.list().expect("all records");
        assert_eq!(expected.len(), 2);
        assert!(expected.contains(&saved));
        drop(store);

        for _ in 0..2 {
            let reopened = HistoryStore::new(directory.path().to_owned()).expect("reopen history");
            assert_eq!(reopened.list().expect("unchanged records"), expected);
        }
    }

    #[test]
    fn failed_insert_removes_only_the_new_audio_file() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let audio_dir = directory.path().join("audio");
        fs::create_dir(&audio_dir).expect("audio directory");
        let legacy_path = audio_dir.join("existing.wav");
        fs::write(&legacy_path, b"keep this recording").expect("legacy audio");
        let store = HistoryStore::new(directory.path().to_owned()).expect("history store");

        // Model a database schema lost after startup, without a failure-injection hook.
        let connection = Connection::open(directory.path().join("history.sqlite3"))
            .expect("open database fixture");
        connection
            .execute_batch("DROP TABLE speech_history")
            .expect("remove database table");
        drop(connection);

        assert!(store.save(b"new audio", "新配音", "mimo_default", "").is_err());
        assert_eq!(
            fs::read(&legacy_path).expect("legacy audio remains"),
            b"keep this recording"
        );
        assert_eq!(fs::read_dir(&audio_dir).expect("audio entries").count(), 1);
    }
}
