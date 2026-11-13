import type { SpeechAlignmentSegment } from "./types";

export function activeSentenceIndex(
  segments: readonly Pick<SpeechAlignmentSegment, "start" | "end">[],
  seconds: number,
): number {
  if (!Number.isFinite(seconds)) return -1;
  return segments.findIndex(({ start, end }) => start !== null && end !== null
    && Number.isFinite(start) && Number.isFinite(end) && start <= seconds && seconds < end);
}
