use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, TransactionBehavior};
use uuid::Uuid;

use crate::database::{Database, DATABASE_ERROR};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::model::audio_record::{AudioKind, AudioRecord};
use crate::repository::alignment_repository::AlignmentRepository;
use crate::repository::history_repository::HistoryRepository;
use crate::storage::audio::audio_storage::AudioStorage;
use crate::storage::audio::pending_edit::PendingEditFile;
use crate::storage::audio::pending_speech::PendingSpeechFile;

const RECORD_NOT_FOUND_ERROR: &str = "找不到该配音历史记录，可能已被删除";

#[derive(Clone)]
pub struct HistoryService {
    database: Database,
    storage: AudioStorage,
}

pub struct PendingSpeech {
    database: Database,
    record: AudioRecord,
    file: PendingSpeechFile,
}

pub(crate) struct PendingEdit {
    database: Database,
    record: AudioRecord,
    file: PendingEditFile,
}

impl HistoryService {
    pub(crate) fn new(database: Database, storage: AudioStorage) -> AppResult<Self> {
        let history = Self { database, storage };
        let mut connection = history.connect()?;
        history.import_legacy(&mut connection)?;
        Ok(history)
    }

    pub fn save(
        &self,
        audio: &[u8],
        text: &str,
        voice: &str,
        style: &str,
    ) -> AppResult<AudioRecord> {
        let record = self.create_record(text, voice, style)?;
        let mut file = self.storage.create_audio(&record)?;
        let saved = file
            .write(audio)
            .and_then(|()| HistoryRepository::insert(&self.connect()?, &record));
        if let Err(error) = saved {
            file.rollback()?;
            return Err(error);
        }
        file.commit();
        Ok(record)
    }

    pub fn begin_stream(
        &self,
        text: &str,
        voice: &str,
        style: &str,
    ) -> AppResult<PendingSpeech> {
        let record = self.create_record(text, voice, style)?;
        let file = self.storage.begin_stream(&record)?;
        Ok(PendingSpeech {
            database: self.database.clone(),
            record,
            file,
        })
    }

    pub(crate) fn begin_edit(&self) -> AppResult<PendingEdit> {
        let created_at = epoch_millis(SystemTime::now())?;
        let local_time = HistoryRepository::local_time(&self.connect()?, created_at)?;
        let local_time = local_time.ok_or_else(|| AppError::new(ErrorCode::Internal, "无法获取本地时间"))?;
        let id = Uuid::new_v4().to_string();
        let file_name = format!("edit-{id}.wav");
        let final_path = self.storage.directory_for_kind(AudioKind::Edit)?.join(&file_name);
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
        let file = self.storage.begin_edit(&record)?;
        Ok(PendingEdit {
            database: self.database.clone(),
            record,
            file,
        })
    }

    pub fn list(&self, kind: AudioKind) -> AppResult<Vec<AudioRecord>> {
        let mut records = HistoryRepository::list(&self.connect()?, kind)?;
        for record in &mut records {
            self.storage.resolve_record(record)?;
        }
        Ok(records)
    }

    pub fn get(&self, kind: AudioKind, id: &str) -> AppResult<AudioRecord> {
        let connection = self.connect()?;
        self.find_record(&connection, kind, id).map(|(record, _)| record)
    }

