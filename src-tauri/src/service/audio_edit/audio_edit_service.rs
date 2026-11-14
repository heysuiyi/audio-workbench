use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::model::audio_edit::{AudioSource, EditClip, ImportError, ImportResult, PreviewResult, SaveResult};
use crate::model::audio_record::AudioKind;
use crate::service::history::history_service::HistoryService;

use super::edit_session::EditSession;
use super::renderer::{render_audio_into, render_audio_range_into, analyze_audio};
use crate::model::audio_edit::{AudioAnalysis, PreviewRange};
use super::project::{ProjectStore, SaveProject, ProjectSummary, OpenProject};

const TASK_ERROR: &str = "音频导入任务异常结束";

struct ServiceInner {
    history: HistoryService,
    session: EditSession,
    projects: ProjectStore,
}

#[derive(Clone)]
pub(crate) struct AudioEditService {
    inner: Arc<ServiceInner>,
}

// If the awaiting IPC request is cancelled, dropping the blocking task's
// unclaimed result also releases its registered temporary WAV.
struct PendingPreviewResult {
    service: AudioEditService,
    result: Option<PreviewResult>,
}

impl PendingPreviewResult {
    fn claim(mut self) -> PreviewResult {
        self.result.take().expect("preview result is claimed once")
    }
}

impl Drop for PendingPreviewResult {
    fn drop(&mut self) {
        if let Some(result) = &self.result {
            let _ = self.service.release_preview(&result.preview_id);
        }
    }
}

impl AudioEditService {
    pub(crate) fn new(data_dir: PathBuf, history: HistoryService) -> AppResult<Self> {
        let session = EditSession::new(data_dir.clone())?;
        let projects = ProjectStore::new(&data_dir)?;
        Ok(Self { inner: Arc::new(ServiceInner { history, session, projects }) })
    }

    // Paths are selected by the native dialog, never deserialized from IPC.
    pub(crate) async fn import_files(&self, paths: Vec<PathBuf>) -> AppResult<ImportResult> {
        let service = self.clone();
        let pending = tokio::task::spawn_blocking(move || {
            paths.into_iter().map(|path| {
                let name = file_name(&path);
                let decoded = service.inner.session.decode_source(&path, name.clone());
                (name, decoded)
            }).collect::<Vec<_>>()
        }).await.map_err(|error| AppError::with_source(ErrorCode::TaskFailed, TASK_ERROR, error))?;
        let mut result = ImportResult::default();
        for (name, decoded) in pending {
            match decoded.and_then(|source| self.inner.session.register_source(source)) {
                Ok(source) => result.sources.push(source),
                Err(error) => result.errors.push(ImportError { name, error }),
            }
        }
        Ok(result)
    }

    pub(crate) async fn import_history(
        &self,
        kind: AudioKind,
        id: String,
    ) -> AppResult<AudioSource> {
        let service = self.clone();
        let pending = tokio::task::spawn_blocking(move || {
            let record = service.inner.history.get(kind, &id)?;
            let path = service.inner.history.audio_path(kind, &id)?;
            service.inner.session.decode_source(&path, record.title)
        })
        .await
        .map_err(|error| AppError::with_source(ErrorCode::TaskFailed, TASK_ERROR, error))??;
        self.inner.session.register_source(pending)
    }

    pub(crate) async fn render_preview(&self, clips: Vec<EditClip>) -> AppResult<PreviewResult> {
        self.render_preview_range(clips, None).await
    }

    pub(crate) async fn analyze(&self, clips: Vec<EditClip>) -> AppResult<AudioAnalysis> {
        let prepared = self.inner.session.prepare_render(&clips)?;
        tokio::task::spawn_blocking(move || analyze_audio(prepared.clips())).await
            .map_err(|error| AppError::with_source(ErrorCode::TaskFailed, "音频检查任务异常结束", error))?
    }

    pub(crate) async fn render_preview_range(&self, clips: Vec<EditClip>, range: Option<PreviewRange>) -> AppResult<PreviewResult> {
        let prepared = self.inner.session.prepare_render(&clips)?;
        let service = self.clone();
        let pending = tokio::task::spawn_blocking(move || {
            let (preview, file) = prepared.create_preview()?;
            let clipped = render_audio_range_into(prepared.clips(), file, range)?;
            let result = service.inner.session.register_preview(preview, clipped)?;
            Ok::<_, AppError>(PendingPreviewResult { service, result: Some(result) })
        }).await.map_err(|error| AppError::with_source(ErrorCode::TaskFailed, "音频试听任务异常结束", error))??;
        Ok(pending.claim())
    }

    pub(crate) fn release_preview(&self, id: &str) -> AppResult<()> {
        self.inner.session.release_preview(id)
    }

    pub(crate) async fn save_edit(&self, clips: Vec<EditClip>) -> AppResult<SaveResult> {
        let prepared = self.inner.session.prepare_render(&clips)?;
        let history = self.inner.history.clone();
        tokio::task::spawn_blocking(move || {
            let mut pending = history.begin_edit()?;
            let clipped = render_audio_into(prepared.clips(), pending.take_file())?;
            let record = pending.finish(prepared.frames())?;
            Ok(SaveResult { record, clipped })
        }).await.map_err(|error| AppError::with_source(ErrorCode::TaskFailed, "音频保存任务异常结束", error))?
    }

    pub(crate) fn release_source(&self, id: &str) -> AppResult<()> {
        self.inner.session.release_source(id)
    }

    pub(crate) fn shutdown_and_wait(&self) {
        self.inner.session.shutdown_and_wait();
    }

    pub(crate) async fn list_projects(&self) -> AppResult<Vec<ProjectSummary>> {
        let service = self.clone();
        tokio::task::spawn_blocking(move || service.inner.projects.list()).await
            .map_err(|error| AppError::with_source(ErrorCode::TaskFailed, "工程列表读取失败", error))?
    }

    pub(crate) async fn save_project(&self, request: SaveProject) -> AppResult<ProjectSummary> {
        let service = self.clone();
        tokio::task::spawn_blocking(move || service.inner.projects.save(&service.inner.session, request)).await
            .map_err(|error| AppError::with_source(ErrorCode::TaskFailed, "工程保存失败", error))?
    }

    pub(crate) async fn open_project(&self, id: String) -> AppResult<OpenProject> {
        let service = self.clone();
        tokio::task::spawn_blocking(move || service.inner.projects.open(&service.inner.session, &id)).await
            .map_err(|error| AppError::with_source(ErrorCode::TaskFailed, "工程打开失败", error))?
    }

    pub(crate) async fn relink_project_source(&self, id: String, asset_id: String, path: PathBuf) -> AppResult<AudioSource> {
        let service = self.clone();
        tokio::task::spawn_blocking(move || service.inner.projects.relink(&service.inner.session, &id, &asset_id, &path)).await
            .map_err(|error| AppError::with_source(ErrorCode::TaskFailed, "素材重新定位失败", error))?
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty()).unwrap_or_else(|| "音频文件".to_owned())
}

#[cfg(test)]
#[path = "audio_edit_service_tests.rs"]
mod tests;
