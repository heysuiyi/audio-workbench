use crate::error::{AppError, AppResult, ErrorCode};
use crate::model::audio_edit::{AudioSource, EditClip, ImportError, ImportResult, PreviewResult, SaveResult};
use crate::model::audio_record::AudioKind;
use crate::model::audio_edit::{AudioAnalysis, PreviewRange};
use crate::service::audio_edit::audio_edit_service::AudioEditService;
use tauri_plugin_dialog::DialogExt;
use crate::service::audio_edit::project::{SaveProject, ProjectSummary, OpenProject};

#[tauri::command]
pub(crate) async fn list_edit_projects(service: tauri::State<'_, AudioEditService>) -> AppResult<Vec<ProjectSummary>> {
    service.list_projects().await
}

#[tauri::command]
pub(crate) async fn save_edit_project(service: tauri::State<'_, AudioEditService>, request: SaveProject) -> AppResult<ProjectSummary> {
    service.save_project(request).await
}

#[tauri::command]
pub(crate) async fn open_edit_project(service: tauri::State<'_, AudioEditService>, id: String) -> AppResult<OpenProject> {
    service.open_project(id).await
}

#[tauri::command]
pub(crate) async fn relink_edit_project_source(
    window: tauri::WebviewWindow,
    service: tauri::State<'_, AudioEditService>,
    id: String,
    asset_id: String,
) -> AppResult<Option<AudioSource>> {
    let selected = tokio::task::spawn_blocking(move || window.dialog().file().set_parent(&window)
        .set_title("重新定位原音频素材（内容必须一致）").add_filter("音频", &["wav", "mp3", "m4a"]).blocking_pick_file())
        .await.map_err(|error| AppError::with_source(ErrorCode::DialogFailed, "无法打开素材对话框", error))?;
    let Some(selected) = selected else { return Ok(None) };
    let path = selected.into_path().map_err(|_| AppError::new(ErrorCode::InvalidInput, "请选择本地音频文件"))?;
    service.relink_project_source(id, asset_id, path).await.map(Some)
}

#[tauri::command]
pub(crate) async fn import_edit_files(
    window: tauri::WebviewWindow,
    service: tauri::State<'_, AudioEditService>,
) -> AppResult<ImportResult> {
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
    .map_err(|error| AppError::with_source(ErrorCode::DialogFailed, "无法打开音频导入对话框", error))?;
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
                error: AppError::new(ErrorCode::InvalidInput, "请选择本地音频文件"),
            }),
        }
    }
    let mut result = service.import_files(paths).await?;
    result.errors.extend(errors);
    Ok(result)
}

#[tauri::command]
pub(crate) async fn import_history_audio(
    service: tauri::State<'_, AudioEditService>,
    kind: AudioKind,
    id: String,
) -> AppResult<AudioSource> {
    service.import_history(kind, id).await
}

#[tauri::command]
pub(crate) fn release_edit_source(
    service: tauri::State<'_, AudioEditService>,
    source_id: String,
) -> AppResult<()> {
    service.release_source(&source_id)
}

#[tauri::command]
pub(crate) async fn render_edit_preview(
    service: tauri::State<'_, AudioEditService>,
    clips: Vec<EditClip>,
    range: Option<PreviewRange>,
) -> AppResult<PreviewResult> {
    match range {
        Some(range) => service.render_preview_range(clips, Some(range)).await,
        None => service.render_preview(clips).await,
    }
}

#[tauri::command]
pub(crate) async fn analyze_audio_edit(service: tauri::State<'_, AudioEditService>, clips: Vec<EditClip>) -> AppResult<AudioAnalysis> {
    service.analyze(clips).await
}

#[tauri::command]
pub(crate) fn release_edit_preview(
    service: tauri::State<'_, AudioEditService>,
    preview_id: String,
) -> AppResult<()> {
    service.release_preview(&preview_id)
}

#[tauri::command]
pub(crate) async fn save_audio_edit(
    service: tauri::State<'_, AudioEditService>,
    clips: Vec<EditClip>,
) -> AppResult<SaveResult> {
    service.save_edit(clips).await
}
