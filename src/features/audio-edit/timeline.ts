import { SAMPLE_RATE } from "./types.ts";
import type {
  AudioSource, ClipDraft, ClipErrors, GestureKind, GestureUpdate, TimelineClip,
  TimelineDocument, TimelineGesture,
} from "./types.ts";

// RIFF size includes the 36 header bytes after its size field; stereo PCM16 uses 4 bytes/frame.
export const MAX_OUTPUT_FRAMES = Math.floor((0xffff_ffff - 36) / 4);

export function formatFrames(frames: number): string {
  const milliseconds = Math.round(frames * 1000 / SAMPLE_RATE);
  const minutes = Math.floor(milliseconds / 60000);
  const seconds = Math.floor(milliseconds / 1000) % 60;
  return `${String(minutes).padStart(2, "0")}:${String(seconds).padStart(2, "0")}.${String(milliseconds % 1000).padStart(3, "0")}`;
}

export function parseFrameTime(text: string): number | null {
  const match = /^(\d+):([0-5]\d)(?:\.(\d{1,3}))?$/.exec(text.trim());
  if (!match) return null;
  const milliseconds = Number(match[1]) * 60_000 + Number(match[2]) * 1000
    + Number((match[3] ?? "").padEnd(3, "0"));
  const frames = Math.round(milliseconds * SAMPLE_RATE / 1000);
  return Number.isSafeInteger(frames) && frames >= 0 ? frames : null;
}

export function clipEnd(clip: TimelineClip): number {
  return clip.offsetFrame + (clip.endFrame - clip.startFrame);
}

/** Prefer a selected intersecting clip; never guess between overlapping tracks. */
export function clipAtPlayhead(clips: TimelineClip[], position: number, selectedId: string | null): TimelineClip | null {
  if (!Number.isSafeInteger(position) || position < 0) return null;
  let candidate: TimelineClip | null = null;
  let count = 0;
  for (const clip of clips) {
    if (position <= clip.offsetFrame || position >= clipEnd(clip)) continue;
    if (clip.id === selectedId) return clip;
    candidate = clip;
    count += 1;
  }
  return count === 1 ? candidate : null;
}

export function clipsOverlap(a: TimelineClip, b: TimelineClip): boolean {
  return a.id !== b.id && a.trackId === b.trackId
    && a.offsetFrame < clipEnd(b) && b.offsetFrame < clipEnd(a);
}

function frame(value: number): boolean { return Number.isSafeInteger(value) && value >= 0; }

export function clipErrors(
  clip: TimelineClip, source: AudioSource | undefined, document: TimelineDocument,
): ClipErrors {
  return {
    range: !source || !frame(clip.startFrame) || !frame(clip.endFrame)
      || clip.startFrame >= clip.endFrame || clip.endFrame > source.frames,
    offset: !frame(clip.offsetFrame) || !Number.isSafeInteger(clipEnd(clip))
      || clipEnd(clip) > MAX_OUTPUT_FRAMES || !document.tracks.some((track) => track.id === clip.trackId),
    gain: !Number.isFinite(clip.gain) || clip.gain < 0 || clip.gain > 2,
    fade: [clip.fadeInFrames ?? 0, clip.fadeOutFrames ?? 0].some((value) => !frame(value) || value > clip.endFrame - clip.startFrame),
    collision: document.clips.some((other) => clipsOverlap(clip, other)),
  };
}

export function hasErrors(errors: ClipErrors): boolean {
  return errors.range || errors.offset || errors.gain || errors.collision || errors.fade;
}

export function draftForClip(clip: TimelineClip): ClipDraft {
  return { start: formatFrames(clip.startFrame), end: formatFrames(clip.endFrame),
    offset: formatFrames(clip.offsetFrame), gain: String(clip.gain),
    fadeIn: formatFrames(clip.fadeInFrames ?? 0), fadeOut: formatFrames(clip.fadeOutFrames ?? 0) };
}

/** Unchanged display strings preserve exact, potentially sub-millisecond frame positions. */
export function evaluateDraft(
  clip: TimelineClip, draft: ClipDraft, source: AudioSource | undefined, document: TimelineDocument,
): { clip: TimelineClip; errors: ClipErrors } {
  const canonical = draftForClip(clip);
  const time = (field: "start" | "end" | "offset", current: number) =>
    draft[field] === canonical[field] ? current : parseFrameTime(draft[field]);
  const start = time("start", clip.startFrame);
  const end = time("end", clip.endFrame);
  const offset = time("offset", clip.offsetFrame);
  const gain = /^\s*(?:\d+(?:\.\d+)?|\.\d+)\s*$/.test(draft.gain) ? Number(draft.gain) : NaN;
  const fade = (field: "fadeIn" | "fadeOut", value: number | undefined) =>
    draft[field] === canonical[field] ? value ?? 0 : parseFrameTime(draft[field]) ?? NaN;
  const candidate = { ...clip, startFrame: start ?? NaN, endFrame: end ?? NaN,
    offsetFrame: offset ?? NaN, gain, fadeInFrames: fade("fadeIn", clip.fadeInFrames), fadeOutFrames: fade("fadeOut", clip.fadeOutFrames) };
  return { clip: candidate, errors: clipErrors(candidate, source, document) };
}

