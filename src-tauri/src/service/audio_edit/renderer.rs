use std::fs::{self, File};
use std::io::{BufWriter, Read, Seek, SeekFrom};
use std::path::PathBuf;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::model::audio_edit::{AudioAnalysis, PreviewRange};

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
    pub fade_in_frames: u64,
    pub fade_out_frames: u64,
}

struct OpenClip<'a> {
    clip: &'a RenderClip,
    file: File,
    timeline_end: u64,
}

/// Renders to an already exclusively created file. The caller owns cleanup.
pub(crate) fn render_audio_into(clips: &[RenderClip], file: File) -> AppResult<bool> {
    let (mut open_clips, output_frames) = open_clips(clips)?;
    render_to_file(&mut open_clips, output_frames, file)
}

pub(crate) fn render_audio_range_into(clips: &[RenderClip], file: File, range: Option<PreviewRange>) -> AppResult<bool> {
    let (mut open, frames) = open_clips(clips)?;
    write_audio(&mut open, frames, file, range)
}

pub(crate) fn analyze_audio(clips: &[RenderClip]) -> AppResult<AudioAnalysis> {
    let (mut open, frames) = open_clips(clips)?;
    mix_audio(&mut open, frames, None, |_| Ok(()))
}


fn open_clips(clips: &[RenderClip]) -> AppResult<(Vec<OpenClip<'_>>, u64)> {
    if clips.is_empty() {
        return Err(AppError::new(ErrorCode::InvalidInput, "没有可渲染的音频片段"));
    }
    let mut open_clips = Vec::with_capacity(clips.len());
    let mut output_frames = 0;
    for clip in clips {
        if clip.start_frame >= clip.end_frame || clip.end_frame > clip.source_frames {
            return Err(AppError::new(ErrorCode::InvalidInput, "音频片段的起止范围无效"));
        }
        if !clip.gain.is_finite() || !(0.0..=2.0).contains(&clip.gain) {
            return Err(AppError::new(ErrorCode::InvalidInput, "音频片段的音量必须在 0 到 2 之间"));
        }
        if clip.fade_in_frames > clip.end_frame - clip.start_frame || clip.fade_out_frames > clip.end_frame - clip.start_frame {
            return Err(AppError::new(ErrorCode::InvalidInput, "淡入淡出不能超过片段时长"));
        }
        let timeline_end = clip.offset_frame.checked_add(clip.end_frame - clip.start_frame)
            .ok_or_else(|| AppError::new(ErrorCode::AudioLimitExceeded, "音频时间线超出 WAV 文件大小限制"))?;
        if timeline_end > MAX_WAV_FRAMES {
            return Err(AppError::new(ErrorCode::AudioLimitExceeded, "音频时间线超出 WAV 文件大小限制"));
        }
        let expected_bytes = clip.source_frames.checked_mul(CACHE_BYTES_PER_FRAME)
            .ok_or_else(|| AppError::new(ErrorCode::AudioLimitExceeded, "音频缓存大小无效"))?;
        let path_metadata = fs::symlink_metadata(&clip.path)
            .map_err(|error| AppError::with_source(ErrorCode::FileAccess, "无法访问音频缓存文件", error))?;
        if !path_metadata.is_file() || path_metadata.file_type().is_symlink() {
            return Err(AppError::new(ErrorCode::UnsafePath, "音频缓存路径不是普通文件"));
        }
        let file = File::open(&clip.path)
            .map_err(|error| AppError::with_source(ErrorCode::FileAccess, "无法打开音频缓存文件", error))?;
        let metadata = file.metadata()
            .map_err(|error| AppError::with_source(ErrorCode::FileAccess, "无法读取音频缓存文件信息", error))?;
        if !metadata.is_file() || metadata.len() != expected_bytes {
            return Err(AppError::new(ErrorCode::InvalidAudio, "音频缓存文件大小与素材不匹配"));
        }
        output_frames = output_frames.max(timeline_end);
        open_clips.push(OpenClip { clip, file, timeline_end });
    }
    Ok((open_clips, output_frames))
}

