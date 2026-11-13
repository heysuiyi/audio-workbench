use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use crate::model::audio_record::AudioRecord;
use crate::model::speech_alignment::SpeechAlignmentSegment;
use crate::service::history::history_service::test_history;

struct Fixture {
    directory: tempfile::TempDir,
    history: HistoryService,
    runtime: Runtime,
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let history = test_history(directory.path().to_owned()).unwrap();
        let home = directory.path().join("alignment");
        for path in ["venv/Scripts", "venv/bin", "models/zh", "models/en", "nltk"] {
            fs::create_dir_all(home.join(path)).unwrap();
        }
        let runtime = Runtime { home: Some(home.clone()), worker_path: home.join("worker.py") };
        fs::write(runtime.python_path().unwrap(), b"controlled worker boundary, never executed").unwrap();
        fs::write(&runtime.worker_path, b"controlled worker boundary, never executed").unwrap();
        fs::write(home.join("manifest.json"), serde_json::to_vec(&serde_json::json!({
            "algorithmVersion": worker::ALGORITHM_VERSION,
            "models": {
                "zh": {"id": "jonatasgrosman/wav2vec2-large-xlsr-53-chinese-zh-cn", "revision": "99ccb2737be22b8bb50dcfcc39ad4d567fb90cfd"},
                "en": {"id": "facebook/wav2vec2-base-960h", "revision": "22aad52d435eb6dbaf354bdad9b0da84ce7d6156"}
            },
            "dependencies": {"whisperx": "3.8.6", "torch": "2.8.0+cpu"}
        })).unwrap()).unwrap();
        Self { directory, history, runtime }
    }

    fn save(&self, text: &str) -> AudioRecord {
        self.history.save(&wav(), text, "voice", "").unwrap()
    }

    fn service(&self) -> (AlignmentService, Control) {
        let (worker, control) = ControlledWorker::new();
        (AlignmentService::with_worker(self.history.clone(), self.runtime.clone(), Arc::new(worker)).unwrap(), control)
    }

    fn cache_count(&self, id: &str) -> usize {
        self.history.connect().unwrap().query_row(
            "SELECT count(*) FROM speech_alignment WHERE record_id = ?1", [id], |row| row.get(0),
        ).unwrap()
    }
}

fn wav() -> Vec<u8> {
    let pcm_bytes = 1600_u32;
    let mut audio = vec![0; 44 + pcm_bytes as usize];
    audio[0..4].copy_from_slice(b"RIFF");
    audio[4..8].copy_from_slice(&(36 + pcm_bytes).to_le_bytes());
    audio[8..12].copy_from_slice(b"WAVE");
    audio[12..16].copy_from_slice(b"fmt ");
    audio[16..20].copy_from_slice(&16_u32.to_le_bytes());
    audio[20..22].copy_from_slice(&1_u16.to_le_bytes());
    audio[22..24].copy_from_slice(&1_u16.to_le_bytes());
    audio[24..28].copy_from_slice(&8000_u32.to_le_bytes());
    audio[28..32].copy_from_slice(&16000_u32.to_le_bytes());
    audio[32..34].copy_from_slice(&2_u16.to_le_bytes());
    audio[34..36].copy_from_slice(&16_u16.to_le_bytes());
    audio[36..40].copy_from_slice(b"data");
    audio[40..44].copy_from_slice(&pcm_bytes.to_le_bytes());
    audio
}

enum Action {
    Success,
    Failure,
    Panic,
    Result(AlignmentResult),
    FinishOnCancellation,
}

struct ControlledWorker {
    started: Sender<PathBuf>,
    actions: Mutex<Receiver<Action>>,
    starts: Arc<AtomicUsize>,
    active: Arc<AtomicUsize>,
    max_active: Arc<AtomicUsize>,
}

struct Control {
    started: Receiver<PathBuf>,
    actions: Sender<Action>,
    starts: Arc<AtomicUsize>,
    active: Arc<AtomicUsize>,
    max_active: Arc<AtomicUsize>,
}

