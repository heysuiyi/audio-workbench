mod generation;
mod history;
mod tts;

use generation::{SpeechGeneration, StreamEvent};
use history::SpeechRecord;
use serde::Serialize;
use tauri::Manager;

#[derive(Serialize)]
struct TtsStatus {
    configured: bool,
}

#[tauri::command]
fn get_tts_status(service: tauri::State<'_, SpeechGeneration>) -> TtsStatus {
    TtsStatus {
        configured: service.configured(),
    }
}

#[tauri::command]
async fn list_speech_history(
    service: tauri::State<'_, SpeechGeneration>,
) -> Result<Vec<SpeechRecord>, String> {
    service.list_history().await
}

#[tauri::command]
async fn generate_speech(
    service: tauri::State<'_, SpeechGeneration>,
    text: String,
    voice: String,
    style: String,
) -> Result<SpeechRecord, String> {
    service.generate(text, voice, style).await
}

#[tauri::command]
async fn generate_speech_stream(
    service: tauri::State<'_, SpeechGeneration>,
    text: String,
    voice: String,
    style: String,
    on_audio: tauri::ipc::Channel<tauri::ipc::Response>,
    on_event: tauri::ipc::Channel<StreamEvent>,
) -> Result<SpeechRecord, String> {
    service
        .generate_stream(
            text,
            voice,
            style,
            move |pcm| {
                on_audio
                    .send(tauri::ipc::Response::new(pcm))
                    .map_err(|_| "无法向播放器传送音频".to_owned())
            },
            move |event| {
                on_event
                    .send(event)
                    .map_err(|_| "无法向界面传送生成状态".to_owned())
            },
        )
        .await
}

#[tauri::command]
fn cancel_speech(
    service: tauri::State<'_, SpeechGeneration>,
    task_id: String,
) -> Result<bool, String> {
    service.cancel(&task_id)
}

#[tauri::command]
fn acknowledge_speech_audio(
    service: tauri::State<'_, SpeechGeneration>,
    task_id: String,
    sequence: u64,
) -> Result<(), String> {
    service.acknowledge(&task_id, sequence)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Destroyed) {
                if let Some(service) = window.try_state::<SpeechGeneration>() {
                    service.cancel_all();
                }
            }
        })
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let service = SpeechGeneration::new(data_dir).map_err(std::io::Error::other)?;
            app.manage(service);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_tts_status,
            generate_speech,
            list_speech_history,
            generate_speech_stream,
            cancel_speech,
            acknowledge_speech_audio
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
