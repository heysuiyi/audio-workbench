use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::model::audio_record::AudioRecord;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AudioSource {
    pub id: String,
    pub name: String,
    pub frames: u64,
    pub peaks: Vec<f32>,
}

#[derive(Debug, Serialize)]
pub(crate) struct ImportError {
    pub name: String,
    #[serde(flatten)]
    pub error: AppError,
}

#[derive(Default, Debug, Serialize)]
pub(crate) struct ImportResult {
    pub sources: Vec<AudioSource>,
    pub errors: Vec<ImportError>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EditClip {
    pub id: String,
    pub source_id: String,
    pub start_frame: u64,
    pub end_frame: u64,
    pub offset_frame: u64,
    pub gain: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PreviewResult {
    pub preview_id: String,
    pub path: String,
    pub clipped: bool,
}

#[derive(Debug, Serialize)]
pub(crate) struct SaveResult {
    pub record: AudioRecord,
    pub clipped: bool,
}
