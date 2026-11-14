use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

use uuid::Uuid;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::model::audio_edit::{AudioSource, EditClip, PreviewResult};

use super::decoder::decode_audio;
use super::renderer::{MAX_WAV_FRAMES, RenderClip};

const SESSION_ERROR: &str = "无法访问音频编辑会话，请检查音频目录权限";
const CLOSED_ERROR: &str = "音频编辑会话已关闭";
const SOURCE_ERROR: &str = "找不到该音频素材，请重新导入";
const LOCK_ERROR: &str = "无法访问音频编辑会话";

// The session is removed only after all ongoing imports and acquired sources
// have finished. It never owns, or cleans up, another instance's directory.
struct CleanupSignal {
    finished: Mutex<bool>,
    changed: Condvar,
}

struct SessionDirectory {
    path: PathBuf,
    cleanup: Arc<CleanupSignal>,
}

impl Drop for SessionDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
        if let Ok(mut finished) = self.cleanup.finished.lock() {
            *finished = true;
            self.cleanup.changed.notify_all();
        }
    }
}

// A distinct directory makes cleanup safe even if opening the PCM cache fails:
// no colliding or pre-existing file can be removed by this import.
pub(super) struct SourceCache {
    directory: PathBuf,
    path: PathBuf,
    frames: u64,
    _session: Arc<SessionDirectory>,
}

impl SourceCache {
    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    pub(super) fn frames(&self) -> u64 {
        self.frames
    }
}

impl Drop for SourceCache {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

struct PreviewFile {
    path: PathBuf,
    _session: Arc<SessionDirectory>,
}

impl Drop for PreviewFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub(super) struct PendingSource {
    source: AudioSource,
    cache: Arc<SourceCache>,
}

pub(super) struct PendingPreview {
    id: String,
    preview: PreviewFile,
}

pub(super) struct PreparedRender {
    clips: Vec<RenderClip>,
    _caches: Vec<Arc<SourceCache>>,
    session: Arc<SessionDirectory>,
    frames: u64,
}

impl PreparedRender {
    pub(super) fn clips(&self) -> &[RenderClip] {
        &self.clips
    }

    pub(super) fn frames(&self) -> u64 {
        self.frames
    }

    pub(super) fn create_preview(&self) -> AppResult<(PendingPreview, File)> {
        let (id, preview, file) = create_preview(Arc::clone(&self.session))?;
        Ok((PendingPreview { id, preview }, file))
    }
}

#[derive(Default)]
struct Sources {
    closed: bool,
    session: Option<Arc<SessionDirectory>>,
    by_id: HashMap<String, Arc<SourceCache>>,
    previews: HashMap<String, PreviewFile>,
}

pub(super) struct EditSession {
    cleanup: Arc<CleanupSignal>,
    sources: Mutex<Sources>,
}

impl EditSession {
    pub(super) fn acquire_source(&self, id: &str) -> AppResult<Arc<SourceCache>> {
        self.sources.lock().map_err(|_| AppError::new(ErrorCode::Internal, LOCK_ERROR))?
            .by_id.get(id).cloned().ok_or_else(|| AppError::new(ErrorCode::SourceNotFound, SOURCE_ERROR))
    }

    // Persisted identity belongs to the project. Each reopen gets a new session/cache ID.
    pub(super) fn restore_cache(&self, path: &Path, descriptor: &AudioSource) -> AppResult<AudioSource> {
        let session = {
            let sources = self.sources.lock().map_err(|_| AppError::new(ErrorCode::Internal, LOCK_ERROR))?;
            if sources.closed { return Err(AppError::new(ErrorCode::SessionClosed, CLOSED_ERROR)); }
            sources.session.clone().ok_or_else(|| AppError::new(ErrorCode::SessionClosed, CLOSED_ERROR))?
        };
        let directory = create_unique_directory(&session.path)?;
        let id = Uuid::new_v4().to_string();
        let cache = SourceCache { path: directory.join(format!("{id}.pcm")), directory,
            frames: descriptor.frames, _session: session };
        fs::copy(path, &cache.path).map_err(|error| AppError::with_source(ErrorCode::FileAccess, "无法恢复工程素材", error))?;
        self.register_source(PendingSource { source: AudioSource { id, ..descriptor.clone() }, cache: Arc::new(cache) })
    }

