use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use serde::Serialize;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::model::speech_alignment::AlignmentResult;

pub(super) const ALGORITHM_VERSION: &str = "sentence-alignment-v2-emission-frames";
const STDOUT_LIMIT: usize = 8 * 1024 * 1024;
const STDERR_LIMIT: usize = 256 * 1024;

#[derive(Clone)]
pub(super) struct Runtime {
    pub home: Option<PathBuf>,
    pub worker_path: PathBuf,
}

impl Runtime {
    pub fn new(data_dir: PathBuf, worker_path: PathBuf) -> Self {
        let home = match std::env::var_os("AUDIO_WORKBENCH_ALIGN_HOME") {
            Some(value) => {
                let path = PathBuf::from(value);
                path.is_absolute().then_some(path)
            }
            None => Some(data_dir.join("alignment")),
        };
        Self { home, worker_path }
    }

    pub fn home(&self) -> AppResult<&std::path::Path> {
        self.home.as_deref().ok_or_else(configuration_error)
    }

    pub fn python_path(&self) -> AppResult<PathBuf> {
        let home = self.home()?;
        Ok(home.join(if cfg!(windows) { "venv/Scripts/python.exe" } else { "venv/bin/python" }))
    }

    pub fn check_installation(&self) -> AppResult<()> {
        let home = self.home()?;
        if !self.python_path()?.is_file() || !self.worker_path.is_file()
            || !home.join("models/zh").is_dir() || !home.join("models/en").is_dir()
            || !home.join("nltk").is_dir()
        {
            return Err(configuration_error());
        }
        Ok(())
    }
}

pub(super) fn configuration_error() -> AppError {
    AppError::new(ErrorCode::Configuration,
        "本地逐句时间轴环境未安装或配置无效。请手动执行 alignment/setup.ps1 -Home <绝对运行目录>；默认运行目录为应用数据目录下的 alignment，也可设置 AUDIO_WORKBENCH_ALIGN_HOME 为绝对目录。分析不会自动下载资源。")
}

pub(super) fn task_error() -> AppError {
    AppError::new(ErrorCode::TaskFailed, "逐句时间轴分析失败，请重试；原文和普通回听仍可使用")
}

pub(super) fn cancelled_error() -> AppError {
    AppError::new(ErrorCode::Cancelled, "已取消时间轴分析")
}

#[derive(Default)]
pub(super) struct Cancellation {
    cancelled: AtomicBool,
    mutex: Mutex<()>,
    wake: Condvar,
}

impl Cancellation {
    pub fn cancel(&self) {
        let _guard = self.mutex.lock().unwrap_or_else(|error| error.into_inner());
        self.cancelled.store(true, Ordering::Release);
        self.wake.notify_all();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    pub fn wait(&self) {
        let guard = self.mutex.lock().unwrap_or_else(|error| error.into_inner());
        let _wait = self.wake.wait_timeout_while(guard, Duration::from_millis(50), |_| !self.is_cancelled());
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct WorkerRequest {
    pub protocol_version: u32,
    pub audio_path: PathBuf,
    pub sentences: Vec<String>,
}

pub(super) trait AlignmentWorker: Send + Sync {
    fn run(&self, runtime: &Runtime, request: WorkerRequest, cancel: &Cancellation) -> AppResult<AlignmentResult>;
}

pub(super) struct PythonWorker;

impl AlignmentWorker for PythonWorker {
    fn run(&self, runtime: &Runtime, request: WorkerRequest, cancel: &Cancellation) -> AppResult<AlignmentResult> {
        runtime.check_installation()?;
        if cancel.is_cancelled() {
            return Err(cancelled_error());
        }
        let mut command = Command::new(runtime.python_path()?);
        command.arg(&runtime.worker_path).arg("--home").arg(runtime.home()?)
            .env("HF_HUB_OFFLINE", "1")
            .env("HF_HUB_DISABLE_TELEMETRY", "1")
            .env("NLTK_DATA", runtime.home()?.join("nltk"))
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        let mut child = command.spawn().map_err(|error| {
            AppError::with_source(ErrorCode::Configuration, configuration_error().message, error)
        })?;
        // These handles are guaranteed by Stdio::piped, and are all joined before returning.
        let stdin = child.stdin.take().expect("piped alignment stdin");
        let stdout = child.stdout.take().expect("piped alignment stdout");
        let stderr = child.stderr.take().expect("piped alignment stderr");
        let exceeded = Arc::new(AtomicBool::new(false));
        let stdout_reader = bounded_reader(stdout, STDOUT_LIMIT, exceeded.clone());
        let stderr_reader = bounded_reader(stderr, STDERR_LIMIT, exceeded.clone());
        let writer = thread::spawn(move || {
            let mut stdin = stdin;
            serde_json::to_writer(&mut stdin, &request)?;
            stdin.flush().map_err(serde_json::Error::io)
        });
        let status = loop {
            if cancel.is_cancelled() || exceeded.load(Ordering::Acquire) {
                let _ = child.kill();
                break child.wait();
            }
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) => cancel.wait(),
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(error);
                }
            }
        };
        let written = writer.join();
        let output = stdout_reader.join();
        let diagnostic = stderr_reader.join();
        if cancel.is_cancelled() {
            return Err(cancelled_error());
        }
        if exceeded.load(Ordering::Acquire) {
            return Err(task_error());
        }
        let output = output.map_err(|_| task_error())?.map_err(|_| task_error())?;
        diagnostic.map_err(|_| task_error())?.map_err(|_| task_error())?;
        let status = status.map_err(|_| task_error())?;
        if !status.success() {
            return Err(worker_failure(&output));
        }
        written.map_err(|_| task_error())?.map_err(|_| task_error())?;
        serde_json::from_slice(&output).map_err(|_| task_error())
    }
}

