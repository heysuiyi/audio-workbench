use std::borrow::Cow;
use std::error::Error;
use std::fmt;

use serde::Serialize;
use super::ErrorCode;

#[derive(Debug, Serialize)]
pub(crate) struct AppError {
    pub(crate) code: ErrorCode,
    pub(crate) message: Cow<'static, str>,
    #[serde(skip)]
    source: Option<Box<dyn Error + Send + Sync>>,
}

impl AppError {
    pub(crate) fn new(code: ErrorCode, message: impl Into<Cow<'static, str>>) -> Self {
        Self { code, message: message.into(), source: None }
    }

    pub(crate) fn with_source(
        code: ErrorCode,
        message: impl Into<Cow<'static, str>>,
        source: impl Error + Send + Sync + 'static,
    ) -> Self {
        Self { code, message: message.into(), source: Some(Box::new(source)) }
    }

    pub(crate) fn cancelled() -> Self {
        Self::new(ErrorCode::Cancelled, "已取消生成")
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl Error for AppError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.source.as_deref().map(|source| source as &(dyn Error + 'static))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_error_excludes_internal_source_and_serializes_stable_code() {
        let private = "secret-token /private/audio.wav sqlite details";
        let error = AppError::with_source(
            ErrorCode::FileAccess,
            "无法读取音频",
            std::io::Error::other(private),
        );
        assert!(error.source().unwrap().to_string().contains(private));
        let payload = serde_json::to_value(&error).unwrap();
        assert_eq!(payload["code"], "file_access");
        assert_eq!(payload.as_object().unwrap().keys().cloned().collect::<Vec<_>>(), ["code", "message"]);
        assert!(!payload.to_string().contains(private));
        assert!(!error.to_string().contains(private));
    }
}