    pub fn rename(&self, kind: AudioKind, id: &str, title: &str) -> AppResult<AudioRecord> {
        let title = title.trim();
        if title.is_empty() {
            return Err(AppError::new(ErrorCode::InvalidInput, "配音标题不能为空"));
        }
        if title.chars().take(121).count() > 120 {
            return Err(AppError::new(ErrorCode::InvalidInput, "配音标题不能超过 120 个字符"));
        }
        let mut connection = self.connect()?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))?;
        let (mut record, _) = self.find_record(&transaction, kind, id)?;
        let changed = HistoryRepository::rename(&transaction, kind, id, title)?;
        if changed != 1 {
            return Err(AppError::new(ErrorCode::Database, DATABASE_ERROR));
        }
        transaction.commit().map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))?;
        record.title = title.to_owned();
        Ok(record)
    }

    pub fn delete(&self, kind: AudioKind, id: &str) -> AppResult<()> {
        let mut connection = self.connect()?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))?;
        let (_, path) = self.find_record(&transaction, kind, id)?;
        let file_exists = self.storage.audio_file_exists(&path, true)?;
        // SQL must succeed before touching the file. Any unlink error drops the
        // uncommitted transaction, restoring the row.
        let changed = HistoryRepository::delete(&transaction, kind, id)?;
        if changed != 1 {
            return Err(AppError::new(ErrorCode::Database, DATABASE_ERROR));
        }
        if kind == AudioKind::Speech {
            AlignmentRepository::delete(&transaction, id)?;
        }
        if file_exists {
            self.storage.remove_audio(&path)?;
        }
        // SQLite and the filesystem cannot commit atomically across power loss.
        // A failed commit can leave a missing-file row, which remains retryable.
        transaction.commit().map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))
    }

    pub fn export(&self, kind: AudioKind, id: &str, destination: &Path) -> AppResult<()> {
        let connection = self.connect()?;
        let (_, source_path) = self.find_record(&connection, kind, id)?;
        self.storage.export(&source_path, destination)
    }

    /// Resolve a history source for native consumers without accepting caller paths.
    pub fn audio_path(&self, kind: AudioKind, id: &str) -> AppResult<PathBuf> {
        let connection = self.connect()?;
        let (record, path) = self.find_record(&connection, kind, id)?;
        if !self.storage.audio_file_exists(&path, true)? {
            return Err(AppError::new(ErrorCode::AudioNotFound, "音频文件不存在或不可用，请刷新状态"));
        }
        if !record.file_exists {
            return Err(AppError::new(ErrorCode::InvalidAudio, "音频文件已损坏或不完整，请重新生成或导入"));
        }
        Ok(path)
    }

    pub async fn list_history(&self, kind: AudioKind) -> AppResult<Vec<AudioRecord>> {
        let history = self.clone();
        tokio::task::spawn_blocking(move || history.list(kind))
            .await
            .map_err(|error| AppError::with_source(ErrorCode::TaskFailed, "历史记录读取任务异常结束", error))?
    }

    pub async fn get_record(&self, kind: AudioKind, id: String) -> AppResult<AudioRecord> {
        let history = self.clone();
        tokio::task::spawn_blocking(move || history.get(kind, &id))
            .await
            .map_err(|error| AppError::with_source(ErrorCode::TaskFailed, "历史记录读取任务异常结束", error))?
    }

    pub async fn rename_record(&self, kind: AudioKind, id: String, title: String) -> AppResult<AudioRecord> {
        let history = self.clone();
        tokio::task::spawn_blocking(move || history.rename(kind, &id, &title))
            .await
            .map_err(|error| AppError::with_source(ErrorCode::TaskFailed, "历史记录重命名任务异常结束", error))?
    }

    pub async fn export_record(&self, kind: AudioKind, id: String, destination: PathBuf) -> AppResult<()> {
        let history = self.clone();
        tokio::task::spawn_blocking(move || history.export(kind, &id, &destination))
            .await
            .map_err(|error| AppError::with_source(ErrorCode::TaskFailed, "音频导出任务异常结束", error))?
    }

    fn find_record(
        &self,
        connection: &Connection,
        kind: AudioKind,
        id: &str,
    ) -> AppResult<(AudioRecord, PathBuf)> {
        let mut record = HistoryRepository::find(connection, kind, id)?
            .ok_or_else(|| AppError::new(ErrorCode::RecordNotFound, RECORD_NOT_FOUND_ERROR))?;
        let path = self.storage.resolve_record(&mut record)?;
        Ok((record, path))
    }

    pub(crate) fn connect(&self) -> AppResult<Connection> {
        self.database.connect()
    }

    fn create_record(&self, text: &str, voice: &str, style: &str) -> AppResult<AudioRecord> {
        let id = Uuid::new_v4().to_string();
        let file_name = format!("speech-{id}.wav");
        let path = self.storage.directory_for_kind(AudioKind::Speech)?.join(&file_name);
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

    fn import_legacy(&self, connection: &mut Connection) -> AppResult<()> {
        let transaction = connection
            .transaction()
            .map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))?;
        {
            let mut insert = HistoryRepository::prepare_legacy_insert(&transaction)?;
            self.storage.scan_legacy(|file_name, title, created_at| {
                insert.insert(
                    &Uuid::new_v4().to_string(),
                    title,
                    epoch_millis(created_at)?,
                    file_name,
                )
            })?;
        }
        transaction.commit().map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))
    }
}

