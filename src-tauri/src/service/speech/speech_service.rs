use std::sync::Arc;

use crate::client::mimo::mimo_client::MimoClient;
use crate::error::{AppError, AppResult, ErrorCode};
use crate::model::audio_record::AudioRecord;
use crate::model::speech::{StreamEvent, StreamPhase};
use crate::service::history::history_service::{HistoryService, PendingSpeech};

use super::generation_task::TaskRegistry;

const SAVE_ERROR: &str = "音频与历史记录保存任务异常结束";

pub struct SpeechService {
    tts: MimoClient,
    history: HistoryService,
    tasks: TaskRegistry,
}

impl SpeechService {
    pub fn new(tts: MimoClient, history: HistoryService) -> Self {
        Self {
            tts,
            history,
            tasks: TaskRegistry::default(),
        }
    }

    pub fn configured(&self) -> bool {
        self.tts.configured()
    }

    pub async fn generate(
        &self,
        text: String,
        voice: String,
        style: String,
    ) -> AppResult<AudioRecord> {
        let audio = self.tts.synthesize(&text, &voice, &style).await?;
        let history = self.history.clone();
        tokio::task::spawn_blocking(move || history.save(&audio, &text, &voice, &style))
            .await
            .map_err(|error| AppError::with_source(ErrorCode::TaskFailed, SAVE_ERROR, error))?
    }

    pub async fn generate_stream<F, G>(
        &self,
        text: String,
        voice: String,
        style: String,
        on_audio: F,
        on_event: G,
    ) -> AppResult<AudioRecord>
    where
        F: Fn(Vec<u8>) -> AppResult<()> + Send + Sync,
        G: Fn(StreamEvent) -> AppResult<()> + Send + Sync,
    {
        let (guard, control) = self.tasks.register()?;
        let mut pending: Option<PendingSpeech> = None;
        let result = async {
            on_event(StreamEvent {
                task_id: guard.task_id().to_owned(),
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
                    Ok::<_, AppError>(writer)
                })
                .await
                .map_err(|error| AppError::with_source(ErrorCode::TaskFailed, SAVE_ERROR, error))??,
            );
            control.ensure_running()?;
            let mut sequence = 0_u64;
            while let Some(pcm) = control.cancellable(upstream.next_packet()).await? {
                if sequence == 0 {
                    on_event(StreamEvent {
                        task_id: guard.task_id().to_owned(),
                        phase: StreamPhase::Streaming,
                    })?;
                }
                let mut writer = pending.take().ok_or_else(|| AppError::new(ErrorCode::Internal, SAVE_ERROR))?;
                let append_control = Arc::clone(&control);
                let (writer, pcm) = tokio::task::spawn_blocking(move || {
                    append_control.ensure_running()?;
                    writer.append(&pcm)?;
                    append_control.ensure_running()?;
                    Ok::<_, AppError>((writer, pcm))
                })
                .await
                .map_err(|error| AppError::with_source(ErrorCode::TaskFailed, SAVE_ERROR, error))??;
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
                task_id: guard.task_id().to_owned(),
                phase: StreamPhase::Saving,
            })?;
            // This CAS is the single cancellation/commit boundary. No blocking
            // task which can insert a record is launched before it succeeds.
            control.begin_commit()?;
            let writer = pending.take().ok_or_else(|| AppError::new(ErrorCode::Internal, SAVE_ERROR))?;
            tokio::task::spawn_blocking(move || writer.finish())
                .await
                .map_err(|error| AppError::with_source(ErrorCode::TaskFailed, SAVE_ERROR, error))?
        }
        .await;

        // Explicit error/cancel returns await cleanup, rather than detaching an
        // owned writer. A dropped future is also safe through PendingSpeech RAII.
        if let Some(writer) = pending.take() {
            let _ = tokio::task::spawn_blocking(move || drop(writer)).await;
        }
        if control.is_cancelled() {
            Err(AppError::cancelled())
        } else {
            result
        }
    }

    pub fn cancel(&self, task_id: &str) -> AppResult<bool> {
        self.tasks.cancel(task_id)
    }

    pub fn acknowledge(&self, task_id: &str, sequence: u64) -> AppResult<()> {
        self.tasks.acknowledge(task_id, sequence)
    }

    pub fn cancel_all(&self) {
        self.tasks.cancel_all();
    }
}

#[cfg(test)]
#[path = "speech_service_tests.rs"]
mod tests;
