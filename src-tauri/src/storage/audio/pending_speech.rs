use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::PathBuf;

use super::audio_storage::{CREATE_ERROR, MAX_PCM_BYTES, WRITE_ERROR};
use crate::error::{AppError, AppResult, ErrorCode};

const EMPTY_PCM_ERROR: &str = "流式音频没有有效的 PCM 采样";
const PCM_ALIGNMENT_ERROR: &str = "流式音频包含不完整的 PCM 采样";
const PCM_SIZE_ERROR: &str = "流式音频超出 WAV 文件大小限制";

pub struct PendingSpeechFile {
    file: Option<File>,
    part_path: PathBuf,
    final_path: PathBuf,
    pcm_bytes: u32,
    failed: bool,
    owns_part: bool,
    published: bool,
    committed: bool,
}

impl PendingSpeechFile {
    pub(super) fn new(final_path: PathBuf) -> AppResult<Self> {
        let part_path = final_path.with_extension("part");
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part_path)
            .map_err(|error| AppError::with_source(ErrorCode::FileWrite, CREATE_ERROR, error))?;
        let mut pending = Self {
            file: Some(file),
            part_path,
            final_path,
            pcm_bytes: 0,
            failed: false,
            owns_part: true,
            published: false,
            committed: false,
        };
        pending
            .file
            .as_mut()
            .expect("pending speech owns its open file")
            .write_all(&wav_header(0))
            .map_err(|error| AppError::with_source(ErrorCode::FileWrite, WRITE_ERROR, error))?;
        Ok(pending)
    }

    pub fn append(&mut self, pcm: &[u8]) -> AppResult<()> {
        if self.failed {
            return Err(AppError::new(ErrorCode::FileWrite, WRITE_ERROR));
        }
        if pcm.len() % 2 != 0 {
            self.failed = true;
            return Err(AppError::new(ErrorCode::InvalidAudio, PCM_ALIGNMENT_ERROR));
        }
        let Some(pcm_bytes) = u32::try_from(pcm.len())
            .ok()
            .and_then(|length| self.pcm_bytes.checked_add(length))
            .filter(|length| *length <= MAX_PCM_BYTES)
        else {
            self.failed = true;
            return Err(AppError::new(ErrorCode::AudioLimitExceeded, PCM_SIZE_ERROR));
        };
        if let Err(error) = self
            .file
            .as_mut()
            .expect("pending speech owns its open file")
            .write_all(pcm)
        {
            self.failed = true;
            return Err(AppError::with_source(ErrorCode::FileWrite, WRITE_ERROR, error));
        }
        self.pcm_bytes = pcm_bytes;
        Ok(())
    }

    pub fn publish(&mut self) -> AppResult<()> {
        if self.failed {
            return Err(AppError::new(ErrorCode::FileWrite, WRITE_ERROR));
        }
        if self.pcm_bytes == 0 {
            return Err(AppError::new(ErrorCode::InvalidAudio, EMPTY_PCM_ERROR));
        }
        let file = self.file.as_mut().expect("pending speech owns its open file");
        file.seek(SeekFrom::Start(0))
            .and_then(|_| file.write_all(&wav_header(self.pcm_bytes)))
            .and_then(|()| file.flush())
            .and_then(|()| file.sync_all())
            .map_err(|error| AppError::with_source(ErrorCode::FileWrite, WRITE_ERROR, error))?;
        drop(self.file.take());

        super::wav_validation::validate_path(&self.part_path)?;

        // A same-directory hard link publishes atomically without replacing any
        // existing file; portable rename would overwrite a colliding target.
        fs::hard_link(&self.part_path, &self.final_path).map_err(|error| {
            AppError::with_source(ErrorCode::FileWrite, "无法提交音频文件，请确认音频目录所在文件系统支持硬链接并检查目录权限", error)
        })?;
        self.published = true;
        fs::remove_file(&self.part_path)
            .map_err(|error| AppError::with_source(ErrorCode::FileCleanup, "无法清理临时音频文件，请检查目录权限", error))?;
        self.owns_part = false;
        Ok(())
    }

    pub fn commit(&mut self) {
        self.committed = true;
    }
}

impl Drop for PendingSpeechFile {
    fn drop(&mut self) {
        // Windows must release the writer before either path can be removed.
        drop(self.file.take());
        if !self.committed {
            if self.owns_part {
                let _ = fs::remove_file(&self.part_path);
            }
            if self.published {
                let _ = fs::remove_file(&self.final_path);
            }
        }
    }
}

fn wav_header(pcm_bytes: u32) -> [u8; 44] {
    let mut header = [0; 44];
    header[0..4].copy_from_slice(b"RIFF");
    header[4..8].copy_from_slice(&(36 + pcm_bytes).to_le_bytes());
    header[8..12].copy_from_slice(b"WAVE");
    header[12..16].copy_from_slice(b"fmt ");
    header[16..20].copy_from_slice(&16_u32.to_le_bytes());
    header[20..22].copy_from_slice(&1_u16.to_le_bytes());
    header[22..24].copy_from_slice(&1_u16.to_le_bytes());
    header[24..28].copy_from_slice(&24_000_u32.to_le_bytes());
    header[28..32].copy_from_slice(&48_000_u32.to_le_bytes());
    header[32..34].copy_from_slice(&2_u16.to_le_bytes());
    header[34..36].copy_from_slice(&16_u16.to_le_bytes());
    header[36..40].copy_from_slice(b"data");
    header[40..44].copy_from_slice(&pcm_bytes.to_le_bytes());
    header
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::audio_record::{AudioKind, AudioRecord};
    use crate::storage::audio::audio_storage::AudioStorage;

    #[test]
    fn riff32_limit_rejects_sample_without_allocating_a_giant_recording() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let storage = AudioStorage::new(directory.path().to_owned()).expect("audio storage");
        let audio_dir = storage.directory_for_kind(AudioKind::Speech).expect("audio directory");
        let file_name = "speech-limit.wav".to_owned();
        let final_path = audio_dir.join(&file_name);
        let record = AudioRecord {
            kind: AudioKind::Speech,
            id: "limit".to_owned(),
            title: "超长音频".to_owned(),
            created_at: 0,
            text: None,
            model: None,
            voice: None,
            style: None,
            path: dunce::simplified(&final_path).to_string_lossy().into_owned(),
            file_name,
            file_exists: true,
        };
        let mut pending = storage.begin_stream(&record).expect("begin stream");
        let part_path = pending.part_path.clone();
        pending.pcm_bytes = MAX_PCM_BYTES & !1;
        assert_eq!(pending.append(&[0, 0]).unwrap_err().code, ErrorCode::AudioLimitExceeded);
        assert_eq!(pending.publish().unwrap_err().code, ErrorCode::FileWrite);
        drop(pending);
        assert!(!part_path.exists());
        assert!(!final_path.exists());
        assert_eq!(fs::read_dir(audio_dir).expect("audio entries").count(), 1);
    }
}
