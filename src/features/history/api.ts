import { invokeCommand } from "../../shared/tauri/invoke";
import type { AudioRecord, AudioRecordKind, SpeechAlignmentSnapshot } from "./types";

export function listSpeechHistory(): Promise<AudioRecord[]> {
  return invokeCommand<AudioRecord[]>("list_speech_history");
}

export function listEditHistory(): Promise<AudioRecord[]> {
  return invokeCommand<AudioRecord[]>("list_edit_history");
}

export function getAudioRecord(kind: AudioRecordKind, id: string): Promise<AudioRecord> {
  return invokeCommand<AudioRecord>("get_audio_record", { kind, id });
}

export function renameAudioRecord(kind: AudioRecordKind, id: string, title: string): Promise<AudioRecord> {
  return invokeCommand<AudioRecord>("rename_audio_record", { kind, id, title });
}

export function deleteAudioRecord(kind: AudioRecordKind, id: string): Promise<void> {
  return invokeCommand<void>("delete_audio_record", { kind, id });
}

export function exportAudioRecord(kind: AudioRecordKind, id: string): Promise<string | null> {
  return invokeCommand<string | null>("export_audio_record", { kind, id });
}

export function getSpeechAlignment(id: string): Promise<SpeechAlignmentSnapshot> {
  return invokeCommand<SpeechAlignmentSnapshot>("get_speech_alignment", { id });
}

export function startSpeechAlignment(id: string): Promise<SpeechAlignmentSnapshot> {
  return invokeCommand<SpeechAlignmentSnapshot>("start_speech_alignment", { id });
}

export function cancelSpeechAlignment(id: string): Promise<void> {
  return invokeCommand<void>("cancel_speech_alignment", { id });
}
