use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::{Client, RequestBuilder, StatusCode};
use crate::error::{AppError, AppResult, ErrorCode};
use super::model::{AudioOptions, Message, SpeechRequest, SpeechResponse};
use super::stream::PcmStream;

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
pub(super) const NETWORK_ERROR: &str = "无法连接 MiMo 或请求超时，请检查网络后重试";
const AUDIO_ERROR: &str = "API 未返回有效的音频数据";

pub(crate) struct MimoClient {
    client: Client,
    read_api_key: fn() -> Option<String>,
}

impl MimoClient {
    pub(crate) fn new(client: Client, read_api_key: fn() -> Option<String>) -> Self {
        Self { client, read_api_key }
    }

    pub fn configured(&self) -> bool {
        (self.read_api_key)().is_some()
    }

    pub async fn synthesize(
        &self,
        text: &str,
        voice: &str,
        style: &str,
    ) -> AppResult<Vec<u8>> {
        let response = self
            .speech_request(text, voice, style, false)?
            .send()
            .await
            .map_err(|error| AppError::with_source(ErrorCode::Network, NETWORK_ERROR, error))?;
        check_status(response.status())?;

        let body = response
            .bytes()
            .await
            .map_err(|error| AppError::with_source(ErrorCode::Network, NETWORK_ERROR, error))?;
        let result: SpeechResponse =
            serde_json::from_slice(&body)
                .map_err(|error| AppError::with_source(ErrorCode::InvalidResponse, AUDIO_ERROR, error))?;
        let encoded = &result
            .choices
            .first()
            .ok_or_else(|| AppError::new(ErrorCode::InvalidResponse, AUDIO_ERROR))?
            .message
            .audio
            .data;
        let audio = STANDARD
            .decode(encoded)
            .map_err(|error| AppError::with_source(ErrorCode::InvalidResponse, AUDIO_ERROR, error))?;
        if audio.len() < 12 || &audio[..4] != b"RIFF" || &audio[8..12] != b"WAVE" {
            return Err(AppError::new(ErrorCode::InvalidResponse, "API 返回的音频不是有效的 WAV 文件"));
        }
        Ok(audio)
    }

    pub(crate) async fn start_stream(
        &self,
        text: &str,
        voice: &str,
        style: &str,
    ) -> AppResult<PcmStream> {
        let response = self
            .speech_request(text, voice, style, true)?
            .send()
            .await
            .map_err(|error| AppError::with_source(ErrorCode::Network, NETWORK_ERROR, error))?;
        check_status(response.status())?;
        Ok(PcmStream::new(response))
    }

    fn speech_request(
        &self,
        text: &str,
        voice: &str,
        style: &str,
        streaming: bool,
    ) -> AppResult<RequestBuilder> {
        let text = text.trim();
        if text.is_empty() {
            return Err(AppError::new(ErrorCode::InvalidInput, "朗读文字不能为空"));
        }
        if !VOICES.contains(&voice) {
            return Err(AppError::new(ErrorCode::InvalidInput, "请选择有效的 MiMo 音色"));
        }
        let style = style.trim();
        let key = (self.read_api_key)()
            .ok_or_else(|| AppError::new(ErrorCode::Configuration, "请先设置环境变量 MIMO_API_KEY，然后重新启动应用"))?;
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

fn check_status(status: StatusCode) -> AppResult<()> {
    if status.is_success() {
        return Ok(());
    }
    let (code, hint) = match status {
        StatusCode::UNAUTHORIZED => (ErrorCode::Authentication, "认证失败，请核对密钥、套餐状态及对应接口地址"),
        StatusCode::FORBIDDEN => (ErrorCode::PermissionDenied, "没有访问权限"),
        StatusCode::TOO_MANY_REQUESTS => (ErrorCode::RateLimited, "额度不足或请求过于频繁"),
        _ => (ErrorCode::InvalidResponse, "请检查服务状态和请求参数"),
    };
    Err(AppError::new(code, format!("API 请求失败（HTTP {}）：{hint}", status.as_u16())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upstream_status_classification_does_not_require_response_details() {
        assert!(check_status(StatusCode::OK).is_ok());
        for (status, code) in [
            (StatusCode::UNAUTHORIZED, ErrorCode::Authentication),
            (StatusCode::FORBIDDEN, ErrorCode::PermissionDenied),
            (StatusCode::TOO_MANY_REQUESTS, ErrorCode::RateLimited),
            (StatusCode::BAD_REQUEST, ErrorCode::InvalidResponse),
            (StatusCode::INTERNAL_SERVER_ERROR, ErrorCode::InvalidResponse),
            (StatusCode::FOUND, ErrorCode::InvalidResponse),
        ] {
            assert_eq!(check_status(status).unwrap_err().code, code);
        }
    }

    #[test]
    fn invalid_inputs_and_missing_key_are_classified_before_sending() {
        let client = MimoClient::new(Client::new(), || None);
        assert_eq!(
            client.speech_request(" ", "苏打", "", false).unwrap_err().code,
            ErrorCode::InvalidInput
        );
        assert_eq!(
            client.speech_request("test", "invalid", "", true).unwrap_err().code,
            ErrorCode::InvalidInput
        );
        assert_eq!(
            client.speech_request("test", "苏打", "", true).unwrap_err().code,
            ErrorCode::Configuration
        );
    }
}
