use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, File, Metadata};
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};

use rusqlite::TransactionBehavior;
use sha2::{Digest, Sha256};

use crate::database::DATABASE_ERROR;
use crate::error::{AppError, AppResult, ErrorCode};
use crate::model::audio_record::AudioKind;
use crate::model::speech_alignment::{AlignmentResult, SpeechAlignmentSnapshot, SpeechAlignmentStatus};
use crate::repository::alignment_repository::AlignmentRepository;
use crate::repository::history_repository::HistoryRepository;
use crate::service::history::history_service::HistoryService;
use crate::service::history::sentences::split_sentences;

use super::worker::{self, AlignmentWorker, Cancellation, PythonWorker, Runtime, WorkerRequest};

const SPLITTER_VERSION: &str = "sentence-splitter-v1";

#[derive(Clone)]
pub(crate) struct AlignmentService {
    inner: Arc<Inner>,
}

struct Inner {
    history: HistoryService,
    runtime: Runtime,
    shared: Arc<Shared>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

#[derive(Default)]
struct Shared {
    registry: Mutex<Registry>,
    changed: Condvar,
}

#[derive(Default)]
struct Registry {
    shutdown: bool,
    next_token: u64,
    epochs: HashMap<String, u64>,
    jobs: HashMap<String, Job>,
    queue: VecDeque<Task>,
    current: Option<(String, u64)>,
    deleting: HashSet<String>,
}

struct Job {
    token: u64,
    status: SpeechAlignmentStatus,
    cancel: Arc<Cancellation>,
    failure: Option<(ErrorCode, String)>,
}

struct Task {
    id: String,
    token: u64,
    input: Input,
    cancel: Arc<Cancellation>,
}

struct Input {
    text: String,
    file_name: String,
    audio_path: PathBuf,
    audio_metadata: Metadata,
    manifest_metadata: Metadata,
    sentences: Vec<String>,
    fingerprint: String,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Registry> {
        self.registry.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn wait<'a>(&self, registry: MutexGuard<'a, Registry>) -> MutexGuard<'a, Registry> {
        self.changed.wait(registry).unwrap_or_else(|error| error.into_inner())
    }
}

impl AlignmentService {
    pub(crate) fn new(history: HistoryService, data_dir: PathBuf, worker_path: PathBuf) -> AppResult<Self> {
        Self::with_worker(history, Runtime::new(data_dir, worker_path), Arc::new(PythonWorker))
    }

    fn with_worker(history: HistoryService, runtime: Runtime, worker: Arc<dyn AlignmentWorker>) -> AppResult<Self> {
        let shared = Arc::new(Shared::default());
        let thread_shared = shared.clone();
        let thread_history = history.clone();
        let thread_runtime = runtime.clone();
        let thread = thread::Builder::new().name("speech-alignment".to_owned()).spawn(move || {
            process_queue(thread_shared, thread_history, thread_runtime, worker);
        }).map_err(|error| AppError::with_source(ErrorCode::TaskFailed, "无法启动逐句时间轴分析任务", error))?;
        Ok(Self { inner: Arc::new(Inner { history, runtime, shared, thread: Mutex::new(Some(thread)) }) })
    }

    pub(crate) fn get(&self, id: &str) -> AppResult<SpeechAlignmentSnapshot> {
        // Never return a cached timeline for a missing parent or missing audio.
        let record = self.inner.history.get(AudioKind::Speech, id)?;
        if !record.file_exists {
            return Ok(absent(id));
        }
        {
            let registry = self.inner.shared.lock();
            if registry.deleting.contains(id) {
                return Ok(absent(id));
            }
            if let Some(job) = registry.jobs.get(id) {
                return Ok(job_snapshot(id, job));
            }
        }
        let input = match load_input(&self.inner.history, &self.inner.runtime, id, None) {
            Ok(input) => input,
            Err(error) if matches!(error.code, ErrorCode::Configuration | ErrorCode::AudioNotFound | ErrorCode::InvalidInput) => return Ok(absent(id)),
            Err(error) => return Err(error),
        };
        let result = cached_result(&self.inner.history, id, &input)?;
        // A deletion or a newly registered task may have happened while hashing.
        let registry = self.inner.shared.lock();
        if registry.deleting.contains(id) {
            return Ok(absent(id));
        }
        if let Some(job) = registry.jobs.get(id) {
            return Ok(job_snapshot(id, job));
        }
        if !input_still_current(&self.inner.history, &self.inner.runtime, id, &input)? {
            return Ok(absent(id));
        }
        Ok(result.map_or_else(|| absent(id), |result| ready(id, result)))
    }

