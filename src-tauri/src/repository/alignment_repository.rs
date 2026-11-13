use rusqlite::{Connection, OptionalExtension, params};

use crate::database::DATABASE_ERROR;
use crate::error::{AppError, AppResult, ErrorCode};

pub(crate) struct AlignmentRepository;

impl AlignmentRepository {
    pub(crate) fn find(connection: &Connection, id: &str) -> AppResult<Option<(String, String)>> {
        connection.query_row(
            "SELECT fingerprint, result_json FROM speech_alignment WHERE record_id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).optional().map_err(database_error)
    }

    pub(crate) fn save(connection: &Connection, id: &str, fingerprint: &str, result_json: &str) -> AppResult<()> {
        connection.execute(
            "INSERT INTO speech_alignment (record_id, fingerprint, result_json) VALUES (?1, ?2, ?3)
             ON CONFLICT(record_id) DO UPDATE SET fingerprint = excluded.fingerprint, result_json = excluded.result_json",
            params![id, fingerprint, result_json],
        ).map_err(database_error)?;
        Ok(())
    }

    pub(crate) fn delete(connection: &Connection, id: &str) -> AppResult<()> {
        connection.execute("DELETE FROM speech_alignment WHERE record_id = ?1", [id])
            .map_err(database_error)?;
        Ok(())
    }
}

fn database_error(error: rusqlite::Error) -> AppError {
    AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error)
}
