use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::{Client, RequestBuilder, StatusCode};
use serde::{Deserialize, Serialize};

#[path = "tts_stream.rs"]
mod stream;

pub(crate) use stream::PcmStream;

const VOICES: [&str; 9] = [
    "冰糖",
    "茉莉",
    "苏打",
    "白桦",
    "Mia",
    "Chloe",
    "Milo",
    "Dean",
    "mimo_default",
];
const NETWORK_ERROR: &str = "无法连接 MiMo 或请求超时，请检查网络后重试";
const AUDIO_ERROR: &str = "API 未返回有效的音频数据";

pub struct TtsService {
    client: Client,
}

impl TtsService {
    pub fn new() -> Result<Self, String> {
        let client = Client::builder()
            .read_timeout(Duration::from_secs(120))
            .connect_timeout(Duration::from_secs(15))
            .retry(reqwest::retry::never())
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| "无法初始化 MiMo 网络客户端".to_owned())?;
        Ok(Self { client })
    }

    pub fn configured(&self) -> bool {
        read_api_key().is_some()
    }

    pub async fn synthesize(
        &self,
        text: &str,
        voice: &str,
        style: &str,
    ) -> Result<Vec<u8>, String> {
        let response = self
            .speech_request(text, voice, style, false)?
            .send()
            .await
            .map_err(|_| NETWORK_ERROR.to_owned())?;
        check_status(response.status())?;

        let body = response
            .bytes()
            .await
            .map_err(|_| NETWORK_ERROR.to_owned())?;
        let result: SpeechResponse =
            serde_json::from_slice(&body).map_err(|_| AUDIO_ERROR.to_owned())?;
        let encoded = &result
            .choices
            .first()
            .ok_or_else(|| AUDIO_ERROR.to_owned())?
            .message
            .audio
            .data;
        let audio = STANDARD
            .decode(encoded)
            .map_err(|_| AUDIO_ERROR.to_owned())?;
        if audio.len() < 12 || &audio[..4] != b"RIFF" || &audio[8..12] != b"WAVE" {
            return Err("API 返回的音频不是有效的 WAV 文件".to_owned());
        }
        Ok(audio)
    }

    pub(crate) async fn start_stream(
        &self,
        text: &str,
        voice: &str,
        style: &str,
    ) -> Result<PcmStream, String> {
        let response = self
            .speech_request(text, voice, style, true)?
            .send()
            .await
            .map_err(|_| NETWORK_ERROR.to_owned())?;
        check_status(response.status())?;
        Ok(PcmStream::new(response))
    }

    fn speech_request(
        &self,
        text: &str,
        voice: &str,
        style: &str,
        streaming: bool,
    ) -> Result<RequestBuilder, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("朗读文字不能为空".to_owned());
        }
        if !VOICES.contains(&voice) {
            return Err("请选择有效的 MiMo 音色".to_owned());
        }
        let style = style.trim();
        let key = read_api_key()
            .ok_or_else(|| "请先设置环境变量 MIMO_API_KEY，然后重新启动应用".to_owned())?;
        let key = key.trim();
        let endpoint = if key.starts_with("tp-") || key.starts_with("ttp-") {
            "https://token-plan-cn.xiaomimimo.com/v1/chat/completions"
        } else {
            "https://api.xiaomimimo.com/v1/chat/completions"
        };

        let messages = [
            Message {
                role: "user",
                content: style,
            },
            Message {
                role: "assistant",
                content: text,
            },
        ];
        let messages = if style.is_empty() {
            &messages[1..]
        } else {
            &messages[..]
        };
        let request = SpeechRequest {
            model: "mimo-v2.5-tts",
            messages,
            audio: AudioOptions {
                format: if streaming { "pcm16" } else { "wav" },
                voice,
            },
            stream: streaming,
        };
        let request = self.client.post(endpoint).bearer_auth(key).json(&request);
        Ok(if streaming {
            request.header(reqwest::header::ACCEPT, "text/event-stream")
        } else {
            request.timeout(Duration::from_secs(120))
        })
    }
}

fn check_status(status: StatusCode) -> Result<(), String> {
    if status.is_success() {
        return Ok(());
    }
    let hint = match status {
        StatusCode::UNAUTHORIZED => "认证失败，请核对密钥、套餐状态及对应接口地址",
        StatusCode::FORBIDDEN => "没有访问权限",
        StatusCode::TOO_MANY_REQUESTS => "额度不足或请求过于频繁",
        _ => "请检查服务状态和请求参数",
    };
    Err(format!("API 请求失败（HTTP {}）：{hint}", status.as_u16()))
}

#[derive(Serialize)]
struct Message<'a> {
    role: &'static str,
    content: &'a str,
}

#[derive(Serialize)]
struct SpeechRequest<'a> {
    model: &'static str,
    messages: &'a [Message<'a>],
    audio: AudioOptions<'a>,
    stream: bool,
}

#[derive(Serialize)]
struct AudioOptions<'a> {
    format: &'static str,
    voice: &'a str,
}

#[derive(Deserialize)]
struct SpeechResponse {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: ResponseMessage,
}

#[derive(Deserialize)]
struct ResponseMessage {
    audio: ResponseAudio,
}

#[derive(Deserialize)]
struct ResponseAudio {
    data: String,
}

fn read_api_key() -> Option<String> {
    if let Ok(key) = std::env::var("MIMO_API_KEY") {
        if !key.trim().is_empty() {
            return Some(key);
        }
    }
    read_user_api_key()
}

#[cfg(windows)]
fn read_user_api_key() -> Option<String> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};

    let environment = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Environment")
        .ok()?;
    let key: String = environment.get_value("MIMO_API_KEY").ok()?;
    if key.trim().is_empty() {
        None
    } else {
        Some(key)
    }
}

#[cfg(not(windows))]
fn read_user_api_key() -> Option<String> {
    None
}
