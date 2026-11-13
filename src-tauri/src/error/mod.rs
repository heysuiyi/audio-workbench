mod app_error;
mod error_code;

pub(crate) use app_error::AppError;
pub(crate) use error_code::ErrorCode;

pub(crate) type AppResult<T> = Result<T, AppError>;
