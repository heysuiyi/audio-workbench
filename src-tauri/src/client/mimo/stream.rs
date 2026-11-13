use std::borrow::Cow;

use base64::{Engine, engine::general_purpose::STANDARD};
use bytes::{Buf, Bytes};
use reqwest::Response;
use serde::Deserialize;
use crate::error::{AppError, AppResult, ErrorCode};

use super::mimo_client::NETWORK_ERROR;

pub(crate) const MAX_PCM_PACKET: usize = 48_000;
const MAX_EVENT_BYTES: usize = 16 * 1024 * 1024;
const STREAM_ERROR: &str = "API 返回了无效的流式音频数据";
const TRUNCATED_ERROR: &str = "流式连接提前结束，音频可能不完整";
const SAMPLE_ERROR: &str = "音频数据不完整：PCM 样本被截断";

pub(crate) struct PcmStream {
    response: Response,
    incoming: Bytes,
    sse: SseDecoder,
    pcm: PcmDecoder,
}

impl PcmStream {
    pub(super) fn new(response: Response) -> Self {
        Self {
            response,
            incoming: Bytes::new(),
            sse: SseDecoder::default(),
            pcm: PcmDecoder::default(),
        }
    }

    pub(crate) async fn next_packet(&mut self) -> AppResult<Option<Vec<u8>>> {
        loop {
            if let Some(packet) = self.pcm.take_packet() {
                return Ok(Some(packet));
            }
            if self.pcm.finished {
                return Ok(None);
            }
            if !self.incoming.is_empty() {
                let (consumed, event) = self.sse.feed(&self.incoming)?;
                self.incoming.advance(consumed);
                if let Some(event) = event {
                    self.pcm.event(&event)?;
                }
                continue;
            }
            match self
                .response
                .chunk()
                .await
                .map_err(|error| AppError::with_source(ErrorCode::Network, NETWORK_ERROR, error))?
            {
                Some(bytes) => self.incoming = bytes,
                None => {
                    if let Some(event) = self.sse.end()? {
                        self.pcm.event(&event)?;
                    }
                    if !self.pcm.finished {
                        return Err(AppError::new(ErrorCode::InvalidResponse, TRUNCATED_ERROR));
                    }
                }
            }
        }
    }
}

#[derive(Default)]
struct SseDecoder {
    line: Vec<u8>,
    data: Vec<u8>,
    has_data: bool,
    skip_lf: bool,
    seen_line: bool,
}

impl SseDecoder {
    // Stop at one event, leaving later events in the HTTP chunk unread until ACK.
    fn feed(&mut self, bytes: &[u8]) -> AppResult<(usize, Option<Vec<u8>>)> {
        for (index, &byte) in bytes.iter().enumerate() {
            if self.skip_lf {
                self.skip_lf = false;
                if byte == b'\n' {
                    continue;
                }
            }
            if byte == b'\r' || byte == b'\n' {
                self.skip_lf = byte == b'\r';
                if let Some(event) = self.end_line()? {
                    return Ok((index + 1, Some(event)));
                }
            } else {
                if self.line.len() + self.data.len() >= MAX_EVENT_BYTES {
                    return Err(AppError::new(ErrorCode::InvalidResponse, "流式音频事件过大，无法安全处理"));
                }
                self.line.push(byte);
            }
        }
        Ok((bytes.len(), None))
    }

    fn end_line(&mut self) -> AppResult<Option<Vec<u8>>> {
        // An optional UTF-8 BOM belongs only to the start of an SSE stream.
        let first_line = !self.seen_line;
        self.seen_line = true;
        let line = if first_line {
            self.line
                .strip_prefix(&[0xef, 0xbb, 0xbf])
                .unwrap_or(&self.line)
        } else {
            &self.line
        };
        std::str::from_utf8(line)
            .map_err(|error| AppError::with_source(ErrorCode::InvalidResponse, STREAM_ERROR, error))?;
        if line.is_empty() {
            self.line.clear();
            return Ok(self.dispatch());
        }
        let (field, value) = match line.iter().position(|&byte| byte == b':') {
            Some(colon) => (&line[..colon], &line[colon + 1..]),
            None => (line, &[][..]),
        };
        if field == b"data" {
            if self.has_data {
                self.data.push(b'\n');
            }
            self.data
                .extend_from_slice(value.strip_prefix(b" ").unwrap_or(value));
            self.has_data = true;
        }
        self.line.clear();
        Ok(None)
    }

    fn dispatch(&mut self) -> Option<Vec<u8>> {
        if !self.has_data {
            return None;
        }
        self.has_data = false;
        Some(std::mem::take(&mut self.data))
    }

