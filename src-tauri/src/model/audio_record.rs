use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioKind {
    Speech,
    Edit,
}

impl AudioKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Speech => "speech",
            Self::Edit => "edit",
        }
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioRecord {
    pub kind: AudioKind,
    pub id: String,
    pub title: String,
    pub created_at: i64,
    pub text: Option<String>,
    pub model: Option<String>,
    pub voice: Option<String>,
    pub style: Option<String>,
    pub path: String,
    pub file_name: String,
    pub file_exists: bool,
}