    pub(crate) fn start(&self, id: &str) -> AppResult<SpeechAlignmentSnapshot> {
        let epoch = {
            let registry = self.inner.shared.lock();
            check_available(&registry, id)?;
            if let Some(job) = registry.jobs.get(id) {
                if matches!(job.status, SpeechAlignmentStatus::Queued | SpeechAlignmentStatus::Running) {
                    return Ok(job_snapshot(id, job));
                }
            }
            *registry.epochs.get(id).unwrap_or(&0)
        };
        let input = load_input(&self.inner.history, &self.inner.runtime, id, None)?;
        let cached = cached_result(&self.inner.history, id, &input)?;
        // Existing caches deliberately do not require an interpreter or model files.
        if cached.is_none() {
            validate_wav(&input.audio_path)?;
            self.inner.runtime.check_installation()?;
        }
        let mut registry = self.inner.shared.lock();
        check_available(&registry, id)?;
        if *registry.epochs.get(id).unwrap_or(&0) != epoch {
            return Err(worker::cancelled_error());
        }
        if let Some(job) = registry.jobs.get(id) {
            if matches!(job.status, SpeechAlignmentStatus::Queued | SpeechAlignmentStatus::Running) {
                return Ok(job_snapshot(id, job));
            }
        }
        if !input_still_current(&self.inner.history, &self.inner.runtime, id, &input)? {
            return Err(AppError::new(ErrorCode::InvalidInput, "音频或原文已变化，请重新生成时间轴"));
        }
        if let Some(result) = cached {
            registry.jobs.remove(id);
            return Ok(ready(id, result));
        }
        registry.next_token += 1;
        let token = registry.next_token;
        let cancel = Arc::new(Cancellation::default());
        registry.jobs.insert(id.to_owned(), Job {
            token, status: SpeechAlignmentStatus::Queued, cancel: cancel.clone(), failure: None,
        });
        registry.queue.push_back(Task { id: id.to_owned(), token, input, cancel });
        self.inner.shared.changed.notify_all();
        Ok(SpeechAlignmentSnapshot::empty(id, SpeechAlignmentStatus::Queued))
    }

    pub(crate) fn cancel(&self, id: &str) -> AppResult<()> {
        let shared = &self.inner.shared;
        let mut registry = shared.lock();
        bump_epoch(&mut registry, id);
        cancel_record(&mut registry, id);
        shared.changed.notify_all();
        while registry.current.as_ref().is_some_and(|(running, _)| running == id) {
            registry = shared.wait(registry);
        }
        Ok(())
    }

    pub(crate) fn delete(&self, kind: AudioKind, id: &str) -> AppResult<()> {
        if kind != AudioKind::Speech {
            return self.inner.history.delete(kind, id);
        }
        let shared = &self.inner.shared;
        let mut registry = shared.lock();
        while registry.deleting.contains(id) {
            registry = shared.wait(registry);
        }
        registry.deleting.insert(id.to_owned());
        bump_epoch(&mut registry, id);
        let barrier = DeleteBarrier { shared: shared.clone(), id: id.to_owned() };
        cancel_record(&mut registry, id);
        shared.changed.notify_all();
        while registry.current.as_ref().is_some_and(|(running, _)| running == id) {
            registry = shared.wait(registry);
        }
        drop(registry);
        // No SQLite transaction is held while the worker closes the WAV handle.
        let result = self.inner.history.delete(kind, id);
        drop(barrier);
        result
    }