impl ControlledWorker {
    fn new() -> (Self, Control) {
        let (started_tx, started_rx) = mpsc::channel();
        let (actions_tx, actions_rx) = mpsc::channel();
        let starts = Arc::new(AtomicUsize::new(0));
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));
        (Self { started: started_tx, actions: Mutex::new(actions_rx), starts: starts.clone(), active: active.clone(), max_active: max_active.clone() },
            Control { started: started_rx, actions: actions_tx, starts, active, max_active })
    }
}

struct ActiveGuard(Arc<AtomicUsize>);

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl AlignmentWorker for ControlledWorker {
    fn run(&self, _runtime: &Runtime, request: WorkerRequest, cancel: &Cancellation) -> AppResult<AlignmentResult> {
        self.starts.fetch_add(1, Ordering::SeqCst);
        let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_active.fetch_max(active, Ordering::SeqCst);
        let _active = ActiveGuard(self.active.clone());
        self.started.send(request.audio_path.clone()).unwrap();
        let actions = self.actions.lock().unwrap_or_else(|error| error.into_inner());
        let action = loop {
            if cancel.is_cancelled() {
                return Err(worker::cancelled_error());
            }
            match actions.recv_timeout(Duration::from_millis(10)) {
                Ok(action) => break action,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err(worker::task_error()),
            }
        };
        match action {
            Action::Failure => Err(worker::task_error()),
            Action::Panic => panic!("controlled runtime panic"),
            Action::Result(result) => Ok(result),
            Action::FinishOnCancellation => {
                while !cancel.is_cancelled() { cancel.wait(); }
                Ok(success(&request.sentences))
            }
            Action::Success => Ok(success(&request.sentences)),
        }
    }
}

impl Control {
    fn started(&self, record: &AudioRecord) {
        let started = self.started.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(dunce::simplified(&started), std::path::Path::new(&record.path));
    }

    fn release(&self, action: Action) {
        self.actions.send(action).unwrap();
    }
}

fn success(sentences: &[String]) -> AlignmentResult {
    AlignmentResult {
        protocol_version: 1,
        duration: sentences.len() as f64 * 2.0 + 1.0,
        segments: sentences.iter().enumerate().map(|(index, text)| SpeechAlignmentSegment {
            text: text.clone(), start: Some(index as f64 * 2.0 + 0.25), end: Some(index as f64 * 2.0 + 1.0), partial: false,
        }).collect(),
    }
}

fn drained(service: &AlignmentService) {
    let shared = &service.inner.shared;
    let registry = shared.lock();
    let (registry, timeout) = shared.changed.wait_timeout_while(registry, Duration::from_secs(5), |registry| {
        registry.current.is_some() || !registry.queue.is_empty()
    }).unwrap();
    assert!(!timeout.timed_out(), "worker did not release its running slot");
    assert!(registry.current.is_none());
}

fn build_cache(service: &AlignmentService, control: &Control, record: &AudioRecord) {
    assert_eq!(service.start(&record.id).unwrap().status, SpeechAlignmentStatus::Queued);
    control.started(record);
    control.release(Action::Success);
    drained(service);
    assert_eq!(service.get(&record.id).unwrap().status, SpeechAlignmentStatus::Ready);
}

#[test]
fn caches_survive_restart_rename_and_missing_interpreter_without_starting_worker() {
    let fixture = Fixture::new();
    let record = fixture.save("第一句。第二句！");
    let (service, control) = fixture.service();
    assert_eq!(service.get(&record.id).unwrap().status, SpeechAlignmentStatus::Absent);
    assert_eq!(control.starts.load(Ordering::SeqCst), 0);
    build_cache(&service, &control, &record);
    fixture.history.rename(AudioKind::Speech, &record.id, "手动标题").unwrap();
    assert_eq!(service.get(&record.id).unwrap().status, SpeechAlignmentStatus::Ready);
    service.shutdown_and_wait();
    fs::remove_file(fixture.runtime.python_path().unwrap()).unwrap();
    fs::remove_dir_all(fixture.runtime.home().unwrap().join("models")).unwrap();
    let (reopened, reopened_control) = fixture.service();
    assert_eq!(reopened.get(&record.id).unwrap().status, SpeechAlignmentStatus::Ready);
    assert_eq!(reopened.start(&record.id).unwrap().status, SpeechAlignmentStatus::Ready);
    assert_eq!(reopened_control.starts.load(Ordering::SeqCst), 0);
    assert_eq!(fixture.history.get(AudioKind::Speech, &record.id).unwrap().title, "手动标题");
    fs::remove_file(&record.path).unwrap();
    assert_eq!(reopened.get(&record.id).unwrap().status, SpeechAlignmentStatus::Absent);
    assert_eq!(reopened.start(&record.id).unwrap_err().code, ErrorCode::AudioNotFound);
}

