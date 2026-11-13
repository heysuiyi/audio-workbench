mod migration;

use std::path::PathBuf;
use rusqlite::Connection;
use crate::error::{AppError, AppResult, ErrorCode};

pub(crate) const DATABASE_ERROR: &str = "无法读取或保存配音历史记录，请检查磁盘空间和目录权限";

#[derive(Clone)]
pub(crate) struct Database {
    path: PathBuf,
}

impl Database {
    pub(crate) fn initialize(path: PathBuf) -> AppResult<Self> {
        let database = Self { path };
        migration::migrate(&mut database.connect()?)?;
        Ok(database)
    }

    pub(crate) fn connect(&self) -> AppResult<Connection> {
        Connection::open(&self.path).map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))
    }
}
