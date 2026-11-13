import { useEffect, useLayoutEffect, useRef, useState, type UIEvent } from "react";
import { SAMPLE_RATE, type AudioEditorController, type TimelineClip, type TimelineTrack } from "../types";
import { TIMELINE_GAP_HEIGHT, TIMELINE_RULER_HEIGHT, TIMELINE_TRACK_HEIGHT, useTimelineGesture, type TimelineGestureController } from "./useTimelineGesture";

export interface TimelineViewport {
  gesture: TimelineGestureController;
  pixelsPerSecond: number;
  viewportWidth: number;
  latestEnd: number;
  scale: number;
  candidate: TimelineClip | undefined;
  width: number;
  tracks: TimelineTrack[];
  rowHeight: number;
  timelineHeight: number;
  scrollLeft: number;
  ticks: number[];
  zoom: (next: number) => void;
  onScroll: (event: UIEvent<HTMLDivElement>) => void;
}

/** Coordinates timeline geometry and zoom with the library's pointer gestures. */
export function useTimelineViewport(editor: AudioEditorController): TimelineViewport {
  const [pixelsPerSecond, setPixelsPerSecond] = useState(80);
  const [viewportWidth, setViewportWidth] = useState(600);
  const zoomAnchor = useRef<{ frame: number; pixel: number } | null>(null);
  const latestEnd = editor.clips.reduce((end, clip) => Math.max(end, clip.offsetFrame + clip.endFrame - clip.startFrame), 0);
  const longestSource = editor.sources.reduce((longest, source) => Math.max(longest, source.frames), 0);
  const baseScale = pixelsPerSecond / SAMPLE_RATE;
  const baseWidth = Math.max(viewportWidth, (Math.max(10 * SAMPLE_RATE, latestEnd, longestSource) + 5 * SAMPLE_RATE) * baseScale);
  const gesture = useTimelineGesture(editor, baseScale, baseWidth);
  const scale = gesture.viewport?.scale ?? baseScale;
  const candidate = gesture.overTimeline ? editor.gesture?.candidate : undefined;
  const candidateEnd = candidate ? candidate.offsetFrame + candidate.endFrame - candidate.startFrame : 0;
  const width = Math.max(gesture.viewport?.width ?? baseWidth, (candidateEnd + 5 * SAMPLE_RATE) * scale);
  const tracks = gesture.overTimeline ? editor.gesture?.tracks ?? editor.tracks : editor.tracks;
  const rowHeight = TIMELINE_TRACK_HEIGHT + TIMELINE_GAP_HEIGHT;
  const timelineHeight = TIMELINE_RULER_HEIGHT + Math.max(1, tracks.length) * rowHeight + TIMELINE_GAP_HEIGHT;
  const tickSeconds = Math.pow(10, Math.floor(Math.log10(100 / (scale * SAMPLE_RATE))));
  const tickStep = [1, 2, 5, 10].find((factor) => factor * tickSeconds * SAMPLE_RATE * scale >= 90)! * tickSeconds * SAMPLE_RATE;
  const tickCount = Math.ceil(width / (tickStep * scale));
  const visibleLeft = useRef(0);
  const [scrollLeft, setScrollLeft] = useState(0);
  const firstTick = Math.max(0, Math.floor(scrollLeft / (tickStep * scale)) - 1);
  const lastTick = Math.min(tickCount, Math.ceil((scrollLeft + viewportWidth) / (tickStep * scale)) + 1);
  const ticks = Array.from({ length: Math.max(0, lastTick - firstTick + 1) }, (_, index) => (firstTick + index) * tickStep);

  useEffect(() => {
    const scroller = gesture.scrollRef.current;
    if (!scroller) return;
    const observer = new ResizeObserver(() => setViewportWidth(scroller.clientWidth));
    observer.observe(scroller);
    return () => observer.disconnect();
  }, [gesture.scrollRef]);

  useLayoutEffect(() => {
    const anchor = zoomAnchor.current;
    if (anchor && gesture.scrollRef.current) {
      gesture.scrollRef.current.scrollLeft = anchor.frame * baseScale - anchor.pixel;
      visibleLeft.current = gesture.scrollRef.current.scrollLeft;
      setScrollLeft(visibleLeft.current);
      zoomAnchor.current = null;
    }
  }, [baseScale, gesture.scrollRef]);

  useEffect(() => {
    const scroller = gesture.scrollRef.current;
    if (!scroller) return;
    const wheel = (event: WheelEvent) => {
      if (!event.ctrlKey && !event.metaKey) return;
      event.preventDefault();
      if (gesture.dragging) return;
      const rect = scroller.getBoundingClientRect();
      const pixel = event.clientX - rect.left - scroller.clientLeft;
      zoomAnchor.current = { frame: (scroller.scrollLeft + pixel) / baseScale, pixel };
      setPixelsPerSecond((current) => Math.max(8, Math.min(640, current * Math.exp(-event.deltaY * 0.002))));
    };
    scroller.addEventListener("wheel", wheel, { passive: false });
    return () => scroller.removeEventListener("wheel", wheel);
  }, [baseScale, gesture.dragging, gesture.scrollRef]);

  function zoom(next: number) {
    const scroller = gesture.scrollRef.current;
    if (!scroller || gesture.dragging) return;
    const pixel = scroller.clientWidth / 2;
    zoomAnchor.current = { frame: (scroller.scrollLeft + pixel) / baseScale, pixel };
    setPixelsPerSecond(Math.max(8, Math.min(640, next)));
  }

  function onScroll(event: UIEvent<HTMLDivElement>) {
    visibleLeft.current = event.currentTarget.scrollLeft;
    setScrollLeft(event.currentTarget.scrollLeft);
  }

  return {
    gesture, pixelsPerSecond, viewportWidth, latestEnd, scale, candidate, width,
    tracks, rowHeight, timelineHeight, scrollLeft, ticks, zoom, onScroll,
  };
}