    pub(crate) fn shutdown_and_wait(&self) {
        self.inner.shutdown_and_wait();
    }
}

impl Inner {
    fn shutdown_and_wait(&self) {
        {
            let mut registry = self.shared.lock();
            registry.shutdown = true;
            registry.queue.clear();
            for job in registry.jobs.values() {
                job.cancel.cancel();
            }
            registry.jobs.clear();
            self.shared.changed.notify_all();
        }
        // Serializing join also makes concurrent shutdown callers wait for full teardown.
        let mut thread = self.thread.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(thread) = thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.shutdown_and_wait();
    }
}

struct DeleteBarrier {
    shared: Arc<Shared>,
    id: String,
}

impl Drop for DeleteBarrier {
    fn drop(&mut self) {
        self.shared.lock().deleting.remove(&self.id);
        self.shared.changed.notify_all();
    }
}

fn bump_epoch(registry: &mut Registry, id: &str) {
    *registry.epochs.entry(id.to_owned()).or_default() += 1;
}

fn cancel_record(registry: &mut Registry, id: &str) {
    if let Some(job) = registry.jobs.remove(id) {
        job.cancel.cancel();
    }
    registry.queue.retain(|task| task.id != id);
}

fn check_available(registry: &Registry, id: &str) -> AppResult<()> {
    if registry.shutdown {
        return Err(worker::cancelled_error());
    }
    if registry.deleting.contains(id) {
        return Err(AppError::new(ErrorCode::RecordNotFound, "记录正在删除，无法分析时间轴"));
    }
    Ok(())
}

fn job_snapshot(id: &str, job: &Job) -> SpeechAlignmentSnapshot {
    let mut snapshot = SpeechAlignmentSnapshot::empty(id, job.status);
    snapshot.error = job.failure.as_ref().map(|(code, message)| AppError::new(*code, message.clone()));
    snapshot
}

fn absent(id: &str) -> SpeechAlignmentSnapshot {
    SpeechAlignmentSnapshot::empty(id, SpeechAlignmentStatus::Absent)
}

fn ready(id: &str, result: AlignmentResult) -> SpeechAlignmentSnapshot {
    SpeechAlignmentSnapshot { id: id.to_owned(), status: SpeechAlignmentStatus::Ready,
        segments: result.segments, duration: Some(result.duration), error: None }
}

fn process_queue(shared: Arc<Shared>, history: HistoryService, runtime: Runtime, worker: Arc<dyn AlignmentWorker>) {
    loop {
        let task = {
            let mut registry = shared.lock();
            loop {
                if registry.shutdown {
                    return;
                }
                if let Some(task) = registry.queue.pop_front() {
                    if task.cancel.is_cancelled() || registry.deleting.contains(&task.id) {
                        continue;
                    }
                    let Some(job) = registry.jobs.get_mut(&task.id).filter(|job| job.token == task.token) else {
                        continue;
                    };
                    job.status = SpeechAlignmentStatus::Running;
                    registry.current = Some((task.id.clone(), task.token));
                    shared.changed.notify_all();
                    break task;
                }
                registry = shared.wait(registry);
            }
        };
        // Model/runtime panics must not strand the single running slot or deletion waiters.
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_task(&shared, &history, &runtime, worker.as_ref(), &task)
        })).unwrap_or_else(|_| Err(worker::task_error()));
        let mut registry = shared.lock();
        if registry.jobs.get(&task.id).is_some_and(|job| job.token == task.token) {
            match outcome {
                Err(error) if error.code != ErrorCode::Cancelled && !task.cancel.is_cancelled() => {
                    if let Some(job) = registry.jobs.get_mut(&task.id) {
                        job.status = SpeechAlignmentStatus::Failed;
                        job.failure = Some((error.code, error.message.into_owned()));
                    }
                }
                _ => { registry.jobs.remove(&task.id); }
            }
        }
        registry.current = None;
        shared.changed.notify_all();
    }
}

