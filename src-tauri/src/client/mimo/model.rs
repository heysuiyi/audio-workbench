use serde::{Deserialize, Serialize};

#[derive(Serialize)]
pub(super) struct Message<'a> {
    pub(super) role: &'static str,
    pub(super) content: &'a str,
}

#[derive(Serialize)]
pub(super) struct SpeechRequest<'a> {
    pub(super) model: &'static str,
    pub(super) messages: &'a [Message<'a>],
    pub(super) audio: AudioOptions<'a>,
    pub(super) stream: bool,
}

#[derive(Serialize)]
pub(super) struct AudioOptions<'a> {
    pub(super) format: &'static str,
    pub(super) voice: &'a str,
}

#[derive(Deserialize)]
pub(super) struct SpeechResponse {
    pub(super) choices: Vec<Choice>,
}

#[derive(Deserialize)]
pub(super) struct Choice {
    pub(super) message: ResponseMessage,
}

#[derive(Deserialize)]
pub(super) struct ResponseMessage {
    pub(super) audio: ResponseAudio,
}

#[derive(Deserialize)]
pub(super) struct ResponseAudio {
    pub(super) data: String,
}