    pub(super) fn new(data_dir: PathBuf) -> AppResult<Self> {
        let data_dir = fs::canonicalize(data_dir)
            .map_err(|error| AppError::with_source(ErrorCode::FileAccess, SESSION_ERROR, error))?;
        let audio_dir = data_dir.join("audio");
        validate_directory(&audio_dir)?;
        let editing_dir = audio_dir.join(".editing");
        match fs::create_dir(&editing_dir) {
            Ok(()) => (),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => (),
            Err(error) => return Err(AppError::with_source(ErrorCode::FileWrite, SESSION_ERROR, error)),
        }
        validate_directory(&editing_dir)?;
        let path = create_unique_directory(&editing_dir)?;
        let cleanup = Arc::new(CleanupSignal {
            finished: Mutex::new(false),
            changed: Condvar::new(),
        });
        Ok(Self {
            cleanup: Arc::clone(&cleanup),
            sources: Mutex::new(Sources {
                closed: false,
                session: Some(Arc::new(SessionDirectory { path, cleanup })),
                by_id: HashMap::new(),
                previews: HashMap::new(),
            }),
        })
    }

    pub(super) fn decode_source(&self, path: &Path, name: String) -> AppResult<PendingSource> {
        let session = {
            let sources = self.sources.lock().map_err(|_| AppError::new(ErrorCode::Internal, LOCK_ERROR))?;
            if sources.closed {
                return Err(AppError::new(ErrorCode::SessionClosed, CLOSED_ERROR));
            }
            sources.session.clone().ok_or_else(|| AppError::new(ErrorCode::SessionClosed, CLOSED_ERROR))?
        };
        let directory = create_unique_directory(&session.path)?;
        let id = directory.file_name().and_then(|name| name.to_str())
            .ok_or_else(|| AppError::new(ErrorCode::Internal, LOCK_ERROR))?.to_owned();
        let mut cache = SourceCache {
            path: directory.join(format!("{id}.pcm")),
            directory,
            frames: 0,
            _session: session,
        };
        let decoded = decode_audio(path, &cache.path)?;
        cache.frames = decoded.frames;
        let source = AudioSource { id, name, frames: decoded.frames, peaks: decoded.peaks };
        Ok(PendingSource { source, cache: Arc::new(cache) })
    }

    pub(super) fn register_source(&self, pending: PendingSource) -> AppResult<AudioSource> {
        let PendingSource { source, cache } = pending;
        let mut sources = self.sources.lock().map_err(|_| AppError::new(ErrorCode::Internal, LOCK_ERROR))?;
        if sources.closed {
            return Err(AppError::new(ErrorCode::SessionClosed, CLOSED_ERROR));
        }
        sources.by_id.insert(source.id.clone(), cache);
        Ok(source)
    }

    // Acquire all cache owners under one lock before starting a blocking render.
    pub(super) fn prepare_render(&self, clips: &[EditClip]) -> AppResult<PreparedRender> {
        if clips.is_empty() {
            return Err(AppError::new(ErrorCode::InvalidInput, "没有可渲染的音频片段"));
        }
        let sources = self.sources.lock().map_err(|_| AppError::new(ErrorCode::Internal, LOCK_ERROR))?;
        if sources.closed {
            return Err(AppError::new(ErrorCode::SessionClosed, CLOSED_ERROR));
        }
        let session = sources.session.clone().ok_or_else(|| AppError::new(ErrorCode::SessionClosed, CLOSED_ERROR))?;
        let mut ids = HashSet::with_capacity(clips.len());
        let mut rendered = Vec::with_capacity(clips.len());
        let mut caches = Vec::with_capacity(clips.len());
        let mut frames = 0_u64;
        for clip in clips {
            if clip.id.trim().is_empty() || !ids.insert(&clip.id) {
                return Err(AppError::new(ErrorCode::InvalidInput, "音频片段标识无效或重复"));
            }
            let cache = sources.by_id.get(&clip.source_id)
                .cloned().ok_or_else(|| AppError::new(ErrorCode::SourceNotFound, SOURCE_ERROR))?;
            if clip.start_frame >= clip.end_frame || clip.end_frame > cache.frames()
                || clip.end_frame > 9_007_199_254_740_991
            {
                return Err(AppError::new(ErrorCode::InvalidInput, "音频片段的起止范围无效"));
            }
            if !clip.gain.is_finite() || !(0.0..=2.0).contains(&clip.gain) {
                return Err(AppError::new(ErrorCode::InvalidInput, "音频片段的音量必须在 0 到 2 之间"));
            }
            let end = clip.offset_frame.checked_add(clip.end_frame - clip.start_frame)
                .filter(|end| *end <= MAX_WAV_FRAMES)
                .ok_or_else(|| AppError::new(ErrorCode::AudioLimitExceeded, "音频时间线超出 WAV 文件大小限制"))?;
            frames = frames.max(end);
            rendered.push(RenderClip {
                path: cache.path().to_owned(),
                source_frames: cache.frames(),
                start_frame: clip.start_frame,
                end_frame: clip.end_frame,
                offset_frame: clip.offset_frame,
                gain: clip.gain as f32,
                fade_in_frames: clip.fade_in_frames,
                fade_out_frames: clip.fade_out_frames,
            });
            caches.push(cache);
        }
        Ok(PreparedRender { clips: rendered, _caches: caches, session, frames })
    }

