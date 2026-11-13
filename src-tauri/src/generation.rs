use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use tokio::sync::{Notify, oneshot};
use uuid::Uuid;

use crate::history::{AudioKind, AudioRecord, HistoryStore, PendingSpeech};
use crate::tts::TtsService;

const CANCELLED: &str = "已取消生成";
const TASK_ERROR: &str = "无法访问语音生成任务";
const SAVE_ERROR: &str = "音频与历史记录保存任务异常结束";
const RUNNING: u8 = 0;
const CANCELLED_STATE: u8 = 1;
const COMMITTING: u8 = 2;
const ACK_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StreamPhase {
    Requesting,
    Streaming,
    Saving,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamEvent {
    pub task_id: String,
    pub phase: StreamPhase,
}

pub struct SpeechGeneration {
    tts: TtsService,
    history: HistoryStore,
    tasks: TaskRegistry,
}

impl SpeechGeneration {
    pub fn new(data_dir: PathBuf) -> Result<Self, String> {
        Ok(Self {
            tts: TtsService::new()?,
            history: HistoryStore::new(data_dir)?,
            tasks: TaskRegistry::default(),
        })
    }

    pub fn configured(&self) -> bool {
        self.tts.configured()
    }

    pub async fn generate(
        &self,
        text: String,
        voice: String,
        style: String,
    ) -> Result<AudioRecord, String> {
        let audio = self.tts.synthesize(&text, &voice, &style).await?;
        let history = self.history.clone();
        tokio::task::spawn_blocking(move || history.save(&audio, &text, &voice, &style))
            .await
            .map_err(|_| SAVE_ERROR.to_owned())?
    }

    pub async fn generate_stream<F, G>(
        &self,
        text: String,
        voice: String,
        style: String,
        on_audio: F,
        on_event: G,
    ) -> Result<AudioRecord, String>
    where
        F: Fn(Vec<u8>) -> Result<(), String> + Send + Sync,
        G: Fn(StreamEvent) -> Result<(), String> + Send + Sync,
    {
        let (guard, control) = self.tasks.register()?;
        let mut pending: Option<PendingSpeech> = None;
        let result = async {
            on_event(StreamEvent {
                task_id: guard.task_id.clone(),
                phase: StreamPhase::Requesting,
            })?;
            let mut upstream = control
                .cancellable(self.tts.start_stream(&text, &voice, &style))
                .await?;
            let history = self.history.clone();
            let begin_control = Arc::clone(&control);
            pending = Some(
                tokio::task::spawn_blocking(move || {
                    begin_control.ensure_running()?;
                    let writer = history.begin_stream(&text, &voice, &style)?;
                    begin_control.ensure_running()?;
                    Ok::<_, String>(writer)
                })
                .await
                .map_err(|_| SAVE_ERROR.to_owned())??,
            );
            control.ensure_running()?;
            let mut sequence = 0_u64;
            while let Some(pcm) = control.cancellable(upstream.next_packet()).await? {
                if sequence == 0 {
                    on_event(StreamEvent {
                        task_id: guard.task_id.clone(),
                        phase: StreamPhase::Streaming,
                    })?;
                }
                let mut writer = pending.take().ok_or_else(|| SAVE_ERROR.to_owned())?;
                let append_control = Arc::clone(&control);
                let (writer, pcm) = tokio::task::spawn_blocking(move || {
                    append_control.ensure_running()?;
                    writer.append(&pcm)?;
                    append_control.ensure_running()?;
                    Ok::<_, String>((writer, pcm))
                })
                .await
                .map_err(|_| SAVE_ERROR.to_owned())??;
                pending = Some(writer);
                control.ensure_running()?;
                sequence += 1;
                // Arm before sending: a synchronous/very fast renderer ACK must
                // not race the registration of this packet's acknowledgement.
                let acknowledgement = control.expect_acknowledgement(sequence)?;
                on_audio(pcm)?;
                control.wait_for_acknowledgement(acknowledgement).await?;
            }
            drop(upstream);
            control.ensure_running()?;
            on_event(StreamEvent {
                task_id: guard.task_id.clone(),
                phase: StreamPhase::Saving,
            })?;
            // This CAS is the single cancellation/commit boundary. No blocking
            // task which can insert a record is launched before it succeeds.
            control.begin_commit()?;
            let writer = pending.take().ok_or_else(|| SAVE_ERROR.to_owned())?;
            tokio::task::spawn_blocking(move || writer.finish())
                .await
                .map_err(|_| SAVE_ERROR.to_owned())?
        }
        .await;

        // Explicit error/cancel returns await cleanup, rather than detaching an
        // owned writer. A dropped future is also safe through PendingSpeech RAII.
        if let Some(writer) = pending.take() {
            let _ = tokio::task::spawn_blocking(move || drop(writer)).await;
        }
        if control.is_cancelled() {
            Err(CANCELLED.to_owned())
        } else {
            result
        }
    }

    pub fn cancel(&self, task_id: &str) -> Result<bool, String> {
        Ok(self
            .tasks
            .control(task_id)?
            .is_some_and(|control| control.cancel()))
    }

    pub fn acknowledge(&self, task_id: &str, sequence: u64) -> Result<(), String> {
        self.tasks
            .control(task_id)?
            .ok_or_else(|| "语音生成任务已结束".to_owned())?
            .acknowledge(sequence)
    }

    pub fn cancel_all(&self) {
        let tasks = self
            .tasks
            .tasks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for control in tasks.values() {
            control.cancel();
        }
    }

    pub async fn list_history(&self, kind: AudioKind) -> Result<Vec<AudioRecord>, String> {
        let history = self.history.clone();
        tokio::task::spawn_blocking(move || history.list(kind))
            .await
            .map_err(|_| "历史记录读取任务异常结束".to_owned())?
    }

    pub async fn get_record(&self, kind: AudioKind, id: String) -> Result<AudioRecord, String> {
        let history = self.history.clone();
        tokio::task::spawn_blocking(move || history.get(kind, &id))
            .await
            .map_err(|_| "历史记录读取任务异常结束".to_owned())?
    }

    pub async fn rename_record(&self, kind: AudioKind, id: String, title: String) -> Result<AudioRecord, String> {
        let history = self.history.clone();
        tokio::task::spawn_blocking(move || history.rename(kind, &id, &title))
            .await
            .map_err(|_| "历史记录重命名任务异常结束".to_owned())?
    }

    pub async fn delete_record(&self, kind: AudioKind, id: String) -> Result<(), String> {
        let history = self.history.clone();
        tokio::task::spawn_blocking(move || history.delete(kind, &id))
            .await
            .map_err(|_| "历史记录删除任务异常结束".to_owned())?
    }

    pub async fn export_record(&self, kind: AudioKind, id: String, destination: PathBuf) -> Result<(), String> {
        let history = self.history.clone();
        tokio::task::spawn_blocking(move || history.export(kind, &id, &destination))
            .await
            .map_err(|_| "音频导出任务异常结束".to_owned())?
    }
}

#[derive(Clone, Default)]
struct TaskRegistry {
    tasks: Arc<Mutex<HashMap<String, Arc<TaskControl>>>>,
}

impl TaskRegistry {
    fn register(&self) -> Result<(TaskGuard, Arc<TaskControl>), String> {
        let task_id = Uuid::new_v4().to_string();
        let control = Arc::new(TaskControl::default());
        self.tasks
            .lock()
            .map_err(|_| TASK_ERROR.to_owned())?
            .insert(task_id.clone(), Arc::clone(&control));
        Ok((
            TaskGuard {
                task_id,
                registry: self.clone(),
            },
            control,
        ))
    }

    fn control(&self, task_id: &str) -> Result<Option<Arc<TaskControl>>, String> {
        Ok(self
            .tasks
            .lock()
            .map_err(|_| TASK_ERROR.to_owned())?
            .get(task_id)
            .cloned())
    }
}

struct TaskGuard {
    task_id: String,
    registry: TaskRegistry,
}

impl Drop for TaskGuard {
    fn drop(&mut self) {
        self.registry
            .tasks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&self.task_id);
    }
}

