use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::audio_edit_decode::decode_audio;
use crate::audio_edit_render::{MAX_WAV_FRAMES, RenderClip, render_audio_into};
use crate::history::{AudioKind, AudioRecord, HistoryStore};

const SESSION_ERROR: &str = "无法访问音频编辑会话，请检查音频目录权限";
const CLOSED_ERROR: &str = "音频编辑会话已关闭";
const SOURCE_ERROR: &str = "找不到该音频素材，请重新导入";
const TASK_ERROR: &str = "音频导入任务异常结束";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AudioSource {
    pub id: String,
    pub name: String,
    pub frames: u64,
    pub peaks: Vec<f32>,
}

#[derive(Debug, Serialize)]
pub(crate) struct ImportError {
    pub name: String,
    pub message: String,
}

#[derive(Default, Debug, Serialize)]
pub(crate) struct ImportResult {
    pub sources: Vec<AudioSource>,
    pub errors: Vec<ImportError>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EditClip {
    pub id: String,
    pub source_id: String,
    pub start_frame: u64,
    pub end_frame: u64,
    pub offset_frame: u64,
    pub gain: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PreviewResult {
    pub preview_id: String,
    pub path: String,
    pub clipped: bool,
}

#[derive(Debug, Serialize)]
pub(crate) struct SaveResult {
    pub record: AudioRecord,
    pub clipped: bool,
}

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
pub(crate) struct SourceCache {
    directory: PathBuf,
    path: PathBuf,
    frames: u64,
    _session: Arc<SessionDirectory>,
}

impl SourceCache {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn frames(&self) -> u64 {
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

struct PreparedRender {
    clips: Vec<RenderClip>,
    _caches: Vec<Arc<SourceCache>>,
    session: Arc<SessionDirectory>,
    frames: u64,
}

#[derive(Default)]
struct Sources {
    closed: bool,
    session: Option<Arc<SessionDirectory>>,
    by_id: HashMap<String, Arc<SourceCache>>,
    previews: HashMap<String, PreviewFile>,
}

struct ServiceInner {
    cleanup: Arc<CleanupSignal>,
    history: HistoryStore,
    sources: Mutex<Sources>,
}

#[derive(Clone)]
pub(crate) struct AudioEditService {
    inner: Arc<ServiceInner>,
}

// If the awaiting IPC request is cancelled, dropping the blocking task's
// unclaimed result also releases its registered temporary WAV.
struct PendingPreviewResult {
    service: AudioEditService,
    result: Option<PreviewResult>,
}

impl PendingPreviewResult {
    fn claim(mut self) -> PreviewResult {
        self.result.take().expect("preview result is claimed once")
    }
}

impl Drop for PendingPreviewResult {
    fn drop(&mut self) {
        if let Some(result) = &self.result {
            let _ = self.service.release_preview(&result.preview_id);
        }
    }
}

impl AudioEditService {
    pub(crate) fn new(data_dir: PathBuf) -> Result<Self, String> {
        // HistoryStore initializes and validates the managed audio directory.
        let history = HistoryStore::new(data_dir.clone())?;
        let data_dir = fs::canonicalize(data_dir).map_err(|_| SESSION_ERROR.to_owned())?;
        let audio_dir = data_dir.join("audio");
        validate_directory(&audio_dir)?;
        let editing_dir = audio_dir.join(".editing");
        match fs::create_dir(&editing_dir) {
            Ok(()) => (),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => (),
            Err(_) => return Err(SESSION_ERROR.to_owned()),
        }
        validate_directory(&editing_dir)?;
        let path = create_unique_directory(&editing_dir)?;
        let cleanup = Arc::new(CleanupSignal {
            finished: Mutex::new(false),
            changed: Condvar::new(),
        });
        Ok(Self {
            inner: Arc::new(ServiceInner {
                cleanup: Arc::clone(&cleanup),
                history,
                sources: Mutex::new(Sources {
                    closed: false,
                    session: Some(Arc::new(SessionDirectory { path, cleanup })),
                    by_id: HashMap::new(),
                    previews: HashMap::new(),
                }),
            }),
        })
    }

    // Paths are selected by the native dialog, never deserialized from IPC.
    pub(crate) async fn import_files(&self, paths: Vec<PathBuf>) -> Result<ImportResult, String> {
        let service = self.clone();
        let pending = tokio::task::spawn_blocking(move || {
            paths.into_iter().map(|path| {
                let name = file_name(&path);
                let decoded = service.decode_source(&path, name.clone());
                (name, decoded)
            }).collect::<Vec<_>>()
        }).await.map_err(|_| TASK_ERROR.to_owned())?;
        let mut result = ImportResult::default();
        for (name, decoded) in pending {
            match decoded.and_then(|source| self.register(source)) {
                Ok(source) => result.sources.push(source),
                Err(message) => result.errors.push(ImportError { name, message }),
            }
        }
        Ok(result)
    }

    pub(crate) async fn import_history(
        &self,
        kind: AudioKind,
        id: String,
    ) -> Result<AudioSource, String> {
        let service = self.clone();
        let pending = tokio::task::spawn_blocking(move || {
            let record = service.inner.history.get(kind, &id)?;
            let path = service.inner.history.audio_path(kind, &id)?;
            service.decode_source(&path, record.title)
        })
        .await
        .map_err(|_| TASK_ERROR.to_owned())??;
        self.register(pending)
    }

    fn decode_source(&self, path: &Path, name: String) -> Result<(AudioSource, Arc<SourceCache>), String> {
        let session = {
            let sources = self.inner.sources.lock().map_err(|_| SESSION_ERROR.to_owned())?;
            if sources.closed {
                return Err(CLOSED_ERROR.to_owned());
            }
            sources.session.clone().ok_or_else(|| CLOSED_ERROR.to_owned())?
        };
        let directory = create_unique_directory(&session.path)?;
        let id = directory.file_name().and_then(|name| name.to_str())
            .ok_or_else(|| SESSION_ERROR.to_owned())?.to_owned();
        let mut cache = SourceCache {
            path: directory.join(format!("{id}.pcm")),
            directory,
            frames: 0,
            _session: session,
        };
        let decoded = decode_audio(path, &cache.path)?;
        cache.frames = decoded.frames;
        let source = AudioSource { id, name, frames: decoded.frames, peaks: decoded.peaks };
        Ok((source, Arc::new(cache)))
    }

    fn register(&self, pending: (AudioSource, Arc<SourceCache>)) -> Result<AudioSource, String> {
        let (source, cache) = pending;
        let mut sources = self.inner.sources.lock().map_err(|_| SESSION_ERROR.to_owned())?;
        if sources.closed {
            return Err(CLOSED_ERROR.to_owned());
        }
        sources.by_id.insert(source.id.clone(), cache);
        Ok(source)
    }

    #[cfg(test)]
    fn acquire_source(&self, id: &str) -> Result<Arc<SourceCache>, String> {
        let sources = self.inner.sources.lock().map_err(|_| SESSION_ERROR.to_owned())?;
        if sources.closed {
            return Err(CLOSED_ERROR.to_owned());
        }
        sources.by_id.get(id).cloned().ok_or_else(|| SOURCE_ERROR.to_owned())
    }

    // Acquire all cache owners under one lock before starting a blocking render.
    fn prepare_render(&self, clips: &[EditClip]) -> Result<PreparedRender, String> {
        if clips.is_empty() {
            return Err("没有可渲染的音频片段".to_owned());
        }
        let sources = self.inner.sources.lock().map_err(|_| SESSION_ERROR.to_owned())?;
        if sources.closed {
            return Err(CLOSED_ERROR.to_owned());
        }
        let session = sources.session.clone().ok_or_else(|| CLOSED_ERROR.to_owned())?;
        let mut ids = HashSet::with_capacity(clips.len());
        let mut rendered = Vec::with_capacity(clips.len());
        let mut caches = Vec::with_capacity(clips.len());
        let mut frames = 0_u64;
        for clip in clips {
            if clip.id.trim().is_empty() || !ids.insert(&clip.id) {
                return Err("音频片段标识无效或重复".to_owned());
            }
            let cache = sources.by_id.get(&clip.source_id)
                .cloned().ok_or_else(|| SOURCE_ERROR.to_owned())?;
            if clip.start_frame >= clip.end_frame || clip.end_frame > cache.frames()
                || clip.end_frame > 9_007_199_254_740_991
            {
                return Err("音频片段的起止范围无效".to_owned());
            }
            if !clip.gain.is_finite() || !(0.0..=2.0).contains(&clip.gain) {
                return Err("音频片段的音量必须在 0 到 2 之间".to_owned());
            }
            let end = clip.offset_frame.checked_add(clip.end_frame - clip.start_frame)
                .filter(|end| *end <= MAX_WAV_FRAMES)
                .ok_or_else(|| "音频时间线超出 WAV 文件大小限制".to_owned())?;
            frames = frames.max(end);
            rendered.push(RenderClip {
                path: cache.path().to_owned(),
                source_frames: cache.frames(),
                start_frame: clip.start_frame,
                end_frame: clip.end_frame,
                offset_frame: clip.offset_frame,
                gain: clip.gain as f32,
            });
            caches.push(cache);
        }
        Ok(PreparedRender { clips: rendered, _caches: caches, session, frames })
    }

    pub(crate) async fn render_preview(&self, clips: Vec<EditClip>) -> Result<PreviewResult, String> {
        let PreparedRender { clips, _caches: caches, session, .. } = self.prepare_render(&clips)?;
        let service = self.clone();
        let pending = tokio::task::spawn_blocking(move || {
            let _caches = caches;
            let (id, preview, file) = create_preview(session)?;
            let clipped = render_audio_into(&clips, file)?;
            let path = dunce::simplified(&preview.path).to_string_lossy().into_owned();
            let mut sources = service.inner.sources.lock().map_err(|_| SESSION_ERROR.to_owned())?;
            if sources.closed {
                return Err(CLOSED_ERROR.to_owned());
            }
            sources.previews.insert(id.clone(), preview);
            drop(sources);
            Ok(PendingPreviewResult {
                service,
                result: Some(PreviewResult { preview_id: id, path, clipped }),
            })
        }).await.map_err(|_| "音频试听任务异常结束".to_owned())??;
        Ok(pending.claim())
    }

    pub(crate) fn release_preview(&self, id: &str) -> Result<(), String> {
        let preview = self.inner.sources.lock().map_err(|_| SESSION_ERROR.to_owned())?
            .previews.remove(id)
            .ok_or_else(|| "找不到该试听文件或试听已释放".to_owned())?;
        drop(preview);
        Ok(())
    }

    pub(crate) async fn save_edit(&self, clips: Vec<EditClip>) -> Result<SaveResult, String> {
        let PreparedRender { clips, _caches: caches, session, frames } = self.prepare_render(&clips)?;
        let history = self.inner.history.clone();
        tokio::task::spawn_blocking(move || {
            let _owners = (caches, session);
            let mut pending = history.begin_edit()?;
            let clipped = render_audio_into(&clips, pending.take_file())?;
            let record = pending.finish(frames)?;
            Ok(SaveResult { record, clipped })
        }).await.map_err(|_| "音频保存任务异常结束".to_owned())?
    }

    pub(crate) fn release_source(&self, id: &str) -> Result<(), String> {
        let cache = self.inner.sources.lock().map_err(|_| SESSION_ERROR.to_owned())?.by_id.remove(id);
        drop(cache);
        Ok(())
    }

    pub(crate) fn shutdown(&self) {
        let mut sources = self.inner.sources.lock().unwrap_or_else(|error| error.into_inner());
        sources.closed = true;
        sources.by_id.clear();
        sources.previews.clear();
        sources.session.take();
    }

    // Tauri exits the process directly after closing its windows. Wait for any
    // in-flight decode/render owners so their cleanup runs before that exit.
    pub(crate) fn shutdown_and_wait(&self) {
        self.shutdown();
        if let Ok(mut finished) = self.inner.cleanup.finished.lock() {
            while !*finished {
                match self.inner.cleanup.changed.wait(finished) {
                    Ok(next) => finished = next,
                    Err(_) => return,
                }
            }
        }
    }
}

fn validate_directory(path: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path).map_err(|_| SESSION_ERROR.to_owned())?;
    if !metadata.is_dir() || metadata.file_type().is_symlink()
        || fs::canonicalize(path).map_err(|_| SESSION_ERROR.to_owned())? != path
    {
        return Err("音频编辑目录不安全或不可用".to_owned());
    }
    Ok(())
}

fn create_unique_directory(parent: &Path) -> Result<PathBuf, String> {
    for _ in 0..10 {
        let path = parent.join(Uuid::new_v4().to_string());
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(_) => return Err(SESSION_ERROR.to_owned()),
        }
    }
    Err(SESSION_ERROR.to_owned())
}

fn create_preview(session: Arc<SessionDirectory>) -> Result<(String, PreviewFile, File), String> {
    validate_directory(&session.path)?;
    for _ in 0..10 {
        let id = Uuid::new_v4().to_string();
        let path = session.path.join(format!("preview-{id}.wav"));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((id, PreviewFile { path, _session: session }, file)),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(_) => return Err(SESSION_ERROR.to_owned()),
        }
    }
    Err(SESSION_ERROR.to_owned())
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty()).unwrap_or_else(|| "音频文件".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(path: &Path) {
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, spec).expect("fixture WAV");
        for _ in 0..480 {
            writer.write_sample(8192_i16).expect("left sample");
            writer.write_sample(-8192_i16).expect("right sample");
        }
        writer.finalize().expect("complete fixture");
    }

