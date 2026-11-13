use super::*;
use std::fs::{self, OpenOptions};

use crate::service::audio_edit::renderer::MAX_WAV_FRAMES;
use crate::service::audio_edit::test_support::{clip, session_directory, wav};

fn test_service(data_dir: PathBuf) -> AppResult<AudioEditService> {
    let history = crate::service::history::history_service::test_history(data_dir.clone())?;
    AudioEditService::new(data_dir, history)
}

#[tokio::test]
async fn previews_and_distinct_saves_share_real_renderer_and_are_session_owned() {
    let temp = tempfile::tempdir().expect("temp directory");
    let original = temp.path().join("source.wav");
    wav(&original);
    let original_bytes = fs::read(&original).expect("source bytes");
    let data = temp.path().join("data");
    let first = test_service(data.clone()).expect("first session");
    let second = test_service(data.clone()).expect("second session");
    let source = first.import_files(vec![original.clone()]).await.expect("import").sources.remove(0);
    let mut a = clip(&source, "a");
    let mut b = clip(&source, "b");
    a.gain = 2.0;
    b.gain = 2.0;
    let clips = vec![a, b, clip(&source, "c")];
    let preview = first.render_preview(clips.clone()).await.expect("preview");
    assert!(preview.clipped);
    let preview_path = PathBuf::from(&preview.path);
    assert!(preview_path.is_file());
    assert_eq!(second.release_preview(&preview.preview_id).unwrap_err().code, ErrorCode::PreviewNotFound);
    assert_eq!(first.release_preview("../source.wav").unwrap_err().code, ErrorCode::PreviewNotFound);
    let preview_bytes = fs::read(&preview_path).expect("preview bytes");
    let mut reader = hound::WavReader::open(&preview_path).expect("preview WAV");
    assert_eq!(reader.duration(), 110);
    let samples = reader.samples::<i16>().collect::<Result<Vec<_>, _>>().expect("samples");
    assert!(samples[..20].iter().all(|sample| *sample == 0));
    assert!(samples[20..].chunks_exact(2).all(|pair| pair == [i16::MAX, i16::MIN]));
    drop(reader);

    let saved = first.save_edit(clips.clone()).await.expect("save");
    let saved_again = first.save_edit(clips.clone()).await.expect("save again");
    assert!(saved.clipped && saved_again.clipped);
    assert_ne!(saved.record.id, saved_again.record.id);
    assert_ne!(saved.record.path, saved_again.record.path);
    assert_eq!(fs::read(&saved.record.path).expect("saved WAV"), preview_bytes);
    assert_eq!(fs::read(&saved_again.record.path).expect("second WAV"), preview_bytes);
    assert_eq!(fs::read(&original).expect("unchanged source"), original_bytes);
    let history = crate::service::history::history_service::test_history(data.clone()).expect("history");
    assert!(history.list(AudioKind::Speech).expect("speech history").is_empty());
    assert_eq!(history.list(AudioKind::Edit).expect("edit history").len(), 2);
    first.release_preview(&preview.preview_id).expect("release preview");
    assert!(!preview_path.exists());
    assert_eq!(first.release_preview(&preview.preview_id).unwrap_err().code, ErrorCode::PreviewNotFound);
    let remaining = first.render_preview(clips).await.expect("remaining preview");
    let remaining_path = PathBuf::from(remaining.path);
    let first_dir = remaining_path.parent().expect("preview session").to_owned();
    let second_dir = fs::read_dir(data.join("audio/.editing")).expect("editing directory")
        .map(|entry| entry.expect("session entry").path())
        .find(|path| dunce::simplified(path) != dunce::simplified(&first_dir))
        .expect("second session directory");
    first.shutdown_and_wait();
    assert!(!remaining_path.exists());
    assert!(!first_dir.exists());
    assert!(second_dir.exists());
    second.shutdown_and_wait();
}

