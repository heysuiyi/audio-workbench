use crate::service::alignment::alignment_service::AlignmentService;
use crate::service::audio_edit::audio_edit_service::AudioEditService;
use crate::service::speech::speech_service::SpeechService;
use tauri::Manager;

pub(super) fn configure(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    builder.on_window_event(|window, event| {
        if matches!(event, tauri::WindowEvent::Destroyed) {
            if let Some(service) = window.try_state::<SpeechService>() {
                service.cancel_all();
            }
            if let Some(service) = window.try_state::<AudioEditService>() {
                service.shutdown_and_wait();
            }
            if let Some(service) = window.try_state::<AlignmentService>() {
                service.shutdown_and_wait();
            }
        }
    })
}
