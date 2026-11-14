use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

use crate::model::audio_record::AudioKind;
use crate::error::{AppError, AppResult, ErrorCode};

use super::audio_storage::{AudioStorage, CREATE_ERROR, MAX_PCM_BYTES, UNSAFE_AUDIO_ERROR, WRITE_ERROR};

pub struct PendingEditFile {
    storage: AudioStorage,
    file: Option<File>,
    part_path: PathBuf,
    final_path: PathBuf,
    published: bool,
    committed: bool,
}

impl PendingEditFile {
    pub(super) fn new(storage: AudioStorage, final_path: PathBuf) -> AppResult<Self> {
        let part_path = final_path.with_extension("part");
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part_path)
            .map_err(|error| AppError::with_source(ErrorCode::FileWrite, CREATE_ERROR, error))?;
        Ok(Self {
            storage,
            file: Some(file),
            part_path,
            final_path,
            published: false,
            committed: false,
        })
    }

    pub fn take_file(&mut self) -> File {
        self.file.take().expect("pending edit owns its open file")
    }

    pub fn publish(&mut self, frames: u64) -> AppResult<()> {
        drop(self.file.take());
        self.storage.directory_for_kind(AudioKind::Edit)?;
        let metadata = fs::symlink_metadata(&self.part_path).map_err(|error| AppError::with_source(ErrorCode::FileWrite, WRITE_ERROR, error))?;
        if !metadata.is_file() || metadata.file_type().is_symlink()
            || fs::canonicalize(&self.part_path).map_err(|error| AppError::with_source(ErrorCode::FileWrite, WRITE_ERROR, error))? != self.part_path
        {
            return Err(AppError::new(ErrorCode::UnsafePath, UNSAFE_AUDIO_ERROR));
        }
        if frames == 0 {
            return Err(AppError::new(ErrorCode::InvalidAudio, "编辑音频没有有效的 PCM 采样"));
        }
        let data_bytes = frames.checked_mul(4)
            .filter(|bytes| *bytes <= u64::from(MAX_PCM_BYTES))
            .ok_or_else(|| AppError::new(ErrorCode::AudioLimitExceeded, "编辑音频超出 WAV 文件大小限制"))?;
        if metadata.len() != 44 + data_bytes {
            return Err(AppError::new(ErrorCode::InvalidAudio, "编辑音频文件不完整，请重新保存"));
        }
        let mut file = OpenOptions::new().read(true).write(true).open(&self.part_path)
            .map_err(|error| AppError::with_source(ErrorCode::FileWrite, WRITE_ERROR, error))?;
        let mut header = [0_u8; 44];
        file.read_exact(&mut header).map_err(|error| AppError::with_source(ErrorCode::FileWrite, WRITE_ERROR, error))?;
        let bytes = data_bytes as u32;
        if &header[0..4] != b"RIFF"
            || header[4..8] != (36 + bytes).to_le_bytes()
            || &header[8..16] != b"WAVEfmt "
            || header[16..20] != 16_u32.to_le_bytes()
            || header[20..22] != 1_u16.to_le_bytes()
            || header[22..24] != 2_u16.to_le_bytes()
            || header[24..28] != 48_000_u32.to_le_bytes()
            || header[28..32] != 192_000_u32.to_le_bytes()
            || header[32..34] != 4_u16.to_le_bytes()
            || header[34..36] != 16_u16.to_le_bytes()
            || &header[36..40] != b"data"
            || header[40..44] != bytes.to_le_bytes()
        {
            return Err(AppError::new(ErrorCode::InvalidAudio, "编辑音频文件头无效，请重新保存"));
        }
        file.seek(SeekFrom::Start(0)).map_err(|error| AppError::with_source(ErrorCode::FileWrite, WRITE_ERROR, error))?;
        {
            let reader = hound::WavReader::new(&mut file)
                .map_err(|error| AppError::with_source(ErrorCode::InvalidAudio, "编辑音频文件头无效，请重新保存", error))?;
            let spec = reader.spec();
            if spec.channels != 2 || spec.sample_rate != 48_000
                || spec.bits_per_sample != 16 || spec.sample_format != hound::SampleFormat::Int
                || u64::from(reader.duration()) != frames || u64::from(reader.len()) != frames * 2
            {
                return Err(AppError::new(ErrorCode::InvalidAudio, "编辑音频文件不完整，请重新保存"));
            }
        }
        file.sync_all().map_err(|error| AppError::with_source(ErrorCode::FileWrite, WRITE_ERROR, error))?;
        drop(file);

        super::wav_validation::validate_path(&self.part_path)?;

        fs::hard_link(&self.part_path, &self.final_path).map_err(|error| {
            AppError::with_source(ErrorCode::FileWrite, "无法提交音频文件，请确认音频目录所在文件系统支持硬链接并检查目录权限", error)
        })?;
        self.published = true;
        fs::remove_file(&self.part_path)
            .map_err(|error| AppError::with_source(ErrorCode::FileCleanup, "无法清理临时音频文件，请检查目录权限", error))?;
        Ok(())
    }

    pub fn commit(&mut self) {
        self.committed = true;
    }
}

impl Drop for PendingEditFile {
    fn drop(&mut self) {
        drop(self.file.take());
        if !self.committed {
            let _ = fs::remove_file(&self.part_path);
            if self.published {
                let _ = fs::remove_file(&self.final_path);
            }
        }
    }
}