#[tokio::test]
async fn malformed_clips_never_create_preview_or_history() {
    let temp = tempfile::tempdir().expect("temp directory");
    let original = temp.path().join("source.wav");
    wav(&original);
    let service = test_service(temp.path().join("data")).expect("service");
    let source = service.import_files(vec![original]).await.expect("import").sources.remove(0);
    let good = clip(&source, "valid");
    let mut missing = good.clone();
    missing.source_id = "../source.wav".to_owned();
    let mut empty_id = good.clone();
    empty_id.id.clear();
    let mut reversed = good.clone();
    reversed.start_frame = reversed.end_frame;
    let mut beyond_source = good.clone();
    beyond_source.end_frame = source.frames + 1;
    let mut beyond_wav = good.clone();
    beyond_wav.offset_frame = MAX_WAV_FRAMES;
    let mut infinite = good.clone();
    infinite.gain = f64::INFINITY;
    let mut too_loud = good.clone();
    too_loud.gain = 2.000_000_000_1;
    let mut negative_gain = good.clone();
    negative_gain.gain = -0.1;
    let invalid = vec![
        (vec![], ErrorCode::InvalidInput),
        (vec![missing], ErrorCode::SourceNotFound),
        (vec![empty_id], ErrorCode::InvalidInput),
        (vec![reversed], ErrorCode::InvalidInput),
        (vec![beyond_source], ErrorCode::InvalidInput),
        (vec![beyond_wav], ErrorCode::AudioLimitExceeded),
        (vec![infinite], ErrorCode::InvalidInput),
        (vec![too_loud], ErrorCode::InvalidInput),
        (vec![negative_gain], ErrorCode::InvalidInput),
        (vec![good.clone(), good], ErrorCode::InvalidInput),
    ];
    for (clips, code) in invalid {
        assert_eq!(service.render_preview(clips.clone()).await.unwrap_err().code, code);
        assert_eq!(service.save_edit(clips).await.unwrap_err().code, code);
    }
    let session = session_directory(&temp.path().join("data"));
    assert!(!fs::read_dir(session).expect("session").any(|entry| {
        entry.expect("session entry").path().extension().is_some_and(|ext| ext == "wav")
    }));
    assert!(service.inner.history.list(AudioKind::Edit).expect("history").is_empty());
    assert_eq!(fs::read_dir(temp.path().join("data/audio/edits")).expect("edit directory").count(), 0);
    assert!(serde_json::from_str::<EditClip>(r#"{"id":"x","sourceId":"y","startFrame":-1,"endFrame":2,"offsetFrame":0,"gain":1}"#).is_err());
    assert!(serde_json::from_str::<EditClip>(r#"{"id":"x","sourceId":"y","startFrame":0.5,"endFrame":2,"offsetFrame":0,"gain":1}"#).is_err());
    service.shutdown_and_wait();
}

#[tokio::test]
async fn render_failure_removes_preview_and_save_part() {
    use std::io::{Seek, SeekFrom, Write};
    let temp = tempfile::tempdir().expect("temp directory");
    let original = temp.path().join("source.wav");
    wav(&original);
    let service = test_service(temp.path().join("data")).expect("service");
    let source = service.import_files(vec![original]).await.expect("import").sources.remove(0);
    let prepared = service.inner.session.prepare_render(&[clip(&source, "clip")]).expect("cache owner");
    let session = session_directory(&temp.path().join("data"));
    let mut file = OpenOptions::new().write(true).open(&prepared.clips()[0].path).expect("open cache");
    file.seek(SeekFrom::Start(20 * 8)).expect("selected frame");
    file.write_all(&f32::NAN.to_le_bytes()).expect("corrupt sample");
    drop(file);
    drop(prepared);
    let clips = vec![clip(&source, "clip")];
    assert_eq!(service.render_preview(clips.clone()).await.unwrap_err().code, ErrorCode::InvalidAudio);
    assert_eq!(service.save_edit(clips).await.unwrap_err().code, ErrorCode::InvalidAudio);
    assert!(!fs::read_dir(session).expect("session").any(|entry| {
        entry.expect("session entry").path().extension().is_some_and(|ext| ext == "wav")
    }));
    assert_eq!(fs::read_dir(temp.path().join("data/audio/edits")).expect("edits").count(), 0);
    assert!(service.inner.history.list(AudioKind::Edit).expect("history").is_empty());
    service.shutdown_and_wait();
}

#[tokio::test]
async fn unclaimed_preview_result_releases_its_wav() {
    let temp = tempfile::tempdir().expect("temp directory");
    let original = temp.path().join("source.wav");
    wav(&original);
    let service = test_service(temp.path().join("data")).expect("service");
    let source = service.import_files(vec![original]).await.expect("import").sources.remove(0);
    let result = service.render_preview(vec![clip(&source, "clip")]).await.expect("preview");
    let path = PathBuf::from(&result.path);
    let pending = PendingPreviewResult { service: service.clone(), result: Some(result) };
    drop(pending);
    assert!(!path.exists());
    service.shutdown_and_wait();
}

#[tokio::test]
async fn imports_are_independent_and_live_handles_survive_release() {
    let temp = tempfile::tempdir().expect("temp directory");
    let original = temp.path().join("source.wav");
    wav(&original);
    let service = test_service(temp.path().join("data")).expect("service");
    let imported = service.import_files(vec![original.clone(), original.clone()]).await.expect("import");
    assert!(imported.errors.is_empty());
    assert_eq!(imported.sources.len(), 2);
    let first = &imported.sources[0];
    let second = &imported.sources[1];
    assert_ne!(first.id, second.id);
    assert_eq!(first.frames, 480);
    let first_owner = service.inner.session.prepare_render(&[clip(first, "first")]).expect("first cache owner");
    let second_owner = service.inner.session.prepare_render(&[clip(second, "second")]).expect("second cache owner");
    let first_path = first_owner.clips()[0].path.clone();
    let second_path = second_owner.clips()[0].path.clone();
    fs::remove_file(original).expect("delete original");
    assert_eq!(fs::metadata(&first_path).expect("first PCM").len(), 480 * 2 * 4);
    assert_eq!(first_owner.clips()[0].source_frames, 480);
    service.release_source(&first.id).expect("release first");
    assert_eq!(service.inner.session.prepare_render(&[clip(first, "released")]).err().unwrap().code, ErrorCode::SourceNotFound);
    assert!(first_path.exists());
    drop(first_owner);
    assert!(!first_path.exists());
    assert!(second_path.exists());
    service.release_source(&second.id).expect("release second");
    assert!(second_path.exists());
    drop(second_owner);
    assert!(!second_path.exists());
}

#[tokio::test]
async fn history_source_survives_history_deletion_and_sessions_are_isolated() {
    let temp = tempfile::tempdir().expect("temp directory");
    let source = temp.path().join("source.wav");
    wav(&source);
    let data = temp.path().join("data");
    let history = crate::service::history::history_service::test_history(data.clone()).expect("history");
    let record = history.save(&fs::read(source).expect("WAV bytes"), "历史", "voice", "").expect("save");
    let first = test_service(data.clone()).expect("first session");
    let second = test_service(data.clone()).expect("second session");
    let imported = first.import_history(AudioKind::Speech, record.id.clone()).await.expect("import history");
    let prepared = first.inner.session.prepare_render(&[clip(&imported, "clip")]).expect("cache owner");
    let cache_path = prepared.clips()[0].path.clone();
    history.delete(AudioKind::Speech, &record.id).expect("delete history");
    assert!(cache_path.exists());
    let first_dir = cache_path.parent().expect("cache directory").parent().expect("session").to_owned();
    let second_dir = fs::read_dir(data.join("audio/.editing")).expect("editing directory")
        .map(|entry| entry.expect("session entry").path())
        .find(|path| dunce::simplified(path) != dunce::simplified(&first_dir))
        .expect("second session directory");
    first.inner.session.shutdown();
    drop(first);
    assert!(first_dir.exists());
    drop(prepared);
    assert!(!first_dir.exists());
    assert!(second_dir.exists());
    second.inner.session.shutdown();
    drop(second);
    assert!(!second_dir.exists());
}

#[tokio::test]
async fn import_reports_each_failure_without_discarding_success() {
    let temp = tempfile::tempdir().expect("temp directory");
    let source = temp.path().join("source.wav");
    wav(&source);
    let invalid = temp.path().join("broken.wav");
    fs::write(&invalid, b"not audio").expect("bad fixture");
    let missing = temp.path().join("private-backend-directory").join("missing.wav");
    let service = test_service(temp.path().join("data")).expect("service");
    let result = service.import_files(vec![invalid, source, missing]).await.expect("import");
    assert_eq!(result.sources.len(), 1);
    assert_eq!(result.errors.len(), 2);
    assert_eq!(result.errors[0].name, "broken.wav");
    assert_eq!(result.errors[0].error.code, ErrorCode::InvalidAudio);
    assert_eq!(result.errors[1].name, "missing.wav");
    assert_eq!(result.errors[1].error.code, ErrorCode::FileAccess);
    let payload = serde_json::to_value(&result).expect("import IPC payload");
    assert_eq!(payload["errors"][0]["code"], "invalid_audio");
    assert_eq!(payload["errors"][1]["code"], "file_access");
    for (error, wire) in result.errors.iter().zip(payload["errors"].as_array().unwrap()) {
        assert_eq!(wire.as_object().unwrap().len(), 3);
        assert!(wire.get("name").is_some() && wire.get("code").is_some() && wire.get("message").is_some());
        let cause = std::error::Error::source(&error.error).expect("retained decode or file cause").to_string();
        assert!(!error.error.message.contains(cause.as_str()));
        assert!(!wire.to_string().contains("private-backend-directory"));
        assert!(!wire.to_string().contains(cause.as_str()));
    }
}
