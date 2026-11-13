use rusqlite::{Connection, TransactionBehavior};
use super::DATABASE_ERROR;
use crate::error::{AppError, AppResult, ErrorCode};

pub(super) fn migrate(connection: &mut Connection) -> AppResult<()> {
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
        .map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))?;
    let has_kind = {
        let mut statement = transaction.prepare("PRAGMA table_info(speech_history)")
            .map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))?;
        let columns = statement.query_map([], |row| row.get::<_, String>(1))
            .map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))?;
        let mut found = false;
        for column in columns {
            if column.map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))? == "kind" {
                found = true;
            }
        }
        found
    };
    if !has_kind {
        transaction.execute_batch(
            "ALTER TABLE speech_history ADD COLUMN kind TEXT NOT NULL DEFAULT 'speech'"
        ).map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))?;
    }
    transaction.execute_batch(
        "CREATE TABLE IF NOT EXISTS speech_alignment (
            record_id TEXT PRIMARY KEY NOT NULL,
            fingerprint TEXT NOT NULL,
            result_json TEXT NOT NULL
        );"
    ).map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))?;
    transaction.commit().map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))
}
