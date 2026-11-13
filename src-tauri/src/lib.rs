mod audio_edit;
mod audio_edit_decode;
mod audio_edit_render;
mod generation;
mod history;
mod tts;

use audio_edit::{AudioEditService, AudioSource, EditClip, ImportError, ImportResult, PreviewResult, SaveResult};
use generation::{SpeechGeneration, StreamEvent};
use history::{AudioKind, AudioRecord};
use serde::Serialize;
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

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
) -> Result<Vec<AudioRecord>, String> {
    service.list_history(AudioKind::Speech).await
}

#[tauri::command]
async fn list_edit_history(
    service: tauri::State<'_, SpeechGeneration>,
) -> Result<Vec<AudioRecord>, String> {
    service.list_history(AudioKind::Edit).await
}

#[tauri::command]
async fn generate_speech(
    service: tauri::State<'_, SpeechGeneration>,
    text: String,
    voice: String,
    style: String,
) -> Result<AudioRecord, String> {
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
) -> Result<AudioRecord, String> {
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

#[tauri::command]
async fn get_audio_record(
    service: tauri::State<'_, SpeechGeneration>,
    kind: AudioKind,
    id: String,
) -> Result<AudioRecord, String> {
    service.get_record(kind, id).await
}

#[tauri::command]
async fn rename_audio_record(
    service: tauri::State<'_, SpeechGeneration>,
    kind: AudioKind,
    id: String,
    title: String,
) -> Result<AudioRecord, String> {
    service.rename_record(kind, id, title).await
}

#[tauri::command]
async fn delete_audio_record(
    service: tauri::State<'_, SpeechGeneration>,
    kind: AudioKind,
    id: String,
) -> Result<(), String> {
    service.delete_record(kind, id).await
}

#[tauri::command]
async fn export_audio_record(
    window: tauri::WebviewWindow,
    service: tauri::State<'_, SpeechGeneration>,
    kind: AudioKind,
    id: String,
) -> Result<Option<String>, String> {
    let record = service.get_record(kind, id).await?;
    if !record.file_exists {
        return Err("音频文件不存在或不可用，请刷新状态".to_owned());
    }
    let name: String = record
        .title
        .chars()
        .take(80)
        .map(|character| match character {
            '<' | '>' | ':' | '\"' | '/' | '\\' | '|' | '?' | '*' => '_',
            character if character.is_control() => '_',
            character => character,
        })
        .collect();
    let stem = name.trim_matches(|character: char| character.is_whitespace() || character == '.');
    let suggested_name = format!("audio-{}.wav", if stem.is_empty() { "speech" } else { stem });
    let selected = tokio::task::spawn_blocking(move || {
        window
            .dialog()
            .file()
            .set_parent(&window)
            .set_title("导出音频")
            .add_filter("WAV 音频", &["wav"])
            .set_file_name(suggested_name)
            .blocking_save_file()
    })
    .await
    .map_err(|_| "无法打开音频保存对话框".to_owned())?;
    let Some(selected) = selected else {
        return Ok(None);
    };
    let destination = selected
        .into_path()
        .map_err(|_| "请选择本地 WAV 文件保存位置".to_owned())?;
    let exported_path = dunce::simplified(&destination).to_string_lossy().into_owned();
    service.export_record(kind, record.id, destination).await?;
    Ok(Some(exported_path))
}

#[tauri::command]
async fn import_edit_files(
    window: tauri::WebviewWindow,
    service: tauri::State<'_, AudioEditService>,
) -> Result<ImportResult, String> {
    let selected = tokio::task::spawn_blocking(move || {
        window
            .dialog()
            .file()
            .set_parent(&window)
            .set_title("导入音频")
            .add_filter("音频文件", &["wav", "mp3", "m4a"])
            .blocking_pick_files()
    })
    .await
    .map_err(|_| "无法打开音频导入对话框".to_owned())?;
    let Some(selected) = selected else {
        return Ok(ImportResult::default());
    };
    let mut paths = Vec::with_capacity(selected.len());
    let mut errors = Vec::new();
    for selection in selected {
        let name = selection.to_string();
        match selection.into_path() {
            Ok(path) => paths.push(path),
            Err(_) => errors.push(ImportError {
                name,
                message: "请选择本地音频文件".to_owned(),
            }),
        }
    }
    let mut result = service.import_files(paths).await?;
    result.errors.extend(errors);
    Ok(result)
}

#[tauri::command]
async fn import_history_audio(
    service: tauri::State<'_, AudioEditService>,
    kind: AudioKind,
    id: String,
) -> Result<AudioSource, String> {
    service.import_history(kind, id).await
}

#[tauri::command]
fn release_edit_source(
    service: tauri::State<'_, AudioEditService>,
    source_id: String,
) -> Result<(), String> {
    service.release_source(&source_id)
}

#[tauri::command]
async fn render_edit_preview(
    service: tauri::State<'_, AudioEditService>,
    clips: Vec<EditClip>,
) -> Result<PreviewResult, String> {
    service.render_preview(clips).await
}

#[tauri::command]
fn release_edit_preview(
    service: tauri::State<'_, AudioEditService>,
    preview_id: String,
) -> Result<(), String> {
    service.release_preview(&preview_id)
}

#[tauri::command]
async fn save_audio_edit(
    service: tauri::State<'_, AudioEditService>,
    clips: Vec<EditClip>,
) -> Result<SaveResult, String> {
    service.save_edit(clips).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Destroyed) {
                if let Some(service) = window.try_state::<SpeechGeneration>() {
                    service.cancel_all();
                }
                if let Some(service) = window.try_state::<AudioEditService>() {
                    service.shutdown_and_wait();
                }
            }
        })
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let service = SpeechGeneration::new(data_dir.clone()).map_err(std::io::Error::other)?;
            let audio_edit = AudioEditService::new(data_dir).map_err(std::io::Error::other)?;
            app.manage(service);
            app.manage(audio_edit);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_tts_status,
            generate_speech,
            list_speech_history,
            list_edit_history,
            generate_speech_stream,
            cancel_speech,
            acknowledge_speech_audio,
            get_audio_record,
            rename_audio_record,
            delete_audio_record,
            export_audio_record,
            import_edit_files,
            import_history_audio,
            release_edit_source,
            render_edit_preview,
            release_edit_preview,
            save_audio_edit
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
