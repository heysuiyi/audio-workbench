use std::fs;
use std::path::Path;
use crate::database::Database;
use crate::error::{AppError, AppResult, ErrorCode};

pub(crate) fn initialize(data_dir: &Path) -> AppResult<Database> {
    const DIRECTORY_ERROR: &str = "无法访问应用音频目录，请检查目录权限";
    fs::create_dir_all(data_dir)
        .map_err(|error| AppError::with_source(ErrorCode::FileAccess, DIRECTORY_ERROR, error))?;
    let data_dir = fs::canonicalize(data_dir)
        .map_err(|error| AppError::with_source(ErrorCode::FileAccess, DIRECTORY_ERROR, error))?;
    Database::initialize(data_dir.join("history.sqlite3"))
}
