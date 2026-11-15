use std::fs;
use std::path::{Path, PathBuf};

use crate::model::audio_edit::{AudioSource, EditClip};

pub(super) fn wav(path: &Path) {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec).expect("fixture WAV");
    for _ in 0..480 {
        writer.write_sample(8192_i16).expect("left sample");
        writer.write_sample(-8192_i16).expect("right sample");
    }
    writer.finalize().expect("complete fixture");
}

pub(super) fn clip(source: &AudioSource, id: &str) -> EditClip {
    EditClip {
        id: id.to_owned(),
        source_id: source.id.clone(),
        start_frame: 20,
        end_frame: 120,
        offset_frame: 10,
        gain: 1.0,
        fade_in_frames: 0,
        fade_out_frames: 0,
    }
}

pub(super) fn session_directory(data_dir: &Path) -> PathBuf {
    let mut entries = fs::read_dir(data_dir.join("audio/.editing")).expect("editing directory");
    let path = entries.next().expect("session directory").expect("directory entry").path();
    assert!(entries.next().is_none(), "one active session");
    path
}
