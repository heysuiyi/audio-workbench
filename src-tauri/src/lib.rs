mod tts;

use serde::Serialize;
use std::io::Write;
use tauri::Manager;

#[derive(Serialize)]
struct TtsStatus {
    configured: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GeneratedSpeech {
    path: String,
    file_name: String,
}

#[tauri::command]
fn get_tts_status(service: tauri::State<'_, tts::TtsService>) -> TtsStatus {
    TtsStatus {
        configured: service.configured(),
    }
}

#[tauri::command]
async fn generate_speech(
    app: tauri::AppHandle,
    service: tauri::State<'_, tts::TtsService>,
    text: String,
    voice: String,
    style: String,
) -> Result<GeneratedSpeech, String> {
    let directory = app
        .path()
        .app_data_dir()
        .map_err(|_| "无法确定应用音频保存目录".to_owned())?
        .join("audio");
    let audio = service.synthesize(text, voice, style).await?;

    tauri::async_runtime::spawn_blocking(move || {
        std::fs::create_dir_all(&directory)
            .map_err(|_| "无法创建音频目录，请检查磁盘空间和目录权限".to_owned())?;
        let file_name = format!("speech-{}.wav", uuid::Uuid::new_v4());
        let path = directory.join(&file_name);
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|_| "无法创建音频文件，请检查磁盘空间和目录权限".to_owned())?;
        if file.write_all(&audio).is_err() {
            drop(file);
            let _ = std::fs::remove_file(&path);
            return Err("音频写入失败，请检查磁盘空间和目录权限".to_owned());
        }
        Ok(GeneratedSpeech {
            path: path.to_string_lossy().into_owned(),
            file_name,
        })
    })
    .await
    .map_err(|_| "音频保存任务异常结束".to_owned())?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let service = tts::TtsService::new().map_err(std::io::Error::other)?;
            app.manage(service);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![get_tts_status, generate_speech])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
