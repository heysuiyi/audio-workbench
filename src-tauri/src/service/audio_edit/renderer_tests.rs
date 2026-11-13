use super::*;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use tempfile::TempDir;

fn cache(dir: &TempDir, name: &str, frames: &[(f32, f32)]) -> PathBuf {
    let path = dir.path().join(name);
    let mut file = File::create(&path).unwrap();
    for &(left, right) in frames {
        file.write_all(&left.to_le_bytes()).unwrap();
        file.write_all(&right.to_le_bytes()).unwrap();
    }
    path
}

fn clip(path: PathBuf, frames: u64, start: u64, end: u64, offset: u64, gain: f32) -> RenderClip {
    RenderClip { path, source_frames: frames, start_frame: start, end_frame: end, offset_frame: offset, gain }
}

fn samples(path: &Path) -> Vec<i16> {
    let mut wav = hound::WavReader::open(path).unwrap();
    assert_eq!(wav.spec().channels, 2);
    assert_eq!(wav.spec().sample_rate, SAMPLE_RATE);
    assert_eq!(wav.spec().bits_per_sample, 16);
    wav.samples::<i16>().map(Result::unwrap).collect()
}

fn render_audio(clips: &[RenderClip], output: &Path) -> AppResult<bool> {
    let (mut open_clips, output_frames) = open_clips(clips)?;
    let file = OpenOptions::new().write(true).create_new(true).open(output)
        .map_err(|error| AppError::with_source(ErrorCode::FileWrite, "无法创建音频文件，请检查目标路径和目录权限", error))?;
    let result = render_to_file(&mut open_clips, output_frames, file);
    if result.is_err() {
        let _ = fs::remove_file(output);
    }
    result
}

#[test]
fn trims_half_second_on_frame_boundaries() {
    let dir = TempDir::new().unwrap();
    let mut input = vec![(0.0, 0.0); 48_000];
    input[12_000..36_000].fill((0.5, -0.5));
    let source = cache(&dir, "source.pcm", &input);
    let output = dir.path().join("trim.wav");
    assert!(!render_audio(&[clip(source, 48_000, 12_000, 36_000, 0, 1.0)], &output).unwrap());
    let output_samples = samples(&output);
    assert_eq!(output_samples.len(), 24_000 * 2);
    assert!(output_samples.chunks_exact(2).all(|frame| frame == [16_384, -16_384]));
}

#[test]
fn concatenates_selected_ranges_in_order() {
    let dir = TempDir::new().unwrap();
    let first = cache(&dir, "a.pcm", &[(0.0, 0.0), (0.25, -0.25), (0.5, -0.5)]);
    let second = cache(&dir, "b.pcm", &[(-1.0, 1.0), (0.0, 0.0)]);
    let output = dir.path().join("sequence.wav");
    let clips = [clip(first, 3, 1, 3, 0, 1.0), clip(second, 2, 0, 1, 2, 1.0)];
    assert!(!render_audio(&clips, &output).unwrap());
    assert_eq!(samples(&output), [8192, -8192, 16384, -16384, -32768, 32767]);
}

#[test]
fn mixes_gain_gaps_and_reports_clipping() {
    let dir = TempDir::new().unwrap();
    let first = cache(&dir, "a.pcm", &[(0.75, -0.75), (0.5, -0.5)]);
    let second = cache(&dir, "b.pcm", &[(0.75, -0.75), (1.0, -1.0)]);
    let output = dir.path().join("mix.wav");
    let clips = [clip(first, 2, 0, 2, 2, 1.0), clip(second, 2, 0, 2, 3, 2.0)];
    assert!(render_audio(&clips, &output).unwrap());
    assert_eq!(samples(&output), [0, 0, 0, 0, 24575, -24576, 32767, -32768, 32767, -32768]);
}

#[test]
fn rejects_invalid_clips_before_creating_output() {
    let dir = TempDir::new().unwrap();
    let source = cache(&dir, "source.pcm", &[(0.0, 0.0)]);
    let output = dir.path().join("output.wav");
    let invalid = [
        (clip(source.clone(), 1, 0, 0, 0, 1.0), ErrorCode::InvalidInput),
        (clip(source.clone(), 1, 0, 2, 0, 1.0), ErrorCode::InvalidInput),
        (clip(source.clone(), 1, 0, 1, 0, f32::NAN), ErrorCode::InvalidInput),
        (clip(source.clone(), 1, 0, 1, 0, 2.1), ErrorCode::InvalidInput),
        (clip(source.clone(), 1, 0, 1, 0, -0.1), ErrorCode::InvalidInput),
        (clip(source.clone(), 2, 0, 1, 0, 1.0), ErrorCode::InvalidAudio),
        (clip(dir.path().join("missing"), 1, 0, 1, 0, 1.0), ErrorCode::FileAccess),
        (clip(dir.path().to_path_buf(), 1, 0, 1, 0, 1.0), ErrorCode::UnsafePath),
        (clip(source.clone(), 1, 0, 1, MAX_WAV_FRAMES, 1.0), ErrorCode::AudioLimitExceeded),
        (clip(source.clone(), 1, 0, 1, u64::MAX, 1.0), ErrorCode::AudioLimitExceeded),
        (clip(source.clone(), u64::MAX, 0, 1, 0, 1.0), ErrorCode::AudioLimitExceeded),
    ];
    assert_eq!(render_audio(&[], &output).unwrap_err().code, ErrorCode::InvalidInput);
    for (bad, code) in invalid {
        assert_eq!(render_audio(&[clip(source.clone(), 1, 0, 1, 0, 1.0), bad], &output).unwrap_err().code, code);
        assert!(!output.exists());
    }
    assert!(MAX_WAV_FRAMES * WAV_BYTES_PER_FRAME + 36 <= u32::MAX as u64);
    assert!((MAX_WAV_FRAMES + 1) * WAV_BYTES_PER_FRAME + 36 > u32::MAX as u64);
}

#[test]
fn cleans_partial_output_and_never_overwrites_existing_file() {
    let dir = TempDir::new().unwrap();
    let source = cache(&dir, "invalid.pcm", &[(f32::NAN, 0.0)]);
    let output = dir.path().join("output.wav");
    let clips = [clip(source, 1, 0, 1, 0, 1.0)];
    assert_eq!(render_audio(&clips, &output).unwrap_err().code, ErrorCode::InvalidAudio);
    assert!(!output.exists());
    fs::write(&output, b"keep me").unwrap();
    assert_eq!(render_audio(&clips, &output).unwrap_err().code, ErrorCode::FileWrite);
    assert_eq!(fs::read(&output).unwrap(), b"keep me");
}