    fn end(&mut self) -> AppResult<Option<Vec<u8>>> {
        if !self.line.is_empty() {
            if let Some(event) = self.end_line()? {
                return Ok(Some(event));
            }
        }
        Ok(self.dispatch())
    }
}

#[derive(Default)]
struct PcmDecoder {
    pending: Vec<u8>,
    offset: usize,
    trailing: Option<u8>,
    received_audio: bool,
    finished: bool,
}

impl PcmDecoder {
    fn event(&mut self, data: &[u8]) -> AppResult<()> {
        if data == b"[DONE]" {
            return self.complete();
        }
        let event: Envelope<'_> =
            serde_json::from_slice(data)
                .map_err(|error| AppError::with_source(ErrorCode::InvalidResponse, STREAM_ERROR, error))?;
        if event.error.is_some() {
            return Err(AppError::new(ErrorCode::InvalidResponse, "服务端在流式响应中返回错误，请检查账户或稍后重试"));
        }
        let terminal = event
            .choices
            .iter()
            .any(|choice| {
                choice
                    .finish_reason
                    .as_ref()
                    .is_some_and(|reason| !reason.is_empty())
            });
        let capacity = event
            .choices
            .iter()
            .filter_map(|choice| choice.delta.as_ref()?.audio.as_ref()?.data.as_ref())
            .map(|data| base64::decoded_len_estimate(data.len()))
            .sum::<usize>()
            + usize::from(self.trailing.is_some());
        let mut pcm = Vec::with_capacity(capacity);
        if let Some(byte) = self.trailing.take() {
            pcm.push(byte);
        }
        for choice in &event.choices {
            if let Some(data) = choice
                .delta
                .as_ref()
                .and_then(|delta| delta.audio.as_ref())
                .and_then(|audio| audio.data.as_ref())
            {
                STANDARD
                    .decode_vec(data.as_bytes(), &mut pcm)
                    .map_err(|error| AppError::with_source(ErrorCode::InvalidResponse, STREAM_ERROR, error))?;
            }
        }
        if pcm.len() % 2 != 0 {
            self.trailing = pcm.pop();
        }
        self.received_audio |= !pcm.is_empty();
        // Completion is checked after decoding: a terminal event may carry audio.
        if terminal {
            self.complete()?;
        }
        self.pending = pcm;
        self.offset = 0;
        Ok(())
    }

    fn complete(&mut self) -> AppResult<()> {
        if self.trailing.is_some() {
            return Err(AppError::new(ErrorCode::InvalidResponse, SAMPLE_ERROR));
        }
        if !self.received_audio {
            return Err(AppError::new(ErrorCode::InvalidResponse, "服务端没有返回音频"));
        }
        self.finished = true;
        Ok(())
    }

    fn take_packet(&mut self) -> Option<Vec<u8>> {
        if self.pending.is_empty() {
            return None;
        }
        if self.pending.len() <= MAX_PCM_PACKET {
            return Some(std::mem::take(&mut self.pending));
        }
        // Only oversized events are copied, once per bounded IPC packet. Keep an
        // offset instead of repeatedly shifting/copying the entire remainder.
        let end = (self.offset + MAX_PCM_PACKET).min(self.pending.len());
        let packet = self.pending[self.offset..end].to_vec();
        self.offset = end;
        if end == self.pending.len() {
            self.pending = Vec::new();
            self.offset = 0;
        }
        Some(packet)
    }
}

#[derive(Deserialize)]
struct Envelope<'a> {
    #[serde(default, borrow)]
    choices: Vec<StreamChoice<'a>>,
    error: Option<serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
struct StreamChoice<'a> {
    #[serde(borrow)]
    delta: Option<Delta<'a>>,
    #[serde(borrow)]
    finish_reason: Option<Cow<'a, str>>,
}

#[derive(Deserialize)]
struct Delta<'a> {
    #[serde(borrow)]
    audio: Option<AudioDelta<'a>>,
}

