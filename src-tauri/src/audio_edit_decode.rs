use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

const OUTPUT_RATE: u32 = 48_000;
const CHUNK_FRAMES: usize = 1024;
const MAX_PEAKS: usize = 2048;

pub(crate) struct DecodedAudio {
    pub frames: u64,
    pub peaks: Vec<f32>,
}

/// Decode into a newly created session cache. Never remove an existing file on failure.
pub(crate) fn decode_audio(input: &Path, output: &Path) -> Result<DecodedAudio, String> {
    let file = OpenOptions::new().read(true).write(true).create_new(true).open(output)
        .map_err(|e| format!("无法创建音频缓存：{e}"))?;
    let result = decode_into(input, file);
    if result.is_err() {
        let _ = fs::remove_file(output);
    }
    result
}

fn decode_into(input: &Path, cache: File) -> Result<DecodedAudio, String> {
    let mut source = File::open(input).map_err(|e| format!("无法读取音频文件：{e}"))?;
    // Symphonia treats EOF as end-of-stream, including a truncated RIFF data chunk.
    // Check the enclosing RIFF length independently before handing it the file.
    let mut header = [0_u8; 12];
    let header_len = source.read(&mut header).map_err(|e| format!("无法读取音频文件：{e}"))?;
    if header_len == 12 && &header[..4] == b"RIFF" && &header[8..] == b"WAVE" {
        let declared = u32::from_le_bytes(header[4..8].try_into().unwrap()) as u64 + 8;
        let actual = source.metadata().map_err(|e| format!("无法读取音频文件：{e}"))?.len();
        if declared > actual {
            return Err("音频文件已损坏或不完整".into());
        }
    }
    source.seek(SeekFrom::Start(0)).map_err(|e| format!("无法读取音频文件：{e}"))?;
    let stream = MediaSourceStream::new(Box::new(source), Default::default());
    let mut hint = Hint::new();
    if let Some(extension) = input.extension().and_then(|s| s.to_str()) {
        hint.with_extension(extension);
    }
    let options = FormatOptions { enable_gapless: true, ..Default::default() };
    let probed = symphonia::default::get_probe()
        .format(&hint, stream, &options, &MetadataOptions::default())
        .map_err(|e| format!("无法识别音频格式或文件已损坏：{e}"))?;
    let mut format = probed.format;
    let track = format.tracks().iter().find(|track| track.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| "音频文件不包含支持的音轨".to_string())?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("不支持此音频编码：{e}"))?;
    let mut sink = None;
    let mut cache = Some(cache);
    let mut sample_buffer: Option<SampleBuffer<f32>> = None;
    loop {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(format!("读取音频数据失败或文件已损坏：{e}")),
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = decoder.decode(&packet)
            .map_err(|e| format!("解码音频失败或编码不受支持：{e}"))?;
        let spec = *decoded.spec();
        let channels = spec.channels.count();
        if channels == 0 || channels > 2 {
            return Err("仅支持单声道或双声道音频".into());
        }
        if spec.rate == 0 {
            return Err("音频采样率无效".into());
        }
        if let Some(existing) = sink.as_ref() {
            let existing: &PcmSink = existing;
            if existing.input_rate != spec.rate || existing.channels != channels {
                return Err("音频中途改变了采样率或声道数".into());
            }
        } else {
            sink = Some(PcmSink::new(cache.take().unwrap(), spec.rate, channels)?);
        }
        let needed = decoded.capacity().saturating_mul(channels);
        if sample_buffer.as_ref().is_none_or(|buffer| buffer.capacity() < needed) {
            sample_buffer = Some(SampleBuffer::new(decoded.capacity() as u64, spec));
        }
        let samples = sample_buffer.as_mut().unwrap();
        samples.copy_interleaved_ref(decoded);
        sink.as_mut().unwrap().push(samples.samples())?;
    }
    match sink {
        Some(sink) => sink.finish(),
        None => Err("音频文件为空或不包含可解码的音频".into()),
    }
}

struct PcmSink {
    writer: BufWriter<File>,
    input_rate: u32,
    channels: usize,
    resampler: Option<Fft<f32>>,
    input: Vec<f32>,
    output: Vec<f32>,
    delay_remaining: usize,
    input_frames: u64,
    written_frames: u64,
}

impl PcmSink {
    fn new(cache: File, input_rate: u32, channels: usize) -> Result<Self, String> {
        let resampler = if input_rate == OUTPUT_RATE {
            None
        } else {
            // FFT block sizes are multiples of the reduced rate ratio. Bound them
            // before constructing Rubato, including for malformed sample rates.
            let mut a = input_rate;
            let mut b = OUTPUT_RATE;
            while b != 0 { let r = a % b; a = b; b = r; }
            if input_rate > 768_000 || input_rate / a > 65_536 {
                return Err("不支持此音频采样率".into());
            }
            Some(Fft::<f32>::new(input_rate as usize, OUTPUT_RATE as usize, CHUNK_FRAMES, 2, FixedSync::Input)
                .map_err(|e| format!("无法初始化音频重采样：{e}"))?)
        };
        let delay_remaining = resampler.as_ref().map_or(0, |r| r.output_delay());
        let output_len = resampler.as_ref().map_or(0, |r| r.output_frames_max() * 2);
        Ok(Self {
            writer: BufWriter::new(cache), input_rate, channels, resampler,
            input: Vec::with_capacity(CHUNK_FRAMES * 2), output: vec![0.0; output_len],
            delay_remaining, input_frames: 0, written_frames: 0,
        })
    }

