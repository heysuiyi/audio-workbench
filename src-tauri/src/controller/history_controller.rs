use crate::error::{AppError, AppResult, ErrorCode};
use crate::model::audio_record::{AudioKind, AudioRecord};
use crate::service::alignment::alignment_service::AlignmentService;
use crate::service::history::history_service::HistoryService;
use tauri_plugin_dialog::DialogExt;

#[tauri::command]
pub(crate) async fn list_speech_history(
    service: tauri::State<'_, HistoryService>,
) -> AppResult<Vec<AudioRecord>> {
    service.list_history(AudioKind::Speech).await
}

#[tauri::command]
pub(crate) async fn list_edit_history(
    service: tauri::State<'_, HistoryService>,
) -> AppResult<Vec<AudioRecord>> {
    service.list_history(AudioKind::Edit).await
}

#[tauri::command]
pub(crate) async fn get_audio_record(
    service: tauri::State<'_, HistoryService>,
    kind: AudioKind,
    id: String,
) -> AppResult<AudioRecord> {
    service.get_record(kind, id).await
}

#[tauri::command]
pub(crate) async fn rename_audio_record(
    service: tauri::State<'_, HistoryService>,
    kind: AudioKind,
    id: String,
    title: String,
) -> AppResult<AudioRecord> {
    service.rename_record(kind, id, title).await
}

#[tauri::command]
pub(crate) async fn delete_audio_record(
    service: tauri::State<'_, AlignmentService>,
    kind: AudioKind,
    id: String,
) -> AppResult<()> {
    let service = service.inner().clone();
    tokio::task::spawn_blocking(move || service.delete(kind, &id))
        .await
        .map_err(|error| AppError::with_source(ErrorCode::TaskFailed, "历史记录删除任务异常结束", error))?
}

#[tauri::command]
pub(crate) async fn export_audio_record(
    window: tauri::WebviewWindow,
    service: tauri::State<'_, HistoryService>,
    kind: AudioKind,
    id: String,
) -> AppResult<Option<String>> {
    let record = service.get_record(kind, id).await?;
    if !record.file_exists {
        return Err(AppError::new(ErrorCode::AudioNotFound, "音频文件不存在或不可用，请刷新状态"));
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
    .map_err(|error| AppError::with_source(ErrorCode::DialogFailed, "无法打开音频保存对话框", error))?;
    let Some(selected) = selected else {
        return Ok(None);
    };
    let destination = selected
        .into_path()
        .map_err(|_| AppError::new(ErrorCode::InvalidInput, "请选择本地 WAV 文件保存位置"))?;
    let exported_path = dunce::simplified(&destination).to_string_lossy().into_owned();
    service.export_record(kind, record.id, destination).await?;
    Ok(Some(exported_path))
}

