use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use uuid::Uuid;

use crate::model::audio_record::{AudioKind, AudioRecord};
use crate::error::{AppError, AppResult, ErrorCode};

use super::pending_edit::PendingEditFile;
use super::pending_speech::PendingSpeechFile;

const DIRECTORY_ERROR: &str = "无法访问应用音频目录，请检查目录权限";
pub(super) const CREATE_ERROR: &str = "无法创建音频文件，请检查磁盘空间和目录权限";
pub(super) const WRITE_ERROR: &str = "音频写入失败，请检查磁盘空间和目录权限";
pub(super) const UNSAFE_AUDIO_ERROR: &str = "音频路径不安全：仅可操作应用音频目录中的普通 WAV 文件";
const AUDIO_ACCESS_ERROR: &str = "无法访问音频文件，请检查文件状态和目录权限";
const EXPORT_ERROR: &str = "导出音频失败，请检查目标文件、磁盘空间和目录权限";
pub(super) const MAX_PCM_BYTES: u32 = u32::MAX - 36;

#[derive(Clone)]
pub struct AudioStorage {
    audio_dir: PathBuf,
    edits_dir: PathBuf,
}

pub struct PendingAudioFile {
    file: Option<File>,
    path: PathBuf,
    committed: bool,
    owns_file: bool,
}

impl AudioStorage {
    pub fn new(data_dir: PathBuf) -> AppResult<Self> {
        fs::create_dir_all(&data_dir).map_err(|error| AppError::with_source(ErrorCode::FileAccess, DIRECTORY_ERROR, error))?;
        let data_dir = fs::canonicalize(data_dir).map_err(|error| AppError::with_source(ErrorCode::FileAccess, DIRECTORY_ERROR, error))?;
        let audio_dir = data_dir.join("audio");
        fs::create_dir_all(&audio_dir).map_err(|error| AppError::with_source(ErrorCode::FileAccess, DIRECTORY_ERROR, error))?;
        let directory_metadata =
            fs::symlink_metadata(&audio_dir).map_err(|error| AppError::with_source(ErrorCode::FileAccess, DIRECTORY_ERROR, error))?;
        if !directory_metadata.is_dir() || directory_metadata.file_type().is_symlink() {
            return Err(AppError::new(ErrorCode::UnsafePath, "应用音频目录不能是符号链接"));
        }

        let audio_dir = fs::canonicalize(audio_dir).map_err(|error| AppError::with_source(ErrorCode::FileAccess, DIRECTORY_ERROR, error))?;
        let edits_dir = audio_dir.join("edits");
        fs::create_dir_all(&edits_dir).map_err(|error| AppError::with_source(ErrorCode::FileAccess, DIRECTORY_ERROR, error))?;
        let edits_metadata = fs::symlink_metadata(&edits_dir).map_err(|error| AppError::with_source(ErrorCode::FileAccess, DIRECTORY_ERROR, error))?;
        if !edits_metadata.is_dir() || edits_metadata.file_type().is_symlink() {
            return Err(AppError::new(ErrorCode::UnsafePath, "应用音频目录不能是符号链接"));
        }
        let canonical_edits = fs::canonicalize(&edits_dir).map_err(|error| AppError::with_source(ErrorCode::FileAccess, DIRECTORY_ERROR, error))?;
        if canonical_edits != edits_dir {
            return Err(AppError::new(ErrorCode::UnsafePath, UNSAFE_AUDIO_ERROR));
        }
        Ok(Self { audio_dir, edits_dir })
    }

    pub fn directory_for_kind(&self, kind: AudioKind) -> AppResult<&Path> {
        let directory = fs::symlink_metadata(&self.audio_dir)
            .map_err(|error| AppError::with_source(ErrorCode::FileAccess, DIRECTORY_ERROR, error))?;
        if !directory.is_dir()
            || directory.file_type().is_symlink()
            || fs::canonicalize(&self.audio_dir).map_err(|error| AppError::with_source(ErrorCode::FileAccess, DIRECTORY_ERROR, error))?
                != self.audio_dir
        {
            return Err(AppError::new(ErrorCode::UnsafePath, UNSAFE_AUDIO_ERROR));
        }
        match kind {
            AudioKind::Speech => Ok(&self.audio_dir),
            AudioKind::Edit => {
                let directory = fs::symlink_metadata(&self.edits_dir)
                    .map_err(|error| AppError::with_source(ErrorCode::FileAccess, DIRECTORY_ERROR, error))?;
                if !directory.is_dir()
                    || directory.file_type().is_symlink()
                    || fs::canonicalize(&self.edits_dir).map_err(|error| AppError::with_source(ErrorCode::FileAccess, DIRECTORY_ERROR, error))?
                        != self.edits_dir
                {
                    return Err(AppError::new(ErrorCode::UnsafePath, UNSAFE_AUDIO_ERROR));
                }
                Ok(&self.edits_dir)
            }
        }
    }

