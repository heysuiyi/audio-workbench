import { Channel } from "@tauri-apps/api/core";
import type { AudioRecord } from "../history/types";
import { invokeCommand } from "../../shared/tauri/invoke";
import type {
  SpeechGenerationInput,
  SpeechStreamEvent,
  SpeechStreamHandlers,
  TtsStatus,
} from "./types";

export function getTtsStatus(): Promise<TtsStatus> {
  return invokeCommand<TtsStatus>("get_tts_status");
}

export function generateSpeech(input: SpeechGenerationInput): Promise<AudioRecord> {
  return invokeCommand<AudioRecord>("generate_speech", {
    text: input.text,
    voice: input.voice,
    style: input.style ?? "",
  });
}

export function generateSpeechStream(
  input: SpeechGenerationInput,
  handlers: SpeechStreamHandlers,
): Promise<AudioRecord> {
  const onAudio = new Channel<ArrayBuffer>(handlers.onAudio);
  const onEvent = new Channel<SpeechStreamEvent>(handlers.onEvent);
  return invokeCommand<AudioRecord>("generate_speech_stream", {
    text: input.text,
    voice: input.voice,
    style: input.style ?? "",
    onAudio,
    onEvent,
  });
}

export function acknowledgeSpeechAudio(taskId: string, sequence: number): Promise<void> {
  return invokeCommand<void>("acknowledge_speech_audio", { taskId, sequence });
}

export function cancelSpeech(taskId: string): Promise<boolean> {
  return invokeCommand<boolean>("cancel_speech", { taskId });
}