fn run_task(shared: &Shared, history: &HistoryService, runtime: &Runtime, worker: &dyn AlignmentWorker, task: &Task) -> AppResult<()> {
    if task.cancel.is_cancelled() {
        return Err(worker::cancelled_error());
    }
    let result = worker.run(runtime, WorkerRequest {
        protocol_version: 1, audio_path: task.input.audio_path.clone(), sentences: task.input.sentences.clone(),
    }, &task.cancel)?;
    validate_result(&result, &task.input.sentences)?;
    if task.cancel.is_cancelled() {
        return Err(worker::cancelled_error());
    }
    // Rehash outside the write transaction: inference never holds a database lock.
    let current = match load_input(history, runtime, &task.id, Some(&task.cancel)) {
        Ok(current) => current,
        Err(error) if matches!(error.code, ErrorCode::RecordNotFound | ErrorCode::AudioNotFound | ErrorCode::InvalidInput | ErrorCode::Configuration) => return Ok(()),
        Err(error) => return Err(error),
    };
    if current.fingerprint != task.input.fingerprint || current.file_name != task.input.file_name
        || current.audio_path != task.input.audio_path
        || !same_metadata(&current.audio_metadata, &task.input.audio_metadata)
    {
        return Ok(());
    }
    let result_json = serde_json::to_string(&result).map_err(|_| worker::task_error())?;
    let registry = shared.lock();
    if registry.shutdown || registry.deleting.contains(&task.id) || task.cancel.is_cancelled()
        || !registry.jobs.get(&task.id).is_some_and(|job| job.token == task.token)
    {
        return Err(worker::cancelled_error());
    }
    let mut connection = history.connect()?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))?;
    let parent = HistoryRepository::find(&transaction, AudioKind::Speech, &task.id)?;
    if !parent.is_some_and(|record| record.text.as_deref() == Some(current.text.as_str()) && record.file_name == current.file_name)
        || !metadata_still_current(runtime, &current)
    {
        return Ok(());
    }
    AlignmentRepository::save(&transaction, &task.id, &current.fingerprint, &result_json)?;
    transaction.commit().map_err(|error| AppError::with_source(ErrorCode::Database, DATABASE_ERROR, error))?;
    drop(registry);
    Ok(())
}

fn cached_result(history: &HistoryService, id: &str, input: &Input) -> AppResult<Option<AlignmentResult>> {
    let Some((fingerprint, json)) = AlignmentRepository::find(&history.connect()?, id)? else {
        return Ok(None);
    };
    if fingerprint != input.fingerprint {
        return Ok(None);
    }
    let Ok(result) = serde_json::from_str::<AlignmentResult>(&json) else {
        return Ok(None);
    };
    Ok(validate_result(&result, &input.sentences).is_ok().then_some(result))
}

fn load_input(history: &HistoryService, runtime: &Runtime, id: &str, cancel: Option<&Cancellation>) -> AppResult<Input> {
    let record = history.get(AudioKind::Speech, id)?;
    let text = record.text.filter(|text| !text.trim().is_empty())
        .ok_or_else(|| AppError::new(ErrorCode::InvalidInput, "此记录没有可用于逐句对齐的原文"))?;
    let sentences = split_sentences(&text);
    if sentences.is_empty() {
        return Err(AppError::new(ErrorCode::InvalidInput, "此记录没有可用于逐句对齐的原文"));
    }
    let audio_path = history.audio_path(AudioKind::Speech, id)?;
    let mut file = File::open(&audio_path).map_err(audio_error)?;
    let before = file.metadata().map_err(audio_error)?;
    let (manifest, manifest_metadata) = worker::read_manifest(runtime)?;
    let mut hash = Sha256::new();
    hash_field(&mut hash, text.as_bytes());
    hash.update(before.len().to_le_bytes());
    let mut buffer = [0_u8; 64 * 1024];
    let mut total = 0_u64;
    loop {
        if cancel.is_some_and(Cancellation::is_cancelled) {
            return Err(worker::cancelled_error());
        }
        let count = match file.read(&mut buffer) {
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            value => value.map_err(audio_error)?,
        };
        if count == 0 {
            break;
        }
        total += count as u64;
        hash.update(&buffer[..count]);
    }
    let after = fs::metadata(&audio_path).map_err(audio_error)?;
    if total != before.len() || !same_metadata(&before, &after) {
        return Err(AppError::new(ErrorCode::InvalidInput, "音频正在变化，请稍后重新分析"));
    }
    hash_field(&mut hash, SPLITTER_VERSION.as_bytes());
    hash_field(&mut hash, worker::ALGORITHM_VERSION.as_bytes());
    hash_field(&mut hash, &manifest);
    Ok(Input { text, file_name: record.file_name, audio_path, audio_metadata: after,
        manifest_metadata, sentences, fingerprint: format!("{:x}", hash.finalize()) })
}