fn bounded_reader<R: Read + Send + 'static>(mut pipe: R, limit: usize, exceeded: Arc<AtomicBool>)
    -> thread::JoinHandle<std::io::Result<Vec<u8>>>
{
    thread::spawn(move || {
        let mut output = Vec::new();
        let mut buffer = [0_u8; 8192];
        loop {
            let count = match pipe.read(&mut buffer) {
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                result => result?,
            };
            if count == 0 {
                return Ok(output);
            }
            if count > limit.saturating_sub(output.len()) {
                exceeded.store(true, Ordering::Release);
                // Keep draining until the owning thread kills and reaps the child.
            } else if !exceeded.load(Ordering::Acquire) {
                output.extend_from_slice(&buffer[..count]);
            }
        }
    })
}

fn worker_failure(output: &[u8]) -> AppError {
    // The worker's message/stderr may contain local paths or original text. Never expose it.
    let value: serde_json::Value = serde_json::from_slice(output).unwrap_or_default();
    match value.pointer("/error/code").and_then(serde_json::Value::as_str) {
        Some("configuration") => configuration_error(),
        Some("invalid_audio") => AppError::new(ErrorCode::InvalidAudio, "无法分析此 WAV 音频，文件可能损坏或不是受支持的 PCM 格式"),
        Some("invalid_input") => AppError::new(ErrorCode::InvalidInput, "原文没有可用于本地中英文对齐的内容"),
        Some("cancelled") => cancelled_error(),
        _ => task_error(),
    }
}

pub(super) fn read_manifest(runtime: &Runtime) -> AppResult<(Vec<u8>, fs::Metadata)> {
    let path = runtime.home()?.join("manifest.json");
    let file = fs::File::open(&path).map_err(|_| configuration_error())?;
    let before = file.metadata().map_err(|_| configuration_error())?;
    if !before.is_file() || before.len() > 1024 * 1024 {
        return Err(configuration_error());
    }
    let mut bytes = Vec::new();
    file.take(1024 * 1024 + 1).read_to_end(&mut bytes).map_err(|_| configuration_error())?;
    let after = fs::metadata(path).map_err(|_| configuration_error())?;
    if bytes.len() > 1024 * 1024 || !super::alignment_service::same_metadata(&before, &after) {
        return Err(configuration_error());
    }
    let manifest: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| configuration_error())?;
    if manifest.get("algorithmVersion").and_then(serde_json::Value::as_str) != Some(ALGORITHM_VERSION)
        || manifest.pointer("/models/zh/id").and_then(serde_json::Value::as_str)
            != Some("jonatasgrosman/wav2vec2-large-xlsr-53-chinese-zh-cn")
        || manifest.pointer("/models/zh/revision").and_then(serde_json::Value::as_str)
            != Some("99ccb2737be22b8bb50dcfcc39ad4d567fb90cfd")
        || manifest.pointer("/models/en/id").and_then(serde_json::Value::as_str)
            != Some("facebook/wav2vec2-base-960h")
        || manifest.pointer("/models/en/revision").and_then(serde_json::Value::as_str)
            != Some("22aad52d435eb6dbaf354bdad9b0da84ce7d6156")
        || !manifest.get("dependencies").and_then(serde_json::Value::as_object)
            .is_some_and(|dependencies| !dependencies.is_empty()
                && dependencies.values().all(|value| value.as_str().is_some_and(|version| !version.is_empty())))
    {
        return Err(configuration_error());
    }
    Ok((bytes, after))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn pipe_readers_bound_each_output_and_flag_overflow() {
        for limit in [STDOUT_LIMIT, STDERR_LIMIT] {
            let exceeded = Arc::new(AtomicBool::new(false));
            let reader = bounded_reader(Cursor::new(vec![b'x'; limit + 8192]), limit, exceeded.clone());
            let output = reader.join().unwrap().unwrap();
            assert!(exceeded.load(Ordering::Acquire));
            assert!(output.len() <= limit);
        }
        let exceeded = Arc::new(AtomicBool::new(false));
        let output = bounded_reader(Cursor::new(b"exact".to_vec()), 5, exceeded.clone()).join().unwrap().unwrap();
        assert_eq!(output, b"exact");
        assert!(!exceeded.load(Ordering::Acquire));
    }

    #[test]
    fn worker_error_contract_never_exposes_untrusted_message_or_paths() {
        for (code, expected) in [
            ("configuration", ErrorCode::Configuration),
            ("invalid_audio", ErrorCode::InvalidAudio),
            ("invalid_input", ErrorCode::InvalidInput),
            ("cancelled", ErrorCode::Cancelled),
            ("task_failed", ErrorCode::TaskFailed),
            ("unknown", ErrorCode::TaskFailed),
        ] {
            let error = worker_failure(serde_json::json!({
                "error": {"code": code, "message": "private original text E:/private/audio.wav"}
            }).to_string().as_bytes());
            assert_eq!(error.code, expected);
            assert!(!error.message.contains("private"));
        }
        assert_eq!(worker_failure(b"not JSON").code, ErrorCode::TaskFailed);
    }
}