#[test]
fn migration_reopening_preserves_title_and_existing_alignment() {
    let fixture = Fixture::new();
    let record = fixture.save("原始标题。");
    let (service, control) = fixture.service();
    build_cache(&service, &control, &record);
    fixture.history.rename(AudioKind::Speech, &record.id, "保留旧标题").unwrap();
    for _ in 0..3 {
        let history = test_history(fixture.directory.path().to_owned()).unwrap();
        assert_eq!(history.get(AudioKind::Speech, &record.id).unwrap().title, "保留旧标题");
        assert!(AlignmentRepository::find(&history.connect().unwrap(), &record.id).unwrap().is_some());
    }
}

#[test]
fn fingerprint_covers_same_length_audio_replacement_original_text_and_complete_manifest() {
    let fixture = Fixture::new();
    let record = fixture.save("第一句。第二句！");
    let (service, control) = fixture.service();
    build_cache(&service, &control, &record);
    let original_audio = fs::read(&record.path).unwrap();
    let mut changed_audio = original_audio.clone();
    changed_audio[50] ^= 1;
    fs::write(&record.path, changed_audio).unwrap();
    assert_eq!(service.get(&record.id).unwrap().status, SpeechAlignmentStatus::Absent);
    fs::write(&record.path, original_audio).unwrap();
    assert_eq!(service.get(&record.id).unwrap().status, SpeechAlignmentStatus::Ready);
    let manifest_path = fixture.runtime.home().unwrap().join("manifest.json");
    let original_manifest = fs::read(&manifest_path).unwrap();
    let mut changed_manifest = original_manifest.clone();
    changed_manifest.push(b'\n');
    fs::write(&manifest_path, changed_manifest).unwrap();
    assert_eq!(service.get(&record.id).unwrap().status, SpeechAlignmentStatus::Absent);
    fs::write(&manifest_path, original_manifest).unwrap();
    fixture.history.connect().unwrap().execute("UPDATE speech_history SET text = ?1 WHERE id = ?2", rusqlite::params!["不同原文。", record.id]).unwrap();
    assert_eq!(service.get(&record.id).unwrap().status, SpeechAlignmentStatus::Absent);
}

#[test]
fn damaged_or_invalid_cache_is_absent_and_never_automatically_runs() {
    let fixture = Fixture::new();
    let record = fixture.save("第一句。第二句！");
    let (service, control) = fixture.service();
    build_cache(&service, &control, &record);
    for json in ["not json", "{}", "{\"protocolVersion\":1,\"duration\":1,\"segments\":[]}"] {
        fixture.history.connect().unwrap().execute("UPDATE speech_alignment SET result_json = ?1 WHERE record_id = ?2", rusqlite::params![json, record.id]).unwrap();
        assert_eq!(service.get(&record.id).unwrap().status, SpeechAlignmentStatus::Absent);
    }
    assert_eq!(control.starts.load(Ordering::SeqCst), 1);
}