fn hash_field(hash: &mut Sha256, bytes: &[u8]) {
    hash.update((bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
}

fn audio_error(error: std::io::Error) -> AppError {
    AppError::with_source(ErrorCode::AudioNotFound, "音频文件不存在或不可读取，请刷新状态", error)
}

fn validate_wav(path: &std::path::Path) -> AppResult<()> {
    let reader = hound::WavReader::open(path).map_err(|error| {
        AppError::with_source(ErrorCode::InvalidAudio, "无法分析此 WAV 音频，文件可能损坏或不是受支持的 PCM 格式", error)
    })?;
    let spec = reader.spec();
    if spec.sample_format != hound::SampleFormat::Int || !matches!(spec.channels, 1 | 2)
        || !matches!(spec.bits_per_sample, 8 | 16 | 24 | 32) || spec.sample_rate == 0 || reader.duration() == 0
    {
        return Err(AppError::new(ErrorCode::InvalidAudio, "逐句时间轴仅支持有效的单声道或双声道整数 PCM WAV 音频"));
    }
    Ok(())
}

fn input_still_current(history: &HistoryService, runtime: &Runtime, id: &str, input: &Input) -> AppResult<bool> {
    let Some(parent) = HistoryRepository::find(&history.connect()?, AudioKind::Speech, id)? else {
        return Ok(false);
    };
    Ok(parent.text.as_deref() == Some(input.text.as_str()) && parent.file_name == input.file_name
        && metadata_still_current(runtime, input))
}

fn metadata_still_current(runtime: &Runtime, input: &Input) -> bool {
    let Ok(home) = runtime.home() else { return false; };
    fs::symlink_metadata(&input.audio_path).is_ok_and(|metadata| metadata.is_file() && same_metadata(&metadata, &input.audio_metadata))
        && fs::metadata(home.join("manifest.json")).is_ok_and(|metadata| same_metadata(&metadata, &input.manifest_metadata))
}

pub(super) fn same_metadata(left: &Metadata, right: &Metadata) -> bool {
    if left.len() != right.len() || left.modified().ok() != right.modified().ok()
        || left.created().ok() != right.created().ok() || left.is_file() != right.is_file()
    {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if left.dev() != right.dev() || left.ino() != right.ino() {
            return false;
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if left.file_attributes() != right.file_attributes() {
            return false;
        }
    }
    true
}

pub(super) fn validate_result(result: &AlignmentResult, sentences: &[String]) -> AppResult<()> {
    if result.protocol_version != 1 || !result.duration.is_finite() || result.duration <= 0.0
        || result.segments.len() != sentences.len()
    {
        return Err(worker::task_error());
    }
    let mut previous_end = 0.0;
    let mut timed = false;
    for (segment, text) in result.segments.iter().zip(sentences) {
        if segment.text != *text {
            return Err(worker::task_error());
        }
        match (segment.start, segment.end) {
            (Some(start), Some(end)) if start.is_finite() && end.is_finite()
                && start >= 0.0 && start < end && end <= result.duration && start >= previous_end => {
                previous_end = end;
                timed = true;
            }
            (None, None) => {}
            _ => return Err(worker::task_error()),
        }
    }
    if !timed {
        return Err(worker::task_error());
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
