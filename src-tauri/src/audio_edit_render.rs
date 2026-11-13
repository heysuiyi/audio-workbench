use std::fs::{self, File};
#[cfg(test)]
use std::fs::OpenOptions;
use std::io::{BufWriter, Read, Seek, SeekFrom};
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;

const SAMPLE_RATE: u32 = 48_000;
const CHANNELS: u64 = 2;
const CACHE_BYTES_PER_FRAME: u64 = CHANNELS * 4;
const WAV_BYTES_PER_FRAME: u64 = CHANNELS * 2;
// Hound writes a 44-byte PCM header for stereo 16-bit audio; RIFF's size
// field includes the file after its first eight bytes.
pub(crate) const MAX_WAV_FRAMES: u64 = (u32::MAX as u64 - 36) / WAV_BYTES_PER_FRAME;
const CHUNK_FRAMES: usize = 4096;

#[derive(Clone, Debug)]
pub(crate) struct RenderClip {
    pub path: PathBuf,
    pub source_frames: u64,
    pub start_frame: u64,
    pub end_frame: u64,
    pub offset_frame: u64,
    pub gain: f32,
}

struct OpenClip<'a> {
    clip: &'a RenderClip,
    file: File,
    timeline_end: u64,
}

/// Renders to an already exclusively created file. The caller owns cleanup.
pub(crate) fn render_audio_into(clips: &[RenderClip], file: File) -> Result<bool, String> {
    let (mut open_clips, output_frames) = open_clips(clips)?;
    render_to_file(&mut open_clips, output_frames, file)
}

#[cfg(test)]
fn render_audio(clips: &[RenderClip], output: &Path) -> Result<bool, String> {
    let (mut open_clips, output_frames) = open_clips(clips)?;
    let file = OpenOptions::new().write(true).create_new(true).open(output)
        .map_err(|_| "无法创建音频文件，请检查目标路径和目录权限".to_owned())?;
    let result = render_to_file(&mut open_clips, output_frames, file);
    if result.is_err() {
        let _ = fs::remove_file(output);
    }
    result
}

fn open_clips(clips: &[RenderClip]) -> Result<(Vec<OpenClip<'_>>, u64), String> {
    if clips.is_empty() {
        return Err("没有可渲染的音频片段".to_owned());
    }
    let mut open_clips = Vec::with_capacity(clips.len());
    let mut output_frames = 0;
    for clip in clips {
        if clip.start_frame >= clip.end_frame || clip.end_frame > clip.source_frames {
            return Err("音频片段的起止范围无效".to_owned());
        }
        if !clip.gain.is_finite() || !(0.0..=2.0).contains(&clip.gain) {
            return Err("音频片段的音量必须在 0 到 2 之间".to_owned());
        }
        let timeline_end = clip.offset_frame.checked_add(clip.end_frame - clip.start_frame)
            .ok_or_else(|| "音频时间线超出 WAV 文件大小限制".to_owned())?;
        if timeline_end > MAX_WAV_FRAMES {
            return Err("音频时间线超出 WAV 文件大小限制".to_owned());
        }
        let expected_bytes = clip.source_frames.checked_mul(CACHE_BYTES_PER_FRAME)
            .ok_or_else(|| "音频缓存大小无效".to_owned())?;
        let path_metadata = fs::symlink_metadata(&clip.path)
            .map_err(|_| "无法访问音频缓存文件".to_owned())?;
        if !path_metadata.is_file() || path_metadata.file_type().is_symlink() {
            return Err("音频缓存路径不是普通文件".to_owned());
        }
        let file = File::open(&clip.path).map_err(|_| "无法打开音频缓存文件".to_owned())?;
        let metadata = file.metadata().map_err(|_| "无法读取音频缓存文件信息".to_owned())?;
        if !metadata.is_file() || metadata.len() != expected_bytes {
            return Err("音频缓存文件大小与素材不匹配".to_owned());
        }
        output_frames = output_frames.max(timeline_end);
        open_clips.push(OpenClip { clip, file, timeline_end });
    }
    Ok((open_clips, output_frames))
}

