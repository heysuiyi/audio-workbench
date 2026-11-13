use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const DATABASE_ERROR: &str = "无法读取或保存配音历史记录，请检查磁盘空间和目录权限";
const DIRECTORY_ERROR: &str = "无法访问应用音频目录，请检查目录权限";
const CREATE_ERROR: &str = "无法创建音频文件，请检查磁盘空间和目录权限";
const WRITE_ERROR: &str = "音频写入失败，请检查磁盘空间和目录权限";
const RECORD_NOT_FOUND_ERROR: &str = "找不到该配音历史记录，可能已被删除";
const UNSAFE_AUDIO_ERROR: &str = "音频路径不安全：仅可操作应用音频目录中的普通 WAV 文件";
const AUDIO_ACCESS_ERROR: &str = "无法访问音频文件，请检查文件状态和目录权限";
const EXPORT_ERROR: &str = "导出音频失败，请检查目标文件、磁盘空间和目录权限";
const EMPTY_PCM_ERROR: &str = "流式音频没有有效的 PCM 采样";
const PCM_ALIGNMENT_ERROR: &str = "流式音频包含不完整的 PCM 采样";
const PCM_SIZE_ERROR: &str = "流式音频超出 WAV 文件大小限制";
const MAX_PCM_BYTES: u32 = u32::MAX - 36;

#[derive(Clone)]
pub struct HistoryStore {
    database_path: PathBuf,
    audio_dir: PathBuf,
    edits_dir: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioKind {
    Speech,
    Edit,
}

impl AudioKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Speech => "speech",
            Self::Edit => "edit",
        }
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioRecord {
    pub kind: AudioKind,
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
    record: Option<AudioRecord>,
    file: Option<File>,
    part_path: PathBuf,
    final_path: PathBuf,
    pcm_bytes: u32,
    failed: bool,
    owns_part: bool,
    published: bool,
    committed: bool,
}

pub(crate) struct PendingEdit {
    store: HistoryStore,
    record: Option<AudioRecord>,
    file: Option<File>,
    part_path: PathBuf,
    final_path: PathBuf,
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

