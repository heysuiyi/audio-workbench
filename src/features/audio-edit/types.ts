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
  fadeInFrames?: number;
  fadeOutFrames?: number;
}

export interface TimelineClip extends EditClip { trackId: string }
export interface TimelineTrack { id: string }
export interface TimelineDocument { tracks: TimelineTrack[]; clips: TimelineClip[] }
export type ClipField = "start" | "end" | "offset" | "gain" | "fadeIn" | "fadeOut";
export type ClipCutAction = "split" | "trim-left" | "trim-right";
export type ClipDraft = Record<ClipField, string>;
export interface ClipErrors { range: boolean; offset: boolean; gain: boolean; collision: boolean; fade: boolean }
export interface PreviewRange { startFrame: number; endFrame: number }
export interface AudioAnalysis { peak: number; clippedSamples: number; frames: number }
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
export interface ProjectSummary { id: string; name: string; savedAt: number }
export interface MissingSource { sourceId: string; assetId: string; name: string }
export interface OpenProject {
  id: string; name: string; document: TimelineDocument; sources: AudioSource[];
  missing: MissingSource[]; recovered: boolean; warnings: string[];
}
export interface SaveProject {
  id: string; name: string; document: TimelineDocument; sources: AudioSource[]; autosave: boolean;
}

/** Native operations are supplied by the composition root, never imported by editor rules. */
export interface AudioEditPort {
  available: boolean;
  importFiles: () => Promise<AudioImportResult>;
  importHistory: (kind: AudioRecordKind, id: string) => Promise<AudioSource>;
  releaseSource: (sourceId: string) => Promise<void>;
  renderPreview: (clips: EditClip[], range?: PreviewRange) => Promise<EditPreview>;
  analyze: (clips: EditClip[]) => Promise<AudioAnalysis>;
  releasePreview: (previewId: string) => Promise<void>;
  save: (clips: EditClip[]) => Promise<SavedAudioEdit>;
  fileUrl: (path: string) => string;
  listProjects: () => Promise<ProjectSummary[]>;
  saveProject: (request: SaveProject) => Promise<ProjectSummary>;
  openProject: (id: string) => Promise<OpenProject>;
  relinkSource: (id: string, assetId: string) => Promise<AudioSource | null>;
  exportAudio: (id: string) => Promise<string | null>;
}

/** View-facing contract: no React hook or native implementation dependency. */
export interface AudioEditorController extends TimelineDocument {
  projectName: string;
  setProjectName: (name: string) => void;
  projectStatus: string;
  projectBusy: boolean;
  projects: ProjectSummary[];
  missingSources: MissingSource[];
  refreshProjects: () => Promise<void>;
  newProject: () => Promise<void>;
  openProject: (id: string) => Promise<void>;
  saveProject: () => Promise<void>;
  relinkSource: (assetId: string) => Promise<void>;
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
  playhead: number;
  playing: boolean;
  seek: (frame: number) => void;
  syncPlayback: () => void;
  initializePlayback: () => void;
  togglePlayback: () => Promise<void>;
  previewSourceId: string | null;
  playSource: (id: string) => Promise<void>;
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
  cutSelectedClip: (action: ClipCutAction) => void;
  beginGesture: (kind: GestureKind, id: string) => boolean;
  updateGesture: (update: GestureUpdate) => void;
  commitGesture: () => boolean;
  cancelGesture: () => void;
  undo: () => void;
  redo: () => void;
  play: (id?: string) => Promise<void>;
  save: () => Promise<void>;
  stopPreview: () => void;
  playRange: (start: number, end: number) => Promise<void>;
  analysis: AudioAnalysis | null;
  checking: boolean;
  checkAudio: () => Promise<void>;
}