fn render_to_file(clips: &mut [OpenClip<'_>], output_frames: u64, file: File) -> AppResult<bool> {
    write_audio(clips, output_frames, file, None)
}

fn write_audio(clips: &mut [OpenClip<'_>], output_frames: u64, file: File, range: Option<PreviewRange>) -> AppResult<bool> {
    let spec = hound::WavSpec {
        channels: CHANNELS as u16,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::new(BufWriter::new(file), spec)
        .map_err(|error| AppError::with_source(ErrorCode::FileWrite, "无法写入 WAV 文件头", error))?;
    let analysis = mix_audio(clips, output_frames, range, |sample| {
        let sample = sample.clamp(-1.0, 1.0);
        let quantized = if sample < 0.0 { (sample * 32768.0).round() as i16 }
            else { (sample * 32767.0).round() as i16 };
        writer.write_sample(quantized)
            .map_err(|error| AppError::with_source(ErrorCode::FileWrite, "写入 WAV 音频失败", error))
    })?;
    writer.finalize()
        .map_err(|error| AppError::with_source(ErrorCode::FileWrite, "完成 WAV 音频文件失败", error))?;
    Ok(analysis.clipped_samples > 0)
}

// One mixer for analysis, preview (including ranges), and export. Peak is measured before clamping.
fn mix_audio(clips: &mut [OpenClip<'_>], output_frames: u64, range: Option<PreviewRange>, mut emit: impl FnMut(f64) -> AppResult<()>) -> AppResult<AudioAnalysis> {
    let range = range.unwrap_or(PreviewRange { start_frame: 0, end_frame: output_frames });
    if range.start_frame >= range.end_frame || range.end_frame > output_frames {
        return Err(AppError::new(ErrorCode::InvalidInput, "试听范围须在时间线内且起点早于终点"));
    }
    let mut analysis = AudioAnalysis { peak: 0.0, clipped_samples: 0, frames: range.end_frame - range.start_frame };
    let mut mixed = vec![0.0_f64; CHUNK_FRAMES * CHANNELS as usize];
    let mut bytes = vec![0_u8; CHUNK_FRAMES * CACHE_BYTES_PER_FRAME as usize];
    let mut chunk_start = range.start_frame;

    while chunk_start < range.end_frame {
        let frames = (range.end_frame - chunk_start).min(CHUNK_FRAMES as u64) as usize;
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
                .map_err(|error| AppError::with_source(ErrorCode::FileAccess, "读取音频缓存失败，文件可能已损坏", error))?;
            let dest_start = (overlap_start - chunk_start) as usize * CHANNELS as usize;
            for (index, sample_bytes) in bytes[..byte_count].chunks_exact(4).enumerate() {
                let sample = f32::from_le_bytes(sample_bytes.try_into().unwrap());
                if !sample.is_finite() {
                    return Err(AppError::new(ErrorCode::InvalidAudio, "音频缓存包含无效采样"));
                }
                let position = overlap_start - open.clip.offset_frame + index as u64 / CHANNELS;
                let duration = open.clip.end_frame - open.clip.start_frame;
                // Inclusive endpoints reach zero, including a one-frame fade. Overlapping fades multiply.
                let fade_in = if open.clip.fade_in_frames == 0 { 1.0 } else {
                    (position as f64 / open.clip.fade_in_frames.saturating_sub(1).max(1) as f64).min(1.0)
                };
                let fade_out = if open.clip.fade_out_frames == 0 { 1.0 } else {
                    ((duration - 1 - position) as f64 / open.clip.fade_out_frames.saturating_sub(1).max(1) as f64).min(1.0)
                };
                mixed[dest_start + index] += f64::from(sample) * f64::from(open.clip.gain) * fade_in * fade_out;
            }
        }
        for &sample in &mixed[..frames * CHANNELS as usize] {
            analysis.peak = analysis.peak.max(sample.abs());
            analysis.clipped_samples += u64::from(sample.abs() > 1.0);
            emit(sample)?;
        }
        chunk_start = chunk_end;
    }
    Ok(analysis)
}

#[cfg(test)]
#[path = "renderer_tests.rs"]
mod tests;
