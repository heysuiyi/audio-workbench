import { Channel, invoke } from "@tauri-apps/api/core";
import type { SpeechRecord } from "../types";

export interface TtsStatus {
  configured: boolean;
}

export interface SpeechGenerationInput {
  text: string;
  voice: string;
  style?: string;
}

export type SpeechGenerationMode = "stream" | "batch";

export interface SpeechStreamEvent {
  taskId: string;
  phase: "requesting" | "streaming" | "saving";
}

export interface SpeechStreamHandlers {
  onAudio: (pcm: ArrayBuffer) => void;
  onEvent: (event: SpeechStreamEvent) => void;
}

export function getTtsStatus(): Promise<TtsStatus> {
  return invoke<TtsStatus>("get_tts_status");
}

export function generateSpeech(input: SpeechGenerationInput): Promise<SpeechRecord> {
  return invoke<SpeechRecord>("generate_speech", {
    text: input.text,
    voice: input.voice,
    style: input.style ?? "",
  });
}

export function generateSpeechStream(
  input: SpeechGenerationInput,
  handlers: SpeechStreamHandlers,
): Promise<SpeechRecord> {
  const onAudio = new Channel<ArrayBuffer>(handlers.onAudio);
  const onEvent = new Channel<SpeechStreamEvent>(handlers.onEvent);
  return invoke<SpeechRecord>("generate_speech_stream", {
    text: input.text,
    voice: input.voice,
    style: input.style ?? "",
    onAudio,
    onEvent,
  });
}

export function acknowledgeSpeechAudio(taskId: string, sequence: number): Promise<void> {
  return invoke<void>("acknowledge_speech_audio", { taskId, sequence });
}

export function cancelSpeech(taskId: string): Promise<boolean> {
  return invoke<boolean>("cancel_speech", { taskId });
}

export function listSpeechHistory(): Promise<SpeechRecord[]> {
  return invoke<SpeechRecord[]>("list_speech_history");
}

export function getSpeechRecord(id: string): Promise<SpeechRecord> {
  return invoke<SpeechRecord>("get_speech_record", { id });
}

export function renameSpeechRecord(id: string, title: string): Promise<SpeechRecord> {
  return invoke<SpeechRecord>("rename_speech_record", { id, title });
}

export function deleteSpeechRecord(id: string): Promise<void> {
  return invoke<void>("delete_speech_record", { id });
}

export function exportSpeechRecord(id: string): Promise<string | null> {
  return invoke<string | null>("export_speech_record", { id });
}
