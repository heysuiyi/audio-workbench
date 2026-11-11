use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, params};
use serde::Serialize;
use uuid::Uuid;

const DATABASE_ERROR: &str = "无法读取或保存配音历史记录，请检查磁盘空间和目录权限";
const DIRECTORY_ERROR: &str = "无法访问应用音频目录，请检查目录权限";
const CREATE_ERROR: &str = "无法创建音频文件，请检查磁盘空间和目录权限";
const WRITE_ERROR: &str = "音频写入失败，请检查磁盘空间和目录权限";
const EMPTY_PCM_ERROR: &str = "流式音频没有有效的 PCM 采样";
const PCM_ALIGNMENT_ERROR: &str = "流式音频包含不完整的 PCM 采样";
const PCM_SIZE_ERROR: &str = "流式音频超出 WAV 文件大小限制";
const MAX_PCM_BYTES: u32 = u32::MAX - 36;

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

pub struct PendingSpeech {
    store: HistoryStore,
    record: Option<SpeechRecord>,
    file: Option<File>,
    part_path: PathBuf,
    final_path: PathBuf,
    pcm_bytes: u32,
    failed: bool,
    owns_part: bool,
    published: bool,
    committed: bool,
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
        let record = self.create_record(text, voice, style)?;
        let path = self.audio_dir.join(&record.file_name);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|_| CREATE_ERROR.to_owned())?;
        let written = file
            .write_all(audio)
            .and_then(|()| file.sync_all())
            .map_err(|_| WRITE_ERROR.to_owned());
        drop(file);
        let saved = written.and_then(|()| self.insert_record(&record));
        if let Err(error) = saved {
            if fs::remove_file(&path).is_err() {
                return Err("保存失败且无法清理新音频文件，请检查目录权限".to_owned());
            }
            return Err(error);
        }
        Ok(record)
    }

    pub fn begin_stream(
        &self,
        text: &str,
        voice: &str,
        style: &str,
    ) -> Result<PendingSpeech, String> {
        let record = self.create_record(text, voice, style)?;
        let final_path = self.audio_dir.join(&record.file_name);
        let part_path = final_path.with_extension("part");
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part_path)
            .map_err(|_| CREATE_ERROR.to_owned())?;
        let mut pending = PendingSpeech {
            store: self.clone(),
            record: Some(record),
            file: Some(file),
            part_path,
            final_path,
            pcm_bytes: 0,
            failed: false,
            owns_part: true,
            published: false,
            committed: false,
        };
        pending
            .file
            .as_mut()
            .expect("pending speech owns its open file")
            .write_all(&wav_header(0))
            .map_err(|_| WRITE_ERROR.to_owned())?;
        Ok(pending)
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

    fn create_record(&self, text: &str, voice: &str, style: &str) -> Result<SpeechRecord, String> {
        let id = Uuid::new_v4().to_string();
        let file_name = format!("speech-{id}.wav");
        let path = self.audio_dir.join(&file_name);
        let text = text.trim();
        Ok(SpeechRecord {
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
        })
    }

    fn insert_record(&self, record: &SpeechRecord) -> Result<(), String> {
        self.connect()?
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

impl PendingSpeech {
    pub fn append(&mut self, pcm: &[u8]) -> Result<(), String> {
        if self.failed {
            return Err(WRITE_ERROR.to_owned());
        }
        if pcm.len() % 2 != 0 {
            self.failed = true;
            return Err(PCM_ALIGNMENT_ERROR.to_owned());
        }
        let Some(pcm_bytes) = u32::try_from(pcm.len())
            .ok()
            .and_then(|length| self.pcm_bytes.checked_add(length))
            .filter(|length| *length <= MAX_PCM_BYTES)
        else {
            self.failed = true;
            return Err(PCM_SIZE_ERROR.to_owned());
        };
        if self
            .file
            .as_mut()
            .expect("pending speech owns its open file")
            .write_all(pcm)
            .is_err()
        {
            self.failed = true;
            return Err(WRITE_ERROR.to_owned());
        }
        self.pcm_bytes = pcm_bytes;
        Ok(())
    }

    pub fn finish(mut self) -> Result<SpeechRecord, String> {
        if self.failed {
            return Err(WRITE_ERROR.to_owned());
        }
        if self.pcm_bytes == 0 {
            return Err(EMPTY_PCM_ERROR.to_owned());
        }
        let file = self.file.as_mut().expect("pending speech owns its open file");
        file.seek(SeekFrom::Start(0))
            .and_then(|_| file.write_all(&wav_header(self.pcm_bytes)))
            .and_then(|()| file.flush())
            .and_then(|()| file.sync_all())
            .map_err(|_| WRITE_ERROR.to_owned())?;
        drop(self.file.take());

        // A same-directory hard link publishes atomically without replacing any
        // existing file; portable rename would overwrite a colliding target.
        fs::hard_link(&self.part_path, &self.final_path).map_err(|_| {
            "无法提交音频文件，请确认音频目录所在文件系统支持硬链接并检查目录权限".to_owned()
        })?;
        self.published = true;
        fs::remove_file(&self.part_path)
            .map_err(|_| "无法清理临时音频文件，请检查目录权限".to_owned())?;
        self.owns_part = false;
        self.store.insert_record(
            self.record
                .as_ref()
                .expect("pending speech retains its metadata until committed"),
        )?;
        self.committed = true;
        Ok(self
            .record
            .take()
            .expect("committed speech retains its metadata"))
    }
}

impl Drop for PendingSpeech {
    fn drop(&mut self) {
        // Windows must release the writer before either path can be removed.
        drop(self.file.take());
        if !self.committed {
            if self.owns_part {
                let _ = fs::remove_file(&self.part_path);
            }
            if self.published {
                let _ = fs::remove_file(&self.final_path);
            }
        }
    }
}

fn wav_header(pcm_bytes: u32) -> [u8; 44] {
    let mut header = [0; 44];
    header[0..4].copy_from_slice(b"RIFF");
    header[4..8].copy_from_slice(&(36 + pcm_bytes).to_le_bytes());
    header[8..12].copy_from_slice(b"WAVE");
    header[12..16].copy_from_slice(b"fmt ");
    header[16..20].copy_from_slice(&16_u32.to_le_bytes());
    header[20..22].copy_from_slice(&1_u16.to_le_bytes());
    header[22..24].copy_from_slice(&1_u16.to_le_bytes());
    header[24..28].copy_from_slice(&24_000_u32.to_le_bytes());
    header[28..32].copy_from_slice(&48_000_u32.to_le_bytes());
    header[32..34].copy_from_slice(&2_u16.to_le_bytes());
    header[34..36].copy_from_slice(&16_u16.to_le_bytes());
    header[36..40].copy_from_slice(b"data");
    header[40..44].copy_from_slice(&pcm_bytes.to_le_bytes());
    header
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

#[cfg(test)]
mod stream_tests {
    use super::*;

    #[test]
    fn stream_writes_real_pcm_and_commits_standard_wav_with_metadata() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let store = HistoryStore::new(directory.path().to_owned()).expect("history store");
        let mut pending = store
            .begin_stream(" \n真实采样测试 \t", "mimo_default", " 轻声 \n")
            .expect("begin stream");
        let part_path = pending.part_path.clone();
        let final_path = pending.final_path.clone();
        assert_eq!(part_path.extension().and_then(|value| value.to_str()), Some("part"));
        assert!(!final_path.exists());
        assert_eq!(fs::metadata(&part_path).expect("provisional WAV").len(), 44);

        let pcm = [0x00, 0x80, 0xc7, 0xcf, 0x00, 0x00, 0x01, 0x00, 0xff, 0x7f];
        pending.append(&pcm[..4]).expect("first PCM packet");
        assert_eq!(
            &fs::read(&part_path).expect("incremental PCM")[44..],
            &pcm[..4]
        );
        pending.append(&pcm[4..]).expect("second PCM packet");
        let reopened = HistoryStore::new(directory.path().to_owned()).expect("reopen during stream");
        assert!(reopened.list().expect("uncommitted history").is_empty());
        assert_eq!(fs::read_dir(&store.audio_dir).expect("pending entries").count(), 1);

        let record = pending.finish().expect("commit stream");
        assert!(!part_path.exists());
        assert_eq!(PathBuf::from(&record.path), final_path);
        assert_eq!(record.text.as_deref(), Some("真实采样测试"));
        assert_eq!(record.title, "真实采样测试");
        assert_eq!(record.style.as_deref(), Some("轻声"));
        assert_eq!(record.voice.as_deref(), Some("mimo_default"));
        assert_eq!(record.model.as_deref(), Some("mimo-v2.5-tts"));
        assert!(record.file_exists);
        assert!(record.created_at > 0);
        let audio = fs::read(&record.path).expect("committed WAV");
        assert_eq!(audio.len(), 54);
        assert_eq!(&audio[0..4], b"RIFF");
        assert_eq!(&audio[4..8], &46_u32.to_le_bytes());
        assert_eq!(&audio[8..16], b"WAVEfmt ");
        assert_eq!(&audio[16..20], &16_u32.to_le_bytes());
        assert_eq!(&audio[20..22], &1_u16.to_le_bytes());
        assert_eq!(&audio[22..24], &1_u16.to_le_bytes());
        assert_eq!(&audio[24..28], &24_000_u32.to_le_bytes());
        assert_eq!(&audio[28..32], &48_000_u32.to_le_bytes());
        assert_eq!(&audio[32..34], &2_u16.to_le_bytes());
        assert_eq!(&audio[34..36], &16_u16.to_le_bytes());
        assert_eq!(&audio[36..40], b"data");
        assert_eq!(&audio[40..44], &10_u32.to_le_bytes());
        assert_eq!(&audio[44..], &pcm);
        let samples: Vec<i16> = audio[44..]
            .chunks_exact(2)
            .map(|sample| i16::from_le_bytes([sample[0], sample[1]]))
            .collect();
        assert_eq!(samples, [i16::MIN, -12345, 0, 1, i16::MAX]);
        assert_eq!(store.list().expect("committed history"), vec![record]);
    }

    #[test]
    fn dropping_uncommitted_stream_removes_only_its_own_open_file() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let store = HistoryStore::new(directory.path().to_owned()).expect("history store");
        let previous = store
            .save(b"keep previous recording", "旧配音", "mimo_default", "")
            .expect("previous recording");
        let unrelated_part = store.audio_dir.join("unrelated.part");
        fs::write(&unrelated_part, b"keep unrelated part").expect("unrelated partial file");
        let mut pending = store
            .begin_stream("取消配音", "mimo_default", "")
            .expect("begin stream");
        pending.append(&[0x34, 0x12]).expect("PCM packet");
        let part_path = pending.part_path.clone();
        let final_path = pending.final_path.clone();

        drop(pending);

        assert!(!part_path.exists());
        assert!(!final_path.exists());
        assert_eq!(
            fs::read(&previous.path).expect("previous audio remains"),
            b"keep previous recording"
        );
        assert_eq!(
            fs::read(&unrelated_part).expect("unrelated partial remains"),
            b"keep unrelated part"
        );
        assert_eq!(store.list().expect("unchanged history"), vec![previous]);
        assert_eq!(fs::read_dir(&store.audio_dir).expect("audio entries").count(), 2);
    }

    #[test]
    fn empty_and_incomplete_pcm_cannot_be_committed() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let store = HistoryStore::new(directory.path().to_owned()).expect("history store");
        let empty = store
            .begin_stream("空音频", "mimo_default", "")
            .expect("empty stream");
        let empty_path = empty.part_path.clone();
        assert_eq!(empty.finish(), Err(EMPTY_PCM_ERROR.to_owned()));
        assert!(!empty_path.exists());

        let mut incomplete = store
            .begin_stream("不完整音频", "mimo_default", "")
            .expect("incomplete stream");
        incomplete.append(&[0, 0]).expect("complete sample");
        let incomplete_path = incomplete.part_path.clone();
        assert_eq!(
            incomplete.append(&[1, 2, 3]),
            Err(PCM_ALIGNMENT_ERROR.to_owned())
        );
        assert_eq!(fs::metadata(&incomplete_path).expect("unchanged PCM").len(), 46);
        assert!(incomplete.finish().is_err());
        assert!(!incomplete_path.exists());
        assert!(store.list().expect("empty history").is_empty());
        assert_eq!(fs::read_dir(&store.audio_dir).expect("audio entries").count(), 0);
    }

    #[test]
    fn failed_stream_insert_removes_published_wav_and_preserves_previous_audio() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let store = HistoryStore::new(directory.path().to_owned()).expect("history store");
        let previous = store
            .save(b"keep previous recording", "旧配音", "mimo_default", "")
            .expect("previous recording");
        let mut pending = store
            .begin_stream("不能入库", "mimo_default", "")
            .expect("begin stream");
        pending.append(&[0x34, 0x12]).expect("PCM packet");
        let part_path = pending.part_path.clone();
        let final_path = pending.final_path.clone();
        let connection = store.connect().expect("database fixture");
        connection
            .execute_batch(
                "CREATE TRIGGER reject_new_speech BEFORE INSERT ON speech_history
                 BEGIN SELECT RAISE(ABORT, 'reject stream fixture'); END;",
            )
            .expect("reject inserts without changing previous records");
        drop(connection);

        assert_eq!(pending.finish(), Err(DATABASE_ERROR.to_owned()));

        assert!(!part_path.exists());
        assert!(!final_path.exists());
        assert_eq!(
            fs::read(&previous.path).expect("previous audio remains"),
            b"keep previous recording"
        );
        assert_eq!(store.list().expect("previous history remains"), vec![previous]);
        assert_eq!(fs::read_dir(&store.audio_dir).expect("audio entries").count(), 1);
    }

    #[test]
    fn colliding_final_file_is_never_overwritten_or_removed() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let store = HistoryStore::new(directory.path().to_owned()).expect("history store");
        let mut pending = store
            .begin_stream("文件冲突", "mimo_default", "")
            .expect("begin stream");
        pending.append(&[0, 0]).expect("PCM packet");
        let part_path = pending.part_path.clone();
        let final_path = pending.final_path.clone();
        fs::write(&final_path, b"unrelated existing audio").expect("colliding file");

        assert!(pending.finish().is_err());

        assert!(!part_path.exists());
        assert_eq!(
            fs::read(&final_path).expect("colliding file remains"),
            b"unrelated existing audio"
        );
        assert!(store.list().expect("uncommitted history").is_empty());
    }

    #[test]
    fn riff32_limit_rejects_sample_without_allocating_a_giant_recording() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let store = HistoryStore::new(directory.path().to_owned()).expect("history store");
        let mut pending = store
            .begin_stream("超长音频", "mimo_default", "")
            .expect("begin stream");
        pending.pcm_bytes = MAX_PCM_BYTES & !1;
        assert_eq!(pending.append(&[0, 0]), Err(PCM_SIZE_ERROR.to_owned()));
        assert!(pending.finish().is_err());
        assert_eq!(fs::read_dir(&store.audio_dir).expect("audio entries").count(), 0);
        assert!(store.list().expect("uncommitted history").is_empty());
    }
}