#[derive(Default)]
struct TaskControl {
    state: AtomicU8,
    cancellation: Notify,
    acknowledgement: Mutex<Option<Acknowledgement>>,
}

struct Acknowledgement {
    sequence: u64,
    sender: oneshot::Sender<()>,
}

impl TaskControl {
    fn cancel(&self) -> bool {
        if self
            .state
            .compare_exchange(RUNNING, CANCELLED_STATE, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return false;
        }
        self.cancellation.notify_waiters();
        true
    }

    fn is_cancelled(&self) -> bool {
        self.state.load(Ordering::Acquire) == CANCELLED_STATE
    }

    fn ensure_running(&self) -> Result<(), String> {
        if self.is_cancelled() {
            Err(CANCELLED.to_owned())
        } else {
            Ok(())
        }
    }

    fn begin_commit(&self) -> Result<(), String> {
        self.state
            .compare_exchange(RUNNING, COMMITTING, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| ())
            .map_err(|state| {
                if state == CANCELLED_STATE {
                    CANCELLED.to_owned()
                } else {
                    "语音生成任务已进入保存阶段".to_owned()
                }
            })
    }

    async fn cancelled(&self) {
        loop {
            let notified = self.cancellation.notified();
            tokio::pin!(notified);
            // Register before inspecting state so notify_waiters cannot fall in
            // the gap between that inspection and the first await/poll.
            notified.as_mut().enable();
            if self.is_cancelled() {
                return;
            }
            notified.await;
        }
    }

