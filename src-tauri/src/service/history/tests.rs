use super::*;
use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use rusqlite::params;

fn valid_wav(tag: &str) -> &'static [u8] {
    // Keep fixture recordings distinct, so preservation checks detect replacement.
    static WAVS: std::sync::OnceLock<std::collections::HashMap<&'static str, Vec<u8>>> = std::sync::OnceLock::new();
    WAVS.get_or_init(|| {
        ["default", "known", "legacy", "speech bytes", "edit bytes", "RIFF-test-WAVE", "existing recording", "new audio", "keep this recording", "speech remains", "keep previous recording", "other managed audio", "keep other audio"].into_iter().enumerate().map(|(index, tag)| {
            let mut bytes = crate::storage::audio::wav_validation::test_wav();
            bytes[44..46].copy_from_slice(&((index + 1) as i16).to_le_bytes());
            (tag, bytes)
        }).collect()
    }).get(tag).expect("known WAV fixture")
}

mod reliability_tests {
    use super::*;

    #[test]
    fn truncated_stream_staging_file_fails_before_publication() {
        let temp = tempfile::tempdir().unwrap();
        let store = test_history(temp.path().to_owned()).unwrap();
        let mut pending = store.begin_stream("test", "voice", "").unwrap();
        pending.append(&[0, 0, 1, 0]).unwrap();
        let path = PathBuf::from(&pending.record.path);
        OpenOptions::new().write(true).open(path.with_extension("part")).unwrap().set_len(44).unwrap();
        assert_eq!(pending.finish().unwrap_err().code, ErrorCode::InvalidAudio);
        assert!(!path.exists());
        assert!(!path.with_extension("part").exists());
        assert!(store.list(AudioKind::Speech).unwrap().is_empty());
    }

    #[test]
    fn incomplete_generation_never_enters_history_or_overwrites_valid_audio() {
        let temp = tempfile::tempdir().unwrap();
        let store = test_history(temp.path().to_owned()).unwrap();
        let old = store.save(valid_wav("default"), "previous", "voice", "").unwrap();
        for length in [0, 12, 44, valid_wav("default").len() - 1] {
            assert_eq!(store.save(&valid_wav("default")[..length], "bad", "voice", "").unwrap_err().code, ErrorCode::InvalidAudio);
            assert_eq!(store.list(AudioKind::Speech).unwrap().as_slice(), std::slice::from_ref(&old));
            assert_eq!(fs::read(&old.path).unwrap(), valid_wav("default"));
            assert_eq!(fs::read_dir(temp.path().join("audio")).unwrap().count(), 2);
        }
    }

    #[test]
    fn restart_and_refresh_quarantine_corrupt_files_without_removing_bytes_or_metadata() {
        let temp = tempfile::tempdir().unwrap();
        let store = test_history(temp.path().to_owned()).unwrap();
        let old = store.save(valid_wav("default"), "keep", "voice", "").unwrap();
        let broken = store.save(valid_wav("default"), "damaged later", "voice", "").unwrap();
        let bad_bytes = &valid_wav("default")[..45];
        fs::write(&broken.path, bad_bytes).unwrap();
        let audio = temp.path().join("audio");
        fs::write(audio.join("legacy-broken.wav"), bad_bytes).unwrap();
        fs::write(audio.join("legacy-valid.wav"), valid_wav("default")).unwrap();
        fs::write(audio.join("abandoned.part"), bad_bytes).unwrap();
        // Old rows remain visible but disabled, and cannot enter native consumers.
        assert!(!store.get(AudioKind::Speech, &broken.id).unwrap().file_exists);
        assert_eq!(store.audio_path(AudioKind::Speech, &broken.id).unwrap_err().code, ErrorCode::InvalidAudio);
        let exports = tempfile::tempdir().unwrap();
        let destination = exports.path().join("existing.wav");
        fs::write(&destination, b"previous export").unwrap();
        assert_eq!(store.export(AudioKind::Speech, &broken.id, &destination).unwrap_err().code, ErrorCode::InvalidAudio);
        assert_eq!(fs::read(&destination).unwrap(), b"previous export");
        drop(store);
        for _ in 0..2 {
            let reopened = test_history(temp.path().to_owned()).unwrap();
            let rows = reopened.list(AudioKind::Speech).unwrap();
            assert_eq!(rows.len(), 3);
            assert!(!rows.iter().find(|row| row.id == broken.id).unwrap().file_exists);
            assert!(rows.iter().find(|row| row.id == old.id).unwrap().file_exists);
            assert!(rows.iter().any(|row| row.file_name == "legacy-valid.wav" && row.file_exists));
            assert!(!rows.iter().any(|row| row.file_name == "legacy-broken.wav"));
        }
        assert_eq!(fs::read(&broken.path).unwrap(), bad_bytes);
        assert_eq!(fs::read(audio.join("legacy-broken.wav")).unwrap(), bad_bytes);
        assert_eq!(fs::read(audio.join("abandoned.part")).unwrap(), bad_bytes);
        assert_eq!(fs::read(&old.path).unwrap(), valid_wav("default"));
        // A manually repaired file becomes available on refresh, without a new row.
        fs::write(&broken.path, valid_wav("default")).unwrap();
        let reopened = test_history(temp.path().to_owned()).unwrap();
        assert!(reopened.get(AudioKind::Speech, &broken.id).unwrap().file_exists);
    }
}





fn wav_header(pcm_bytes: u32) -> [u8; 44] {
    let mut header = [0; 44];
    header[0..4].copy_from_slice(b"RIFF");
    header[4..8].copy_from_slice(&(36 + pcm_bytes).to_le_bytes());
    header[8..12].copy_from_slice(b"WAVE");
    header[12..16].copy_from_slice(b"fmt ");
    header[16..20].copy_from_slice(&16_u32.to_le_bytes());
    header[20..22].copy_from_slice(&1_u16.to_le_bytes());
    header[22..24].copy_from_slice(&1_u16.to_le_bytes());
    header[24..28].copy_from_slice(&24_000_u32.to_le_bytes());
    header[28..32].copy_from_slice(&48_000_u32.to_le_bytes());
    header[32..34].copy_from_slice(&2_u16.to_le_bytes());
    header[34..36].copy_from_slice(&16_u16.to_le_bytes());
    header[36..40].copy_from_slice(b"data");
    header[40..44].copy_from_slice(&pcm_bytes.to_le_bytes());
    header
}

#[cfg(test)]
mod metadata_tests {
    use super::*;

