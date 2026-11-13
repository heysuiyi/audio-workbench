use serde::{Deserialize, Serialize};

use crate::error::AppError;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SpeechAlignmentSegment {
    pub text: String,
    pub start: Option<f64>,
    pub end: Option<f64>,
    pub partial: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum SpeechAlignmentStatus {
    Absent,
    Queued,
    Running,
    Ready,
    Failed,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SpeechAlignmentSnapshot {
    pub id: String,
    pub status: SpeechAlignmentStatus,
    pub segments: Vec<SpeechAlignmentSegment>,
    pub duration: Option<f64>,
    pub error: Option<AppError>,
}

impl SpeechAlignmentSnapshot {
    pub(crate) fn empty(id: &str, status: SpeechAlignmentStatus) -> Self {
        Self { id: id.to_owned(), status, segments: Vec::new(), duration: None, error: None }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AlignmentResult {
    pub protocol_version: u32,
    pub duration: f64,
    pub segments: Vec<SpeechAlignmentSegment>,
}