    async fn cancellable<T>(
        &self,
        operation: impl Future<Output = Result<T, String>>,
    ) -> Result<T, String> {
        tokio::select! {
            biased;
            _ = self.cancelled() => Err(CANCELLED.to_owned()),
            result = operation => {
                self.ensure_running()?;
                result
            }
        }
    }

    fn expect_acknowledgement(&self, sequence: u64) -> Result<oneshot::Receiver<()>, String> {
        self.ensure_running()?;
        let mut pending = self
            .acknowledgement
            .lock()
            .map_err(|_| TASK_ERROR.to_owned())?;
        if pending.is_some() {
            return Err("上一块音频尚未确认接收".to_owned());
        }
        let (sender, receiver) = oneshot::channel();
        *pending = Some(Acknowledgement { sequence, sender });
        Ok(receiver)
    }

    fn acknowledge(&self, sequence: u64) -> Result<(), String> {
        self.ensure_running()?;
        let mut pending = self
            .acknowledgement
            .lock()
            .map_err(|_| TASK_ERROR.to_owned())?;
        if pending.as_ref().map(|ack| ack.sequence) != Some(sequence) {
            return Err("音频接收确认序号不匹配".to_owned());
        }
        pending
            .take()
            .ok_or_else(|| TASK_ERROR.to_owned())?
            .sender
            .send(())
            .map_err(|_| "语音生成任务已结束".to_owned())
    }

