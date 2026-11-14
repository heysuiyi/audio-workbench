use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use crate::error::{AppError, AppResult, ErrorCode};

fn invalid() -> AppError {
    AppError::new(ErrorCode::InvalidAudio, "WAV 音频已损坏、不完整或编码不受支持，请重新生成")
}

fn read_error(error: std::io::Error) -> AppError {
    if error.kind() == std::io::ErrorKind::UnexpectedEof {
        invalid()
    } else {
        AppError::with_source(ErrorCode::FileAccess, "无法完整读取音频文件", error)
    }
}

fn wav_error(error: hound::Error) -> AppError {
    match error {
        hound::Error::IoError(error) => read_error(error),
        _ => invalid(),
    }
}

pub(super) fn validate_path(path: &Path) -> AppResult<()> {
    let file = File::open(path).map_err(read_error)?;
    validate(file)
}

/// Strict RIFF bounds plus a complete sample read: a plausible header alone
/// (or a decoder which silently stops at EOF) is not evidence of a complete WAV.
/// PCM/IEEE float, including hound-supported extensible headers, are accepted.
pub(super) fn validate(file: File) -> AppResult<()> {
    let actual = file.metadata().map_err(read_error)?.len();
    let mut source = BufReader::new(file);
    let mut riff = [0; 12];
    source.read_exact(&mut riff).map_err(read_error)?;
    let declared = u64::from(u32::from_le_bytes(riff[4..8].try_into().unwrap())) + 8;
    if &riff[..4] != b"RIFF" || &riff[8..] != b"WAVE" || declared != actual {
        return Err(invalid());
    }
    let mut position = 12_u64;
    let mut format = None;
    let mut data = None;
    while position < actual {
        if actual - position < 8 { return Err(invalid()); }
        let mut chunk = [0; 8];
        source.read_exact(&mut chunk).map_err(read_error)?;
        let size = u64::from(u32::from_le_bytes(chunk[4..].try_into().unwrap()));
        let end = position + 8 + size;
        let padded_end = end + size % 2;
        if padded_end > actual { return Err(invalid()); }
        match &chunk[..4] {
            b"fmt " => {
                if format.is_some() || data.is_some() || size < 16 { return Err(invalid()); }
                let mut fmt = [0; 16];
                source.read_exact(&mut fmt).map_err(read_error)?;
                let channels = u16::from_le_bytes(fmt[2..4].try_into().unwrap());
                let rate = u32::from_le_bytes(fmt[4..8].try_into().unwrap());
                let byte_rate = u32::from_le_bytes(fmt[8..12].try_into().unwrap());
                let align = u16::from_le_bytes(fmt[12..14].try_into().unwrap());
                let bits = u16::from_le_bytes(fmt[14..16].try_into().unwrap());
                if channels == 0 || rate == 0 || ![8, 16, 24, 32].contains(&bits)
                    || u32::from(align) != u32::from(channels) * u32::from(bits / 8)
                    || rate.checked_mul(u32::from(align)) != Some(byte_rate)
                { return Err(invalid()); }
                format = Some(align);
            }
            b"data" => {
                let align = format.ok_or_else(invalid)?;
                if data.is_some() || size == 0 || size % u64::from(align) != 0 { return Err(invalid()); }
                data = Some(size);
            }
            _ => {}
        }
        source.seek(SeekFrom::Start(padded_end)).map_err(read_error)?;
        position = padded_end;
    }
    let bytes = data.ok_or_else(invalid)?;
    source.seek(SeekFrom::Start(0)).map_err(read_error)?;
    let mut reader = hound::WavReader::new(source).map_err(wav_error)?;
    let expected = bytes / u64::from(format.ok_or_else(invalid)? / reader.spec().channels);
    let mut count = 0_u64;
    if reader.spec().sample_format == hound::SampleFormat::Float {
        for sample in reader.samples::<f32>() {
            if !sample.map_err(wav_error)?.is_finite() { return Err(invalid()); }
            count += 1;
        }
    } else {
        for sample in reader.samples::<i32>() {
            sample.map_err(wav_error)?;
            count += 1;
        }
    }
    if count != expected { return Err(invalid()); }
    Ok(())
}

#[cfg(test)]
pub(crate) fn test_wav() -> Vec<u8> {
    let mut cursor = std::io::Cursor::new(Vec::new());
    let spec = hound::WavSpec { channels: 1, sample_rate: 24_000,
        bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut writer = hound::WavWriter::new(&mut cursor, spec).unwrap();
    for sample in [0_i16, 1234, -1234, 0] { writer.write_sample(sample).unwrap(); }
    writer.finalize().unwrap();
    cursor.into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn check(bytes: &[u8]) -> AppResult<()> {
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(bytes).unwrap();
        file.rewind().unwrap();
        validate(file)
    }

    #[test]
    fn complete_pcm_and_ancillary_chunks_are_accepted() {
        let mut bytes = test_wav();
        check(&bytes).unwrap();
        bytes.extend_from_slice(b"JUNK\x01\x00\x00\x00x\x00");
        let riff_len = bytes.len() as u32 - 8;
        bytes[4..8].copy_from_slice(&riff_len.to_le_bytes());
        check(&bytes).unwrap();
    }

    #[test]
    fn truncated_riff_chunks_frames_and_invalid_format_are_rejected() {
        let original = test_wav();
        // Every possible truncation, including an intact header with missing samples.
        for length in 0..original.len() { assert!(check(&original[..length]).is_err(), "{length}"); }
        for (offset, value) in [(0, 0), (4, 0), (20, 99), (22, 0), (24, 0), (28, 0), (32, 0), (34, 7), (40, 1)] {
            let mut bytes = original.clone();
            bytes[offset] = value;
            assert!(check(&bytes).is_err(), "offset {offset}");
        }
        let mut trailing = original.clone();
        trailing.push(0);
        assert!(check(&trailing).is_err());
        let mut empty = original[..44].to_vec();
        empty[4..8].copy_from_slice(&36_u32.to_le_bytes());
        empty[40..44].copy_from_slice(&0_u32.to_le_bytes());
        assert!(check(&empty).is_err());
        let mut duplicate = original.clone();
        duplicate.extend_from_slice(&original[36..]);
        let length = duplicate.len() as u32 - 8;
        duplicate[4..8].copy_from_slice(&length.to_le_bytes());
        assert!(check(&duplicate).is_err());
    }

    #[test]
    fn finite_float_and_extensible_pcm_are_supported() {
        for (format, bits) in [(hound::SampleFormat::Float, 32), (hound::SampleFormat::Int, 24)] {
            let mut cursor = std::io::Cursor::new(Vec::new());
            let spec = hound::WavSpec { channels: 2, sample_rate: 48_000, bits_per_sample: bits, sample_format: format };
            let mut writer = hound::WavWriter::new(&mut cursor, spec).unwrap();
            for _ in 0..4 {
                if format == hound::SampleFormat::Float { writer.write_sample(0.25_f32).unwrap(); }
                else { writer.write_sample(123_i32).unwrap(); }
            }
            writer.finalize().unwrap();
            let mut bytes = cursor.into_inner();
            check(&bytes).unwrap();
            if format == hound::SampleFormat::Float {
                let end = bytes.len();
                bytes[end-4..].copy_from_slice(&f32::NAN.to_le_bytes());
                assert!(check(&bytes).is_err());
            }
        }
    }
}
