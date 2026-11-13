import type { AppErrorPayload } from "../../shared/errors/appError";
import type { Notice } from "../../shared/types";
import type { AudioRecord, AudioRecordKind } from "../history/types";

export const SAMPLE_RATE = 48_000;

export interface AudioSource {
  id: string;
  name: string;
  frames: number;
  peaks: number[];
}

export interface EditClip {
  id: string;
  sourceId: string;
  startFrame: number;
  endFrame: number;
  offsetFrame: number;
  gain: number;
}

export interface TimelineClip extends EditClip { trackId: string }
export interface TimelineTrack { id: string }
export interface TimelineDocument { tracks: TimelineTrack[]; clips: TimelineClip[] }
export type ClipField = "start" | "end" | "offset" | "gain";
export type ClipDraft = Record<ClipField, string>;
export interface ClipErrors { range: boolean; offset: boolean; gain: boolean; collision: boolean }
export type GestureKind = "insert" | "move" | "trim-start" | "trim-end";
export interface GestureUpdate {
  deltaFrames?: number;
  offsetFrame?: number;
  trackId?: string;
  insertTrackIndex?: number;
  snapThresholdFrames?: number;
  disableSnap?: boolean;
}
export interface TimelineGesture {
  kind: GestureKind;
  original: TimelineClip;
  candidate: TimelineClip;
  tracks: TimelineTrack[];
  valid: boolean;
  error: string | null;
  snapFrame: number | null;
}
export interface EditPreview { previewId: string; path: string; clipped: boolean }
export type AudioImportError = { name: string } & AppErrorPayload;
export interface AudioImportResult { sources: AudioSource[]; errors: AudioImportError[] }
export interface SavedAudioEdit { record: AudioRecord; clipped: boolean }

/** Native operations are supplied by the composition root, never imported by editor rules. */
export interface AudioEditPort {
  available: boolean;
  importFiles: () => Promise<AudioImportResult>;
  importHistory: (kind: AudioRecordKind, id: string) => Promise<AudioSource>;
  releaseSource: (sourceId: string) => Promise<void>;
  renderPreview: (clips: EditClip[]) => Promise<EditPreview>;
  releasePreview: (previewId: string) => Promise<void>;
  save: (clips: EditClip[]) => Promise<SavedAudioEdit>;
  fileUrl: (path: string) => string;
}

/** View-facing contract: no React hook or native implementation dependency. */
export interface AudioEditorController extends TimelineDocument {
  desktop: boolean;
  sources: AudioSource[];
  selectedId: string | null;
  selectClip: (id: string | null) => void;
  importing: boolean;
  saving: boolean;
  rendering: boolean;
  previewUrl: string | null;
  notice: Notice | null;
  importErrors: string[];
  audioRef: { current: HTMLAudioElement | null };
  drafts: Record<string, ClipDraft>;
  errors: Record<string, ClipErrors>;
  invalid: boolean;
  gesture: TimelineGesture | null;
  canUndo: boolean;
  canRedo: boolean;
  importFiles: () => Promise<void>;
  importHistory: (kind: AudioRecordKind, id: string) => Promise<void>;
  changeField: (id: string, field: ClipField, value: string) => void;
  removeClip: (id: string) => void;
  copyClip: (id: string) => void;
  beginGesture: (kind: GestureKind, id: string) => boolean;
  updateGesture: (update: GestureUpdate) => void;
  commitGesture: () => boolean;
  cancelGesture: () => void;
  undo: () => void;
  redo: () => void;
  play: (id?: string) => Promise<void>;
  save: () => Promise<void>;
  stopPreview: () => void;
}
