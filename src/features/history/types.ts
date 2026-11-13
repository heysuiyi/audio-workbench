import type { AppErrorPayload } from "../../shared/errors/appError";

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

export type HistoryAction = "refresh" | "rename" | "export" | "delete";
export type HistoryLoadState = "loading" | "ready" | "error" | "browser";
export type HistoryDialogRequest = { recordId: string; action: "rename" | "delete" };

export type SpeechAlignmentSegment = {
  text: string;
  start: number | null;
  end: number | null;
  partial: boolean;
};

export type SpeechAlignmentSnapshot = {
  id: string;
  status: "absent" | "queued" | "running" | "ready" | "failed";
  segments: SpeechAlignmentSegment[];
  duration: number | null;
  error: AppErrorPayload | null;
};