        let audio_dir = fs::canonicalize(audio_dir).map_err(|_| DIRECTORY_ERROR.to_owned())?;
        let edits_dir = audio_dir.join("edits");
        fs::create_dir_all(&edits_dir).map_err(|_| DIRECTORY_ERROR.to_owned())?;
        let edits_metadata = fs::symlink_metadata(&edits_dir).map_err(|_| DIRECTORY_ERROR.to_owned())?;
        if !edits_metadata.is_dir() || edits_metadata.file_type().is_symlink() {
            return Err("应用音频目录不能是符号链接".to_owned());
        }
        let canonical_edits = fs::canonicalize(&edits_dir).map_err(|_| DIRECTORY_ERROR.to_owned())?;
        if canonical_edits != edits_dir {
            return Err(UNSAFE_AUDIO_ERROR.to_owned());
        }
        let store = Self {
            database_path: data_dir.join("history.sqlite3"),
            audio_dir,
            edits_dir,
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
                    file_name TEXT NOT NULL UNIQUE,
                    kind TEXT NOT NULL DEFAULT 'speech'
                );",
            )
            .map_err(|_| DATABASE_ERROR.to_owned())?;
        {
            let transaction = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(|_| DATABASE_ERROR.to_owned())?;
            let has_kind = {
                let mut statement = transaction.prepare("PRAGMA table_info(speech_history)")
                    .map_err(|_| DATABASE_ERROR.to_owned())?;
                let columns = statement.query_map([], |row| row.get::<_, String>(1))
                    .map_err(|_| DATABASE_ERROR.to_owned())?;
                let mut found = false;
                for column in columns {
                    if column.map_err(|_| DATABASE_ERROR.to_owned())? == "kind" {
                        found = true;
                    }
                }
                found
            };
            if !has_kind {
                transaction.execute_batch(
                    "ALTER TABLE speech_history ADD COLUMN kind TEXT NOT NULL DEFAULT 'speech'"
                ).map_err(|_| DATABASE_ERROR.to_owned())?;
            }
            transaction.commit().map_err(|_| DATABASE_ERROR.to_owned())?;
        }
        store.import_legacy(&mut connection)?;
        Ok(store)
    }

    pub fn save(
        &self,
        audio: &[u8],
        text: &str,
        voice: &str,
        style: &str,
    ) -> Result<AudioRecord, String> {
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

    pub(crate) fn begin_edit(&self) -> Result<PendingEdit, String> {
        let created_at = epoch_millis(SystemTime::now())?;
        let local_time: Option<String> = self.connect()?
            .query_row(
                "SELECT strftime('%Y-%m-%d %H:%M:%S', ?1 / 1000.0, 'unixepoch', 'localtime')",
                [created_at],
                |row| row.get(0),
            )
            .map_err(|_| DATABASE_ERROR.to_owned())?;
        let local_time = local_time.ok_or_else(|| "无法获取本地时间".to_owned())?;
        let id = Uuid::new_v4().to_string();
        let file_name = format!("edit-{id}.wav");
        let owner = self.directory_for_kind(AudioKind::Edit)?;
        let final_path = owner.join(&file_name);
        let part_path = final_path.with_extension("part");
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part_path)
            .map_err(|_| CREATE_ERROR.to_owned())?;
        let record = AudioRecord {
            kind: AudioKind::Edit,
            id,
            title: format!("音频编辑 · {local_time}"),
            created_at,
            text: None,
            model: None,
            voice: None,
            style: None,
            path: dunce::simplified(&final_path).to_string_lossy().into_owned(),
            file_name,
            file_exists: true,
        };
        Ok(PendingEdit {
            store: self.clone(),
            record: Some(record),
            file: Some(file),
            part_path,
            final_path,
            published: false,
            committed: false,
        })
    }

    pub fn list(&self, kind: AudioKind) -> Result<Vec<AudioRecord>, String> {
        let connection = self.connect()?;
        let mut statement = connection
            .prepare(
                "SELECT id, title, created_at, text, model, voice, style, file_name, kind
                 FROM speech_history WHERE kind = ?1 ORDER BY created_at DESC, id DESC",
            )
            .map_err(|_| DATABASE_ERROR.to_owned())?;
        let records = statement
            .query_map([kind.as_str()], Self::record_from_row)
            .map_err(|_| DATABASE_ERROR.to_owned())?;
        records
            .map(|record| {
                let record = record.map_err(|_| DATABASE_ERROR.to_owned())?;
                self.resolve_record(record).map(|(record, _)| record)
            })
            .collect()
    }

    pub fn get(&self, kind: AudioKind, id: &str) -> Result<AudioRecord, String> {
        let connection = self.connect()?;
        self.find_record(&connection, kind, id).map(|(record, _)| record)
    }

    pub fn rename(&self, kind: AudioKind, id: &str, title: &str) -> Result<AudioRecord, String> {
        let title = title.trim();
        if title.is_empty() {
            return Err("配音标题不能为空".to_owned());
        }
        if title.chars().take(121).count() > 120 {
            return Err("配音标题不能超过 120 个字符".to_owned());
        }
        let mut connection = self.connect()?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| DATABASE_ERROR.to_owned())?;
        let (mut record, _) = self.find_record(&transaction, kind, id)?;
        let changed = transaction
            .execute(
                "UPDATE speech_history SET title = ?1 WHERE id = ?2 AND kind = ?3",
                params![title, id, kind.as_str()],
            )
            .map_err(|_| DATABASE_ERROR.to_owned())?;
        if changed != 1 {
            return Err(DATABASE_ERROR.to_owned());
        }
        transaction.commit().map_err(|_| DATABASE_ERROR.to_owned())?;
        record.title = title.to_owned();
        Ok(record)
    }

    pub fn delete(&self, kind: AudioKind, id: &str) -> Result<(), String> {
        let mut connection = self.connect()?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| DATABASE_ERROR.to_owned())?;
        let (_, path) = self.find_record(&transaction, kind, id)?;
        let file_exists = self.audio_file_exists(&path, true)?;
        // SQL must succeed before touching the file. Any unlink error drops the
        // uncommitted transaction, restoring the row.
        let changed = transaction
            .execute("DELETE FROM speech_history WHERE id = ?1 AND kind = ?2", params![id, kind.as_str()])
            .map_err(|_| DATABASE_ERROR.to_owned())?;
        if changed != 1 {
            return Err(DATABASE_ERROR.to_owned());
        }
        if file_exists {
            match fs::remove_file(path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err("无法删除音频文件，请检查文件占用和目录权限".to_owned()),
            }
        }
        // SQLite and the filesystem cannot commit atomically across power loss.
        // A failed commit can leave a missing-file row, which remains retryable.
        transaction.commit().map_err(|_| DATABASE_ERROR.to_owned())
    }

    pub fn export(&self, kind: AudioKind, id: &str, destination: &Path) -> Result<(), String> {
        let connection = self.connect()?;
        let (_, source_path) = self.find_record(&connection, kind, id)?;
        if !self.audio_file_exists(&source_path, true)? {
            return Err("音频文件不存在，无法导出".to_owned());
        }
        if !destination.is_absolute() {
            return Err("导出位置必须是绝对路径的 WAV 文件".to_owned());
        }
        let file_name = destination
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| Self::is_wav_file_name(name))
            .ok_or_else(|| "导出位置必须是绝对路径的 WAV 文件".to_owned())?;
        let parent = destination
            .parent()
            .and_then(|parent| fs::canonicalize(parent).ok())
            .filter(|parent| parent.is_dir())
            .ok_or_else(|| "导出目录不存在或无法访问".to_owned())?;
        if parent.starts_with(&self.audio_dir) {
            return Err("不能导出到应用管理的音频目录，请选择其他目录".to_owned());
        }
        let destination = parent.join(file_name);
        let mut source = File::open(&source_path).map_err(|_| AUDIO_ACCESS_ERROR.to_owned())?;
        // Recheck after opening: never copy a known symlink or nonregular file.
        // Canonicalization also rejects a source redirected outside its owner.
        if !source
            .metadata()
            .map_err(|_| AUDIO_ACCESS_ERROR.to_owned())?
            .is_file()
            || !self.audio_file_exists(&source_path, true)?
            || fs::canonicalize(&source_path).map_err(|_| AUDIO_ACCESS_ERROR.to_owned())?
                != source_path
        {
            return Err(UNSAFE_AUDIO_ERROR.to_owned());
        }
        let temporary_path = parent.join(format!(".audio-workbench-export-{}.tmp", Uuid::new_v4()));
        let mut temporary = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary_path)
            .map_err(|_| EXPORT_ERROR.to_owned())?;
        let copied = std::io::copy(&mut source, &mut temporary)
            .and_then(|_| temporary.sync_all())
            .map_err(|_| EXPORT_ERROR.to_owned());
        // Close before publication/cleanup, including on Windows.
        drop(temporary);
        drop(source);
        let published = copied.and_then(|()| {
            // The native Save dialog has confirmed replacement. Same-directory
            // rename publishes complete bytes without following a target symlink.
            fs::rename(&temporary_path, &destination).map_err(|_| EXPORT_ERROR.to_owned())
        });
        if let Err(error) = published {
            if let Err(cleanup) = fs::remove_file(&temporary_path) {
                if cleanup.kind() != std::io::ErrorKind::NotFound {
                    return Err("导出失败且无法清理临时文件，请检查目标目录权限".to_owned());
                }
            }
            return Err(error);
        }
        Ok(())
    }

    fn record_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<AudioRecord> {
        let kind = match row.get::<_, String>(8)?.as_str() {
            "speech" => AudioKind::Speech,
            "edit" => AudioKind::Edit,
            _ => return Err(rusqlite::Error::InvalidColumnType(8, "kind".to_owned(), rusqlite::types::Type::Text)),
        };
        Ok(AudioRecord {
            kind,
            id: row.get(0)?,
            title: row.get(1)?,
            created_at: row.get(2)?,
            text: row.get(3)?,
            model: row.get(4)?,
            voice: row.get(5)?,
            style: row.get(6)?,
            path: String::new(),
            file_name: row.get(7)?,
            file_exists: false,
        })
    }

    fn find_record(
        &self,
        connection: &Connection,
        kind: AudioKind,
        id: &str,
    ) -> Result<(AudioRecord, PathBuf), String> {
        let record = connection
            .query_row(
                "SELECT id, title, created_at, text, model, voice, style, file_name, kind
                 FROM speech_history WHERE id = ?1 AND kind = ?2",
                params![id, kind.as_str()],
                Self::record_from_row,
            )
            .optional()
            .map_err(|_| DATABASE_ERROR.to_owned())?
            .ok_or_else(|| RECORD_NOT_FOUND_ERROR.to_owned())?;
        self.resolve_record(record)
    }

    fn resolve_record(&self, mut record: AudioRecord) -> Result<(AudioRecord, PathBuf), String> {
        if !Self::is_wav_file_name(&record.file_name) {
            return Err(UNSAFE_AUDIO_ERROR.to_owned());
        }
        let path = self.directory_for_kind(record.kind)?.join(&record.file_name);
        record.file_exists = self.audio_file_exists(&path, false)?;
        record.path = dunce::simplified(&path).to_string_lossy().into_owned();
        Ok((record, path))
    }

    fn directory_for_kind(&self, kind: AudioKind) -> Result<&Path, String> {
        let directory = fs::symlink_metadata(&self.audio_dir)
            .map_err(|_| DIRECTORY_ERROR.to_owned())?;
        if !directory.is_dir()
            || directory.file_type().is_symlink()
            || fs::canonicalize(&self.audio_dir).map_err(|_| DIRECTORY_ERROR.to_owned())?
                != self.audio_dir
        {
            return Err(UNSAFE_AUDIO_ERROR.to_owned());
        }
        match kind {
            AudioKind::Speech => Ok(&self.audio_dir),
            AudioKind::Edit => {
                let directory = fs::symlink_metadata(&self.edits_dir)
                    .map_err(|_| DIRECTORY_ERROR.to_owned())?;
                if !directory.is_dir()
                    || directory.file_type().is_symlink()
                    || fs::canonicalize(&self.edits_dir).map_err(|_| DIRECTORY_ERROR.to_owned())?
                        != self.edits_dir
                {
                    return Err(UNSAFE_AUDIO_ERROR.to_owned());
                }
                Ok(&self.edits_dir)
            }
        }
    }
    /// Resolve a history source for native consumers without accepting caller paths.
    pub fn audio_path(&self, kind: AudioKind, id: &str) -> Result<PathBuf, String> {
        let connection = self.connect()?;
        let (_, path) = self.find_record(&connection, kind, id)?;
        if !self.audio_file_exists(&path, true)? {
            return Err("音频文件不存在或不可用，请刷新状态".to_owned());
        }
        Ok(path)
    }


    fn is_wav_file_name(file_name: &str) -> bool {
        // Reject Windows separators and alternate data streams on every platform.
        if file_name.contains(['/', '\\', ':']) {
            return false;
        }
        let path = Path::new(file_name);
        let mut components = path.components();
        matches!(components.next(), Some(Component::Normal(_)))
            && components.next().is_none()
            && path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("wav"))
    }

    fn audio_file_exists(&self, path: &Path, reject_unsafe: bool) -> Result<bool, String> {
        match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => Ok(true),
            Ok(_) if reject_unsafe => Err(UNSAFE_AUDIO_ERROR.to_owned()),
            Ok(_) => Ok(false),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(_) => Err(AUDIO_ACCESS_ERROR.to_owned()),
        }
    }

    fn connect(&self) -> Result<Connection, String> {
        Connection::open(&self.database_path).map_err(|_| DATABASE_ERROR.to_owned())
    }

    fn create_record(&self, text: &str, voice: &str, style: &str) -> Result<AudioRecord, String> {
        let id = Uuid::new_v4().to_string();
        let file_name = format!("speech-{id}.wav");
        let path = self.audio_dir.join(&file_name);
        let text = text.trim();
        Ok(AudioRecord {
            kind: AudioKind::Speech,
            id,
            title: speech_title(text),
            created_at: epoch_millis(SystemTime::now())?,
            text: Some(text.to_owned()),
            model: Some("mimo-v2.5-tts".to_owned()),
            voice: Some(voice.to_owned()),
            style: Some(style.trim().to_owned()),
            path: dunce::simplified(&path).to_string_lossy().into_owned(),
            file_name,
            file_exists: true,
        })
    }

    fn insert_record(&self, record: &AudioRecord) -> Result<(), String> {
        self.connect()?
            .execute(
                "INSERT INTO speech_history
                    (id, title, created_at, text, model, voice, style, file_name, kind)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    record.id,
                    record.title,
                    record.created_at,
                    record.text,
                    record.model,
                    record.voice,
                    record.style,
                    record.file_name,
                    record.kind.as_str(),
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

impl PendingEdit {
    pub(crate) fn take_file(&mut self) -> File {
        self.file.take().expect("pending edit owns its open file")
    }

    pub(crate) fn finish(mut self, frames: u64) -> Result<AudioRecord, String> {
        drop(self.file.take());
        self.store.directory_for_kind(AudioKind::Edit)?;
        let metadata = fs::symlink_metadata(&self.part_path).map_err(|_| WRITE_ERROR.to_owned())?;
        if !metadata.is_file() || metadata.file_type().is_symlink()
            || fs::canonicalize(&self.part_path).map_err(|_| WRITE_ERROR.to_owned())? != self.part_path
        {
            return Err(UNSAFE_AUDIO_ERROR.to_owned());
        }
        let data_bytes = frames.checked_mul(4)
            .filter(|bytes| frames > 0 && *bytes <= u64::from(MAX_PCM_BYTES))
            .ok_or_else(|| "编辑音频超出 WAV 文件大小限制".to_owned())?;
        if metadata.len() != 44 + data_bytes {
            return Err("编辑音频文件不完整，请重新保存".to_owned());
        }
        let mut file = OpenOptions::new().read(true).write(true).open(&self.part_path)
            .map_err(|_| WRITE_ERROR.to_owned())?;
        let mut header = [0_u8; 44];
        file.read_exact(&mut header).map_err(|_| WRITE_ERROR.to_owned())?;
        let bytes = data_bytes as u32;
        if &header[0..4] != b"RIFF"
            || header[4..8] != (36 + bytes).to_le_bytes()
            || &header[8..16] != b"WAVEfmt "
            || header[16..20] != 16_u32.to_le_bytes()
            || header[20..22] != 1_u16.to_le_bytes()
            || header[22..24] != 2_u16.to_le_bytes()
            || header[24..28] != 48_000_u32.to_le_bytes()
            || header[28..32] != 192_000_u32.to_le_bytes()
            || header[32..34] != 4_u16.to_le_bytes()
            || header[34..36] != 16_u16.to_le_bytes()
            || &header[36..40] != b"data"
            || header[40..44] != bytes.to_le_bytes()
        {
            return Err("编辑音频文件头无效，请重新保存".to_owned());
        }
        file.seek(SeekFrom::Start(0)).map_err(|_| WRITE_ERROR.to_owned())?;
        {
            let reader = hound::WavReader::new(&mut file)
                .map_err(|_| "编辑音频文件头无效，请重新保存".to_owned())?;
            let spec = reader.spec();
            if spec.channels != 2 || spec.sample_rate != 48_000
                || spec.bits_per_sample != 16 || spec.sample_format != hound::SampleFormat::Int
                || u64::from(reader.duration()) != frames || u64::from(reader.len()) != frames * 2
            {
                return Err("编辑音频文件不完整，请重新保存".to_owned());
            }
        }
        file.sync_all().map_err(|_| WRITE_ERROR.to_owned())?;
        drop(file);

        fs::hard_link(&self.part_path, &self.final_path).map_err(|_| {
            "无法提交音频文件，请确认音频目录所在文件系统支持硬链接并检查目录权限".to_owned()
        })?;
        self.published = true;
        fs::remove_file(&self.part_path)
            .map_err(|_| "无法清理临时音频文件，请检查目录权限".to_owned())?;
        self.store.insert_record(
            self.record.as_ref().expect("pending edit retains its metadata"),
        )?;
        self.committed = true;
        Ok(self.record.take().expect("committed edit retains its metadata"))
    }
}

impl Drop for PendingEdit {
    fn drop(&mut self) {
        drop(self.file.take());
        if !self.committed {
            let _ = fs::remove_file(&self.part_path);
            if self.published {
                let _ = fs::remove_file(&self.final_path);
            }
        }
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

    pub fn finish(mut self) -> Result<AudioRecord, String> {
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
    fn old_database_migration_is_idempotent_and_preserves_legacy_records() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let audio = directory.path().join("audio");
        fs::create_dir(&audio).expect("audio directory");
        fs::write(audio.join("known.wav"), b"known").expect("known audio");
        fs::write(audio.join("legacy.wav"), b"legacy").expect("legacy audio");
        let connection = Connection::open(directory.path().join("history.sqlite3")).expect("old database");
        connection.execute_batch(
            "CREATE TABLE speech_history (
                id TEXT PRIMARY KEY NOT NULL, title TEXT NOT NULL, created_at INTEGER NOT NULL,
                text TEXT, model TEXT, voice TEXT, style TEXT, file_name TEXT NOT NULL UNIQUE
            );
            INSERT INTO speech_history VALUES
                ('old-id', 'old title', 123, 'old text', 'old model', 'old voice', 'old style', 'known.wav');"
        ).expect("old schema and record");
        drop(connection);

        let mut expected = None;
        for _ in 0..3 {
            let store = HistoryStore::new(directory.path().to_owned()).expect("migrate or reopen");
            let records = store.list(AudioKind::Speech).expect("speech records");
            assert_eq!(records.len(), 2);
            assert!(store.list(AudioKind::Edit).expect("edit records").is_empty());
            let old = records.iter().find(|record| record.id == "old-id").expect("old record");
            assert_eq!(old.kind, AudioKind::Speech);
            assert_eq!(old.title, "old title");
            assert_eq!(old.created_at, 123);
            assert_eq!(old.text.as_deref(), Some("old text"));
            assert_eq!(old.model.as_deref(), Some("old model"));
            assert_eq!(old.voice.as_deref(), Some("old voice"));
            assert_eq!(old.style.as_deref(), Some("old style"));
            assert_eq!(records.iter().find(|record| record.file_name == "legacy.wav").expect("legacy").kind, AudioKind::Speech);
            if let Some(previous) = expected {
                assert_eq!(records, previous);
            }
            expected = Some(records);
        }
    }

    #[test]
    fn kinds_isolate_listing_and_all_record_operations() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let store = HistoryStore::new(directory.path().to_owned()).expect("history store");
        let speech = store.save(b"speech bytes", "speech", "voice", "").expect("speech");
        let edit_path = store.edits_dir.join("edit.wav");
        fs::write(&edit_path, b"edit bytes").expect("edit audio");
        store.connect().expect("database").execute(
            "INSERT INTO speech_history (id, title, created_at, file_name, kind)
             VALUES ('edit-id', 'edit title', 456, 'edit.wav', 'edit')", []
        ).expect("edit record fixture");
        fs::write(store.edits_dir.join("orphan.wav"), b"orphan").expect("orphan edit");
        let store = HistoryStore::new(directory.path().to_owned()).expect("reopen");
        let edit = store.get(AudioKind::Edit, "edit-id").expect("edit record");
        assert_eq!(edit.kind, AudioKind::Edit);
        assert_eq!((edit.text.as_ref(), edit.model.as_ref(), edit.voice.as_ref(), edit.style.as_ref()), (None, None, None, None));
        assert_eq!(store.list(AudioKind::Speech).expect("speech list").as_slice(), std::slice::from_ref(&speech));
        assert_eq!(store.list(AudioKind::Edit).expect("edit list").as_slice(), std::slice::from_ref(&edit));
        let exports = tempfile::tempdir().expect("export directory");
        let destination = exports.path().join("copy.wav");
        for (wrong, id) in [(AudioKind::Speech, "edit-id"), (AudioKind::Edit, speech.id.as_str())] {
            assert_eq!(store.get(wrong, id), Err(RECORD_NOT_FOUND_ERROR.to_owned()));
            assert_eq!(store.rename(wrong, id, "wrong"), Err(RECORD_NOT_FOUND_ERROR.to_owned()));
            assert_eq!(store.delete(wrong, id), Err(RECORD_NOT_FOUND_ERROR.to_owned()));
            assert_eq!(store.export(wrong, id, &destination), Err(RECORD_NOT_FOUND_ERROR.to_owned()));
            assert_eq!(store.audio_path(wrong, id), Err(RECORD_NOT_FOUND_ERROR.to_owned()));
        }
        assert!(!destination.exists());
        assert!(store.rename(AudioKind::Edit, "edit-id", &"字".repeat(121)).is_err());
        assert_eq!(store.rename(AudioKind::Edit, "edit-id", " 编辑 ").expect("rename edit").title, "编辑");
        assert_eq!(store.rename(AudioKind::Speech, &speech.id, "语音").expect("rename speech").title, "语音");
        store.export(AudioKind::Edit, "edit-id", &destination).expect("export edit");
        assert_eq!(fs::read(&destination).expect("exported edit"), b"edit bytes");
        assert!(store.export(AudioKind::Edit, "edit-id", &store.edits_dir.join("copy.wav")).is_err());
        store.delete(AudioKind::Edit, "edit-id").expect("delete edit");
        assert!(!edit_path.exists());
        assert_eq!(fs::read(&speech.path).expect("speech retained"), b"speech bytes");
        assert_eq!(fs::read(&destination).expect("export retained"), b"edit bytes");
        assert!(store.list(AudioKind::Edit).expect("empty edit list").is_empty());
        assert_eq!(store.list(AudioKind::Speech).expect("speech retained").len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn edit_directory_symlink_is_rejected_at_startup_and_after_replacement() {
        use std::os::unix::fs::symlink;
        let directory = tempfile::tempdir().expect("temporary directory");
        let external = tempfile::tempdir().expect("external directory");
        let audio = directory.path().join("audio");
        fs::create_dir(&audio).expect("audio directory");
        symlink(external.path(), audio.join("edits")).expect("directory link");
        assert!(HistoryStore::new(directory.path().to_owned()).is_err());
        fs::remove_file(audio.join("edits")).expect("remove link");
        let store = HistoryStore::new(directory.path().to_owned()).expect("history store");
        store.connect().expect("database").execute(
            "INSERT INTO speech_history (id, title, created_at, file_name, kind)
             VALUES ('edit-id', 'edit', 1, 'edit.wav', 'edit')", []
        ).expect("edit record fixture");
        fs::write(external.path().join("edit.wav"), b"external").expect("external audio");
        let linked_file = store.edits_dir.join("edit.wav");
        symlink(external.path().join("edit.wav"), &linked_file).expect("source link");
        assert!(!store.get(AudioKind::Edit, "edit-id").expect("nonplayable link").file_exists);
        assert!(store.audio_path(AudioKind::Edit, "edit-id").is_err());
        assert!(store.delete(AudioKind::Edit, "edit-id").is_err());
        assert!(store.export(AudioKind::Edit, "edit-id", &external.path().join("copy.wav")).is_err());
        fs::remove_file(linked_file).expect("remove source link");
        fs::remove_dir(&store.edits_dir).expect("remove edit directory");
        symlink(external.path(), &store.edits_dir).expect("replace edit directory");
        assert!(store.get(AudioKind::Edit, "edit-id").is_err());
        assert!(store.delete(AudioKind::Edit, "edit-id").is_err());
        assert_eq!(fs::read(external.path().join("edit.wav")).expect("external preserved"), b"external");
    }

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
        #[cfg(windows)]
        assert!(!saved.path.starts_with(r"\\?\"), "ordinary paths must be copyable");
        assert_eq!(fs::read(&saved.path).expect("saved audio"), b"RIFF-test-WAVE");
        drop(store);

        let reopened = HistoryStore::new(directory.path().to_owned()).expect("reopen history");
        assert_eq!(reopened.list(AudioKind::Speech).expect("saved records"), vec![saved]);
        let mut records = reopened.list(AudioKind::Speech).expect("saved records");
        fs::remove_file(&records[0].path).expect("remove audio only");
        records[0].file_exists = false;
        assert_eq!(reopened.list(AudioKind::Speech).expect("missing audio record"), records);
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
        let imported = store.list(AudioKind::Speech).expect("legacy records");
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
        let expected = store.list(AudioKind::Speech).expect("all records");
        assert_eq!(expected.len(), 2);
        assert!(expected.contains(&saved));
        drop(store);

        for _ in 0..2 {
            let reopened = HistoryStore::new(directory.path().to_owned()).expect("reopen history");
            assert_eq!(reopened.list(AudioKind::Speech).expect("unchanged records"), expected);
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
        assert_eq!(fs::read_dir(&audio_dir).expect("audio entries").count(), 2);
    }
}

#[cfg(test)]
mod edit_tests {
    use super::*;

    fn write_edit(pending: &mut PendingEdit) {
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::new(pending.take_file(), spec).expect("edit writer");
        for (left, right) in [(1234_i16, -1234_i16), (5678, -5678)] {
            writer.write_sample(left).expect("left");
            writer.write_sample(right).expect("right");
        }
        writer.finalize().expect("finish fixture");
    }

    #[test]
    fn edit_publication_is_isolated_and_history_operations_preserve_speech() {
        let temp = tempfile::tempdir().expect("temp directory");
        let store = HistoryStore::new(temp.path().join("data")).expect("history");
        let speech = store.save(b"speech remains", "原配音", "voice", "").expect("speech");
        let mut pending = store.begin_edit().expect("begin edit");
        let part = pending.part_path.clone();
        let final_path = pending.final_path.clone();
        write_edit(&mut pending);
        assert!(part.exists());
        assert!(!final_path.exists());
        let edit = pending.finish(2).expect("publish edit");
        assert!(!part.exists());
        assert!(final_path.exists());
        assert_eq!(edit.kind, AudioKind::Edit);
        assert_eq!((edit.text.as_ref(), edit.model.as_ref(), edit.voice.as_ref(), edit.style.as_ref()), (None, None, None, None));
        let local_time: String = store.connect().expect("database").query_row(
            "SELECT strftime('%Y-%m-%d %H:%M:%S', ?1 / 1000.0, 'unixepoch', 'localtime')",
            [edit.created_at], |row| row.get(0),
        ).expect("local time");
        assert_eq!(edit.title, format!("音频编辑 · {local_time}"));
        let mut wav = hound::WavReader::open(&final_path).expect("published WAV");
        assert_eq!(wav.spec().sample_rate, 48_000);
        assert_eq!(wav.spec().channels, 2);
        assert_eq!(wav.duration(), 2);
        assert_eq!(wav.samples::<i16>().collect::<Result<Vec<_>, _>>().expect("samples"), [1234, -1234, 5678, -5678]);
        drop(wav);
        assert_eq!(store.list(AudioKind::Speech).expect("speech"), vec![speech]);
        assert_eq!(store.list(AudioKind::Edit).expect("edit"), vec![edit]);
        let edit = store.list(AudioKind::Edit).expect("edit").remove(0);
        assert!(store.get(AudioKind::Speech, &edit.id).is_err());
        assert!(store.rename(AudioKind::Speech, &edit.id, "wrong").is_err());
        let renamed = store.rename(AudioKind::Edit, &edit.id, "剪辑").expect("rename");
        assert_eq!(renamed.title, "剪辑");
        let export = temp.path().join("export.wav");
        store.export(AudioKind::Edit, &edit.id, &export).expect("export");
        let exported = fs::read(&export).expect("export bytes");
        store.delete(AudioKind::Edit, &edit.id).expect("delete edit");
        assert!(!final_path.exists());
        assert_eq!(fs::read(&export).expect("export remains"), exported);
        assert_eq!(fs::read(store.list(AudioKind::Speech).expect("speech")[0].path.clone()).expect("speech remains"), b"speech remains");
        assert!(store.list(AudioKind::Edit).expect("edit").is_empty());
    }

    #[test]
    fn edit_collision_never_overwrites_or_removes_existing_file() {
        let temp = tempfile::tempdir().expect("temp directory");
        let store = HistoryStore::new(temp.path().to_owned()).expect("history");
        let mut pending = store.begin_edit().expect("begin edit");
        let part = pending.part_path.clone();
        let final_path = pending.final_path.clone();
        write_edit(&mut pending);
        fs::write(&final_path, b"existing file").expect("collision");
        assert!(pending.finish(2).is_err());
        assert!(!part.exists());
        assert_eq!(fs::read(&final_path).expect("existing file remains"), b"existing file");
        assert!(store.list(AudioKind::Edit).expect("edit history").is_empty());
    }

    #[test]
    fn failed_edit_insert_cleans_published_file_and_part() {
        let temp = tempfile::tempdir().expect("temp directory");
        let store = HistoryStore::new(temp.path().to_owned()).expect("history");
        let speech = store.save(b"speech remains", "原配音", "voice", "").expect("speech");
        let mut pending = store.begin_edit().expect("begin edit");
        let part = pending.part_path.clone();
        let final_path = pending.final_path.clone();
        write_edit(&mut pending);
        store.connect().expect("database").execute_batch(
            "CREATE TRIGGER reject_edit BEFORE INSERT ON speech_history
             WHEN NEW.kind = 'edit' BEGIN SELECT RAISE(ABORT, 'fixture'); END;",
        ).expect("reject edit insert");
        assert!(pending.finish(2).is_err());
        assert!(!part.exists());
        assert!(!final_path.exists());
        assert!(store.list(AudioKind::Edit).expect("edit history").is_empty());
        assert_eq!(store.list(AudioKind::Speech).expect("speech history"), vec![speech]);
    }

    #[test]
    fn failed_edit_write_removes_part_without_inserting_history() {
        use crate::audio_edit_render::{render_audio_into, RenderClip};
        let temp = tempfile::tempdir().expect("temp directory");
        let store = HistoryStore::new(temp.path().join("data")).expect("history");
        let cache = temp.path().join("source.pcm");
        fs::write(&cache, [0_u8; 8]).expect("one stereo frame");
        let mut pending = store.begin_edit().expect("begin edit");
        let part = pending.part_path.clone();
        let final_path = pending.final_path.clone();
        drop(pending.take_file());
        let read_only = File::open(&part).expect("read-only output");
        let clip = RenderClip { path: cache.clone(), source_frames: 1, start_frame: 0,
            end_frame: 1, offset_frame: 0, gain: 1.0 };
        assert!(render_audio_into(&[clip], read_only).is_err());
        drop(pending);
        assert!(!part.exists() && !final_path.exists());
        assert!(store.list(AudioKind::Edit).expect("history").is_empty());
        assert_eq!(fs::read(cache).expect("source remains"), [0_u8; 8]);
    }

    #[test]
    fn malformed_or_incomplete_edit_wav_cannot_be_published() {
        let temp = tempfile::tempdir().expect("temp directory");
        let store = HistoryStore::new(temp.path().to_owned()).expect("history");
        let mut wrong_header = store.begin_edit().expect("begin edit");
        let part = wrong_header.part_path.clone();
        let final_path = wrong_header.final_path.clone();
        write_edit(&mut wrong_header);
        let mut file = OpenOptions::new().write(true).open(&part).expect("open part");
        file.seek(SeekFrom::Start(24)).expect("sample rate");
        file.write_all(&24_000_u32.to_le_bytes()).expect("corrupt header");
        drop(file);
        assert!(wrong_header.finish(2).is_err());
        assert!(!part.exists() && !final_path.exists());

        let mut truncated = store.begin_edit().expect("begin edit");
        let part = truncated.part_path.clone();
        let final_path = truncated.final_path.clone();
        write_edit(&mut truncated);
        OpenOptions::new().write(true).open(&part).expect("open part").set_len(46).expect("truncate");
        assert!(truncated.finish(2).is_err());
        assert!(!part.exists() && !final_path.exists());
        assert!(store.list(AudioKind::Edit).expect("edit history").is_empty());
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
        assert!(reopened.list(AudioKind::Speech).expect("uncommitted history").is_empty());
        assert_eq!(fs::read_dir(&store.audio_dir).expect("pending entries").count(), 2);

        let record = pending.finish().expect("commit stream");
        assert!(!part_path.exists());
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
        assert_eq!(store.list(AudioKind::Speech).expect("committed history"), vec![record]);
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
        assert_eq!(store.list(AudioKind::Speech).expect("unchanged history"), vec![previous]);
        assert_eq!(fs::read_dir(&store.audio_dir).expect("audio entries").count(), 3);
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
        assert!(store.list(AudioKind::Speech).expect("empty history").is_empty());
        assert_eq!(fs::read_dir(&store.audio_dir).expect("audio entries").count(), 1);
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
        assert_eq!(store.list(AudioKind::Speech).expect("previous history remains"), vec![previous]);
        assert_eq!(fs::read_dir(&store.audio_dir).expect("audio entries").count(), 2);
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
        assert!(store.list(AudioKind::Speech).expect("uncommitted history").is_empty());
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
        assert_eq!(fs::read_dir(&store.audio_dir).expect("audio entries").count(), 1);
        assert!(store.list(AudioKind::Speech).expect("uncommitted history").is_empty());
    }
}

#[cfg(test)]
mod management_tests {
    use super::*;

    fn fixture() -> (tempfile::TempDir, HistoryStore, AudioRecord, Vec<u8>) {
        let directory = tempfile::tempdir().expect("temporary history directory");
        let store = HistoryStore::new(directory.path().to_owned()).expect("history store");
        let pcm = [0x00, 0x80, 0x34, 0x12, 0x00, 0x00, 0xff, 0x7f];
        let mut audio = wav_header(pcm.len() as u32).to_vec();
        audio.extend_from_slice(&pcm);
        let record = store
            .save(&audio, "原始配音文字", "fixture-voice", "原始风格")
            .expect("save fixture WAV");
        (directory, store, record, audio)
    }

    #[test]
    fn rename_changes_only_trimmed_title_and_validates_unicode_scalar_limit() {
        let (_directory, store, mut record, audio) = fixture();
        let renamed = store.rename(AudioKind::Speech, &record.id, " \n新的标题 🎵\t ").expect("rename");
        record.title = "新的标题 🎵".to_owned();
        assert_eq!(renamed, record);
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("fresh metadata"), record);
        assert_eq!(store.list(AudioKind::Speech).expect("sidebar metadata"), vec![record]);

        let record = store.list(AudioKind::Speech).expect("history").remove(0);
        for title in ["", " \n\t", &"字".repeat(121)] {
            assert!(store.rename(AudioKind::Speech, &record.id, title).is_err());
            assert_eq!(store.get(AudioKind::Speech, &record.id).expect("unchanged metadata"), record);
        }
        let title = "🎵".repeat(120);
        let renamed = store.rename(AudioKind::Speech, &record.id, &title).expect("120 Unicode scalars");
        assert_eq!(renamed.title, title);
        assert_eq!(renamed.text, record.text);
        assert_eq!(renamed.path, record.path);
        assert_eq!(renamed.file_name, record.file_name);
        assert_eq!(fs::read(&renamed.path).expect("unchanged WAV"), audio);
    }

    #[test]
    fn get_refreshes_removed_and_restored_audio_and_missing_record_can_be_renamed() {
        let (_directory, store, mut record, audio) = fixture();
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("present record"), record);
        fs::remove_file(&record.path).expect("remove fixture WAV");
        record.file_exists = false;
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("missing record"), record);
        record.title = "仍可重命名".to_owned();
        assert_eq!(
            store.rename(AudioKind::Speech, &record.id, "仍可重命名").expect("rename missing audio"),
            record
        );
        fs::write(&record.path, &audio).expect("restore fixture WAV");
        record.file_exists = true;
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("restored record"), record);
        assert_eq!(store.list(AudioKind::Speech).expect("refreshed history"), vec![record]);
    }

    #[test]
    fn unknown_ids_fail_without_creating_export_or_mutating_history() {
        let (_directory, store, record, audio) = fixture();
        let exports = tempfile::tempdir().expect("export directory");
        let destination = exports.path().join("unknown.wav");
        assert_eq!(store.get(AudioKind::Speech, "unknown"), Err(RECORD_NOT_FOUND_ERROR.to_owned()));
        assert_eq!(
            store.rename(AudioKind::Speech, "unknown", "title"),
            Err(RECORD_NOT_FOUND_ERROR.to_owned())
        );
        assert_eq!(store.delete(AudioKind::Speech, "unknown"), Err(RECORD_NOT_FOUND_ERROR.to_owned()));
        assert_eq!(
            store.export(AudioKind::Speech, "unknown", &destination),
            Err(RECORD_NOT_FOUND_ERROR.to_owned())
        );
        assert!(!destination.exists());
        assert_eq!(fs::read(&record.path).expect("original audio"), audio);
        assert_eq!(store.list(AudioKind::Speech).expect("unchanged history"), vec![record]);
    }

    #[test]
    fn export_copies_exact_bytes_replaces_confirmed_destination_and_preserves_source() {
        let (_directory, store, record, audio) = fixture();
        let exports = tempfile::tempdir().expect("export directory");
        let destination = exports.path().join("chosen.WaV");
        store.export(AudioKind::Speech, &record.id, &destination).expect("first export");
        assert_eq!(fs::read(&destination).expect("exported WAV"), audio);
        fs::write(&destination, b"previous user-approved destination").expect("old destination");
        store.export(AudioKind::Speech, &record.id, &destination).expect("confirmed overwrite");
        assert_eq!(fs::read(&destination).expect("replaced WAV"), audio);
        assert_eq!(fs::read(&record.path).expect("source remains"), audio);
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("unchanged record"), record);
        assert_eq!(store.list(AudioKind::Speech).expect("unchanged history"), vec![record]);
        assert_eq!(fs::read_dir(exports.path()).expect("export entries").count(), 1);
    }

    #[test]
    fn export_rejects_invalid_and_managed_targets_without_changing_any_audio() {
        let (_directory, store, record, audio) = fixture();
        let exports = tempfile::tempdir().expect("export directory");
        let other = store.save(b"other managed audio", "另一条", "voice", "").expect("other record");
        let nested = store.audio_dir.join("nested");
        fs::create_dir(&nested).expect("managed subdirectory");
        let invalid = [
            PathBuf::from("relative.wav"),
            exports.path().join("not-wave.mp3"),
            exports.path().join("absent").join("export.wav"),
            PathBuf::from(&record.path),
            PathBuf::from(&other.path),
            nested.join("export.wav"),
        ];
        for destination in invalid {
            assert!(store.export(AudioKind::Speech, &record.id, &destination).is_err(), "{destination:?}");
        }
        assert!(!nested.join("export.wav").exists());
        assert!(fs::read_dir(exports.path()).expect("export directory").next().is_none());
        assert_eq!(fs::read(&record.path).expect("source remains"), audio);
        assert_eq!(fs::read(&other.path).expect("other managed audio remains"), b"other managed audio");
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("source record"), record);
        assert_eq!(store.get(AudioKind::Speech, &other.id).expect("other record"), other);
    }

    #[test]
    fn failed_export_preserves_existing_destination_and_cleans_its_temporary_file() {
        let (_directory, store, record, audio) = fixture();
        let exports = tempfile::tempdir().expect("export directory");
        let destination = exports.path().join("existing.wav");
        fs::write(&destination, b"keep exported copy").expect("existing destination");
        fs::remove_file(&record.path).expect("remove source fixture");
        assert!(store.export(AudioKind::Speech, &record.id, &destination).is_err());
        assert_eq!(fs::read(&destination).expect("preserved destination"), b"keep exported copy");

        fs::write(&record.path, &audio).expect("restore source");
        // Publishing a regular temporary file onto a directory must fail on
        // every supported platform, after the streamed copy has completed.
        let directory_target = exports.path().join("directory.wav");
        fs::create_dir(&directory_target).expect("directory collision");
        let child = directory_target.join("keep.txt");
        fs::write(&child, b"keep child").expect("directory contents");
        assert!(store.export(AudioKind::Speech, &record.id, &directory_target).is_err());
        assert_eq!(fs::read(&child).expect("directory content preserved"), b"keep child");
        assert_eq!(fs::read(&destination).expect("previous destination remains"), b"keep exported copy");
        assert_eq!(fs::read(&record.path).expect("source remains"), audio);
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("record unchanged"), record);
        assert_eq!(fs::read_dir(exports.path()).expect("no abandoned temporary").count(), 2);
    }

    #[test]
    fn delete_removes_only_selected_record_and_file_not_exports_or_live_pcm() {
        let (_directory, store, record, audio) = fixture();
        let exports = tempfile::tempdir().expect("export directory");
        let destination = exports.path().join("exported.wav");
        store.export(AudioKind::Speech, &record.id, &destination).expect("export fixture");
        let other = store.save(b"keep other audio", "另一条", "voice", "").expect("other record");
        let mut pending = store.begin_stream("流式配音", "voice", "").expect("live stream");
        pending.append(&[0x34, 0x12]).expect("pending PCM");
        let part = pending.part_path.clone();
        let partial_bytes = fs::read(&part).expect("pending bytes");
        let unrelated_part = store.audio_dir.join("unrelated.part");
        fs::write(&unrelated_part, b"unrelated partial").expect("unrelated partial");

        store.delete(AudioKind::Speech, &record.id).expect("delete managed audio");

        assert!(!Path::new(&record.path).exists());
        assert_eq!(store.get(AudioKind::Speech, &record.id), Err(RECORD_NOT_FOUND_ERROR.to_owned()));
        assert_eq!(store.list(AudioKind::Speech).expect("remaining history"), vec![other]);
        assert_eq!(fs::read(&destination).expect("export remains"), audio);
        assert_eq!(fs::read(&part).expect("live partial remains"), partial_bytes);
        assert_eq!(fs::read(&unrelated_part).expect("unrelated partial remains"), b"unrelated partial");
        pending.append(&[0, 0]).expect("live stream still writable");
        let completed = pending.finish().expect("live stream still commits");
        assert!(store.get(AudioKind::Speech, &completed.id).expect("completed stream").file_exists);
    }

    #[test]
    fn missing_audio_record_can_be_permanently_deleted() {
        let (_directory, store, record, _) = fixture();
        fs::remove_file(&record.path).expect("remove fixture WAV");
        assert!(!store.get(AudioKind::Speech, &record.id).expect("missing record").file_exists);
        store.delete(AudioKind::Speech, &record.id).expect("delete missing-file record");
        assert_eq!(store.get(AudioKind::Speech, &record.id), Err(RECORD_NOT_FOUND_ERROR.to_owned()));
        assert!(store.list(AudioKind::Speech).expect("empty history").is_empty());
        assert_eq!(store.delete(AudioKind::Speech, &record.id), Err(RECORD_NOT_FOUND_ERROR.to_owned()));
    }

    #[test]
    fn failed_sql_delete_leaves_original_audio_and_record_intact() {
        let (_directory, store, record, audio) = fixture();
        let connection = store.connect().expect("database fixture");
        connection
            .execute_batch(
                "CREATE TRIGGER reject_delete AFTER DELETE ON speech_history
                 BEGIN SELECT RAISE(ABORT, 'reject delete fixture'); END;",
            )
            .expect("reject deletion");
        assert_eq!(store.delete(AudioKind::Speech, &record.id), Err(DATABASE_ERROR.to_owned()));
        assert_eq!(fs::read(&record.path).expect("SQL failure keeps audio"), audio);
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("SQL failure keeps record"), record);

        connection
            .execute_batch(
                "DROP TRIGGER reject_delete;
                 CREATE TRIGGER ignore_delete BEFORE DELETE ON speech_history
                 BEGIN SELECT RAISE(IGNORE); END;",
            )
            .expect("ignore deletion without deleting the row");
        assert_eq!(store.delete(AudioKind::Speech, &record.id), Err(DATABASE_ERROR.to_owned()));
        assert_eq!(fs::read(&record.path).expect("ignored SQL keeps audio"), audio);
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("ignored SQL keeps record"), record);
    }

    #[test]
    fn corrupted_database_paths_cannot_escape_audio_owner_or_touch_live_parts() {
        let (directory, store, record, audio) = fixture();
        let external = directory.path().join("outside.wav");
        fs::write(&external, b"external audio").expect("external fixture");
        let live_part = store.audio_dir.join("live.part");
        fs::write(&live_part, b"live PCM").expect("live PCM fixture");
        let exports = tempfile::tempdir().expect("export directory");
        let destination = exports.path().join("chosen.wav");
        fs::write(&destination, b"previous export").expect("previous export");
        let connection = store.connect().expect("database fixture");
        let invalid_names = [
            "../outside.wav".to_owned(),
            external.to_string_lossy().into_owned(),
            "nested/outside.wav".to_owned(),
            "nested\\outside.wav".to_owned(),
            "speech:alternate.wav".to_owned(),
            "live.part".to_owned(),
        ];
        for file_name in invalid_names {
            connection
                .execute(
                    "UPDATE speech_history SET file_name = ?1 WHERE id = ?2",
                    params![file_name, record.id],
                )
                .expect("corrupted path fixture");
            assert!(store.get(AudioKind::Speech, &record.id).is_err(), "{file_name}");
            assert!(store.rename(AudioKind::Speech, &record.id, "must not change").is_err(), "{file_name}");
            assert!(store.delete(AudioKind::Speech, &record.id).is_err(), "{file_name}");
            assert!(store.export(AudioKind::Speech, &record.id, &destination).is_err(), "{file_name}");
        }
        connection
            .execute(
                "UPDATE speech_history SET file_name = ?1 WHERE id = ?2",
                params![record.file_name, record.id],
            )
            .expect("restore fixture path");
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("record preserved"), record);
        assert_eq!(fs::read(&record.path).expect("managed source preserved"), audio);
        assert_eq!(fs::read(&external).expect("external source preserved"), b"external audio");
        assert_eq!(fs::read(&live_part).expect("live PCM preserved"), b"live PCM");
        assert_eq!(fs::read(&destination).expect("previous export preserved"), b"previous export");
    }

    #[test]
    fn replacing_audio_with_a_directory_is_not_treated_as_missing_for_delete() {
        let (_directory, store, record, audio) = fixture();
        fs::remove_file(&record.path).expect("remove fixture WAV");
        fs::create_dir(&record.path).expect("unsafe source directory");
        assert!(!store.get(AudioKind::Speech, &record.id).expect("nonplayable directory status").file_exists);
        assert!(!store.list(AudioKind::Speech).expect("history still readable")[0].file_exists);
        let child = Path::new(&record.path).join("keep.txt");
        fs::write(&child, b"unrelated child").expect("directory fixture");
        let exports = tempfile::tempdir().expect("export directory");
        assert!(store.delete(AudioKind::Speech, &record.id).is_err());
        assert!(store.export(AudioKind::Speech, &record.id, &exports.path().join("export.wav")).is_err());
        assert_eq!(fs::read(&child).expect("child preserved"), b"unrelated child");
        fs::remove_file(child).expect("remove fixture child");
        fs::remove_dir(&record.path).expect("remove fixture directory");
        fs::write(&record.path, &audio).expect("restore fixture WAV");
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("row preserved"), record);
    }

    #[cfg(windows)]
    #[test]
    fn unlink_failure_rolls_back_deleted_row_and_preserves_audio() {
        use std::os::windows::fs::OpenOptionsExt;

        let (_directory, store, record, audio) = fixture();
        // Allow reads but deny FILE_SHARE_DELETE, deterministically blocking
        // unlink without blocking SQLite or the metadata safety checks.
        let locked = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&record.path)
            .expect("lock fixture against deletion");
        let deletion = store.delete(AudioKind::Speech, &record.id);
        drop(locked);
        assert!(deletion.is_err());
        assert_eq!(fs::read(&record.path).expect("unlink failure keeps audio"), audio);
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("unlink failure rolls back row"), record);
        store.delete(AudioKind::Speech, &record.id).expect("retry after releasing file lock");
        assert_eq!(store.get(AudioKind::Speech, &record.id), Err(RECORD_NOT_FOUND_ERROR.to_owned()));
    }

    #[cfg(windows)]
    #[test]
    fn failed_atomic_overwrite_keeps_old_destination_and_cleans_temporary() {
        use std::os::windows::fs::OpenOptionsExt;

        let (_directory, store, record, audio) = fixture();
        let exports = tempfile::tempdir().expect("export directory");
        let destination = exports.path().join("existing.wav");
        fs::write(&destination, b"old destination").expect("destination fixture");
        let locked = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&destination)
            .expect("lock destination against replacement");
        let exported = store.export(AudioKind::Speech, &record.id, &destination);
        drop(locked);
        assert!(exported.is_err());
        assert_eq!(fs::read(&destination).expect("old destination preserved"), b"old destination");
        assert_eq!(fs::read(&record.path).expect("source preserved"), audio);
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("record preserved"), record);
        assert_eq!(fs::read_dir(exports.path()).expect("no temporary left").count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_source_and_owned_directory_alias_are_refused_without_external_mutation() {
        use std::os::unix::fs::symlink;

        let (_directory, store, record, audio) = fixture();
        let exports = tempfile::tempdir().expect("export directory");
        let external = exports.path().join("external.wav");
        fs::write(&external, b"external audio").expect("external fixture");
        fs::remove_file(&record.path).expect("remove fixture source");
        symlink(&external, &record.path).expect("symlink source");
        assert!(!store.get(AudioKind::Speech, &record.id).expect("nonplayable symlink status").file_exists);
        assert!(!store.list(AudioKind::Speech).expect("history still readable")[0].file_exists);
        let destination = exports.path().join("chosen.wav");
        assert!(store.export(AudioKind::Speech, &record.id, &destination).is_err());
        assert!(store.delete(AudioKind::Speech, &record.id).is_err());
        assert!(fs::symlink_metadata(&record.path).expect("source link preserved").file_type().is_symlink());
        assert_eq!(fs::read(&external).expect("external source preserved"), b"external audio");
        assert!(!destination.exists());

        fs::remove_file(&record.path).expect("remove fixture link");
        fs::write(&record.path, &audio).expect("restore managed audio");
        let alias = exports.path().join("managed-alias");
        symlink(&store.audio_dir, &alias).expect("directory alias");
        assert!(store.export(AudioKind::Speech, &record.id, &alias.join("new.wav")).is_err());
        assert!(!store.audio_dir.join("new.wav").exists());
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("record unchanged"), record);
    }

    #[cfg(unix)]
    #[test]
    fn export_atomically_replaces_destination_symlink_without_following_it() {
        use std::os::unix::fs::symlink;

        let (_directory, store, record, audio) = fixture();
        let exports = tempfile::tempdir().expect("export directory");
        let destination = exports.path().join("symlink.wav");
        symlink(&record.path, &destination).expect("destination pointing at managed source");
        store.export(AudioKind::Speech, &record.id, &destination).expect("replace confirmed destination link");
        assert!(!fs::symlink_metadata(&destination).expect("published WAV").file_type().is_symlink());
        assert_eq!(fs::read(&destination).expect("export bytes"), audio);
        assert_eq!(fs::read(&record.path).expect("source never truncated"), audio);
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("record unchanged"), record);
    }
}