export interface TimelineSnapshot {
  document: TimelineDocument;
  selectedId: string | null;
  drafts: Record<string, ClipDraft>;
}
export interface TimelineHistory {
  present: TimelineSnapshot;
  past: TimelineSnapshot[];
  future: TimelineSnapshot[];
}
export function createHistory(trackId: string): TimelineHistory {
  return { present: { document: { tracks: [{ id: trackId }], clips: [] }, selectedId: null, drafts: {} }, past: [], future: [] };
}
export function commitSnapshot(history: TimelineHistory, next: TimelineSnapshot): TimelineHistory {
  return next === history.present ? history : { present: next, past: [...history.past, history.present], future: [] };
}
export function undoTimeline(history: TimelineHistory): TimelineHistory {
  const previous = history.past[history.past.length - 1];
  return previous ? { present: previous, past: history.past.slice(0, -1), future: [history.present, ...history.future] } : history;
}
export function redoTimeline(history: TimelineHistory): TimelineHistory {
  const next = history.future[0];
  return next ? { present: next, past: [...history.past, history.present], future: history.future.slice(1) } : history;
}

export interface GestureSession {
  baseline: TimelineDocument;
  source: AudioSource;
  newTrackId: string;
  initial: TimelineGesture;
}

export function beginTimelineGesture(
  document: TimelineDocument, sources: AudioSource[], kind: GestureKind, id: string,
  clipId: string, newTrackId: string,
): GestureSession | null {
  const existing = kind === "insert" ? undefined : document.clips.find((clip) => clip.id === id);
  const source = sources.find((item) => item.id === (kind === "insert" ? id : existing?.sourceId));
  if (!source || !frame(source.frames) || source.frames < 1 || (kind !== "insert" && !existing)) return null;
  const original: TimelineClip = existing ?? { id: clipId, sourceId: source.id, startFrame: 0,
    endFrame: source.frames, offsetFrame: 0, gain: 1, trackId: document.tracks[0]?.id ?? newTrackId };
  const initial: TimelineGesture = { kind, original, candidate: original, tracks: document.tracks,
    valid: false, error: "请选择放置位置。", snapFrame: null };
  return { baseline: document, source, newTrackId, initial };
}

function snap(
  positions: number[], edges: number[], threshold: number,
): { delta: number; edge: number | null } {
  let delta = 0;
  let edge: number | null = null;
  let distance = threshold + 1;
  for (const position of positions) for (const target of edges) {
    const difference = target - position;
    if (Math.abs(difference) <= threshold && Math.abs(difference) < distance) {
      distance = Math.abs(difference); delta = difference; edge = target;
    }
  }
  return { delta, edge };
}