    #[test]
    fn old_database_migration_is_idempotent_and_preserves_legacy_records() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let audio = directory.path().join("audio");
        fs::create_dir(&audio).expect("audio directory");
        fs::write(audio.join("known.wav"), valid_wav("known")).expect("known audio");
        fs::write(audio.join("legacy.wav"), valid_wav("legacy")).expect("legacy audio");
        let connection = Connection::open(directory.path().join("history.sqlite3")).expect("old database");
        connection.execute_batch(
            "CREATE TABLE speech_history (
                id TEXT PRIMARY KEY NOT NULL, title TEXT NOT NULL, created_at INTEGER NOT NULL,
                text TEXT, model TEXT, voice TEXT, style TEXT, file_name TEXT NOT NULL UNIQUE
            );
            INSERT INTO speech_history VALUES
                ('old-id', 'old title', 123, 'old text', 'old model', 'old voice', 'old style', 'known.wav');"
        ).expect("old schema and record");
        drop(connection);

        let mut expected = None;
        for _ in 0..3 {
            let store = test_history(directory.path().to_owned()).expect("migrate or reopen");
            let records = store.list(AudioKind::Speech).expect("speech records");
            assert_eq!(records.len(), 2);
            assert!(store.list(AudioKind::Edit).expect("edit records").is_empty());
            let old = records.iter().find(|record| record.id == "old-id").expect("old record");
            assert_eq!(old.kind, AudioKind::Speech);
            assert_eq!(old.title, "old title");
            assert_eq!(old.created_at, 123);
            assert_eq!(old.text.as_deref(), Some("old text"));
            assert_eq!(old.model.as_deref(), Some("old model"));
            assert_eq!(old.voice.as_deref(), Some("old voice"));
            assert_eq!(old.style.as_deref(), Some("old style"));
            assert_eq!(records.iter().find(|record| record.file_name == "legacy.wav").expect("legacy").kind, AudioKind::Speech);
            if let Some(previous) = expected {
                assert_eq!(records, previous);
            }
            expected = Some(records);
        }
    }

    #[test]
    fn kinds_isolate_listing_and_all_record_operations() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let store = test_history(directory.path().to_owned()).expect("history store");
        let speech = store.save(valid_wav("speech bytes"), "speech", "voice", "").expect("speech");
        let edit_path = directory.path().join("audio").join("edits").join("edit.wav");
        fs::write(&edit_path, valid_wav("edit bytes")).expect("edit audio");
        store.connect().expect("database").execute(
            "INSERT INTO speech_history (id, title, created_at, file_name, kind)
             VALUES ('edit-id', 'edit title', 456, 'edit.wav', 'edit')", []
        ).expect("edit record fixture");
        fs::write(directory.path().join("audio").join("edits").join("orphan.wav"), b"orphan").expect("orphan edit");
        let store = test_history(directory.path().to_owned()).expect("reopen");
        let edit = store.get(AudioKind::Edit, "edit-id").expect("edit record");
        assert_eq!(edit.kind, AudioKind::Edit);
        assert_eq!((edit.text.as_ref(), edit.model.as_ref(), edit.voice.as_ref(), edit.style.as_ref()), (None, None, None, None));
        assert_eq!(store.list(AudioKind::Speech).expect("speech list").as_slice(), std::slice::from_ref(&speech));
        assert_eq!(store.list(AudioKind::Edit).expect("edit list").as_slice(), std::slice::from_ref(&edit));
        let exports = tempfile::tempdir().expect("export directory");
        let destination = exports.path().join("copy.wav");
        for (wrong, id) in [(AudioKind::Speech, "edit-id"), (AudioKind::Edit, speech.id.as_str())] {
            assert_eq!(store.get(wrong, id).unwrap_err().code, ErrorCode::RecordNotFound);
            assert_eq!(store.rename(wrong, id, "wrong").unwrap_err().code, ErrorCode::RecordNotFound);
            assert_eq!(store.delete(wrong, id).unwrap_err().code, ErrorCode::RecordNotFound);
            assert_eq!(store.export(wrong, id, &destination).unwrap_err().code, ErrorCode::RecordNotFound);
            assert_eq!(store.audio_path(wrong, id).unwrap_err().code, ErrorCode::RecordNotFound);
        }
        assert!(!destination.exists());
        assert_eq!(store.rename(AudioKind::Edit, "edit-id", &"字".repeat(121)).unwrap_err().code, ErrorCode::InvalidInput);
        assert_eq!(store.rename(AudioKind::Edit, "edit-id", " 编辑 ").expect("rename edit").title, "编辑");
        assert_eq!(store.rename(AudioKind::Speech, &speech.id, "语音").expect("rename speech").title, "语音");
        store.export(AudioKind::Edit, "edit-id", &destination).expect("export edit");
        assert_eq!(fs::read(&destination).expect("exported edit"), valid_wav("edit bytes"));
        assert_eq!(store.export(AudioKind::Edit, "edit-id", &directory.path().join("audio").join("edits").join("copy.wav")).unwrap_err().code, ErrorCode::UnsafePath);
        store.delete(AudioKind::Edit, "edit-id").expect("delete edit");
        assert!(!edit_path.exists());
        assert_eq!(fs::read(&speech.path).expect("speech retained"), valid_wav("speech bytes"));
        assert_eq!(fs::read(&destination).expect("export retained"), valid_wav("edit bytes"));
        assert!(store.list(AudioKind::Edit).expect("empty edit list").is_empty());
        assert_eq!(store.list(AudioKind::Speech).expect("speech retained").len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn edit_directory_symlink_is_rejected_at_startup_and_after_replacement() {
        use std::os::unix::fs::symlink;
        let directory = tempfile::tempdir().expect("temporary directory");
        let external = tempfile::tempdir().expect("external directory");
        let audio = directory.path().join("audio");
        fs::create_dir(&audio).expect("audio directory");
        symlink(external.path(), audio.join("edits")).expect("directory link");
        assert_eq!(test_history(directory.path().to_owned()).err().expect("unsafe directory").code, ErrorCode::UnsafePath);
        fs::remove_file(audio.join("edits")).expect("remove link");
        let store = test_history(directory.path().to_owned()).expect("history store");
        store.connect().expect("database").execute(
            "INSERT INTO speech_history (id, title, created_at, file_name, kind)
             VALUES ('edit-id', 'edit', 1, 'edit.wav', 'edit')", []
        ).expect("edit record fixture");
        fs::write(external.path().join("edit.wav"), b"external").expect("external audio");
        let linked_file = directory.path().join("audio").join("edits").join("edit.wav");
        symlink(external.path().join("edit.wav"), &linked_file).expect("source link");
        assert!(!store.get(AudioKind::Edit, "edit-id").expect("nonplayable link").file_exists);
        assert_eq!(store.audio_path(AudioKind::Edit, "edit-id").unwrap_err().code, ErrorCode::UnsafePath);
        assert_eq!(store.delete(AudioKind::Edit, "edit-id").unwrap_err().code, ErrorCode::UnsafePath);
        assert_eq!(store.export(AudioKind::Edit, "edit-id", &external.path().join("copy.wav")).unwrap_err().code, ErrorCode::UnsafePath);
        fs::remove_file(linked_file).expect("remove source link");
        fs::remove_dir(&directory.path().join("audio").join("edits")).expect("remove edit directory");
        symlink(external.path(), &directory.path().join("audio").join("edits")).expect("replace edit directory");
        assert_eq!(store.get(AudioKind::Edit, "edit-id").unwrap_err().code, ErrorCode::UnsafePath);
        assert_eq!(store.delete(AudioKind::Edit, "edit-id").unwrap_err().code, ErrorCode::UnsafePath);
        assert_eq!(fs::read(external.path().join("edit.wav")).expect("external preserved"), b"external");
    }

    #[test]
    fn metadata_roundtrip_reports_missing_audio() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let store = test_history(directory.path().to_owned()).expect("history store");
        let text = " \n你好\t世界  12345678901234567890123456789012345\n ";
        let saved = store
            .save(valid_wav("RIFF-test-WAVE"), text, "mimo_default", "  轻声朗读 \n")
            .expect("save speech");
        assert_eq!(saved.title, "你好 世界 1234567890123456789012345…");
        assert_eq!(saved.title.chars().count(), 32);
        assert_eq!(saved.text.as_deref(), Some(text.trim()));
        assert_eq!(saved.style.as_deref(), Some("轻声朗读"));
        assert_eq!(saved.voice.as_deref(), Some("mimo_default"));
        assert_eq!(saved.model.as_deref(), Some("mimo-v2.5-tts"));
        assert!(saved.created_at > 0);
        assert!(PathBuf::from(&saved.path).is_absolute());
        #[cfg(windows)]
        assert!(!saved.path.starts_with(r"\\?\"), "ordinary paths must be copyable");
        assert_eq!(fs::read(&saved.path).expect("saved audio"), valid_wav("RIFF-test-WAVE"));
        drop(store);

        let reopened = test_history(directory.path().to_owned()).expect("reopen history");
        assert_eq!(reopened.list(AudioKind::Speech).expect("saved records"), vec![saved]);
        let mut records = reopened.list(AudioKind::Speech).expect("saved records");
        fs::remove_file(&records[0].path).expect("remove audio only");
        records[0].file_exists = false;
        assert_eq!(reopened.list(AudioKind::Speech).expect("missing audio record"), records);
    }

    #[test]
    fn legacy_import_is_idempotent_and_preserves_known_metadata() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let audio_dir = directory.path().join("audio");
        fs::create_dir(&audio_dir).expect("audio directory");
        let legacy_path = audio_dir.join("existing-audio.WaV");
        fs::write(&legacy_path, valid_wav("existing recording")).expect("legacy audio");
        fs::write(audio_dir.join("ignored.mp3"), b"not a wav").expect("ignored audio");
        fs::create_dir(audio_dir.join("directory.wav")).expect("ignored directory");

        let store = test_history(directory.path().to_owned()).expect("history store");
        let imported = store.list(AudioKind::Speech).expect("legacy records");
        assert_eq!(imported.len(), 1);
        let legacy = &imported[0];
        assert_eq!(legacy.title, "existing-audio");
        assert_eq!(legacy.file_name, "existing-audio.WaV");
        assert!(legacy.text.is_none());
        assert!(legacy.model.is_none());
        assert!(legacy.voice.is_none());
        assert!(legacy.style.is_none());
        assert!(legacy.file_exists);
        let metadata = fs::metadata(&legacy_path).expect("legacy metadata");
        let timestamp = metadata
            .created()
            .or_else(|_| metadata.modified())
            .expect("legacy timestamp");
        assert_eq!(legacy.created_at, epoch_millis(timestamp).expect("timestamp"));
        let saved = store
            .save(valid_wav("new audio"), "保留真实文字", "mimo_default", "轻声")
            .expect("save known metadata");
        let expected = store.list(AudioKind::Speech).expect("all records");
        assert_eq!(expected.len(), 2);
        assert!(expected.contains(&saved));
        drop(store);

        for _ in 0..2 {
            let reopened = test_history(directory.path().to_owned()).expect("reopen history");
            assert_eq!(reopened.list(AudioKind::Speech).expect("unchanged records"), expected);
        }
    }

    #[test]
    fn failed_insert_removes_only_the_new_audio_file() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let audio_dir = directory.path().join("audio");
        fs::create_dir(&audio_dir).expect("audio directory");
        let legacy_path = audio_dir.join("existing.wav");
        fs::write(&legacy_path, valid_wav("keep this recording")).expect("legacy audio");
        let store = test_history(directory.path().to_owned()).expect("history store");

        // Model a database schema lost after startup, without a failure-injection hook.
        let connection = Connection::open(directory.path().join("history.sqlite3"))
            .expect("open database fixture");
        connection
            .execute_batch("DROP TABLE speech_history")
            .expect("remove database table");
        drop(connection);

        let error = store.save(valid_wav("new audio"), "新配音", "mimo_default", "").unwrap_err();
        assert_eq!(error.code, ErrorCode::Database);
        assert!(std::error::Error::source(&error).expect("database cause").is::<rusqlite::Error>());
        assert!(!serde_json::to_string(&error).expect("IPC payload").contains("speech_history"));
        assert_eq!(
            fs::read(&legacy_path).expect("legacy audio remains"),
            valid_wav("keep this recording")
        );
        assert_eq!(fs::read_dir(&audio_dir).expect("audio entries").count(), 2);
    }
}