fn render_to_file(clips: &mut [OpenClip<'_>], output_frames: u64, file: File) -> Result<bool, String> {
    let spec = hound::WavSpec {
        channels: CHANNELS as u16,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::new(BufWriter::new(file), spec)
        .map_err(|_| "无法写入 WAV 文件头".to_owned())?;
    let mut mixed = vec![0.0_f64; CHUNK_FRAMES * CHANNELS as usize];
    let mut bytes = vec![0_u8; CHUNK_FRAMES * CACHE_BYTES_PER_FRAME as usize];
    let mut clipped = false;
    let mut chunk_start = 0_u64;

    while chunk_start < output_frames {
        let frames = (output_frames - chunk_start).min(CHUNK_FRAMES as u64) as usize;
        let chunk_end = chunk_start + frames as u64;
        mixed[..frames * CHANNELS as usize].fill(0.0);
        for open in clips.iter_mut() {
            let overlap_start = chunk_start.max(open.clip.offset_frame);
            let overlap_end = chunk_end.min(open.timeline_end);
            if overlap_start >= overlap_end {
                continue;
            }
            let count = (overlap_end - overlap_start) as usize;
            let source_frame = open.clip.start_frame + (overlap_start - open.clip.offset_frame);
            // The cache size was checked above, so this multiplication cannot overflow.
            let byte_offset = source_frame * CACHE_BYTES_PER_FRAME;
            let byte_count = count * CACHE_BYTES_PER_FRAME as usize;
            open.file.seek(SeekFrom::Start(byte_offset))
                .and_then(|_| open.file.read_exact(&mut bytes[..byte_count]))
                .map_err(|_| "读取音频缓存失败，文件可能已损坏".to_owned())?;
            let dest_start = (overlap_start - chunk_start) as usize * CHANNELS as usize;
            for (index, sample_bytes) in bytes[..byte_count].chunks_exact(4).enumerate() {
                let sample = f32::from_le_bytes(sample_bytes.try_into().unwrap());
                if !sample.is_finite() {
                    return Err("音频缓存包含无效采样".to_owned());
                }
                mixed[dest_start + index] += f64::from(sample) * f64::from(open.clip.gain);
            }
        }
        for &sample in &mixed[..frames * CHANNELS as usize] {
            clipped |= sample.abs() > 1.0;
            let sample = sample.clamp(-1.0, 1.0);
            let quantized = if sample < 0.0 {
                (sample * 32768.0).round() as i16
            } else {
                (sample * 32767.0).round() as i16
            };
            writer.write_sample(quantized).map_err(|_| "写入 WAV 音频失败".to_owned())?;
        }
        chunk_start = chunk_end;
    }
    writer.finalize().map_err(|_| "完成 WAV 音频文件失败".to_owned())?;
    Ok(clipped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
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
            clip(source.clone(), 1, 0, 0, 0, 1.0),
            clip(source.clone(), 1, 0, 2, 0, 1.0),
            clip(source.clone(), 1, 0, 1, 0, f32::NAN),
            clip(source.clone(), 1, 0, 1, 0, 2.1),
            clip(source.clone(), 1, 0, 1, 0, -0.1),
            clip(source.clone(), 2, 0, 1, 0, 1.0),
            clip(dir.path().join("missing"), 1, 0, 1, 0, 1.0),
            clip(dir.path().to_path_buf(), 1, 0, 1, 0, 1.0),
            clip(source.clone(), 1, 0, 1, MAX_WAV_FRAMES, 1.0),
            clip(source.clone(), 1, 0, 1, u64::MAX, 1.0),
            clip(source.clone(), u64::MAX, 0, 1, 0, 1.0),
        ];
        assert!(render_audio(&[], &output).is_err());
        for bad in invalid {
            assert!(render_audio(&[clip(source.clone(), 1, 0, 1, 0, 1.0), bad], &output).is_err());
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
        assert!(render_audio(&clips, &output).is_err());
        assert!(!output.exists());
        fs::write(&output, b"keep me").unwrap();
        assert!(render_audio(&clips, &output).is_err());
        assert_eq!(fs::read(&output).unwrap(), b"keep me");
    }
}
