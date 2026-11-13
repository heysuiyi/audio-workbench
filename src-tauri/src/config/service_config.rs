use crate::service::alignment::alignment_service::AlignmentService;
use crate::service::audio_edit::audio_edit_service::AudioEditService;
use crate::service::speech::speech_service::SpeechService;
use crate::service::history::history_service::HistoryService;
use crate::storage::audio::audio_storage::AudioStorage;
use tauri::Manager;

pub(super) fn initialize(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let data_dir = app.path().app_data_dir()?;
    let database = super::database_config::initialize(&data_dir)?;
    let storage = AudioStorage::new(data_dir.clone())?;
    let history = HistoryService::new(database, storage)?;
    let alignment = AlignmentService::new(
        history.clone(),
        data_dir.clone(),
        app.path().resource_dir()?.join("alignment/worker.py"),
    )?;
    let mimo = super::mimo_config::initialize()?;
    let speech = SpeechService::new(mimo, history.clone());
    let audio_edit = AudioEditService::new(data_dir, history.clone())?;
    app.manage(speech);
    app.manage(audio_edit);
    app.manage(history);
    app.manage(alignment);
    Ok(())
}