#[test]
fn same_id_coalesces_and_distinct_ids_run_fifo_with_one_worker() {
    let fixture = Fixture::new();
    let first = fixture.save("第一句。");
    let second = fixture.save("第二句。");
    let third = fixture.save("第三句。");
    let (service, control) = fixture.service();
    service.start(&first.id).unwrap();
    control.started(&first);
    assert_eq!(service.start(&first.id).unwrap().status, SpeechAlignmentStatus::Running);
    assert_eq!(service.start(&second.id).unwrap().status, SpeechAlignmentStatus::Queued);
    assert_eq!(service.start(&third.id).unwrap().status, SpeechAlignmentStatus::Queued);
    assert!(control.started.try_recv().is_err());
    control.release(Action::Success);
    control.started(&second);
    control.release(Action::Success);
    control.started(&third);
    control.release(Action::Success);
    drained(&service);
    assert_eq!(control.starts.load(Ordering::SeqCst), 3);
    assert_eq!(control.max_active.load(Ordering::SeqCst), 1);
    assert_eq!(control.active.load(Ordering::SeqCst), 0);
}

#[test]
fn queued_and_running_cancellation_reap_worker_and_return_to_absent() {
    let fixture = Fixture::new();
    let first = fixture.save("第一句。");
    let second = fixture.save("第二句。");
    let (service, control) = fixture.service();
    service.start(&first.id).unwrap();
    control.started(&first);
    service.start(&second.id).unwrap();
    service.cancel(&second.id).unwrap();
    assert_eq!(service.get(&second.id).unwrap().status, SpeechAlignmentStatus::Absent);
    service.cancel(&first.id).unwrap();
    drained(&service);
    assert_eq!(control.active.load(Ordering::SeqCst), 0);
    assert_eq!(control.starts.load(Ordering::SeqCst), 1);
    assert_eq!(service.get(&first.id).unwrap().status, SpeechAlignmentStatus::Absent);
    build_cache(&service, &control, &second);
    service.cancel(&second.id).unwrap();
    assert_eq!(service.get(&second.id).unwrap().status, SpeechAlignmentStatus::Ready);
}

#[test]
fn failure_and_panic_release_slot_and_allow_manual_retry() {
    let fixture = Fixture::new();
    let first = fixture.save("第一句。");
    let second = fixture.save("第二句。");
    let (service, control) = fixture.service();
    for action in [Action::Failure, Action::Panic] {
        service.start(&first.id).unwrap();
        control.started(&first);
        service.start(&second.id).unwrap();
        control.release(action);
        control.started(&second);
        assert_eq!(service.get(&first.id).unwrap().status, SpeechAlignmentStatus::Failed);
        assert_eq!(fixture.cache_count(&first.id), 0);
        service.cancel(&second.id).unwrap();
        drained(&service);
    }
    build_cache(&service, &control, &first);
    assert_eq!(control.active.load(Ordering::SeqCst), 0);
}

#[test]
fn shutdown_cancels_current_clears_queue_and_prevents_new_requests() {
    let fixture = Fixture::new();
    let first = fixture.save("第一句。");
    let second = fixture.save("第二句。");
    let (service, control) = fixture.service();
    service.start(&first.id).unwrap();
    control.started(&first);
    service.start(&second.id).unwrap();
    service.shutdown_and_wait();
    service.shutdown_and_wait();
    assert_eq!(control.active.load(Ordering::SeqCst), 0);
    assert_eq!(control.starts.load(Ordering::SeqCst), 1);
    assert_eq!(service.start(&second.id).unwrap_err().code, ErrorCode::Cancelled);
    assert!(service.inner.shared.lock().queue.is_empty());
}

#[test]
fn completion_before_deletion_removes_parent_audio_and_cache() {
    let fixture = Fixture::new();
    let record = fixture.save("第一句。");
    let (service, control) = fixture.service();
    build_cache(&service, &control, &record);
    assert_eq!(fixture.cache_count(&record.id), 1);
    service.delete(AudioKind::Speech, &record.id).unwrap();
    assert_eq!(fixture.cache_count(&record.id), 0);
    assert!(!PathBuf::from(&record.path).exists());
    assert_eq!(service.get(&record.id).unwrap_err().code, ErrorCode::RecordNotFound);
}