    pub(super) fn register_preview(&self, pending: PendingPreview, clipped: bool) -> AppResult<PreviewResult> {
        let PendingPreview { id, preview } = pending;
        let path = dunce::simplified(&preview.path).to_string_lossy().into_owned();
        let mut sources = self.sources.lock().map_err(|_| AppError::new(ErrorCode::Internal, LOCK_ERROR))?;
        if sources.closed {
            return Err(AppError::new(ErrorCode::SessionClosed, CLOSED_ERROR));
        }
        sources.previews.insert(id.clone(), preview);
        Ok(PreviewResult { preview_id: id, path, clipped })
    }

    pub(super) fn release_preview(&self, id: &str) -> AppResult<()> {
        let preview = self.sources.lock().map_err(|_| AppError::new(ErrorCode::Internal, LOCK_ERROR))?
            .previews.remove(id)
            .ok_or_else(|| AppError::new(ErrorCode::PreviewNotFound, "找不到该试听文件或试听已释放"))?;
        drop(preview);
        Ok(())
    }

    pub(super) fn release_source(&self, id: &str) -> AppResult<()> {
        let cache = self.sources.lock().map_err(|_| AppError::new(ErrorCode::Internal, LOCK_ERROR))?.by_id.remove(id);
        drop(cache);
        Ok(())
    }

    pub(super) fn shutdown(&self) {
        let mut sources = self.sources.lock().unwrap_or_else(|error| error.into_inner());
        sources.closed = true;
        sources.by_id.clear();
        sources.previews.clear();
        sources.session.take();
    }

    // Tauri exits the process directly after closing its windows. Wait for any
    // in-flight decode/render owners so their cleanup runs before that exit.
    pub(super) fn shutdown_and_wait(&self) {
        self.shutdown();
        if let Ok(mut finished) = self.cleanup.finished.lock() {
            while !*finished {
                match self.cleanup.changed.wait(finished) {
                    Ok(next) => finished = next,
                    Err(_) => return,
                }
            }
        }
    }
}

fn validate_directory(path: &Path) -> AppResult<()> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| AppError::with_source(ErrorCode::FileAccess, SESSION_ERROR, error))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink()
        || fs::canonicalize(path)
            .map_err(|error| AppError::with_source(ErrorCode::FileAccess, SESSION_ERROR, error))? != path
    {
        return Err(AppError::new(ErrorCode::UnsafePath, "音频编辑目录不安全或不可用"));
    }
    Ok(())
}

fn create_unique_directory(parent: &Path) -> AppResult<PathBuf> {
    for _ in 0..10 {
        let path = parent.join(Uuid::new_v4().to_string());
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(AppError::with_source(ErrorCode::FileWrite, SESSION_ERROR, error)),
        }
    }
    Err(AppError::new(ErrorCode::FileWrite, SESSION_ERROR))
}

fn create_preview(session: Arc<SessionDirectory>) -> AppResult<(String, PreviewFile, File)> {
    validate_directory(&session.path)?;
    for _ in 0..10 {
        let id = Uuid::new_v4().to_string();
        let path = session.path.join(format!("preview-{id}.wav"));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((id, PreviewFile { path, _session: session }, file)),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(AppError::with_source(ErrorCode::FileWrite, SESSION_ERROR, error)),
        }
    }
    Err(AppError::new(ErrorCode::FileWrite, SESSION_ERROR))
}

#[cfg(test)]
#[path = "edit_session_tests.rs"]
mod tests;
