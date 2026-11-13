use super::*;
use tempfile::tempdir;

fn wav(path: &Path, rate: u32, channels: u16, samples: &[i16]) {
    let spec = hound::WavSpec {
        channels,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec).unwrap();
    for &sample in samples {
        writer.write_sample(sample).unwrap();
    }
    writer.finalize().unwrap();
}

fn pcm(path: &Path) -> Vec<f32> {
    fs::read(path).unwrap().chunks_exact(4)
        .map(|bytes| f32::from_le_bytes(bytes.try_into().unwrap()))
        .collect()
}

#[test]
fn stereo_pcm_is_preserved_and_peaks_cover_both_channels() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("stereo.wav");
    let output = dir.path().join("cache");
    wav(&input, 48_000, 2, &[8192, -16384, -32768, 4096, 0, 0]);
    let result = decode_audio(&input, &output).unwrap();
    assert_eq!(result.frames, 3);
    assert_eq!(pcm(&output), vec![0.25, -0.5, -1.0, 0.125, 0.0, 0.0]);
    assert_eq!(result.peaks, vec![0.5, 1.0, 0.0]);
}

#[test]
fn mono_resampling_compensates_delay_and_preserves_tail() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("mono.wav");
    let output = dir.path().join("cache");
    // A non-block-aligned duration exercises zero-padding and delayed output.
    wav(&input, 8_000, 1, &vec![16384; 8_123]);
    let result = decode_audio(&input, &output).unwrap();
    assert_eq!(result.frames, 8_123 * 6);
    assert_eq!(result.peaks.len(), MAX_PEAKS);
    let samples = pcm(&output);
    assert_eq!(samples.len(), result.frames as usize * 2);
    assert!(samples.chunks_exact(2).all(|frame| (frame[0] - frame[1]).abs() < 1e-6));
    assert!((samples[200] - 0.5).abs() < 0.03);
    assert!((samples[samples.len() - 200] - 0.5).abs() < 0.03);
    assert!(result.peaks.iter().all(|p| p.is_finite() && (0.0..=1.0).contains(p)));
}

#[test]
fn fractional_ratio_keeps_rounded_length_and_last_signal() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("fractional.wav");
    let output = dir.path().join("cache");
    let mut samples = vec![0_i16; 4_411];
    for sample in &mut samples[4_111..] { *sample = 16_384; }
    wav(&input, 44_100, 1, &samples);
    let result = decode_audio(&input, &output).unwrap();
    assert_eq!(result.frames, (4_411_u64 * 48_000 + 22_050) / 44_100);
    let samples = pcm(&output);
    assert!(samples[..100].iter().all(|s| s.abs() < 0.01));
    assert!((samples[samples.len() - 100] - 0.5).abs() < 0.03);
}

#[test]
fn wav_with_non_audio_chunk_decodes() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("chunk.wav");
    let output = dir.path().join("cache");
    wav(&input, 48_000, 1, &[8192, -8192]);
    let mut bytes = fs::read(&input).unwrap();
    let chunk = b"JUNK\x04\x00\x00\x00test";
    bytes.splice(12..12, chunk.iter().copied());
    let riff_size = (bytes.len() - 8) as u32;
    bytes[4..8].copy_from_slice(&riff_size.to_le_bytes());
    fs::write(&input, bytes).unwrap();
    let result = decode_audio(&input, &output).unwrap();
    assert_eq!(result.frames, 2);
    assert_eq!(pcm(&output), vec![0.25, 0.25, -0.25, -0.25]);
}

#[test]
fn invalid_empty_truncated_and_multichannel_files_leave_no_cache() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("input.wav");
    let output = dir.path().join("cache");
    fs::write(&input, []).unwrap();
    assert_eq!(decode_audio(&input, &output).err().unwrap().code, ErrorCode::InvalidAudio);
    assert!(!output.exists());
    fs::write(&input, b"not an audio file").unwrap();
    assert_eq!(decode_audio(&input, &output).err().unwrap().code, ErrorCode::InvalidAudio);
    assert!(!output.exists());
    wav(&input, 48_000, 1, &[]);
    assert_eq!(decode_audio(&input, &output).err().unwrap().code, ErrorCode::InvalidAudio);
    assert!(!output.exists());
    wav(&input, 48_000, 2, &[1, 2, 3, 4]);
    let mut bytes = fs::read(&input).unwrap();
    bytes.truncate(bytes.len() - 2);
    fs::write(&input, bytes).unwrap();
    assert_eq!(decode_audio(&input, &output).err().unwrap().code, ErrorCode::InvalidAudio);
    assert!(!output.exists());
    wav(&input, 48_000, 3, &[1, 2, 3]);
    assert_eq!(decode_audio(&input, &output).err().unwrap().code, ErrorCode::UnsupportedAudio);
    assert!(!output.exists());
}

#[test]
fn existing_cache_is_never_overwritten_or_deleted() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("input.wav");
    let output = dir.path().join("cache");
    wav(&input, 48_000, 1, &[1]);
    fs::write(&output, b"existing").unwrap();
    assert_eq!(decode_audio(&input, &output).err().unwrap().code, ErrorCode::FileWrite);
    assert_eq!(fs::read(&output).unwrap(), b"existing");
}

#[test]
fn peaks_are_clamped_without_clamping_cached_samples() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("float.wav");
    let output = dir.path().join("cache");
    let spec = hound::WavSpec { channels: 2, sample_rate: 48_000, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut writer = hound::WavWriter::create(&input, spec).unwrap();
    writer.write_sample(1.5_f32).unwrap();
    writer.write_sample(-2.0_f32).unwrap();
    writer.finalize().unwrap();
    let result = decode_audio(&input, &output).unwrap();
    assert_eq!(result.peaks, vec![1.0]);
    assert_eq!(pcm(&output), vec![1.5, -2.0]);
}