#[cfg(test)]
mod edit_tests {
    use super::*;

    fn write_edit(pending: &mut PendingEdit) {
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::new(pending.take_file(), spec).expect("edit writer");
        for (left, right) in [(1234_i16, -1234_i16), (5678, -5678)] {
            writer.write_sample(left).expect("left");
            writer.write_sample(right).expect("right");
        }
        writer.finalize().expect("finish fixture");
    }

    #[test]
    fn invalid_edit_frame_counts_keep_history_and_files_unchanged() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let store = test_history(temp.path().to_owned()).expect("history");
        for (frames, code) in [(0, ErrorCode::InvalidAudio), (u64::MAX, ErrorCode::AudioLimitExceeded)] {
            let pending = store.begin_edit().expect("begin edit");
            let final_path = PathBuf::from(&pending.record.path);
            let part = final_path.with_extension("part");
            assert_eq!(pending.finish(frames).unwrap_err().code, code);
            assert!(!part.exists());
            assert!(!final_path.exists());
        }
        assert!(store.list(AudioKind::Edit).expect("edit history").is_empty());
    }

    #[test]
    fn edit_publication_is_isolated_and_history_operations_preserve_speech() {
        let temp = tempfile::tempdir().expect("temp directory");
        let store = test_history(temp.path().join("data")).expect("history");
        let speech = store.save(valid_wav("speech remains"), "原配音", "voice", "").expect("speech");
        let mut pending = store.begin_edit().expect("begin edit");
        let part = PathBuf::from(&pending.record.path).with_extension("part");
        let final_path = PathBuf::from(&pending.record.path);
        write_edit(&mut pending);
        assert!(part.exists());
        assert!(!final_path.exists());
        let edit = pending.finish(2).expect("publish edit");
        assert!(!part.exists());
        assert!(final_path.exists());
        assert_eq!(edit.kind, AudioKind::Edit);
        assert_eq!((edit.text.as_ref(), edit.model.as_ref(), edit.voice.as_ref(), edit.style.as_ref()), (None, None, None, None));
        let local_time: String = store.connect().expect("database").query_row(
            "SELECT strftime('%Y-%m-%d %H:%M:%S', ?1 / 1000.0, 'unixepoch', 'localtime')",
            [edit.created_at], |row| row.get(0),
        ).expect("local time");
        assert_eq!(edit.title, format!("音频编辑 · {local_time}"));
        let mut wav = hound::WavReader::open(&final_path).expect("published WAV");
        assert_eq!(wav.spec().sample_rate, 48_000);
        assert_eq!(wav.spec().channels, 2);
        assert_eq!(wav.duration(), 2);
        assert_eq!(wav.samples::<i16>().collect::<Result<Vec<_>, _>>().expect("samples"), [1234, -1234, 5678, -5678]);
        drop(wav);
        assert_eq!(store.list(AudioKind::Speech).expect("speech"), vec![speech]);
        assert_eq!(store.list(AudioKind::Edit).expect("edit"), vec![edit]);
        let edit = store.list(AudioKind::Edit).expect("edit").remove(0);
        assert_eq!(store.get(AudioKind::Speech, &edit.id).unwrap_err().code, ErrorCode::RecordNotFound);
        assert_eq!(store.rename(AudioKind::Speech, &edit.id, "wrong").unwrap_err().code, ErrorCode::RecordNotFound);
        let renamed = store.rename(AudioKind::Edit, &edit.id, "剪辑").expect("rename");
        assert_eq!(renamed.title, "剪辑");
        let export = temp.path().join("export.wav");
        store.export(AudioKind::Edit, &edit.id, &export).expect("export");
        let exported = fs::read(&export).expect("export bytes");
        store.delete(AudioKind::Edit, &edit.id).expect("delete edit");
        assert!(!final_path.exists());
        assert_eq!(fs::read(&export).expect("export remains"), exported);
        assert_eq!(fs::read(store.list(AudioKind::Speech).expect("speech")[0].path.clone()).expect("speech remains"), valid_wav("speech remains"));
        assert!(store.list(AudioKind::Edit).expect("edit").is_empty());
    }

    #[test]
    fn edit_collision_never_overwrites_or_removes_existing_file() {
        let temp = tempfile::tempdir().expect("temp directory");
        let store = test_history(temp.path().to_owned()).expect("history");
        let mut pending = store.begin_edit().expect("begin edit");
        let part = PathBuf::from(&pending.record.path).with_extension("part");
        let final_path = PathBuf::from(&pending.record.path);
        write_edit(&mut pending);
        fs::write(&final_path, b"existing file").expect("collision");
        assert_eq!(pending.finish(2).unwrap_err().code, ErrorCode::FileWrite);
        assert!(!part.exists());
        assert_eq!(fs::read(&final_path).expect("existing file remains"), b"existing file");
        assert!(store.list(AudioKind::Edit).expect("edit history").is_empty());
    }

    #[test]
    fn failed_edit_insert_cleans_published_file_and_part() {
        let temp = tempfile::tempdir().expect("temp directory");
        let store = test_history(temp.path().to_owned()).expect("history");
        let speech = store.save(valid_wav("speech remains"), "原配音", "voice", "").expect("speech");
        let mut pending = store.begin_edit().expect("begin edit");
        let part = PathBuf::from(&pending.record.path).with_extension("part");
        let final_path = PathBuf::from(&pending.record.path);
        write_edit(&mut pending);
        store.connect().expect("database").execute_batch(
            "CREATE TRIGGER reject_edit BEFORE INSERT ON speech_history
             WHEN NEW.kind = 'edit' BEGIN SELECT RAISE(ABORT, 'fixture'); END;",
        ).expect("reject edit insert");
        assert_eq!(pending.finish(2).unwrap_err().code, ErrorCode::Database);
        assert!(!part.exists());
        assert!(!final_path.exists());
        assert!(store.list(AudioKind::Edit).expect("edit history").is_empty());
        assert_eq!(store.list(AudioKind::Speech).expect("speech history"), vec![speech]);
    }

    #[test]
    fn failed_edit_write_removes_part_without_inserting_history() {
        use crate::service::audio_edit::renderer::{render_audio_into, RenderClip};
        let temp = tempfile::tempdir().expect("temp directory");
        let store = test_history(temp.path().join("data")).expect("history");
        let cache = temp.path().join("source.pcm");
        fs::write(&cache, [0_u8; 8]).expect("one stereo frame");
        let mut pending = store.begin_edit().expect("begin edit");
        let part = PathBuf::from(&pending.record.path).with_extension("part");
        let final_path = PathBuf::from(&pending.record.path);
        drop(pending.take_file());
        let read_only = File::open(&part).expect("read-only output");
        let clip = RenderClip { path: cache.clone(), source_frames: 1, start_frame: 0,
            end_frame: 1, offset_frame: 0, gain: 1.0, fade_in_frames: 0, fade_out_frames: 0 };
        assert!(render_audio_into(&[clip], read_only).is_err());
        drop(pending);
        assert!(!part.exists() && !final_path.exists());
        assert!(store.list(AudioKind::Edit).expect("history").is_empty());
        assert_eq!(fs::read(cache).expect("source remains"), [0_u8; 8]);
    }

    #[test]
    fn malformed_or_incomplete_edit_wav_cannot_be_published() {
        let temp = tempfile::tempdir().expect("temp directory");
        let store = test_history(temp.path().to_owned()).expect("history");
        let mut wrong_header = store.begin_edit().expect("begin edit");
        let part = PathBuf::from(&wrong_header.record.path).with_extension("part");
        let final_path = PathBuf::from(&wrong_header.record.path);
        write_edit(&mut wrong_header);
        let mut file = OpenOptions::new().write(true).open(&part).expect("open part");
        file.seek(SeekFrom::Start(24)).expect("sample rate");
        file.write_all(&24_000_u32.to_le_bytes()).expect("corrupt header");
        drop(file);
        assert_eq!(wrong_header.finish(2).unwrap_err().code, ErrorCode::InvalidAudio);
        assert!(!part.exists() && !final_path.exists());

        let mut truncated = store.begin_edit().expect("begin edit");
        let part = PathBuf::from(&truncated.record.path).with_extension("part");
        let final_path = PathBuf::from(&truncated.record.path);
        write_edit(&mut truncated);
        OpenOptions::new().write(true).open(&part).expect("open part").set_len(46).expect("truncate");
        assert_eq!(truncated.finish(2).unwrap_err().code, ErrorCode::InvalidAudio);
        assert!(!part.exists() && !final_path.exists());
        assert!(store.list(AudioKind::Edit).expect("edit history").is_empty());
    }
}