/** Every update starts from the immutable baseline, not from the previous candidate. */
export function updateTimelineGesture(session: GestureSession, update: GestureUpdate): TimelineGesture {
  const { baseline, initial, source, newTrackId } = session;
  const { original, kind } = initial;
  let candidate = { ...original };
  let tracks = baseline.tracks;
  if ((kind === "move" || kind === "insert") && update.insertTrackIndex !== undefined) {
    if (!Number.isInteger(update.insertTrackIndex) || update.insertTrackIndex < 0 || update.insertTrackIndex > tracks.length) {
      return { ...initial, valid: false, error: "无效轨道位置。" };
    }
    tracks = [...tracks];
    tracks.splice(update.insertTrackIndex, 0, { id: newTrackId });
    candidate.trackId = newTrackId;
  } else if (kind === "move" || kind === "insert") {
    candidate.trackId = update.trackId ?? original.trackId;
  }
  const delta = update.deltaFrames ?? 0;
  if (!Number.isSafeInteger(delta) || (update.offsetFrame !== undefined && !frame(update.offsetFrame))) {
    return { ...initial, valid: false, error: "时间必须为有效采样帧。" };
  }
  const peers = baseline.clips.filter((clip) => clip.id !== original.id);
  const edges = [0, ...peers.flatMap((clip) => [clip.offsetFrame, clipEnd(clip)])];
  const threshold = !update.disableSnap && frame(update.snapThresholdFrames ?? 0) ? update.snapThresholdFrames ?? 0 : -1;
  let snapFrame: number | null = null;
  if (kind === "move" || kind === "insert") {
    const duration = original.endFrame - original.startFrame;
    candidate.offsetFrame = kind === "move" ? original.offsetFrame + delta : update.offsetFrame ?? 0;
    const snapped = snap([candidate.offsetFrame, candidate.offsetFrame + duration], edges, threshold);
    const proposed = candidate.offsetFrame + snapped.delta;
    candidate.offsetFrame = Math.max(0, Math.min(MAX_OUTPUT_FRAMES - duration, proposed));
    snapFrame = candidate.offsetFrame === proposed ? snapped.edge : null;
  } else if (kind === "trim-start") {
    const neighbors = peers.filter((clip) => clip.trackId === original.trackId && clipEnd(clip) <= original.offsetFrame);
    const leftBoundary = neighbors.reduce((end, clip) => Math.max(end, clipEnd(clip)), 0);
    const minimum = Math.max(-original.startFrame, leftBoundary - original.offsetFrame);
    const maximum = original.endFrame - original.startFrame - 1;
    const snapped = snap([original.offsetFrame + delta], edges, threshold);
    const proposed = delta + snapped.delta;
    const bounded = Math.max(minimum, Math.min(maximum, proposed));
    candidate.startFrame += bounded;
    candidate.offsetFrame += bounded;
    snapFrame = bounded === proposed ? snapped.edge : null;
  } else {
    const neighbors = peers.filter((clip) => clip.trackId === original.trackId && clip.offsetFrame >= clipEnd(original));
    const rightBoundary = neighbors.reduce((start, clip) => Math.min(start, clip.offsetFrame), MAX_OUTPUT_FRAMES);
    const minimum = original.startFrame + 1 - original.endFrame;
    const maximum = Math.min(source.frames - original.endFrame, rightBoundary - clipEnd(original));
    const snapped = snap([clipEnd(original) + delta], edges, threshold);
    const proposed = delta + snapped.delta;
    const bounded = Math.max(minimum, Math.min(maximum, proposed));
    candidate.endFrame += bounded;
    snapFrame = bounded === proposed ? snapped.edge : null;
  }
  if (kind === "trim-start" || kind === "trim-end") {
    if (candidate.fadeInFrames !== undefined) candidate.fadeInFrames = Math.min(candidate.fadeInFrames, candidate.endFrame - candidate.startFrame);
    if (candidate.fadeOutFrames !== undefined) candidate.fadeOutFrames = Math.min(candidate.fadeOutFrames, candidate.endFrame - candidate.startFrame);
  }
  const errors = clipErrors(candidate, source, { tracks, clips: peers });
  const error = errors.collision ? "同一轨道的片段不能重叠。" : hasErrors(errors) ? "片段超出素材或 WAV 输出范围。" : null;
  return { ...initial, candidate, tracks, valid: !error, error, snapFrame };
}

export function commitTimelineGesture(
  current: TimelineDocument, session: GestureSession, gesture: TimelineGesture,
): TimelineDocument | null {
  if (current !== session.baseline || !gesture.valid) return null;
  const original = gesture.original;
  const candidate = gesture.candidate;
  if (gesture.kind !== "insert" && original.trackId === candidate.trackId
    && original.startFrame === candidate.startFrame && original.endFrame === candidate.endFrame
    && original.offsetFrame === candidate.offsetFrame) return null;
  return { tracks: gesture.tracks, clips: gesture.kind === "insert" ? [...current.clips, candidate]
    : current.clips.map((clip) => clip.id === original.id ? candidate : clip) };
}

/** Copy directly after the original; use a fresh track if that slot is occupied. */
export function copyTimelineClip(
  document: TimelineDocument, source: AudioSource, id: string, newId: string, newTrackId: string,
): TimelineDocument | null {
  const original = document.clips.find((clip) => clip.id === id);
  if (!original) return null;
  let copy = { ...original, id: newId, offsetFrame: clipEnd(original) };
  let tracks = document.tracks;
  if (document.clips.some((clip) => clipsOverlap(copy, clip)) || clipEnd(copy) > MAX_OUTPUT_FRAMES) {
    copy = { ...copy, trackId: newTrackId, offsetFrame: original.offsetFrame };
    tracks = [...tracks];
    tracks.splice(tracks.findIndex((track) => track.id === original.trackId) + 1, 0, { id: newTrackId });
  }
  if (hasErrors(clipErrors(copy, source, { tracks, clips: document.clips }))) return null;
  return { tracks, clips: [...document.clips, copy] };
}
