use crate::controller::{alignment_controller, audio_edit_controller, history_controller, speech_controller};

pub(super) fn configure(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    builder.invoke_handler(tauri::generate_handler![
        speech_controller::get_tts_status,
        speech_controller::generate_speech,
        history_controller::list_speech_history,
        history_controller::list_edit_history,
        speech_controller::generate_speech_stream,
        speech_controller::cancel_speech,
        speech_controller::acknowledge_speech_audio,
        history_controller::get_audio_record,
        history_controller::rename_audio_record,
        history_controller::delete_audio_record,
        history_controller::export_audio_record,
        alignment_controller::get_speech_alignment,
        alignment_controller::start_speech_alignment,
        alignment_controller::cancel_speech_alignment,
        audio_edit_controller::import_edit_files,
        audio_edit_controller::import_history_audio,
        audio_edit_controller::release_edit_source,
        audio_edit_controller::render_edit_preview,
        audio_edit_controller::analyze_audio_edit,
        audio_edit_controller::release_edit_preview,
        audio_edit_controller::save_audio_edit,
        audio_edit_controller::list_edit_projects,
        audio_edit_controller::save_edit_project,
        audio_edit_controller::open_edit_project,
        audio_edit_controller::relink_edit_project_source
    ])
}