#[cfg(test)]
mod stream_tests {
    use super::*;

    #[test]
    fn stream_writes_real_pcm_and_commits_standard_wav_with_metadata() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let store = test_history(directory.path().to_owned()).expect("history store");
        let mut pending = store
            .begin_stream(" \n真实采样测试 \t", "mimo_default", " 轻声 \n")
            .expect("begin stream");
        let part_path = PathBuf::from(&pending.record.path).with_extension("part");
        let final_path = PathBuf::from(&pending.record.path);
        assert_eq!(part_path.extension().and_then(|value| value.to_str()), Some("part"));
        assert!(!final_path.exists());
        assert_eq!(fs::metadata(&part_path).expect("provisional WAV").len(), 44);

        let pcm = [0x00, 0x80, 0xc7, 0xcf, 0x00, 0x00, 0x01, 0x00, 0xff, 0x7f];
        pending.append(&pcm[..4]).expect("first PCM packet");
        assert_eq!(
            &fs::read(&part_path).expect("incremental PCM")[44..],
            &pcm[..4]
        );
        pending.append(&pcm[4..]).expect("second PCM packet");
        let reopened = test_history(directory.path().to_owned()).expect("reopen during stream");
        assert!(reopened.list(AudioKind::Speech).expect("uncommitted history").is_empty());
        assert_eq!(fs::read_dir(&store.storage.directory_for_kind(AudioKind::Speech).expect("audio directory")).expect("pending entries").count(), 2);