    async fn wait_for_acknowledgement(
        &self,
        receiver: oneshot::Receiver<()>,
    ) -> Result<(), String> {
        self.cancellable(async {
            tokio::time::timeout(ACK_TIMEOUT, receiver)
                .await
                .map_err(|_| "音频接收确认超时，已停止生成".to_owned())?
                .map_err(|_| "音频接收通道已关闭".to_owned())
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Barrier;

    use super::*;

    #[test]
    fn accepted_cancellation_prevents_commit_and_commit_rejects_cancellation() {
        let cancelled = TaskControl::default();
        assert!(cancelled.cancel());
        assert_eq!(cancelled.begin_commit().unwrap_err(), CANCELLED);
        assert!(!cancelled.cancel());

        let committing = TaskControl::default();
        committing.begin_commit().unwrap();
        assert!(!committing.cancel());
        assert!(!committing.is_cancelled());
    }

    #[test]
    fn cancellation_commit_race_has_exactly_one_winner() {
        for _ in 0..32 {
            let control = Arc::new(TaskControl::default());
            let barrier = Arc::new(Barrier::new(2));
            let cancelling = Arc::clone(&control);
            let start = Arc::clone(&barrier);
            let thread = std::thread::spawn(move || {
                start.wait();
                cancelling.cancel()
            });
            barrier.wait();
            let committed = control.begin_commit().is_ok();
            let cancelled = thread.join().unwrap();
            assert_ne!(committed, cancelled);
            assert_eq!(control.is_cancelled(), cancelled);
        }
    }

    #[tokio::test]
    async fn only_exact_ack_releases_waiter_and_fast_ack_is_retained() {
        let control = TaskControl::default();
        let receiver = control.expect_acknowledgement(1).unwrap();
        assert!(control.acknowledge(2).is_err());
        assert!(control.expect_acknowledgement(2).is_err());
        control.acknowledge(1).unwrap();
        control.wait_for_acknowledgement(receiver).await.unwrap();
        assert!(control.acknowledge(1).is_err());
        let receiver = control.expect_acknowledgement(2).unwrap();
        control.acknowledge(2).unwrap();
        control.wait_for_acknowledgement(receiver).await.unwrap();
    }

    #[tokio::test]
    async fn cancellation_interrupts_ack_and_unready_operation_without_lost_notification() {
        let control = TaskControl::default();
        let receiver = control.expect_acknowledgement(1).unwrap();
        assert!(control.cancel());
        assert_eq!(
            control.wait_for_acknowledgement(receiver).await.unwrap_err(),
            CANCELLED
        );
        assert_eq!(
            control
                .cancellable(std::future::pending::<Result<(), String>>())
                .await
                .unwrap_err(),
            CANCELLED
        );
    }

    #[tokio::test]
    async fn dropped_task_future_removes_registry_entry() {
        let registry = TaskRegistry::default();
        let (guard, _control) = registry.register().unwrap();
        let task_id = guard.task_id.clone();
        let (started, ready) = oneshot::channel();
        let task = tokio::spawn(async move {
            let _guard = guard;
            started.send(()).unwrap();
            std::future::pending::<()>().await;
        });
        ready.await.unwrap();
        assert!(registry.control(&task_id).unwrap().is_some());
        task.abort();
        let _ = task.await;
        assert!(registry.control(&task_id).unwrap().is_none());
    }

    #[test]
    fn panic_unwind_removes_registry_entry() {
        let registry = TaskRegistry::default();
        let (guard, _control) = registry.register().unwrap();
        let task_id = guard.task_id.clone();
        assert!(std::panic::catch_unwind(move || {
            let _guard = guard;
            panic!("task failed");
        })
        .is_err());
        assert!(registry.control(&task_id).unwrap().is_none());
    }

    #[tokio::test]
    async fn cancellation_from_first_event_never_requests_or_creates_history() {
        let directory = tempfile::tempdir().unwrap();
        let generation = SpeechGeneration::new(directory.path().to_path_buf()).unwrap();
        let result = generation
            .generate_stream(
                "test".to_owned(),
                "苏打".to_owned(),
                String::new(),
                |_| panic!("cancelled request emitted audio"),
                |event| {
                    assert_eq!(event.phase, StreamPhase::Requesting);
                    assert!(generation.cancel(&event.task_id).unwrap());
                    Ok(())
                },
            )
            .await;
        assert_eq!(result.unwrap_err(), CANCELLED);
        assert!(generation.tasks.tasks.lock().unwrap().is_empty());
        assert!(generation.list_history(AudioKind::Speech).await.unwrap().is_empty());
    }
}