    fn record_path(&self, record: &AudioRecord) -> AppResult<PathBuf> {
        if !Self::is_wav_file_name(&record.file_name) {
            return Err(AppError::new(ErrorCode::UnsafePath, UNSAFE_AUDIO_ERROR));
        }
        Ok(self.directory_for_kind(record.kind)?.join(&record.file_name))
    }

    pub fn resolve_record(&self, record: &mut AudioRecord) -> AppResult<PathBuf> {
        let path = self.record_path(record)?;
        record.file_exists = self.audio_file_exists(&path, false)?;
        record.path = dunce::simplified(&path).to_string_lossy().into_owned();
        Ok(path)
    }

    pub fn audio_file_exists(&self, path: &Path, reject_unsafe: bool) -> AppResult<bool> {
        match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => Ok(true),
            Ok(_) if reject_unsafe => Err(AppError::new(ErrorCode::UnsafePath, UNSAFE_AUDIO_ERROR)),
            Ok(_) => Ok(false),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(AppError::with_source(ErrorCode::FileAccess, AUDIO_ACCESS_ERROR, error)),
        }
    }

    pub fn remove_audio(&self, path: &Path) -> AppResult<()> {
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(AppError::with_source(ErrorCode::FileCleanup, "无法删除音频文件，请检查文件占用和目录权限", error)),
        }
    }

    pub fn create_audio(&self, record: &AudioRecord) -> AppResult<PendingAudioFile> {
        let path = self.record_path(record)?;
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|error| AppError::with_source(ErrorCode::FileWrite, CREATE_ERROR, error))?;
        Ok(PendingAudioFile {
            file: Some(file),
            path,
            committed: false,
            owns_file: true,
        })
    }

    pub fn begin_stream(&self, record: &AudioRecord) -> AppResult<PendingSpeechFile> {
        PendingSpeechFile::new(self.record_path(record)?)
    }

    pub fn begin_edit(&self, record: &AudioRecord) -> AppResult<PendingEditFile> {
        PendingEditFile::new(self.clone(), self.record_path(record)?)
    }

    pub fn export(&self, source_path: &Path, destination: &Path) -> AppResult<()> {
        if !self.audio_file_exists(source_path, true)? {
            return Err(AppError::new(ErrorCode::AudioNotFound, "音频文件不存在，无法导出"));
        }
        if !destination.is_absolute() {
            return Err(AppError::new(ErrorCode::UnsafePath, "导出位置必须是绝对路径的 WAV 文件"));
        }
        let file_name = destination
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| Self::is_wav_file_name(name))
            .ok_or_else(|| AppError::new(ErrorCode::UnsafePath, "导出位置必须是绝对路径的 WAV 文件"))?;
        let parent = destination.parent()
            .ok_or_else(|| AppError::new(ErrorCode::UnsafePath, "导出目录不存在或无法访问"))?;
        let parent = fs::canonicalize(parent)
            .map_err(|error| AppError::with_source(ErrorCode::FileAccess, "导出目录不存在或无法访问", error))?;
        if !parent.is_dir() {
            return Err(AppError::new(ErrorCode::FileAccess, "导出目录不存在或无法访问"));
        }
        if parent.starts_with(&self.audio_dir) {
            return Err(AppError::new(ErrorCode::UnsafePath, "不能导出到应用管理的音频目录，请选择其他目录"));
        }
        let destination = parent.join(file_name);
        let mut source = File::open(source_path).map_err(|error| AppError::with_source(ErrorCode::FileAccess, AUDIO_ACCESS_ERROR, error))?;
        // Recheck after opening: never copy a known symlink or nonregular file.
        // Canonicalization also rejects a source redirected outside its owner.
        if !source
            .metadata()
            .map_err(|error| AppError::with_source(ErrorCode::FileAccess, AUDIO_ACCESS_ERROR, error))?
            .is_file()
            || !self.audio_file_exists(source_path, true)?
            || fs::canonicalize(source_path).map_err(|error| AppError::with_source(ErrorCode::FileAccess, AUDIO_ACCESS_ERROR, error))?
                != source_path
        {
            return Err(AppError::new(ErrorCode::UnsafePath, UNSAFE_AUDIO_ERROR));
        }
        let temporary_path = parent.join(format!(".audio-workbench-export-{}.tmp", Uuid::new_v4()));
        let mut temporary = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary_path)
            .map_err(|error| AppError::with_source(ErrorCode::ExportFailed, EXPORT_ERROR, error))?;
        let copied = std::io::copy(&mut source, &mut temporary)
            .and_then(|_| temporary.sync_all())
            .map_err(|error| AppError::with_source(ErrorCode::ExportFailed, EXPORT_ERROR, error));
        // Close before publication/cleanup, including on Windows.
        drop(temporary);
        drop(source);
        let published = copied.and_then(|()| {
            // The native Save dialog has confirmed replacement. Same-directory
            // rename publishes complete bytes without following a target symlink.
            fs::rename(&temporary_path, &destination).map_err(|error| AppError::with_source(ErrorCode::ExportFailed, EXPORT_ERROR, error))
        });
        if let Err(error) = published {
            if let Err(cleanup) = fs::remove_file(&temporary_path) {
                if cleanup.kind() != std::io::ErrorKind::NotFound {
                    return Err(AppError::with_source(ErrorCode::FileCleanup, "导出失败且无法清理临时文件，请检查目标目录权限", cleanup));
                }
            }
            return Err(error);
        }
        Ok(())
    }

    pub fn scan_legacy(
        &self,
        mut visit: impl FnMut(&str, &str, SystemTime) -> AppResult<()>,
    ) -> AppResult<()> {
        let entries = fs::read_dir(&self.audio_dir).map_err(|error| AppError::with_source(ErrorCode::FileAccess, DIRECTORY_ERROR, error))?;
        for entry in entries {
            let entry = entry.map_err(|error| AppError::with_source(ErrorCode::FileAccess, DIRECTORY_ERROR, error))?;
            let file_type = entry.file_type().map_err(|error| AppError::with_source(ErrorCode::FileAccess, DIRECTORY_ERROR, error))?;
            if !file_type.is_file() || file_type.is_symlink() {
                continue;
            }
            let path = entry.path();
            if !path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("wav"))
            {
                continue;
            }
            let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let Some(title) = path.file_stem().and_then(|name| name.to_str()) else {
                continue;
            };
            let metadata = entry.metadata().map_err(|error| AppError::with_source(ErrorCode::FileAccess, DIRECTORY_ERROR, error))?;
            let created_at = metadata
                .created()
                .or_else(|_| metadata.modified())
                .map_err(|error| AppError::with_source(ErrorCode::FileAccess, "无法读取现有音频文件的时间", error))?;
            visit(file_name, title, created_at)?;
        }
        Ok(())
    }

    fn is_wav_file_name(file_name: &str) -> bool {
        // Reject Windows separators and alternate data streams on every platform.
        if file_name.contains(['/', '\\', ':']) {
            return false;
        }
        let path = Path::new(file_name);
        let mut components = path.components();
        matches!(components.next(), Some(Component::Normal(_)))
            && components.next().is_none()
            && path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("wav"))
    }
}

impl PendingAudioFile {
    pub fn write(&mut self, audio: &[u8]) -> AppResult<()> {
        let mut file = self.file.take().expect("pending audio owns its open file");
        let result = file
            .write_all(audio)
            .and_then(|()| file.sync_all())
            .map_err(|error| AppError::with_source(ErrorCode::FileWrite, WRITE_ERROR, error));
        drop(file);
        result
    }

    pub fn rollback(&mut self) -> AppResult<()> {
        drop(self.file.take());
        if self.owns_file && !self.committed {
            fs::remove_file(&self.path)
                .map_err(|error| AppError::with_source(ErrorCode::FileCleanup, "保存失败且无法清理新音频文件，请检查目录权限", error))?;
            self.owns_file = false;
        }
        Ok(())
    }

    pub fn commit(&mut self) {
        self.committed = true;
    }
}

impl Drop for PendingAudioFile {
    fn drop(&mut self) {
        drop(self.file.take());
        if self.owns_file && !self.committed {
            let _ = fs::remove_file(&self.path);
        }
    }
}
