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

use crate::error::{AppError, AppResult, ErrorCode};

const OUTPUT_RATE: u32 = 48_000;
const CHUNK_FRAMES: usize = 1024;
const MAX_PEAKS: usize = 2048;

pub(super) struct DecodedAudio {
    pub(super) frames: u64,
    pub(super) peaks: Vec<f32>,
}

/// Decode into a newly created session cache. Never remove an existing file on failure.
pub(super) fn decode_audio(input: &Path, output: &Path) -> AppResult<DecodedAudio> {
    let file = OpenOptions::new().read(true).write(true).create_new(true).open(output)
        .map_err(|error| AppError::with_source(ErrorCode::FileWrite, "无法创建音频缓存", error))?;
    let result = decode_into(input, file);
    if result.is_err() {
        let _ = fs::remove_file(output);
    }
    result
}

fn decode_into(input: &Path, cache: File) -> AppResult<DecodedAudio> {
    let mut source = File::open(input)
        .map_err(|error| AppError::with_source(ErrorCode::FileAccess, "无法读取音频文件", error))?;
    // Symphonia treats EOF as end-of-stream, including a truncated RIFF data chunk.
    // Check the enclosing RIFF length independently before handing it the file.
    let mut header = [0_u8; 12];
    let header_len = source.read(&mut header)
        .map_err(|error| AppError::with_source(ErrorCode::FileAccess, "无法读取音频文件", error))?;
    if header_len == 12 && &header[..4] == b"RIFF" && &header[8..] == b"WAVE" {
        let declared = u32::from_le_bytes(header[4..8].try_into().unwrap()) as u64 + 8;
        let actual = source.metadata()
            .map_err(|error| AppError::with_source(ErrorCode::FileAccess, "无法读取音频文件", error))?.len();
        if declared > actual {
            return Err(AppError::new(ErrorCode::InvalidAudio, "音频文件已损坏或不完整"));
        }
    }
    source.seek(SeekFrom::Start(0))
        .map_err(|error| AppError::with_source(ErrorCode::FileAccess, "无法读取音频文件", error))?;
    let stream = MediaSourceStream::new(Box::new(source), Default::default());
    let mut hint = Hint::new();
    if let Some(extension) = input.extension().and_then(|s| s.to_str()) {
        hint.with_extension(extension);
    }
    let options = FormatOptions { enable_gapless: true, ..Default::default() };
    let probed = symphonia::default::get_probe()
        .format(&hint, stream, &options, &MetadataOptions::default())
        .map_err(|error| {
            let code = match &error {
                SymphoniaError::IoError(cause) if cause.kind() != std::io::ErrorKind::UnexpectedEof => ErrorCode::FileAccess,
                _ => ErrorCode::InvalidAudio,
            };
            AppError::with_source(code, "无法识别音频格式或文件已损坏", error)
        })?;
    let mut format = probed.format;
    let track = format.tracks().iter().find(|track| track.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| AppError::new(ErrorCode::UnsupportedAudio, "音频文件不包含支持的音轨"))?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|error| audio_decode_error(error, "不支持此音频编码"))?;
    let mut sink = None;
    let mut cache = Some(cache);
    let mut sample_buffer: Option<SampleBuffer<f32>> = None;
    loop {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(error) => return Err(audio_decode_error(error, "读取音频数据失败或文件已损坏")),
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = decoder.decode(&packet)
            .map_err(|error| audio_decode_error(error, "解码音频失败或编码不受支持"))?;
        let spec = *decoded.spec();
        let channels = spec.channels.count();
        if channels == 0 || channels > 2 {
            return Err(AppError::new(ErrorCode::UnsupportedAudio, "仅支持单声道或双声道音频"));
        }
        if spec.rate == 0 {
            return Err(AppError::new(ErrorCode::InvalidAudio, "音频采样率无效"));
        }
        if let Some(existing) = sink.as_ref() {
            let existing: &PcmSink = existing;
            if existing.input_rate != spec.rate || existing.channels != channels {
                return Err(AppError::new(ErrorCode::UnsupportedAudio, "音频中途改变了采样率或声道数"));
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
        None => Err(AppError::new(ErrorCode::InvalidAudio, "音频文件为空或不包含可解码的音频")),
    }
}

fn audio_decode_error(error: SymphoniaError, message: &'static str) -> AppError {
    let code = match &error {
        SymphoniaError::Unsupported(_) => ErrorCode::UnsupportedAudio,
        SymphoniaError::LimitError(_) => ErrorCode::AudioLimitExceeded,
        SymphoniaError::IoError(cause) if cause.kind() != std::io::ErrorKind::UnexpectedEof => ErrorCode::FileAccess,
        _ => ErrorCode::InvalidAudio,
    };
    AppError::with_source(code, message, error)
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
    fn new(cache: File, input_rate: u32, channels: usize) -> AppResult<Self> {
        let resampler = if input_rate == OUTPUT_RATE {
            None
        } else {
            // FFT block sizes are multiples of the reduced rate ratio. Bound them
            // before constructing Rubato, including for malformed sample rates.
            let mut a = input_rate;
            let mut b = OUTPUT_RATE;
            while b != 0 { let r = a % b; a = b; b = r; }
            if input_rate > 768_000 || input_rate / a > 65_536 {
                return Err(AppError::new(ErrorCode::UnsupportedAudio, "不支持此音频采样率"));
            }
            Some(Fft::<f32>::new(input_rate as usize, OUTPUT_RATE as usize, CHUNK_FRAMES, 2, FixedSync::Input)
                .map_err(|error| AppError::with_source(ErrorCode::UnsupportedAudio, "无法初始化音频重采样", error))?)
        };
        let delay_remaining = resampler.as_ref().map_or(0, |r| r.output_delay());
        let output_len = resampler.as_ref().map_or(0, |r| r.output_frames_max() * 2);
        Ok(Self {
            writer: BufWriter::new(cache), input_rate, channels, resampler,
            input: Vec::with_capacity(CHUNK_FRAMES * 2), output: vec![0.0; output_len],
            delay_remaining, input_frames: 0, written_frames: 0,
        })
    }

    fn push(&mut self, samples: &[f32]) -> AppResult<()> {
        if samples.len() % self.channels != 0 {
            return Err(AppError::new(ErrorCode::InvalidAudio, "音频数据声道不完整"));
        }
        for frame in samples.chunks_exact(self.channels) {
            let left = frame[0];
            let right = if self.channels == 1 { left } else { frame[1] };
            if !left.is_finite() || !right.is_finite() {
                return Err(AppError::new(ErrorCode::InvalidAudio, "音频包含无效的采样数据"));
            }
            self.input_frames = self.input_frames.checked_add(1)
                .ok_or_else(|| AppError::new(ErrorCode::AudioLimitExceeded, "音频过长"))?;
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

    fn write_frame(&mut self, left: f32, right: f32) -> AppResult<()> {
        self.writer.write_all(&left.to_le_bytes()).and_then(|_| self.writer.write_all(&right.to_le_bytes()))
            .map_err(|error| AppError::with_source(ErrorCode::FileWrite, "写入音频缓存失败", error))?;
        self.written_frames = self.written_frames.checked_add(1)
            .ok_or_else(|| AppError::new(ErrorCode::AudioLimitExceeded, "音频过长"))?;
        Ok(())
    }

    fn process_chunk(&mut self, limit: Option<u64>) -> AppResult<()> {
        let resampler = self.resampler.as_mut().unwrap();
        let input_frames = resampler.input_frames_next();
        self.input.resize(input_frames * 2, 0.0);
        let input = InterleavedSlice::new(&self.input, 2, input_frames)
            .map_err(|error| AppError::with_source(ErrorCode::Internal, "音频重采样输入错误", error))?;
        let output_frames = self.output.len() / 2;
        let mut output = InterleavedSlice::new_mut(&mut self.output, 2, output_frames)
            .map_err(|error| AppError::with_source(ErrorCode::Internal, "音频重采样输出错误", error))?;
        let (_, produced) = resampler.process_into_buffer(&input, &mut output, None)
            .map_err(|error| AppError::with_source(ErrorCode::Internal, "音频重采样失败", error))?;
        self.input.clear();
        let skip = self.delay_remaining.min(produced);
        self.delay_remaining -= skip;
        let remaining = limit.map_or(u64::MAX, |end| end.saturating_sub(self.written_frames));
        let count = (produced - skip).min(remaining.min(usize::MAX as u64) as usize);
        for index in skip..skip + count {
            let left = self.output[index * 2];
            let right = self.output[index * 2 + 1];
            if !left.is_finite() || !right.is_finite() {
                return Err(AppError::new(ErrorCode::InvalidAudio, "重采样产生无效的音频数据"));
            }
            self.write_frame(left, right)?;
        }
        Ok(())
    }

    fn finish(mut self) -> AppResult<DecodedAudio> {
        if self.input_frames == 0 {
            return Err(AppError::new(ErrorCode::InvalidAudio, "音频文件为空"));
        }
        if self.resampler.is_some() {
            let target = ((self.input_frames as u128 * OUTPUT_RATE as u128 + self.input_rate as u128 / 2)
                / self.input_rate as u128).max(1);
            let target = u64::try_from(target)
                .map_err(|error| AppError::with_source(ErrorCode::AudioLimitExceeded, "音频过长", error))?;
            // Zero-pad the last input block and, if needed, subsequent blocks so
            // that latency compensation does not discard the end of the clip.
            while self.written_frames < target {
                self.process_chunk(Some(target))?;
            }
        }
        self.writer.flush()
            .map_err(|error| AppError::with_source(ErrorCode::FileWrite, "写入音频缓存失败", error))?;
        let mut file = self.writer.into_inner()
            .map_err(|error| AppError::with_source(ErrorCode::FileWrite, "写入音频缓存失败", error.into_error()))?;
        file.seek(SeekFrom::Start(0))
            .map_err(|error| AppError::with_source(ErrorCode::FileAccess, "读取音频缓存失败", error))?;
        let frames = self.written_frames;
        let peaks = read_peaks(file, frames)?;
        Ok(DecodedAudio { frames, peaks })
    }
}

fn read_peaks(file: File, frames: u64) -> AppResult<Vec<f32>> {
    let buckets = frames.min(MAX_PEAKS as u64) as usize;
    let mut peaks = vec![0.0_f32; buckets];
    let mut reader = BufReader::new(file);
    let mut bytes = [0_u8; 8 * 1024];
    let mut position = 0_u64;
    while position < frames {
        let count = (frames - position).min(1024) as usize;
        reader.read_exact(&mut bytes[..count * 8])
            .map_err(|error| AppError::with_source(ErrorCode::FileAccess, "读取音频缓存失败", error))?;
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
#[path = "decoder_tests.rs"]
mod tests;
