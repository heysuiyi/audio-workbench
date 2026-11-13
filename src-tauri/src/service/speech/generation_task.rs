use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::{Notify, oneshot};
use uuid::Uuid;
use crate::error::{AppError, AppResult, ErrorCode};

const TASK_ERROR: &str = "无法访问语音生成任务";
const RUNNING: u8 = 0;
const CANCELLED_STATE: u8 = 1;
const COMMITTING: u8 = 2;
const ACK_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Default)]
pub(super) struct TaskRegistry {
    tasks: Arc<Mutex<HashMap<String, Arc<TaskControl>>>>,
}

impl TaskRegistry {
    pub(super) fn register(&self) -> AppResult<(TaskGuard, Arc<TaskControl>)> {
        let task_id = Uuid::new_v4().to_string();
        let control = Arc::new(TaskControl::default());
        self.tasks
            .lock()
            .map_err(|_| AppError::new(ErrorCode::Internal, TASK_ERROR))?
            .insert(task_id.clone(), Arc::clone(&control));
        Ok((
            TaskGuard {
                task_id,
                registry: self.clone(),
            },
            control,
        ))
    }

    fn control(&self, task_id: &str) -> AppResult<Option<Arc<TaskControl>>> {
        Ok(self
            .tasks
            .lock()
            .map_err(|_| AppError::new(ErrorCode::Internal, TASK_ERROR))?
            .get(task_id)
            .cloned())
    }

    pub(super) fn cancel(&self, task_id: &str) -> AppResult<bool> {
        Ok(self
            .control(task_id)?
            .is_some_and(|control| control.cancel()))
    }

    pub(super) fn acknowledge(&self, task_id: &str, sequence: u64) -> AppResult<()> {
        self.control(task_id)?
            .ok_or_else(|| AppError::new(ErrorCode::TaskEnded, "语音生成任务已结束"))?
            .acknowledge(sequence)
    }

    pub(super) fn cancel_all(&self) {
        let tasks = self
            .tasks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for control in tasks.values() {
            control.cancel();
        }
    }
}

pub(super) struct TaskGuard {
    task_id: String,
    registry: TaskRegistry,
}

impl TaskGuard {
    pub(super) fn task_id(&self) -> &str {
        &self.task_id
    }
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
pub(super) struct TaskControl {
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

    pub(super) fn is_cancelled(&self) -> bool {
        self.state.load(Ordering::Acquire) == CANCELLED_STATE
    }

    pub(super) fn ensure_running(&self) -> AppResult<()> {
        if self.is_cancelled() {
            Err(AppError::cancelled())
        } else {
            Ok(())
        }
    }

    pub(super) fn begin_commit(&self) -> AppResult<()> {
        self.state
            .compare_exchange(RUNNING, COMMITTING, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| ())
            .map_err(|state| {
                if state == CANCELLED_STATE {
                    AppError::cancelled()
                } else {
                    AppError::new(ErrorCode::TaskState, "语音生成任务已进入保存阶段")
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

    pub(super) async fn cancellable<T>(
        &self,
        operation: impl Future<Output = AppResult<T>>,
    ) -> AppResult<T> {
        tokio::select! {
            biased;
            _ = self.cancelled() => Err(AppError::cancelled()),
            result = operation => {
                self.ensure_running()?;
                result
            }
        }
    }

    pub(super) fn expect_acknowledgement(&self, sequence: u64) -> AppResult<oneshot::Receiver<()>> {
        self.ensure_running()?;
        let mut pending = self
            .acknowledgement
            .lock()
            .map_err(|_| AppError::new(ErrorCode::Internal, TASK_ERROR))?;
        if pending.is_some() {
            return Err(AppError::new(ErrorCode::TaskState, "上一块音频尚未确认接收"));
        }
        let (sender, receiver) = oneshot::channel();
        *pending = Some(Acknowledgement { sequence, sender });
        Ok(receiver)
    }

    fn acknowledge(&self, sequence: u64) -> AppResult<()> {
        self.ensure_running()?;
        let mut pending = self
            .acknowledgement
            .lock()
            .map_err(|_| AppError::new(ErrorCode::Internal, TASK_ERROR))?;
        if pending.as_ref().map(|ack| ack.sequence) != Some(sequence) {
            return Err(AppError::new(ErrorCode::TaskState, "音频接收确认序号不匹配"));
        }
        pending
            .take()
            .ok_or_else(|| AppError::new(ErrorCode::Internal, TASK_ERROR))?
            .sender
            .send(())
            .map_err(|_| AppError::new(ErrorCode::TaskEnded, "语音生成任务已结束"))
    }

    pub(super) async fn wait_for_acknowledgement(
        &self,
        receiver: oneshot::Receiver<()>,
    ) -> AppResult<()> {
        self.cancellable(async {
            tokio::time::timeout(ACK_TIMEOUT, receiver)
                .await
                .map_err(|error| AppError::with_source(ErrorCode::AudioDelivery, "音频接收确认超时，已停止生成", error))?
                .map_err(|error| AppError::with_source(ErrorCode::AudioDelivery, "音频接收通道已关闭", error))
        })
        .await
    }
}

#[cfg(test)]
#[path = "generation_task_tests.rs"]
mod tests;
