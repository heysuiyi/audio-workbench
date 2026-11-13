export type AudioRecordKind = "speech" | "edit";

export interface AudioRecord {
  kind: AudioRecordKind;
  id: string;
  title: string;
  createdAt: number;
  text: string | null;
  model: string | null;
  voice: string | null;
  style: string | null;
  path: string;
  fileName: string;
  fileExists: boolean;
}

export type PreviewAudio =
  | { kind: "saved"; fileName: string; url: string; path: string; fileExists: boolean }
  | { kind: "local"; fileName: string; url: string };

export interface SpeechDraft {
  text: string;
  voice: string;
  style: string;
  audio: PreviewAudio | null;
}

export type HistoryAction = "refresh" | "rename" | "export" | "delete";
export type HistoryLoadState = "loading" | "ready" | "error" | "browser";
export type Notice = { type: "success" | "error"; message: string };
export type HistoryDialogRequest = { recordId: string; action: "rename" | "delete" };
