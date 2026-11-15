use super::*;
use crate::service::audio_edit::audio_edit_service::AudioEditService;
use crate::service::audio_edit::test_support::wav;

fn service(data: &Path) -> AudioEditService {
    let history = crate::service::history::history_service::test_history(data.to_owned()).unwrap();
    AudioEditService::new(data.to_owned(), history).unwrap()
}

fn request(id: &str, sources: &[AudioSource], autosave: bool) -> SaveProject {
    SaveProject {
        id: id.to_owned(),
        name: "两段旁白和背景音乐".to_owned(),
        sources: sources.to_vec(),
        autosave,
        document: ProjectDocument {
            tracks: (0..3)
                .map(|i| ProjectTrack {
                    id: format!("track-{i}"),
                })
                .collect(),
            clips: sources
                .iter()
                .enumerate()
                .map(|(i, source)| ProjectClip {
                    track_id: format!("track-{i}"),
                    clip: EditClip {
                        id: format!("clip-{i}"),
                        source_id: source.id.clone(),
                        start_frame: 20 + i as u64,
                        end_frame: 400 - i as u64,
                        offset_frame: i as u64 * 100,
                        gain: 0.25 + i as f64 * 0.1,
                        fade_in_frames: 30 + i as u64,
                        fade_out_frames: 40 + i as u64,
                    },
                })
                .collect(),
        },
    }
}

#[tokio::test]
async fn cold_reopen_preserves_three_tracks_trim_offsets_gain_and_export_without_original_files() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    let first = service(&data);
    let paths: Vec<_> = (0..3)
        .map(|i| {
            let path = temp.path().join(format!("voice-or-music-{i}.wav"));
            wav(&path);
            // Different valid source content, not three references to the same fixture.
            let mut bytes = fs::read(&path).unwrap();
            let n = bytes.len();
            bytes[n - 2] = i + 10;
            fs::write(&path, bytes).unwrap();
            path
        })
        .collect();
    let sources = first.import_files(paths.clone()).await.unwrap().sources;
    assert_eq!(sources.len(), 3);
    let id = Uuid::new_v4().to_string();
    let original = request(&id, &sources, false);
    let expected = original.document.clone();
    first.save_project(original).await.unwrap();
    let before = first
        .save_edit(expected.clips.iter().map(|c| c.clip.clone()).collect())
        .await
        .unwrap();
    let bytes = fs::read(&before.record.path).unwrap();
    first.shutdown_and_wait();
    for path in paths {
        fs::remove_file(path).unwrap();
    }
    let reopened = service(&data);
    let loaded = reopened.open_project(id.clone()).await.unwrap();
    assert!(!loaded.recovered);
    assert!(loaded.missing.is_empty());
    assert_eq!(loaded.sources.len(), 3);
    assert_eq!(loaded.document.tracks.len(), 3);
    assert!(
        loaded
            .sources
            .iter()
            .all(|s| !sources.iter().any(|old| old.id == s.id))
    );
    for (actual, expected) in loaded.document.clips.iter().zip(&expected.clips) {
        assert_eq!(actual.track_id, expected.track_id);
        assert_eq!(actual.clip.id, expected.clip.id);
        assert_eq!(actual.clip.start_frame, expected.clip.start_frame);
        assert_eq!(actual.clip.end_frame, expected.clip.end_frame);
        assert_eq!(actual.clip.offset_frame, expected.clip.offset_frame);
        assert_eq!(actual.clip.gain, expected.clip.gain);
        assert_eq!(actual.clip.fade_in_frames, expected.clip.fade_in_frames);
        assert_eq!(actual.clip.fade_out_frames, expected.clip.fade_out_frames);
    }
    let after = reopened
        .save_edit(
            loaded
                .document
                .clips
                .iter()
                .map(|c| c.clip.clone())
                .collect(),
        )
        .await
        .unwrap();
    assert_eq!(fs::read(after.record.path).unwrap(), bytes);
    // Continue editing and saving under the same permanent project identity.
    let mut edited = SaveProject {
        id: id.clone(),
        name: loaded.name,
        document: loaded.document,
        sources: loaded.sources,
        autosave: false,
    };
    edited.document.clips[0].clip.offset_frame = 123;
    reopened.save_project(edited).await.unwrap();
    assert_eq!(reopened.list_projects().await.unwrap()[0].id, id);
    assert_eq!(
        reopened.open_project(id).await.unwrap().document.clips[0]
            .clip
            .offset_frame,
        123
    );
    reopened.shutdown_and_wait();
}