    fn clip(source: &AudioSource, id: &str) -> EditClip {
        EditClip {
            id: id.to_owned(),
            source_id: source.id.clone(),
            start_frame: 20,
            end_frame: 120,
            offset_frame: 10,
            gain: 1.0,
        }
    }

    #[tokio::test]
    async fn previews_and_distinct_saves_share_real_renderer_and_are_session_owned() {
        let temp = tempfile::tempdir().expect("temp directory");
        let original = temp.path().join("source.wav");
        wav(&original);
        let original_bytes = fs::read(&original).expect("source bytes");
        let data = temp.path().join("data");
        let first = AudioEditService::new(data.clone()).expect("first session");
        let second = AudioEditService::new(data.clone()).expect("second session");
        let source = first.import_files(vec![original.clone()]).await.expect("import").sources.remove(0);
        let mut a = clip(&source, "a");
        let mut b = clip(&source, "b");
        a.gain = 2.0;
        b.gain = 2.0;
        let clips = vec![a, b, clip(&source, "c")];
        let preview = first.render_preview(clips.clone()).await.expect("preview");
        assert!(preview.clipped);
        let preview_path = PathBuf::from(&preview.path);
        assert!(preview_path.is_file());
        assert!(second.release_preview(&preview.preview_id).is_err());
        assert!(first.release_preview("../source.wav").is_err());
        let preview_bytes = fs::read(&preview_path).expect("preview bytes");
        let mut reader = hound::WavReader::open(&preview_path).expect("preview WAV");
        assert_eq!(reader.duration(), 110);
        let samples = reader.samples::<i16>().collect::<Result<Vec<_>, _>>().expect("samples");
        assert!(samples[..20].iter().all(|sample| *sample == 0));
        assert!(samples[20..].chunks_exact(2).all(|pair| pair == [i16::MAX, i16::MIN]));
        drop(reader);

        let saved = first.save_edit(clips.clone()).await.expect("save");
        let saved_again = first.save_edit(clips.clone()).await.expect("save again");
        assert!(saved.clipped && saved_again.clipped);
        assert_ne!(saved.record.id, saved_again.record.id);
        assert_ne!(saved.record.path, saved_again.record.path);
        assert_eq!(fs::read(&saved.record.path).expect("saved WAV"), preview_bytes);
        assert_eq!(fs::read(&saved_again.record.path).expect("second WAV"), preview_bytes);
        assert_eq!(fs::read(&original).expect("unchanged source"), original_bytes);
        let history = HistoryStore::new(data).expect("history");
        assert!(history.list(AudioKind::Speech).expect("speech history").is_empty());
        assert_eq!(history.list(AudioKind::Edit).expect("edit history").len(), 2);
        first.release_preview(&preview.preview_id).expect("release preview");
        assert!(!preview_path.exists());
        assert!(first.release_preview(&preview.preview_id).is_err());
        let remaining = first.render_preview(clips).await.expect("remaining preview");
        let remaining_path = PathBuf::from(remaining.path);
        let first_dir = first.inner.sources.lock().expect("sources").session.as_ref().expect("session").path.clone();
        let second_dir = second.inner.sources.lock().expect("sources").session.as_ref().expect("session").path.clone();
        first.shutdown_and_wait();
        assert!(!remaining_path.exists());
        assert!(!first_dir.exists());
        assert!(second_dir.exists());
        second.shutdown_and_wait();
    }

