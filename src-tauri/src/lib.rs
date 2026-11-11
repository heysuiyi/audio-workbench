mod history;
mod tts;

use history::{HistoryStore, SpeechRecord};
use serde::Serialize;
use tauri::Manager;

#[derive(Serialize)]
struct TtsStatus {
    configured: bool,
}

#[tauri::command]
fn get_tts_status(service: tauri::State<'_, tts::TtsService>) -> TtsStatus {
    TtsStatus {
        configured: service.configured(),
    }
}

#[tauri::command]
async fn list_speech_history(
    history: tauri::State<'_, HistoryStore>,
) -> Result<Vec<SpeechRecord>, String> {
    let history = history.inner().clone();
    tauri::async_runtime::spawn_blocking(move || history.list())
        .await
        .map_err(|_| "历史记录读取任务异常结束".to_owned())?
}

#[tauri::command]
async fn generate_speech(
    service: tauri::State<'_, tts::TtsService>,
    history: tauri::State<'_, HistoryStore>,
    text: String,
    voice: String,
    style: String,
) -> Result<SpeechRecord, String> {
    let audio = service.synthesize(&text, &voice, &style).await?;
    let history = history.inner().clone();
    tauri::async_runtime::spawn_blocking(move || history.save(&audio, &text, &voice, &style))
        .await
        .map_err(|_| "音频与历史记录保存任务异常结束".to_owned())?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let service = tts::TtsService::new().map_err(std::io::Error::other)?;
            let data_dir = app.path().app_data_dir()?;
            let history = HistoryStore::new(data_dir).map_err(std::io::Error::other)?;
            app.manage(service);
            app.manage(history);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_tts_status,
            generate_speech,
            list_speech_history
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