#[tokio::test]
async fn newer_autosave_recovers_and_corrupt_slots_fall_back_without_overwriting_evidence() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    let path = temp.path().join("voice.wav");
    wav(&path);
    let first = service(&data);
    let sources = first.import_files(vec![path]).await.unwrap().sources;
    let id = Uuid::new_v4().to_string();
    first
        .save_project(request(&id, &sources, false))
        .await
        .unwrap();
    let mut auto = request(&id, &sources, true);
    auto.document.clips[0].clip.gain = 0.75;
    first.save_project(auto).await.unwrap();
    first.shutdown_and_wait();
    let second = service(&data);
    let recovered = second.open_project(id.clone()).await.unwrap();
    assert!(recovered.recovered);
    assert_eq!(recovered.document.clips[0].clip.gain, 0.75);
    let recovery_path = data.join("projects").join(&id).join("recovery.json");
    fs::write(&recovery_path, b"{interrupted").unwrap();
    let fallback = second.open_project(id.clone()).await.unwrap();
    assert_eq!(fallback.document.clips[0].clip.gain, 0.25);
    assert!(!fallback.warnings.is_empty());
    assert_eq!(fs::read(&recovery_path).unwrap(), b"{interrupted");
    // A failed atomic slot replacement cannot destroy the existing valid slot.
    let blocked_slot = data.join("projects").join(&id).join("blocked.json");
    fs::create_dir(&blocked_slot).unwrap();
    assert!(atomic(&blocked_slot, b"new").is_err());
    assert!(second.open_project(id).await.is_ok());
    second.shutdown_and_wait();
}

#[tokio::test]
async fn missing_or_changed_assets_are_explicit_and_relink_requires_original_audio_content() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    let path = temp.path().join("voice.wav");
    wav(&path);
    let first = service(&data);
    let sources = first
        .import_files(vec![path.clone()])
        .await
        .unwrap()
        .sources;
    let id = Uuid::new_v4().to_string();
    first
        .save_project(request(&id, &sources, false))
        .await
        .unwrap();
    let directory = data.join("projects").join(&id);
    let stored: StoredProject =
        serde_json::from_slice(&fs::read(directory.join("project.json")).unwrap()).unwrap();
    let asset_id = stored.sources[0].id.clone();
    let asset_path = directory.join("assets").join(format!("{asset_id}.pcm"));
    let asset_bytes = fs::read(&asset_path).unwrap();
    fs::remove_file(&asset_path).unwrap();
    let missing = first.open_project(id.clone()).await.unwrap();
    assert_eq!(missing.missing.len(), 1);
    assert!(missing.sources.is_empty());
    assert!(
        first
            .save_edit(
                missing
                    .document
                    .clips
                    .iter()
                    .map(|c| c.clip.clone())
                    .collect()
            )
            .await
            .is_err()
    );
    // Same length but changed PCM is also rejected on reopen.
    let mut corrupt = asset_bytes.clone();
    corrupt[0] ^= 1;
    fs::write(&asset_path, corrupt).unwrap();
    assert_eq!(
        first.open_project(id.clone()).await.unwrap().missing.len(),
        1
    );
    let wrong = temp.path().join("wrong.wav");
    wav(&wrong);
    let mut bytes = fs::read(&wrong).unwrap();
    let n = bytes.len();
    bytes[n - 2] ^= 1;
    fs::write(&wrong, bytes).unwrap();
    assert!(
        first
            .relink_project_source(id.clone(), asset_id.clone(), wrong)
            .await
            .is_err()
    );
    assert_eq!(
        first.open_project(id.clone()).await.unwrap().missing.len(),
        1
    );
    first
        .relink_project_source(id.clone(), asset_id, path)
        .await
        .unwrap();
    assert_eq!(fs::read(asset_path).unwrap(), asset_bytes);
    assert!(first.open_project(id).await.unwrap().missing.is_empty());
    first.shutdown_and_wait();
}

#[tokio::test]
async fn invalid_projects_and_path_traversal_never_replace_valid_snapshots() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    let path = temp.path().join("voice.wav");
    wav(&path);
    let first = service(&data);
    let sources = first.import_files(vec![path]).await.unwrap().sources;
    let id = Uuid::new_v4().to_string();
    first
        .save_project(request(&id, &sources, false))
        .await
        .unwrap();
    let file = data.join("projects").join(&id).join("project.json");
    let bytes = fs::read(&file).unwrap();
    let mut invalid_request = request(&id, &sources, false);
    invalid_request.document.clips[0].clip.end_frame = u64::MAX;
    assert!(first.save_project(invalid_request).await.is_err());
    assert!(
        first
            .save_project(request("../escape", &sources, false))
            .await
            .is_err()
    );
    assert!(first.open_project("../escape".to_owned()).await.is_err());
    assert_eq!(fs::read(&file).unwrap(), bytes);
    let mut future: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    future["version"] = 999.into();
    fs::write(&file, serde_json::to_vec(&future).unwrap()).unwrap();
    assert!(first.open_project(id).await.is_err());
    first.shutdown_and_wait();
}
