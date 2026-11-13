import { Channel, invoke } from "@tauri-apps/api/core";
import type { AudioRecord, AudioRecordKind } from "../types";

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

export function generateSpeech(input: SpeechGenerationInput): Promise<AudioRecord> {
  return invoke<AudioRecord>("generate_speech", {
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
  return invoke<AudioRecord>("generate_speech_stream", {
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

export function listSpeechHistory(): Promise<AudioRecord[]> {
  return invoke<AudioRecord[]>("list_speech_history");
}

export function listEditHistory(): Promise<AudioRecord[]> {
  return invoke<AudioRecord[]>("list_edit_history");
}

export function getAudioRecord(kind: AudioRecordKind, id: string): Promise<AudioRecord> {
  return invoke<AudioRecord>("get_audio_record", { kind, id });
}

export function renameAudioRecord(kind: AudioRecordKind, id: string, title: string): Promise<AudioRecord> {
  return invoke<AudioRecord>("rename_audio_record", { kind, id, title });
}

export function deleteAudioRecord(kind: AudioRecordKind, id: string): Promise<void> {
  return invoke<void>("delete_audio_record", { kind, id });
}

export function exportAudioRecord(kind: AudioRecordKind, id: string): Promise<string | null> {
  return invoke<string | null>("export_audio_record", { kind, id });
}