#[test]
fn deletion_barrier_reaps_late_completion_and_prevents_cache_resurrection() {
    let fixture = Fixture::new();
    let record = fixture.save("第一句。");
    let (service, control) = fixture.service();
    service.start(&record.id).unwrap();
    control.started(&record);
    control.release(Action::FinishOnCancellation);
    service.delete(AudioKind::Speech, &record.id).unwrap();
    assert_eq!(control.active.load(Ordering::SeqCst), 0);
    assert_eq!(fixture.cache_count(&record.id), 0);
    assert!(!PathBuf::from(&record.path).exists());
    assert_eq!(service.start(&record.id).unwrap_err().code, ErrorCode::RecordNotFound);
    assert!(!service.inner.shared.lock().deleting.contains(&record.id));
}

#[test]
fn changed_audio_or_text_during_inference_discards_result_without_success_cache() {
    let fixture = Fixture::new();
    let record = fixture.save("第一句。");
    let (service, control) = fixture.service();
    service.start(&record.id).unwrap();
    control.started(&record);
    let mut audio = fs::read(&record.path).unwrap();
    audio[50] = 1;
    fs::write(&record.path, audio).unwrap();
    control.release(Action::Success);
    drained(&service);
    assert_eq!(service.get(&record.id).unwrap().status, SpeechAlignmentStatus::Absent);
    assert_eq!(fixture.cache_count(&record.id), 0);
    service.start(&record.id).unwrap();
    control.started(&record);
    fixture.history.connect().unwrap().execute("UPDATE speech_history SET text = '新的原文。' WHERE id = ?1", [&record.id]).unwrap();
    control.release(Action::Success);
    drained(&service);
    assert_eq!(service.get(&record.id).unwrap().status, SpeechAlignmentStatus::Absent);
    assert_eq!(fixture.cache_count(&record.id), 0);
}

#[test]
fn sql_failure_rolls_back_parent_and_cache_and_releases_delete_barrier() {
    let fixture = Fixture::new();
    let record = fixture.save("第一句。");
    let (service, control) = fixture.service();
    build_cache(&service, &control, &record);
    fixture.history.connect().unwrap().execute_batch(
        "CREATE TRIGGER reject_cache_delete BEFORE DELETE ON speech_alignment
         BEGIN SELECT RAISE(ABORT, 'controlled cache deletion failure'); END;"
    ).unwrap();
    assert_eq!(service.delete(AudioKind::Speech, &record.id).unwrap_err().code, ErrorCode::Database);
    assert_eq!(fixture.cache_count(&record.id), 1);
    assert!(PathBuf::from(&record.path).is_file());
    assert_eq!(service.get(&record.id).unwrap().status, SpeechAlignmentStatus::Ready);
    fixture.history.connect().unwrap().execute_batch("DROP TRIGGER reject_cache_delete").unwrap();
    service.delete(AudioKind::Speech, &record.id).unwrap();
    assert_eq!(fixture.cache_count(&record.id), 0);
}

#[cfg(windows)]
#[test]
fn unlink_failure_rolls_back_cache_and_parent_and_releases_delete_barrier() {
    use std::os::windows::fs::OpenOptionsExt;
    let fixture = Fixture::new();
    let record = fixture.save("第一句。");
    let (service, control) = fixture.service();
    build_cache(&service, &control, &record);
    let locked = fs::OpenOptions::new().read(true).share_mode(1).open(&record.path).unwrap();
    assert_eq!(service.delete(AudioKind::Speech, &record.id).unwrap_err().code, ErrorCode::FileCleanup);
    assert_eq!(fixture.cache_count(&record.id), 1);
    assert_eq!(service.get(&record.id).unwrap().status, SpeechAlignmentStatus::Ready);
    drop(locked);
    service.delete(AudioKind::Speech, &record.id).unwrap();
    assert_eq!(fixture.cache_count(&record.id), 0);
}

