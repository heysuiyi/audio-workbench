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
    RenderClip { path, source_frames: frames, start_frame: start, end_frame: end, offset_frame: offset, gain, fade_in_frames: 0, fade_out_frames: 0 }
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
fn range_preview_matches_export_slice_with_fades_across_chunks() {
    let dir = TempDir::new().unwrap();
    let source = cache(&dir, "fades.pcm", &vec![(0.75, -0.5); 12000]);
    let mut c = clip(source, 12000, 100, 11100, 53, 1.0);
    c.fade_in_frames = 5000;
    c.fade_out_frames = 4000;
    let full = dir.path().join("full.wav");
    let partial = dir.path().join("partial.wav");
    render_audio_into(&[c.clone()], File::create(&full).unwrap()).unwrap();
    render_audio_range_into(&[c.clone()], File::create(&partial).unwrap(), Some(PreviewRange { start_frame: 91, end_frame: 10900 })).unwrap();
    let full_samples = samples(&full);
    assert_eq!(samples(&partial), full_samples[91 * 2..10900 * 2]);
    assert_eq!(&full_samples[53 * 2..53 * 2 + 2], &[0, 0]);
    assert_eq!(&full_samples[11052 * 2..11052 * 2 + 2], &[0, 0]);
    assert_eq!(full_samples[5052 * 2], 24575);
    let analysis = analyze_audio(&[c]).unwrap();
    assert_eq!(analysis.peak, 0.75);
    assert_eq!(analysis.clipped_samples, 0);
}

#[test]
fn analysis_detects_unclamped_overlap_and_clears_after_gain_adjustment() {
    let dir = TempDir::new().unwrap();
    let source = cache(&dir, "loud.pcm", &vec![(0.75, -0.75); 5000]);
    let mut clips = vec![clip(source.clone(), 5000, 0, 5000, 0, 1.0), clip(source, 5000, 0, 5000, 0, 1.0)];
    let loud = analyze_audio(&clips).unwrap();
    assert_eq!(loud.peak, 1.5);
    assert_eq!(loud.clipped_samples, 10000);
    assert_eq!(loud.frames, 5000);
    for c in &mut clips { c.gain = 0.5; }
    let adjusted = analyze_audio(&clips).unwrap();
    assert_eq!(adjusted.peak, 0.75);
    assert_eq!(adjusted.clipped_samples, 0);
}

#[test]
fn invalid_fades_ranges_and_nonfinite_analysis_are_rejected() {
    let dir = TempDir::new().unwrap();
    let source = cache(&dir, "short.pcm", &[(0.5, -0.5); 4]);
    let c = clip(source, 4, 0, 4, 0, 1.0);
    let mut bad = c.clone(); bad.fade_in_frames = 5;
    assert!(analyze_audio(&[bad]).is_err());
    for range in [PreviewRange { start_frame: 2, end_frame: 2 }, PreviewRange { start_frame: 0, end_frame: 5 }] {
        assert!(render_audio_range_into(&[c.clone()], tempfile::tempfile().unwrap(), Some(range)).is_err());
    }
    let nan = cache(&dir, "nan.pcm", &[(f32::NAN, 0.0)]);
    assert!(analyze_audio(&[clip(nan, 1, 0, 1, 0, 1.0)]).is_err());
    let mut single = c; single.fade_in_frames = 1; single.fade_out_frames = 1;
    let output = dir.path().join("single.wav");
    render_audio_into(&[single], File::create(&output).unwrap()).unwrap();
    assert_eq!(samples(&output), [0, 0, 16384, -16384, 16384, -16384, 0, 0]);
}

#[test]
fn legacy_clips_default_to_no_fades_and_bad_frame_values_are_rejected() {
    use crate::model::audio_edit::EditClip;
    let old = r#"{"id":"x","sourceId":"y","startFrame":0,"endFrame":2,"offsetFrame":0,"gain":1}"#;
    let c: EditClip = serde_json::from_str(old).unwrap();
    assert_eq!((c.fade_in_frames, c.fade_out_frames), (0, 0));
    for value in ["-1", "0.5"] {
        let json = old.replace("\"gain\":1", &format!("\"gain\":1,\"fadeInFrames\":{value}"));
        assert!(serde_json::from_str::<EditClip>(&json).is_err());
    }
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