        let record = pending.finish().expect("commit stream");
        assert!(!part_path.exists());
        assert_eq!(record.text.as_deref(), Some("真实采样测试"));
        assert_eq!(record.title, "真实采样测试");
        assert_eq!(record.style.as_deref(), Some("轻声"));
        assert_eq!(record.voice.as_deref(), Some("mimo_default"));
        assert_eq!(record.model.as_deref(), Some("mimo-v2.5-tts"));
        assert!(record.file_exists);
        assert!(record.created_at > 0);
        let audio = fs::read(&record.path).expect("committed WAV");
        assert_eq!(audio.len(), 54);
        assert_eq!(&audio[0..4], b"RIFF");
        assert_eq!(&audio[4..8], &46_u32.to_le_bytes());
        assert_eq!(&audio[8..16], b"WAVEfmt ");
        assert_eq!(&audio[16..20], &16_u32.to_le_bytes());
        assert_eq!(&audio[20..22], &1_u16.to_le_bytes());
        assert_eq!(&audio[22..24], &1_u16.to_le_bytes());
        assert_eq!(&audio[24..28], &24_000_u32.to_le_bytes());
        assert_eq!(&audio[28..32], &48_000_u32.to_le_bytes());
        assert_eq!(&audio[32..34], &2_u16.to_le_bytes());
        assert_eq!(&audio[34..36], &16_u16.to_le_bytes());
        assert_eq!(&audio[36..40], b"data");
        assert_eq!(&audio[40..44], &10_u32.to_le_bytes());
        assert_eq!(&audio[44..], &pcm);
        let samples: Vec<i16> = audio[44..]
            .chunks_exact(2)
            .map(|sample| i16::from_le_bytes([sample[0], sample[1]]))
            .collect();
        assert_eq!(samples, [i16::MIN, -12345, 0, 1, i16::MAX]);
        assert_eq!(store.list(AudioKind::Speech).expect("committed history"), vec![record]);
    }

    #[test]
    fn dropping_uncommitted_stream_removes_only_its_own_open_file() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let store = test_history(directory.path().to_owned()).expect("history store");
        let previous = store
            .save(valid_wav("keep previous recording"), "旧配音", "mimo_default", "")
            .expect("previous recording");
        let unrelated_part = store.storage.directory_for_kind(AudioKind::Speech).expect("audio directory").join("unrelated.part");
        fs::write(&unrelated_part, b"keep unrelated part").expect("unrelated partial file");
        let mut pending = store
            .begin_stream("取消配音", "mimo_default", "")
            .expect("begin stream");
        pending.append(&[0x34, 0x12]).expect("PCM packet");
        let part_path = PathBuf::from(&pending.record.path).with_extension("part");
        let final_path = PathBuf::from(&pending.record.path);

        drop(pending);

        assert!(!part_path.exists());
        assert!(!final_path.exists());
        assert_eq!(
            fs::read(&previous.path).expect("previous audio remains"),
            valid_wav("keep previous recording")
        );
        assert_eq!(
            fs::read(&unrelated_part).expect("unrelated partial remains"),
            b"keep unrelated part"
        );
        assert_eq!(store.list(AudioKind::Speech).expect("unchanged history"), vec![previous]);
        assert_eq!(fs::read_dir(&store.storage.directory_for_kind(AudioKind::Speech).expect("audio directory")).expect("audio entries").count(), 3);
    }

    #[test]
    fn empty_and_incomplete_pcm_cannot_be_committed() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let store = test_history(directory.path().to_owned()).expect("history store");
        let empty = store
            .begin_stream("空音频", "mimo_default", "")
            .expect("empty stream");
        let empty_path = PathBuf::from(&empty.record.path).with_extension("part");
        assert_eq!(empty.finish().unwrap_err().code, ErrorCode::InvalidAudio);
        assert!(!empty_path.exists());

        let mut incomplete = store
            .begin_stream("不完整音频", "mimo_default", "")
            .expect("incomplete stream");
        incomplete.append(&[0, 0]).expect("complete sample");
        let incomplete_path = PathBuf::from(&incomplete.record.path).with_extension("part");
        assert_eq!(incomplete.append(&[1, 2, 3]).unwrap_err().code, ErrorCode::InvalidAudio);
        assert_eq!(fs::metadata(&incomplete_path).expect("unchanged PCM").len(), 46);
        assert_eq!(incomplete.finish().unwrap_err().code, ErrorCode::FileWrite);
        assert!(!incomplete_path.exists());
        assert!(store.list(AudioKind::Speech).expect("empty history").is_empty());
        assert_eq!(fs::read_dir(&store.storage.directory_for_kind(AudioKind::Speech).expect("audio directory")).expect("audio entries").count(), 1);
    }

    #[test]
    fn failed_stream_insert_removes_published_wav_and_preserves_previous_audio() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let store = test_history(directory.path().to_owned()).expect("history store");
        let previous = store
            .save(valid_wav("keep previous recording"), "旧配音", "mimo_default", "")
            .expect("previous recording");
        let mut pending = store
            .begin_stream("不能入库", "mimo_default", "")
            .expect("begin stream");
        pending.append(&[0x34, 0x12]).expect("PCM packet");
        let part_path = PathBuf::from(&pending.record.path).with_extension("part");
        let final_path = PathBuf::from(&pending.record.path);
        let connection = store.connect().expect("database fixture");
        connection
            .execute_batch(
                "CREATE TRIGGER reject_new_speech BEFORE INSERT ON speech_history
                 BEGIN SELECT RAISE(ABORT, 'reject stream fixture'); END;",
            )
            .expect("reject inserts without changing previous records");
        drop(connection);

        assert_eq!(pending.finish().unwrap_err().code, ErrorCode::Database);

        assert!(!part_path.exists());
        assert!(!final_path.exists());
        assert_eq!(
            fs::read(&previous.path).expect("previous audio remains"),
            valid_wav("keep previous recording")
        );
        assert_eq!(store.list(AudioKind::Speech).expect("previous history remains"), vec![previous]);
        assert_eq!(fs::read_dir(&store.storage.directory_for_kind(AudioKind::Speech).expect("audio directory")).expect("audio entries").count(), 2);
    }

    #[test]
    fn colliding_final_file_is_never_overwritten_or_removed() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let store = test_history(directory.path().to_owned()).expect("history store");
        let mut pending = store
            .begin_stream("文件冲突", "mimo_default", "")
            .expect("begin stream");
        pending.append(&[0, 0]).expect("PCM packet");
        let part_path = PathBuf::from(&pending.record.path).with_extension("part");
        let final_path = PathBuf::from(&pending.record.path);
        fs::write(&final_path, b"unrelated existing audio").expect("colliding file");

        assert_eq!(pending.finish().unwrap_err().code, ErrorCode::FileWrite);

        assert!(!part_path.exists());
        assert_eq!(
            fs::read(&final_path).expect("colliding file remains"),
            b"unrelated existing audio"
        );
        assert!(store.list(AudioKind::Speech).expect("uncommitted history").is_empty());
    }

}

