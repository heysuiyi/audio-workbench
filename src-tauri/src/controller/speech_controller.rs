use crate::error::{AppError, AppResult, ErrorCode};
use crate::model::audio_record::AudioRecord;
use crate::model::speech::StreamEvent;
use crate::service::speech::speech_service::SpeechService;
use serde::Serialize;

#[derive(Serialize)]
pub(crate) struct TtsStatus {
    configured: bool,
}

#[tauri::command]
pub(crate) fn get_tts_status(service: tauri::State<'_, SpeechService>) -> TtsStatus {
    TtsStatus {
        configured: service.configured(),
    }
}

#[tauri::command]
pub(crate) async fn generate_speech(
    service: tauri::State<'_, SpeechService>,
    text: String,
    voice: String,
    style: String,
) -> AppResult<AudioRecord> {
    service.generate(text, voice, style).await
}

#[tauri::command]
pub(crate) async fn generate_speech_stream(
    service: tauri::State<'_, SpeechService>,
    text: String,
    voice: String,
    style: String,
    on_audio: tauri::ipc::Channel<tauri::ipc::Response>,
    on_event: tauri::ipc::Channel<StreamEvent>,
) -> AppResult<AudioRecord> {
    service
        .generate_stream(
            text,
            voice,
            style,
            move |pcm| {
                on_audio
                    .send(tauri::ipc::Response::new(pcm))
                    .map_err(|error| AppError::with_source(ErrorCode::AudioDelivery, "无法向播放器传送音频", error))
            },
            move |event| {
                on_event
                    .send(event)
                    .map_err(|error| AppError::with_source(ErrorCode::AudioDelivery, "无法向界面传送生成状态", error))
            },
        )
        .await
}

#[tauri::command]
pub(crate) fn cancel_speech(
    service: tauri::State<'_, SpeechService>,
    task_id: String,
) -> AppResult<bool> {
    service.cancel(&task_id)
}

#[tauri::command]
pub(crate) fn acknowledge_speech_audio(
    service: tauri::State<'_, SpeechService>,
    task_id: String,
    sequence: u64,
) -> AppResult<()> {
    service.acknowledge(&task_id, sequence)
}