impl PendingEdit {
    pub(crate) fn take_file(&mut self) -> File {
        self.file.take_file()
    }

    pub(crate) fn finish(mut self, frames: u64) -> AppResult<AudioRecord> {
        self.file.publish(frames)?;
        HistoryRepository::insert(&self.database.connect()?, &self.record)?;
        self.file.commit();
        Ok(self.record)
    }
}

impl PendingSpeech {
    pub fn append(&mut self, pcm: &[u8]) -> AppResult<()> {
        self.file.append(pcm)
    }

    pub fn finish(mut self) -> AppResult<AudioRecord> {
        self.file.publish()?;
        HistoryRepository::insert(&self.database.connect()?, &self.record)?;
        self.file.commit();
        Ok(self.record)
    }
}

fn epoch_millis(time: SystemTime) -> AppResult<i64> {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => i64::try_from(duration.as_millis()),
        Err(error) => i64::try_from(error.duration().as_millis()).map(|millis| -millis),
    }
    .map_err(|error| AppError::with_source(ErrorCode::InvalidInput, "音频文件时间超出支持范围", error))
}

fn speech_title(text: &str) -> String {
    let sentence = text.split(['。', '！', '？', '!', '?']).next().unwrap_or_default();
    let normalized = sentence.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.is_empty() { return "未命名音频".to_owned(); }
    normalized.chars().take(20).collect()
}

#[cfg(test)]
mod title_tests {
    use super::*;
    #[test]
    fn first_sentence_titles_preserve_full_transcript() {
        assert_eq!(speech_title("第一句。第二句！"), "第一句");
        assert_eq!(speech_title("你好，欢迎收听。下面开始"), "你好，欢迎收听");
        for punctuation in ['。', '！', '？', '!', '?'] {
            assert_eq!(speech_title(&format!("你好，欢迎收听{punctuation}下面开始")), "你好，欢迎收听");
        }
        assert_eq!(speech_title("！？\n第一句！"), "未命名音频");
        assert_eq!(speech_title(" \n"), "未命名音频");
        assert_eq!(speech_title("v1.2, hello"), "v1.2, hello");
        let text = "字".repeat(33);
        assert_eq!(speech_title(&text), "字".repeat(20));
        assert_eq!(speech_title(&"🎵".repeat(21)), "🎵".repeat(20));
        assert_eq!(super::super::sentences::split_sentences(&text), vec![text]);
        let directory = tempfile::tempdir().unwrap();
        let history = test_history(directory.path().to_owned()).unwrap();
        let saved = history.save(&crate::storage::audio::wav_validation::test_wav(), "第一句。第二句！", "voice", "").unwrap();
        let mut pending = history.begin_stream("第一句。第二句！", "voice", "").unwrap();
        pending.append(&[0, 0, 0, 0]).unwrap();
        assert_eq!(pending.finish().unwrap().title, saved.title);
    }
}

#[cfg(test)]
pub(crate) fn test_history(data_dir: PathBuf) -> AppResult<HistoryService> {
    let database = crate::config::database_config::initialize(&data_dir)?;
    let storage = AudioStorage::new(data_dir)?;
    HistoryService::new(database, storage)
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