#[cfg(test)]
mod management_tests {
    use super::*;

    fn fixture() -> (tempfile::TempDir, HistoryService, AudioRecord, Vec<u8>) {
        let directory = tempfile::tempdir().expect("temporary history directory");
        let store = test_history(directory.path().to_owned()).expect("history store");
        let pcm = [0x00, 0x80, 0x34, 0x12, 0x00, 0x00, 0xff, 0x7f];
        let mut audio = wav_header(pcm.len() as u32).to_vec();
        audio.extend_from_slice(&pcm);
        let record = store
            .save(&audio, "原始配音文字", "fixture-voice", "原始风格")
            .expect("save fixture WAV");
        (directory, store, record, audio)
    }

    #[test]
    fn rename_changes_only_trimmed_title_and_validates_unicode_scalar_limit() {
        let (_directory, store, mut record, audio) = fixture();
        let renamed = store.rename(AudioKind::Speech, &record.id, " \n新的标题 🎵\t ").expect("rename");
        record.title = "新的标题 🎵".to_owned();
        assert_eq!(renamed, record);
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("fresh metadata"), record);
        assert_eq!(store.list(AudioKind::Speech).expect("sidebar metadata"), vec![record]);

        let record = store.list(AudioKind::Speech).expect("history").remove(0);
        for title in ["", " \n\t", &"字".repeat(121)] {
            assert_eq!(store.rename(AudioKind::Speech, &record.id, title).unwrap_err().code, ErrorCode::InvalidInput);
            assert_eq!(store.get(AudioKind::Speech, &record.id).expect("unchanged metadata"), record);
        }
        let title = "🎵".repeat(120);
        let renamed = store.rename(AudioKind::Speech, &record.id, &title).expect("120 Unicode scalars");
        assert_eq!(renamed.title, title);
        assert_eq!(renamed.text, record.text);
        assert_eq!(renamed.path, record.path);
        assert_eq!(renamed.file_name, record.file_name);
        assert_eq!(fs::read(&renamed.path).expect("unchanged WAV"), audio);
    }

    #[test]
    fn get_refreshes_removed_and_restored_audio_and_missing_record_can_be_renamed() {
        let (_directory, store, mut record, audio) = fixture();
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("present record"), record);
        fs::remove_file(&record.path).expect("remove fixture WAV");
        record.file_exists = false;
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("missing record"), record);
        record.title = "仍可重命名".to_owned();
        assert_eq!(
            store.rename(AudioKind::Speech, &record.id, "仍可重命名").expect("rename missing audio"),
            record
        );
        fs::write(&record.path, &audio).expect("restore fixture WAV");
        record.file_exists = true;
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("restored record"), record);
        assert_eq!(store.list(AudioKind::Speech).expect("refreshed history"), vec![record]);
    }

    #[test]
    fn unknown_ids_fail_without_creating_export_or_mutating_history() {
        let (_directory, store, record, audio) = fixture();
        let exports = tempfile::tempdir().expect("export directory");
        let destination = exports.path().join("unknown.wav");
        assert_eq!(store.get(AudioKind::Speech, "unknown").unwrap_err().code, ErrorCode::RecordNotFound);
        assert_eq!(store.rename(AudioKind::Speech, "unknown", "title").unwrap_err().code, ErrorCode::RecordNotFound);
        assert_eq!(store.delete(AudioKind::Speech, "unknown").unwrap_err().code, ErrorCode::RecordNotFound);
        assert_eq!(store.export(AudioKind::Speech, "unknown", &destination).unwrap_err().code, ErrorCode::RecordNotFound);
        assert!(!destination.exists());
        assert_eq!(fs::read(&record.path).expect("original audio"), audio);
        assert_eq!(store.list(AudioKind::Speech).expect("unchanged history"), vec![record]);
    }

    #[test]
    fn export_copies_exact_bytes_replaces_confirmed_destination_and_preserves_source() {
        let (_directory, store, record, audio) = fixture();
        let exports = tempfile::tempdir().expect("export directory");
        let destination = exports.path().join("chosen.WaV");
        store.export(AudioKind::Speech, &record.id, &destination).expect("first export");
        assert_eq!(fs::read(&destination).expect("exported WAV"), audio);
        fs::write(&destination, b"previous user-approved destination").expect("old destination");
        store.export(AudioKind::Speech, &record.id, &destination).expect("confirmed overwrite");
        assert_eq!(fs::read(&destination).expect("replaced WAV"), audio);
        assert_eq!(fs::read(&record.path).expect("source remains"), audio);
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("unchanged record"), record);
        assert_eq!(store.list(AudioKind::Speech).expect("unchanged history"), vec![record]);
        assert_eq!(fs::read_dir(exports.path()).expect("export entries").count(), 1);
    }

    #[test]
    fn export_rejects_invalid_and_managed_targets_without_changing_any_audio() {
        let (_directory, store, record, audio) = fixture();
        let exports = tempfile::tempdir().expect("export directory");
        let other = store.save(valid_wav("other managed audio"), "另一条", "voice", "").expect("other record");
        let nested = store.storage.directory_for_kind(AudioKind::Speech).expect("audio directory").join("nested");
        fs::create_dir(&nested).expect("managed subdirectory");
        let invalid = [
            (PathBuf::from("relative.wav"), ErrorCode::UnsafePath),
            (exports.path().join("not-wave.mp3"), ErrorCode::UnsafePath),
            (exports.path().join("absent").join("export.wav"), ErrorCode::FileAccess),
            (PathBuf::from(&record.path), ErrorCode::UnsafePath),
            (PathBuf::from(&other.path), ErrorCode::UnsafePath),
            (nested.join("export.wav"), ErrorCode::UnsafePath),
        ];
        for (destination, code) in invalid {
            assert_eq!(store.export(AudioKind::Speech, &record.id, &destination).unwrap_err().code, code, "{destination:?}");
        }
        assert!(!nested.join("export.wav").exists());
        assert!(fs::read_dir(exports.path()).expect("export directory").next().is_none());
        assert_eq!(fs::read(&record.path).expect("source remains"), audio);
        assert_eq!(fs::read(&other.path).expect("other managed audio remains"), valid_wav("other managed audio"));
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("source record"), record);
        assert_eq!(store.get(AudioKind::Speech, &other.id).expect("other record"), other);
    }

    #[test]
    fn failed_export_preserves_existing_destination_and_cleans_its_temporary_file() {
        let (_directory, store, record, audio) = fixture();
        let exports = tempfile::tempdir().expect("export directory");
        let destination = exports.path().join("existing.wav");
        fs::write(&destination, b"keep exported copy").expect("existing destination");
        fs::remove_file(&record.path).expect("remove source fixture");
        assert_eq!(store.export(AudioKind::Speech, &record.id, &destination).unwrap_err().code, ErrorCode::AudioNotFound);
        assert_eq!(fs::read(&destination).expect("preserved destination"), b"keep exported copy");

        fs::write(&record.path, &audio).expect("restore source");
        // Publishing a regular temporary file onto a directory must fail on
        // every supported platform, after the streamed copy has completed.
        let directory_target = exports.path().join("directory.wav");
        fs::create_dir(&directory_target).expect("directory collision");
        let child = directory_target.join("keep.txt");
        fs::write(&child, b"keep child").expect("directory contents");
        assert_eq!(store.export(AudioKind::Speech, &record.id, &directory_target).unwrap_err().code, ErrorCode::ExportFailed);
        assert_eq!(fs::read(&child).expect("directory content preserved"), b"keep child");
        assert_eq!(fs::read(&destination).expect("previous destination remains"), b"keep exported copy");
        assert_eq!(fs::read(&record.path).expect("source remains"), audio);
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("record unchanged"), record);
        assert_eq!(fs::read_dir(exports.path()).expect("no abandoned temporary").count(), 2);
    }

    #[test]
    fn delete_removes_only_selected_record_and_file_not_exports_or_live_pcm() {
        let (_directory, store, record, audio) = fixture();
        let exports = tempfile::tempdir().expect("export directory");
        let destination = exports.path().join("exported.wav");
        store.export(AudioKind::Speech, &record.id, &destination).expect("export fixture");
        let other = store.save(valid_wav("keep other audio"), "另一条", "voice", "").expect("other record");
        let mut pending = store.begin_stream("流式配音", "voice", "").expect("live stream");
        pending.append(&[0x34, 0x12]).expect("pending PCM");
        let part = PathBuf::from(&pending.record.path).with_extension("part");
        let partial_bytes = fs::read(&part).expect("pending bytes");
        let unrelated_part = store.storage.directory_for_kind(AudioKind::Speech).expect("audio directory").join("unrelated.part");
        fs::write(&unrelated_part, b"unrelated partial").expect("unrelated partial");

        store.delete(AudioKind::Speech, &record.id).expect("delete managed audio");

        assert!(!Path::new(&record.path).exists());
        assert_eq!(store.get(AudioKind::Speech, &record.id).unwrap_err().code, ErrorCode::RecordNotFound);
        assert_eq!(store.list(AudioKind::Speech).expect("remaining history"), vec![other]);
        assert_eq!(fs::read(&destination).expect("export remains"), audio);
        assert_eq!(fs::read(&part).expect("live partial remains"), partial_bytes);
        assert_eq!(fs::read(&unrelated_part).expect("unrelated partial remains"), b"unrelated partial");
        pending.append(&[0, 0]).expect("live stream still writable");
        let completed = pending.finish().expect("live stream still commits");
        assert!(store.get(AudioKind::Speech, &completed.id).expect("completed stream").file_exists);
    }

    #[test]
    fn missing_audio_record_can_be_permanently_deleted() {
        let (_directory, store, record, _) = fixture();
        fs::remove_file(&record.path).expect("remove fixture WAV");
        assert!(!store.get(AudioKind::Speech, &record.id).expect("missing record").file_exists);
        store.delete(AudioKind::Speech, &record.id).expect("delete missing-file record");
        assert_eq!(store.get(AudioKind::Speech, &record.id).unwrap_err().code, ErrorCode::RecordNotFound);
        assert!(store.list(AudioKind::Speech).expect("empty history").is_empty());
        assert_eq!(store.delete(AudioKind::Speech, &record.id).unwrap_err().code, ErrorCode::RecordNotFound);
    }

    #[test]
    fn failed_sql_delete_leaves_original_audio_and_record_intact() {
        let (_directory, store, record, audio) = fixture();
        let connection = store.connect().expect("database fixture");
        connection
            .execute_batch(
                "CREATE TRIGGER reject_delete AFTER DELETE ON speech_history
                 BEGIN SELECT RAISE(ABORT, 'reject delete fixture'); END;",
            )
            .expect("reject deletion");
        assert_eq!(store.delete(AudioKind::Speech, &record.id).unwrap_err().code, ErrorCode::Database);
        assert_eq!(fs::read(&record.path).expect("SQL failure keeps audio"), audio);
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("SQL failure keeps record"), record);

        connection
            .execute_batch(
                "DROP TRIGGER reject_delete;
                 CREATE TRIGGER ignore_delete BEFORE DELETE ON speech_history
                 BEGIN SELECT RAISE(IGNORE); END;",
            )
            .expect("ignore deletion without deleting the row");
        assert_eq!(store.delete(AudioKind::Speech, &record.id).unwrap_err().code, ErrorCode::Database);
        assert_eq!(fs::read(&record.path).expect("ignored SQL keeps audio"), audio);
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("ignored SQL keeps record"), record);
    }

    #[test]
    fn corrupted_database_paths_cannot_escape_audio_owner_or_touch_live_parts() {
        let (directory, store, record, audio) = fixture();
        let external = directory.path().join("outside.wav");
        fs::write(&external, b"external audio").expect("external fixture");
        let live_part = store.storage.directory_for_kind(AudioKind::Speech).expect("audio directory").join("live.part");
        fs::write(&live_part, b"live PCM").expect("live PCM fixture");
        let exports = tempfile::tempdir().expect("export directory");
        let destination = exports.path().join("chosen.wav");
        fs::write(&destination, b"previous export").expect("previous export");
        let connection = store.connect().expect("database fixture");
        let invalid_names = [
            "../outside.wav".to_owned(),
            external.to_string_lossy().into_owned(),
            "nested/outside.wav".to_owned(),
            "nested\\outside.wav".to_owned(),
            "speech:alternate.wav".to_owned(),
            "live.part".to_owned(),
        ];
        for file_name in invalid_names {
            connection
                .execute(
                    "UPDATE speech_history SET file_name = ?1 WHERE id = ?2",
                    params![file_name, record.id],
                )
                .expect("corrupted path fixture");
            assert_eq!(store.get(AudioKind::Speech, &record.id).unwrap_err().code, ErrorCode::UnsafePath, "{file_name}");
            assert_eq!(store.rename(AudioKind::Speech, &record.id, "must not change").unwrap_err().code, ErrorCode::UnsafePath, "{file_name}");
            assert_eq!(store.delete(AudioKind::Speech, &record.id).unwrap_err().code, ErrorCode::UnsafePath, "{file_name}");
            assert_eq!(store.export(AudioKind::Speech, &record.id, &destination).unwrap_err().code, ErrorCode::UnsafePath, "{file_name}");
        }
        connection
            .execute(
                "UPDATE speech_history SET file_name = ?1 WHERE id = ?2",
                params![record.file_name, record.id],
            )
            .expect("restore fixture path");
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("record preserved"), record);
        assert_eq!(fs::read(&record.path).expect("managed source preserved"), audio);
        assert_eq!(fs::read(&external).expect("external source preserved"), b"external audio");
        assert_eq!(fs::read(&live_part).expect("live PCM preserved"), b"live PCM");
        assert_eq!(fs::read(&destination).expect("previous export preserved"), b"previous export");
    }

    #[test]
    fn replacing_audio_with_a_directory_is_not_treated_as_missing_for_delete() {
        let (_directory, store, record, audio) = fixture();
        fs::remove_file(&record.path).expect("remove fixture WAV");
        fs::create_dir(&record.path).expect("unsafe source directory");
        assert!(!store.get(AudioKind::Speech, &record.id).expect("nonplayable directory status").file_exists);
        assert!(!store.list(AudioKind::Speech).expect("history still readable")[0].file_exists);
        let child = Path::new(&record.path).join("keep.txt");
        fs::write(&child, b"unrelated child").expect("directory fixture");
        let exports = tempfile::tempdir().expect("export directory");
        assert_eq!(store.delete(AudioKind::Speech, &record.id).unwrap_err().code, ErrorCode::UnsafePath);
        assert_eq!(store.export(AudioKind::Speech, &record.id, &exports.path().join("export.wav")).unwrap_err().code, ErrorCode::UnsafePath);
        assert_eq!(fs::read(&child).expect("child preserved"), b"unrelated child");
        fs::remove_file(child).expect("remove fixture child");
        fs::remove_dir(&record.path).expect("remove fixture directory");
        fs::write(&record.path, &audio).expect("restore fixture WAV");
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("row preserved"), record);
    }

    #[cfg(windows)]
    #[test]
    fn unlink_failure_rolls_back_deleted_row_and_preserves_audio() {
        use std::os::windows::fs::OpenOptionsExt;

        let (_directory, store, record, audio) = fixture();
        // Allow reads but deny FILE_SHARE_DELETE, deterministically blocking
        // unlink without blocking SQLite or the metadata safety checks.
        let locked = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&record.path)
            .expect("lock fixture against deletion");
        let deletion = store.delete(AudioKind::Speech, &record.id);
        drop(locked);
        assert_eq!(deletion.unwrap_err().code, ErrorCode::FileCleanup);
        assert_eq!(fs::read(&record.path).expect("unlink failure keeps audio"), audio);
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("unlink failure rolls back row"), record);
        store.delete(AudioKind::Speech, &record.id).expect("retry after releasing file lock");
        assert_eq!(store.get(AudioKind::Speech, &record.id).unwrap_err().code, ErrorCode::RecordNotFound);
    }

    #[cfg(windows)]
    #[test]
    fn failed_atomic_overwrite_keeps_old_destination_and_cleans_temporary() {
        use std::os::windows::fs::OpenOptionsExt;

        let (_directory, store, record, audio) = fixture();
        let exports = tempfile::tempdir().expect("export directory");
        let destination = exports.path().join("existing.wav");
        fs::write(&destination, b"old destination").expect("destination fixture");
        let locked = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&destination)
            .expect("lock destination against replacement");
        let exported = store.export(AudioKind::Speech, &record.id, &destination);
        drop(locked);
        assert_eq!(exported.unwrap_err().code, ErrorCode::ExportFailed);
        assert_eq!(fs::read(&destination).expect("old destination preserved"), b"old destination");
        assert_eq!(fs::read(&record.path).expect("source preserved"), audio);
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("record preserved"), record);
        assert_eq!(fs::read_dir(exports.path()).expect("no temporary left").count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_source_and_owned_directory_alias_are_refused_without_external_mutation() {
        use std::os::unix::fs::symlink;

        let (_directory, store, record, audio) = fixture();
        let exports = tempfile::tempdir().expect("export directory");
        let external = exports.path().join("external.wav");
        fs::write(&external, b"external audio").expect("external fixture");
        fs::remove_file(&record.path).expect("remove fixture source");
        symlink(&external, &record.path).expect("symlink source");
        assert!(!store.get(AudioKind::Speech, &record.id).expect("nonplayable symlink status").file_exists);
        assert!(!store.list(AudioKind::Speech).expect("history still readable")[0].file_exists);
        let destination = exports.path().join("chosen.wav");
        assert_eq!(store.export(AudioKind::Speech, &record.id, &destination).unwrap_err().code, ErrorCode::UnsafePath);
        assert_eq!(store.delete(AudioKind::Speech, &record.id).unwrap_err().code, ErrorCode::UnsafePath);
        assert!(fs::symlink_metadata(&record.path).expect("source link preserved").file_type().is_symlink());
        assert_eq!(fs::read(&external).expect("external source preserved"), b"external audio");
        assert!(!destination.exists());

        fs::remove_file(&record.path).expect("remove fixture link");
        fs::write(&record.path, &audio).expect("restore managed audio");
        let alias = exports.path().join("managed-alias");
        symlink(&store.storage.directory_for_kind(AudioKind::Speech).expect("audio directory"), &alias).expect("directory alias");
        assert_eq!(store.export(AudioKind::Speech, &record.id, &alias.join("new.wav")).unwrap_err().code, ErrorCode::UnsafePath);
        assert!(!store.storage.directory_for_kind(AudioKind::Speech).expect("audio directory").join("new.wav").exists());
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("record unchanged"), record);
    }

    #[cfg(unix)]
    #[test]
    fn export_atomically_replaces_destination_symlink_without_following_it() {
        use std::os::unix::fs::symlink;

        let (_directory, store, record, audio) = fixture();
        let exports = tempfile::tempdir().expect("export directory");
        let destination = exports.path().join("symlink.wav");
        symlink(&record.path, &destination).expect("destination pointing at managed source");
        store.export(AudioKind::Speech, &record.id, &destination).expect("replace confirmed destination link");
        assert!(!fs::symlink_metadata(&destination).expect("published WAV").file_type().is_symlink());
        assert_eq!(fs::read(&destination).expect("export bytes"), audio);
        assert_eq!(fs::read(&record.path).expect("source never truncated"), audio);
        assert_eq!(store.get(AudioKind::Speech, &record.id).expect("record unchanged"), record);
    }
}
