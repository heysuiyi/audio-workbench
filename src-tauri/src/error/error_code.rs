use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ErrorCode {
    Cancelled,
    InvalidInput,
    RecordNotFound,
    AudioNotFound,
    SourceNotFound,
    PreviewNotFound,
    SessionClosed,
    UnsafePath,
    FileAccess,
    FileWrite,
    FileCleanup,
    ExportFailed,
    Database,
    Authentication,
    PermissionDenied,
    RateLimited,
    Network,
    InvalidResponse,
    UnsupportedAudio,
    InvalidAudio,
    AudioLimitExceeded,
    TaskFailed,
    TaskEnded,
    TaskState,
    AudioDelivery,
    DialogFailed,
    Configuration,
    Internal,
}
