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