    fn push(&mut self, samples: &[f32]) -> Result<(), String> {
        if samples.len() % self.channels != 0 {
            return Err("音频数据声道不完整".into());
        }
        for frame in samples.chunks_exact(self.channels) {
            let left = frame[0];
            let right = if self.channels == 1 { left } else { frame[1] };
            if !left.is_finite() || !right.is_finite() {
                return Err("音频包含无效的采样数据".into());
            }
            self.input_frames = self.input_frames.checked_add(1).ok_or("音频过长")?;
            if self.resampler.is_none() {
                self.write_frame(left, right)?;
            } else {
                self.input.extend_from_slice(&[left, right]);
                if self.input.len() / 2 == self.resampler.as_ref().unwrap().input_frames_next() {
                    self.process_chunk(None)?;
                }
            }
        }
        Ok(())
    }

    fn write_frame(&mut self, left: f32, right: f32) -> Result<(), String> {
        self.writer.write_all(&left.to_le_bytes()).and_then(|_| self.writer.write_all(&right.to_le_bytes()))
            .map_err(|e| format!("写入音频缓存失败：{e}"))?;
        self.written_frames = self.written_frames.checked_add(1).ok_or("音频过长")?;
        Ok(())
    }

    fn process_chunk(&mut self, limit: Option<u64>) -> Result<(), String> {
        let resampler = self.resampler.as_mut().unwrap();
        let input_frames = resampler.input_frames_next();
        self.input.resize(input_frames * 2, 0.0);
        let input = InterleavedSlice::new(&self.input, 2, input_frames)
            .map_err(|e| format!("音频重采样输入错误：{e}"))?;
        let output_frames = self.output.len() / 2;
        let mut output = InterleavedSlice::new_mut(&mut self.output, 2, output_frames)
            .map_err(|e| format!("音频重采样输出错误：{e}"))?;
        let (_, produced) = resampler.process_into_buffer(&input, &mut output, None)
            .map_err(|e| format!("音频重采样失败：{e}"))?;
        self.input.clear();
        let skip = self.delay_remaining.min(produced);
        self.delay_remaining -= skip;
        let remaining = limit.map_or(u64::MAX, |end| end.saturating_sub(self.written_frames));
        let count = (produced - skip).min(remaining.min(usize::MAX as u64) as usize);
        for index in skip..skip + count {
            let left = self.output[index * 2];
            let right = self.output[index * 2 + 1];
            if !left.is_finite() || !right.is_finite() {
                return Err("重采样产生无效的音频数据".into());
            }
            self.write_frame(left, right)?;
        }
        Ok(())
    }

    fn finish(mut self) -> Result<DecodedAudio, String> {
        if self.input_frames == 0 {
            return Err("音频文件为空".into());
        }
        if self.resampler.is_some() {
            let target = ((self.input_frames as u128 * OUTPUT_RATE as u128 + self.input_rate as u128 / 2)
                / self.input_rate as u128).max(1);
            let target = u64::try_from(target).map_err(|_| "音频过长")?;
            // Zero-pad the last input block and, if needed, subsequent blocks so
            // that latency compensation does not discard the end of the clip.
            while self.written_frames < target {
                self.process_chunk(Some(target))?;
            }
        }
        self.writer.flush().map_err(|e| format!("写入音频缓存失败：{e}"))?;
        let mut file = self.writer.into_inner().map_err(|e| format!("写入音频缓存失败：{e}"))?;
        file.seek(SeekFrom::Start(0)).map_err(|e| format!("读取音频缓存失败：{e}"))?;
        let frames = self.written_frames;
        let peaks = read_peaks(file, frames)?;
        Ok(DecodedAudio { frames, peaks })
    }
}

fn read_peaks(file: File, frames: u64) -> Result<Vec<f32>, String> {
    let buckets = frames.min(MAX_PEAKS as u64) as usize;
    let mut peaks = vec![0.0_f32; buckets];
    let mut reader = BufReader::new(file);
    let mut bytes = [0_u8; 8 * 1024];
    let mut position = 0_u64;
    while position < frames {
        let count = (frames - position).min(1024) as usize;
        reader.read_exact(&mut bytes[..count * 8]).map_err(|e| format!("读取音频缓存失败：{e}"))?;
        for frame in bytes[..count * 8].chunks_exact(8) {
            // Integer division gives uniformly spaced, nonempty bins.
            let bucket = ((position as u128 * buckets as u128) / frames as u128) as usize;
            let left = f32::from_le_bytes(frame[..4].try_into().unwrap());
            let right = f32::from_le_bytes(frame[4..].try_into().unwrap());
            peaks[bucket] = peaks[bucket].max(left.abs().max(right.abs()).min(1.0));
            position += 1;
        }
    }
    Ok(peaks)
}

#[cfg(test)]
mod tests {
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
        assert!(decode_audio(&input, &output).is_err());
        assert!(!output.exists());
        fs::write(&input, b"not an audio file").unwrap();
        assert!(decode_audio(&input, &output).is_err());
        assert!(!output.exists());
        wav(&input, 48_000, 1, &[]);
        assert!(decode_audio(&input, &output).is_err());
        assert!(!output.exists());
        wav(&input, 48_000, 2, &[1, 2, 3, 4]);
        let mut bytes = fs::read(&input).unwrap();
        bytes.truncate(bytes.len() - 2);
        fs::write(&input, bytes).unwrap();
        assert!(decode_audio(&input, &output).is_err());
        assert!(!output.exists());
        wav(&input, 48_000, 3, &[1, 2, 3]);
        assert!(decode_audio(&input, &output).is_err());
        assert!(!output.exists());
    }

    #[test]
    fn existing_cache_is_never_overwritten_or_deleted() {
        let dir = tempdir().unwrap();
        let input = dir.path().join("input.wav");
        let output = dir.path().join("cache");
        wav(&input, 48_000, 1, &[1]);
        fs::write(&output, b"existing").unwrap();
        assert!(decode_audio(&input, &output).is_err());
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
}
