use crate::error::{AppError, AppResult, ErrorCode};
use crate::model::speech_alignment::SpeechAlignmentSnapshot;
use crate::service::alignment::alignment_service::AlignmentService;

#[tauri::command]
pub(crate) async fn get_speech_alignment(
    service: tauri::State<'_, AlignmentService>,
    id: String,
) -> AppResult<SpeechAlignmentSnapshot> {
    let service = service.inner().clone();
    tokio::task::spawn_blocking(move || service.get(&id)).await.map_err(join_error)?
}

#[tauri::command]
pub(crate) async fn start_speech_alignment(
    service: tauri::State<'_, AlignmentService>,
    id: String,
) -> AppResult<SpeechAlignmentSnapshot> {
    let service = service.inner().clone();
    tokio::task::spawn_blocking(move || service.start(&id)).await.map_err(join_error)?
}

#[tauri::command]
pub(crate) async fn cancel_speech_alignment(
    service: tauri::State<'_, AlignmentService>,
    id: String,
) -> AppResult<()> {
    let service = service.inner().clone();
    tokio::task::spawn_blocking(move || service.cancel(&id)).await.map_err(join_error)?
}

fn join_error(error: tokio::task::JoinError) -> AppError {
    AppError::with_source(ErrorCode::TaskFailed, "逐句时间轴任务异常结束，请重试", error)
}