    #[tokio::test]
    async fn malformed_clips_never_create_preview_or_history() {
        let temp = tempfile::tempdir().expect("temp directory");
        let original = temp.path().join("source.wav");
        wav(&original);
        let service = AudioEditService::new(temp.path().join("data")).expect("service");
        let source = service.import_files(vec![original]).await.expect("import").sources.remove(0);
        let good = clip(&source, "valid");
        let mut missing = good.clone();
        missing.source_id = "../source.wav".to_owned();
        let mut empty_id = good.clone();
        empty_id.id.clear();
        let mut reversed = good.clone();
        reversed.start_frame = reversed.end_frame;
        let mut beyond_source = good.clone();
        beyond_source.end_frame = source.frames + 1;
        let mut beyond_wav = good.clone();
        beyond_wav.offset_frame = MAX_WAV_FRAMES;
        let mut infinite = good.clone();
        infinite.gain = f64::INFINITY;
        let mut too_loud = good.clone();
        too_loud.gain = 2.000_000_000_1;
        let mut negative_gain = good.clone();
        negative_gain.gain = -0.1;
        let invalid = vec![
            vec![], vec![missing], vec![empty_id], vec![reversed], vec![beyond_source],
            vec![beyond_wav], vec![infinite], vec![too_loud], vec![negative_gain],
            vec![good.clone(), good],
        ];
        for clips in invalid {
            assert!(service.render_preview(clips.clone()).await.is_err());
            assert!(service.save_edit(clips).await.is_err());
        }
        assert!(service.inner.sources.lock().expect("sources").previews.is_empty());
        assert!(service.inner.history.list(AudioKind::Edit).expect("history").is_empty());
        assert_eq!(fs::read_dir(temp.path().join("data/audio/edits")).expect("edit directory").count(), 0);
        assert!(serde_json::from_str::<EditClip>(r#"{"id":"x","sourceId":"y","startFrame":-1,"endFrame":2,"offsetFrame":0,"gain":1}"#).is_err());
        assert!(serde_json::from_str::<EditClip>(r#"{"id":"x","sourceId":"y","startFrame":0.5,"endFrame":2,"offsetFrame":0,"gain":1}"#).is_err());
        service.shutdown_and_wait();
    }

    #[tokio::test]
    async fn render_failure_removes_preview_and_save_part() {
        use std::io::{Seek, SeekFrom, Write};
        let temp = tempfile::tempdir().expect("temp directory");
        let original = temp.path().join("source.wav");
        wav(&original);
        let service = AudioEditService::new(temp.path().join("data")).expect("service");
        let source = service.import_files(vec![original]).await.expect("import").sources.remove(0);
        let cache = service.acquire_source(&source.id).expect("cache");
        let session = cache._session.path.clone();
        let mut file = OpenOptions::new().write(true).open(cache.path()).expect("open cache");
        file.seek(SeekFrom::Start(20 * 8)).expect("selected frame");
        file.write_all(&f32::NAN.to_le_bytes()).expect("corrupt sample");
        drop(file);
        drop(cache);
        let clips = vec![clip(&source, "clip")];
        assert!(service.render_preview(clips.clone()).await.is_err());
        assert!(service.save_edit(clips).await.is_err());
        assert!(service.inner.sources.lock().expect("sources").previews.is_empty());
        assert!(!fs::read_dir(session).expect("session").any(|entry| {
            entry.expect("session entry").path().extension().is_some_and(|ext| ext == "wav")
        }));
        assert_eq!(fs::read_dir(temp.path().join("data/audio/edits")).expect("edits").count(), 0);
        assert!(service.inner.history.list(AudioKind::Edit).expect("history").is_empty());
        service.shutdown_and_wait();
    }

    #[test]
    fn unclaimed_preview_result_releases_its_wav() {
        let temp = tempfile::tempdir().expect("temp directory");
        let service = AudioEditService::new(temp.path().join("data")).expect("service");
        let session = service.inner.sources.lock().expect("sources").session.clone().expect("session");
        let (id, preview, file) = create_preview(session).expect("preview");
        drop(file);
        let path = preview.path.clone();
        service.inner.sources.lock().expect("sources").previews.insert(id.clone(), preview);
        let pending = PendingPreviewResult {
            service: service.clone(),
            result: Some(PreviewResult { preview_id: id, path: String::new(), clipped: false }),
        };
        drop(pending);
        assert!(!path.exists());
        service.shutdown_and_wait();
    }

    #[tokio::test]
    async fn render_owners_keep_cache_and_session_alive_across_release_and_shutdown() {
        let temp = tempfile::tempdir().expect("temp directory");
        let original = temp.path().join("source.wav");
        wav(&original);
        let service = AudioEditService::new(temp.path().join("data")).expect("service");
        let source = service.import_files(vec![original]).await.expect("import").sources.remove(0);
        let prepared = service.prepare_render(&[clip(&source, "clip")]).expect("acquire render");
        let session_path = prepared.session.path.clone();
        let cache_path = prepared.clips[0].path.clone();
        service.release_source(&source.id).expect("release source");
        let (closed_tx, closed_rx) = std::sync::mpsc::channel();
        let closing_service = service.clone();
        let closing = std::thread::spawn(move || {
            closing_service.shutdown();
            closed_tx.send(()).expect("notify shutdown");
            closing_service.shutdown_and_wait();
        });
        closed_rx.recv_timeout(std::time::Duration::from_secs(5)).expect("shutdown started");
        assert!(session_path.exists() && cache_path.exists());
        let (_, preview, output) = create_preview(Arc::clone(&prepared.session)).expect("preview");
        render_audio_into(&prepared.clips, output).expect("in-flight render completes");
        assert!(preview.path.exists());
        drop(preview);
        assert!(cache_path.exists());
        drop(prepared);
        assert!(!session_path.exists());
        closing.join().expect("shutdown waits for render owners");
    }

    #[tokio::test]
    async fn imports_are_independent_and_live_handles_survive_release() {
        let temp = tempfile::tempdir().expect("temp directory");
        let original = temp.path().join("source.wav");
        wav(&original);
        let service = AudioEditService::new(temp.path().join("data")).expect("service");
        let imported = service.import_files(vec![original.clone(), original.clone()]).await.expect("import");
        assert!(imported.errors.is_empty());
        assert_eq!(imported.sources.len(), 2);
        let first = &imported.sources[0];
        let second = &imported.sources[1];
        assert_ne!(first.id, second.id);
        assert_eq!(first.frames, 480);
        let first_cache = service.acquire_source(&first.id).expect("first cache");
        let second_cache = service.acquire_source(&second.id).expect("second cache");
        fs::remove_file(original).expect("delete original");
        assert_eq!(fs::metadata(first_cache.path()).expect("first PCM").len(), 480 * 2 * 4);
        assert_eq!(first_cache.frames(), 480);
        service.release_source(&first.id).expect("release first");
        assert!(service.acquire_source(&first.id).is_err());
        assert!(first_cache.path().exists());
        let first_path = first_cache.path().to_owned();
        drop(first_cache);
        assert!(!first_path.exists());
        assert!(second_cache.path().exists());
        service.release_source(&second.id).expect("release second");
        assert!(second_cache.path().exists());
        let second_path = second_cache.path().to_owned();
        drop(second_cache);
        assert!(!second_path.exists());
    }

    #[tokio::test]
    async fn history_source_survives_history_deletion_and_sessions_are_isolated() {
        let temp = tempfile::tempdir().expect("temp directory");
        let source = temp.path().join("source.wav");
        wav(&source);
        let data = temp.path().join("data");
        let history = HistoryStore::new(data.clone()).expect("history");
        let record = history.save(&fs::read(source).expect("WAV bytes"), "历史", "voice", "").expect("save");
        let first = AudioEditService::new(data.clone()).expect("first session");
        let second = AudioEditService::new(data).expect("second session");
        let imported = first.import_history(AudioKind::Speech, record.id.clone()).await.expect("import history");
        let cache = first.acquire_source(&imported.id).expect("cache");
        history.delete(AudioKind::Speech, &record.id).expect("delete history");
        assert!(cache.path().exists());
        let first_dir = first.inner.sources.lock().expect("sources").session.as_ref().expect("session").path.clone();
        let second_dir = second.inner.sources.lock().expect("sources").session.as_ref().expect("session").path.clone();
        first.shutdown();
        drop(first);
        assert!(first_dir.exists());
        drop(cache);
        assert!(!first_dir.exists());
        assert!(second_dir.exists());
        second.shutdown();
        drop(second);
        assert!(!second_dir.exists());
    }

    #[test]
    fn shutdown_rejects_pending_import_and_cleans_its_cache() {
        let temp = tempfile::tempdir().expect("temp directory");
        let source = temp.path().join("source.wav");
        wav(&source);
        let service = AudioEditService::new(temp.path().join("data")).expect("service");
        let pending = service.decode_source(&source, "source.wav".to_owned()).expect("decode");
        let session = pending.1._session.path.clone();
        service.shutdown();
        assert!(session.exists());
        assert!(service.register(pending).is_err());
        assert!(!session.exists());
        service.shutdown_and_wait();
    }

    #[tokio::test]
    async fn import_reports_each_failure_without_discarding_success() {
        let temp = tempfile::tempdir().expect("temp directory");
        let source = temp.path().join("source.wav");
        wav(&source);
        let invalid = temp.path().join("broken.wav");
        fs::write(&invalid, b"not audio").expect("bad fixture");
        let service = AudioEditService::new(temp.path().join("data")).expect("service");
        let result = service.import_files(vec![invalid, source]).await.expect("import");
        assert_eq!(result.sources.len(), 1);
        assert_eq!(result.errors.len(), 1);
        assert_eq!(result.errors[0].name, "broken.wav");
    }
}