#[derive(Deserialize)]
struct AudioDelta<'a> {
    #[serde(borrow)]
    data: Option<Cow<'a, str>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(parts: &[&[u8]]) -> AppResult<Vec<Vec<u8>>> {
        let mut sse = SseDecoder::default();
        let mut pcm = PcmDecoder::default();
        let mut packets = Vec::new();
        for part in parts {
            let mut remaining = *part;
            while !remaining.is_empty() && !pcm.finished {
                let (consumed, event) = sse.feed(remaining)?;
                remaining = &remaining[consumed..];
                if let Some(event) = event {
                    pcm.event(&event)?;
                    while let Some(packet) = pcm.take_packet() {
                        packets.push(packet);
                    }
                }
            }
        }
        if !pcm.finished {
            if let Some(event) = sse.end()? {
                pcm.event(&event)?;
                while let Some(packet) = pcm.take_packet() {
                    packets.push(packet);
                }
            }
        }
        if !pcm.finished {
            return Err(AppError::new(ErrorCode::InvalidResponse, TRUNCATED_ERROR));
        }
        Ok(packets)
    }

    fn event(audio: &[u8], finish: &str) -> String {
        format!(
            "data: {{\"choices\":[{{\"delta\":{{\"audio\":{{\"data\":\"{}\"}}}},\"finish_reason\":{finish}}}]}}\r\n\r\n",
            STANDARD.encode(audio)
        )
    }

    #[test]
    fn every_fragment_boundary_preserves_utf8_crlf_multiline_and_terminal_audio() {
        let stream = concat!(
            "\u{feff}: 语音\r\n",
            "event: message\r\n",
            "data: {\"choices\": [\r\n",
            "data: {\"delta\":{\"audio\":{\"data\":\"AQ==\"}}}]}\r\n\r\n",
            "data: {\"choices\":[{\"delta\":{\"audio\":{\"data\":\"AgME\"}},",
            "\"finish_reason\":\"stop\"}]}\r\n\r\n",
            "data: [DONE]\r\n\r\n"
        );
        for split in 0..=stream.len() {
            let parts = [&stream.as_bytes()[..split], &stream.as_bytes()[split..]];
            assert_eq!(decode(&parts).unwrap().concat(), vec![1, 2, 3, 4]);
        }
        let single_bytes: Vec<&[u8]> = stream.as_bytes().chunks(1).collect();
        assert_eq!(decode(&single_bytes).unwrap().concat(), vec![1, 2, 3, 4]);
    }

    #[test]
    fn done_and_finish_reason_both_complete_including_final_line_without_newline() {
        let mut stream = event(&[1, 2], "null");
        stream.push_str("data: [DONE]");
        assert_eq!(decode(&[stream.as_bytes()]).unwrap(), vec![vec![1, 2]]);
        let stream = event(&[3, 4], "\"stop\"");
        assert_eq!(decode(&[stream.as_bytes()]).unwrap(), vec![vec![3, 4]]);
    }

    #[test]
    fn premature_eof_and_truncated_sample_never_complete() {
        let audio = event(&[1, 2], "null");
        assert_eq!(decode(&[audio.as_bytes()]).unwrap_err().code, ErrorCode::InvalidResponse);
        let mut odd = event(&[1], "null");
        odd.push_str("data: [DONE]\n\n");
        assert_eq!(decode(&[odd.as_bytes()]).unwrap_err().code, ErrorCode::InvalidResponse);
        let terminal_odd = event(&[1, 2, 3], "\"stop\"");
        assert_eq!(decode(&[terminal_odd.as_bytes()]).unwrap_err().code, ErrorCode::InvalidResponse);
        assert_eq!(decode(&[b"data: [DONE]\n\n"]).unwrap_err().code, ErrorCode::InvalidResponse);
        assert_eq!(decode(&[b"data: {\"choices\":["]).unwrap_err().code, ErrorCode::InvalidResponse);
    }

    #[test]
    fn malformed_json_base64_and_server_errors_are_rejected() {
        for data in [
            &b"data: not-json\n\n"[..],
            &b"data: {\"choices\":[{\"delta\":{\"audio\":{\"data\":\"!bad\"}}}]}\n\n"[..],
            &b"data: {\"error\":{\"message\":\"private server details\"}}\n\n"[..],
            &b"data: {\"choices\":\"invalid\"}\n\n"[..],
        ] {
            let error = decode(&[data]).unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidResponse);
            assert!(!serde_json::to_string(&error).unwrap().contains("private server details"));
        }
    }

    #[test]
    fn malformed_response_keeps_private_cause_out_of_public_payload() {
        let error = decode(&[
            b"data: {\"choices\":\"private server details\"}\n\n",
        ]).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidResponse);
        let source = std::error::Error::source(&error).unwrap();
        assert!(source.to_string().contains("private server details"));
        assert!(!error.to_string().contains("private server details"));
        assert!(!serde_json::to_string(&error).unwrap().contains("private server details"));
    }

    #[test]
    fn packets_are_aligned_bounded_and_preserve_samples() {
        let audio: Vec<u8> = (0..MAX_PCM_PACKET * 2 + 4)
            .map(|index| (index % 251) as u8)
            .collect();
        let stream = event(&audio, "\"stop\"");
        let packets = decode(&[stream.as_bytes()]).unwrap();
        assert_eq!(
            packets.iter().map(Vec::len).collect::<Vec<_>>(),
            [48_000, 48_000, 4]
        );
        assert!(packets.iter().all(|packet| packet.len() % 2 == 0));
        assert_eq!(packets.concat(), audio);
    }
}
