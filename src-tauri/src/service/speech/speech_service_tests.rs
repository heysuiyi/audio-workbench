use crate::model::audio_record::AudioKind;

use super::*;

#[tokio::test]
async fn cancellation_from_first_event_never_requests_or_creates_history() {
    let directory = tempfile::tempdir().unwrap();
    let history = crate::service::history::history_service::test_history(directory.path().to_path_buf()).unwrap();
    let client = crate::config::mimo_config::initialize().unwrap();
    let speech = SpeechService::new(client, history);
    let result = speech
        .generate_stream(
            "test".to_owned(),
            "苏打".to_owned(),
            String::new(),
            |_| panic!("cancelled request emitted audio"),
            |event| {
                assert_eq!(event.phase, StreamPhase::Requesting);
                assert!(speech.cancel(&event.task_id).unwrap());
                Ok(())
            },
        )
        .await;
    assert_eq!(result.unwrap_err().code, ErrorCode::Cancelled);
    assert!(speech.history.list(AudioKind::Speech).unwrap().is_empty());
}