#[test]
fn invalid_worker_responses_are_rejected_before_cache_commit() {
    let fixture = Fixture::new();
    let record = fixture.save("第一句。第二句。");
    let (service, control) = fixture.service();
    let sentences = split_sentences(record.text.as_deref().unwrap());
    let valid = success(&sentences);
    let mut responses = Vec::new();
    let mut invalid = valid.clone(); invalid.protocol_version = 2; responses.push(invalid);
    let mut invalid = valid.clone(); invalid.duration = f64::NAN; responses.push(invalid);
    let mut invalid = valid.clone(); invalid.duration = f64::INFINITY; responses.push(invalid);
    let mut invalid = valid.clone(); invalid.segments.pop(); responses.push(invalid);
    let mut invalid = valid.clone(); invalid.segments[0].text = "改写原文".to_owned(); responses.push(invalid);
    let mut invalid = valid.clone(); invalid.segments[0].start = Some(-0.1); responses.push(invalid);
    let mut invalid = valid.clone(); invalid.segments[0].end = None; responses.push(invalid);
    let mut invalid = valid.clone(); invalid.segments[1].start = Some(0.5); responses.push(invalid);
    let mut invalid = valid.clone(); invalid.segments.swap(0, 1); responses.push(invalid);
    let mut invalid = valid.clone(); invalid.segments[0].end = Some(valid.duration + 1.0); responses.push(invalid);
    let mut invalid = valid.clone(); invalid.segments[0].start = Some(f64::INFINITY); responses.push(invalid);
    let mut invalid = valid.clone(); for segment in &mut invalid.segments { segment.start = None; segment.end = None; } responses.push(invalid);
    for invalid in responses {
        service.start(&record.id).unwrap();
        control.started(&record);
        control.release(Action::Result(invalid));
        drained(&service);
        let failed = service.get(&record.id).unwrap();
        assert_eq!(failed.status, SpeechAlignmentStatus::Failed);
        assert_eq!(failed.error.unwrap().code, ErrorCode::TaskFailed);
        assert_eq!(fixture.cache_count(&record.id), 0);
    }
    let mut partial = valid;
    partial.segments[1].start = None;
    partial.segments[1].end = None;
    partial.segments[1].partial = true;
    service.start(&record.id).unwrap();
    control.started(&record);
    control.release(Action::Result(partial));
    drained(&service);
    let ready = service.get(&record.id).unwrap();
    assert_eq!(ready.status, SpeechAlignmentStatus::Ready);
    assert!(ready.segments[1].start.is_none());
    assert!(ready.segments[1].partial);
}

#[test]
fn configuration_and_input_errors_are_safe_and_do_not_start_worker() {
    let fixture = Fixture::new();
    let record = fixture.save("第一句。");
    let empty = fixture.save("   ");
    let (service, control) = fixture.service();
    assert_eq!(service.start(&empty.id).unwrap_err().code, ErrorCode::InvalidInput);
    fs::write(&record.path, b"not a WAV").unwrap();
    assert_eq!(service.start(&record.id).unwrap_err().code, ErrorCode::InvalidAudio);
    fs::write(&record.path, wav()).unwrap();
    fs::remove_file(fixture.runtime.python_path().unwrap()).unwrap();
    let error = service.start(&record.id).unwrap_err();
    assert_eq!(error.code, ErrorCode::Configuration);
    assert!(error.message.contains("setup.ps1"));
    assert!(!error.message.contains(fixture.directory.path().to_str().unwrap()));
    assert_eq!(control.starts.load(Ordering::SeqCst), 0);
    let relative = Runtime { home: None, worker_path: PathBuf::from("worker.py") };
    assert_eq!(relative.home().unwrap_err().code, ErrorCode::Configuration);
}

#[test]
fn snapshot_serialization_matches_camel_case_ipc_contract() {
    let mut snapshot = ready("id", success(&["原文。".to_owned()]));
    let value = serde_json::to_value(&snapshot).unwrap();
    assert_eq!(value["status"], "ready");
    assert_eq!(value["segments"][0]["text"], "原文。");
    assert_eq!(value["segments"][0]["partial"], false);
    assert!(value["error"].is_null());
    snapshot.status = SpeechAlignmentStatus::Failed;
    snapshot.error = Some(worker::cancelled_error());
    assert_eq!(serde_json::to_value(snapshot).unwrap()["error"]["message"], "已取消时间轴分析");
}
