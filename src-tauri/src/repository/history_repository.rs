use rusqlite::{Connection, OptionalExtension, Statement, params};

use crate::database::DATABASE_ERROR;
use crate::model::audio_record::{AudioKind, AudioRecord};
use crate::error::{AppError, AppResult, ErrorCode};

pub(crate) struct HistoryRepository;

impl HistoryRepository {
    pub(crate) fn list(connection: &Connection, kind: AudioKind) -> AppResult<Vec<AudioRecord>> {
        let mut statement = connection.prepare(
            "SELECT id, title, created_at, text, model, voice, style, file_name, kind
             FROM speech_history WHERE kind = ?1 ORDER BY created_at DESC, id DESC",
        ).map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))?;
        let records = statement.query_map([kind.as_str()], Self::record_from_row)
            .map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))?;
        records.map(|record| record.map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))).collect()
    }

    pub(crate) fn find(
        connection: &Connection,
        kind: AudioKind,
        id: &str,
    ) -> AppResult<Option<AudioRecord>> {
        connection.query_row(
            "SELECT id, title, created_at, text, model, voice, style, file_name, kind
             FROM speech_history WHERE id = ?1 AND kind = ?2",
            params![id, kind.as_str()],
            Self::record_from_row,
        ).optional().map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))
    }

    pub(crate) fn rename(
        connection: &Connection,
        kind: AudioKind,
        id: &str,
        title: &str,
    ) -> AppResult<usize> {
        connection.execute(
            "UPDATE speech_history SET title = ?1 WHERE id = ?2 AND kind = ?3",
            params![title, id, kind.as_str()],
        ).map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))
    }

    pub(crate) fn delete(connection: &Connection, kind: AudioKind, id: &str) -> AppResult<usize> {
        connection.execute(
            "DELETE FROM speech_history WHERE id = ?1 AND kind = ?2",
            params![id, kind.as_str()],
        ).map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))
    }

    pub(crate) fn insert(connection: &Connection, record: &AudioRecord) -> AppResult<()> {
        connection.execute(
            "INSERT INTO speech_history
                (id, title, created_at, text, model, voice, style, file_name, kind)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![record.id, record.title, record.created_at, record.text,
                record.model, record.voice, record.style, record.file_name, record.kind.as_str()],
        ).map(|_| ()).map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))
    }

    pub(crate) fn local_time(connection: &Connection, created_at: i64) -> AppResult<Option<String>> {
        connection.query_row(
            "SELECT strftime('%Y-%m-%d %H:%M:%S', ?1 / 1000.0, 'unixepoch', 'localtime')",
            [created_at],
            |row| row.get(0),
        ).map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))
    }

    pub(crate) fn prepare_legacy_insert(connection: &Connection) -> AppResult<LegacyInsert<'_>> {
        let statement = connection.prepare(
            "INSERT OR IGNORE INTO speech_history
                (id, title, created_at, file_name) VALUES (?1, ?2, ?3, ?4)",
        ).map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))?;
        Ok(LegacyInsert { statement })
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
}

pub(crate) struct LegacyInsert<'connection> {
    statement: Statement<'connection>,
}

impl LegacyInsert<'_> {
    pub(crate) fn insert(
        &mut self,
        id: &str,
        title: &str,
        created_at: i64,
        file_name: &str,
    ) -> AppResult<()> {
        self.statement.execute(params![id, title, created_at, file_name])
            .map(|_| ()).map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))
    }
}
