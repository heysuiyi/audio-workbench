use super::*;
use crate::service::audio_edit::renderer::render_audio_into;
use crate::service::audio_edit::test_support::{clip, wav};

fn test_session(data_dir: PathBuf) -> AppResult<EditSession> {
    let _history = crate::service::history::history_service::test_history(data_dir.clone())?;
    EditSession::new(data_dir)
}

#[test]
fn render_owners_keep_cache_and_session_alive_across_release_and_shutdown() {
    let temp = tempfile::tempdir().expect("temp directory");
    let original = temp.path().join("source.wav");
    wav(&original);
    let session = Arc::new(test_session(temp.path().join("data")).expect("session"));
    let pending = session.decode_source(&original, "source.wav".to_owned()).expect("decode");
    let source = session.register_source(pending).expect("register");
    let prepared = session.prepare_render(&[clip(&source, "clip")]).expect("acquire render");
    let session_path = prepared.session.path.clone();
    let cache_path = prepared.clips[0].path.clone();
    session.release_source(&source.id).expect("release source");
    let (closed_tx, closed_rx) = std::sync::mpsc::channel();
    let closing_session = Arc::clone(&session);
    let closing = std::thread::spawn(move || {
        closing_session.shutdown();
        closed_tx.send(()).expect("notify shutdown");
        closing_session.shutdown_and_wait();
    });
    closed_rx.recv_timeout(std::time::Duration::from_secs(5)).expect("shutdown started");
    assert!(session_path.exists() && cache_path.exists());
    let (_, preview, output) = create_preview(Arc::clone(&prepared.session)).expect("preview");
    render_audio_into(&prepared.clips, output).expect("in-flight render completes");
    assert!(preview.path.exists());
    drop(preview);
    assert!(cache_path.exists());
    drop(prepared);
    assert!(!session_path.exists());
    closing.join().expect("shutdown waits for render owners");
}

#[test]
fn shutdown_rejects_pending_import_and_cleans_its_cache() {
    let temp = tempfile::tempdir().expect("temp directory");
    let source = temp.path().join("source.wav");
    wav(&source);
    let session = test_session(temp.path().join("data")).expect("session");
    let pending = session.decode_source(&source, "source.wav".to_owned()).expect("decode");
    let path = pending.cache._session.path.clone();
    session.shutdown();
    assert!(path.exists());
    assert_eq!(session.register_source(pending).unwrap_err().code, ErrorCode::SessionClosed);
    assert_eq!(session.decode_source(&source, "source.wav".to_owned()).err().unwrap().code, ErrorCode::SessionClosed);
    assert!(!path.exists());
    session.shutdown_and_wait();
}

#[test]
fn poisoned_source_map_reports_internal_not_session_closed() {
    let temp = tempfile::tempdir().expect("temp directory");
    let session = test_session(temp.path().join("data")).expect("session");
    std::thread::scope(|scope| {
        let result = scope.spawn(|| {
            let _sources = session.sources.lock().expect("source map");
            panic!("poison source map");
        }).join();
        assert!(result.is_err());
    });
    let error = session.release_source("source").unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal);
    assert!(std::error::Error::source(&error).is_none());
    assert_eq!(session.release_preview("preview").unwrap_err().code, ErrorCode::Internal);
    session.shutdown_and_wait();
}
