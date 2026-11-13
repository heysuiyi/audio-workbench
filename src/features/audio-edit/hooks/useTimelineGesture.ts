import { useCallback, useEffect, useRef, useState, type KeyboardEvent, type PointerEvent, type RefObject } from "react";
import { SAMPLE_RATE, type AudioEditorController, type GestureKind, type GestureUpdate } from "../types";

export const TIMELINE_RULER_HEIGHT = 32;
export const TIMELINE_TRACK_HEIGHT = 88;
export const TIMELINE_GAP_HEIGHT = 14;

type FloatingSource = { sourceId: string; x: number; y: number; width: number };
export interface TimelineGestureController {
  scrollRef: RefObject<HTMLDivElement | null>;
  viewport: { scale: number; width: number } | null;
  overTimeline: boolean;
  dragging: boolean;
  floating: FloatingSource | null;
  begin: (event: PointerEvent<HTMLButtonElement>, kind: GestureKind, id: string) => void;
  keyboard: (event: KeyboardEvent<HTMLButtonElement>, kind: Exclude<GestureKind, "insert">, id: string) => void;
  pointerEvents: {
    onPointerMove: (event: PointerEvent<HTMLButtonElement>) => void;
    onPointerUp: (event: PointerEvent<HTMLButtonElement>) => void;
    onPointerCancel: (event: PointerEvent<HTMLButtonElement>) => void;
    onLostPointerCapture: (event: PointerEvent<HTMLButtonElement>) => void;
  };
}

type ScrollParent = { element: HTMLElement; clipX: boolean; clipY: boolean; scrollX: boolean; scrollY: boolean };

type Session = {
  pointerId: number;
  target: HTMLButtonElement;
  kind: GestureKind;
  id: string;
  x: number;
  y: number;
  currentX: number;
  currentY: number;
  altKey: boolean;
  scale: number;
  initialLeft: number;
  scrollLeft: number;
  left: number;
  top: number;
  right: number;
  bottom: number;
  hitLeft: number;
  hitTop: number;
  hitRight: number;
  hitBottom: number;
  sourceWidth: number;
  grabY: number;
  grabOffset: number;
  tracks: string[];
  active: boolean;
  gestureStarted: boolean;
  lastUpdate: GestureUpdate | null;
  scrollParents: ScrollParent[];
  lastTick: number | null;
};

function scrollParentsFor(scroller: HTMLElement): ScrollParent[] {
  const parents: ScrollParent[] = [];
  const root = document.scrollingElement;
  for (let element = scroller.parentElement; element; element = element.parentElement) {
    if (element === root) continue;
    const style = getComputedStyle(element);
    const clipX = /^(auto|scroll|hidden|clip)$/.test(style.overflowX);
    const clipY = /^(auto|scroll|hidden|clip)$/.test(style.overflowY);
    if (clipX || clipY) parents.push({
      element, clipX, clipY,
      scrollX: /^(auto|scroll)$/.test(style.overflowX),
      scrollY: /^(auto|scroll)$/.test(style.overflowY),
    });
  }
  if (root instanceof HTMLElement) parents.push({ element: root, clipX: false, clipY: false, scrollX: true, scrollY: true });
  return parents;
}

function refreshGeometry(session: Session, scroller: HTMLDivElement) {
  const rect = scroller.getBoundingClientRect();
  session.left = rect.left + scroller.clientLeft;
  session.top = rect.top + scroller.clientTop;
  session.right = session.left + scroller.clientWidth;
  session.bottom = session.top + scroller.clientHeight;
  session.hitLeft = Math.max(0, session.left);
  session.hitTop = Math.max(0, session.top);
  session.hitRight = Math.min(window.innerWidth, session.right);
  session.hitBottom = Math.min(window.innerHeight, session.bottom);
  for (const parent of session.scrollParents) {
    if (!parent.clipX && !parent.clipY) continue;
    const bounds = parent.element.getBoundingClientRect();
    if (parent.clipX) {
      session.hitLeft = Math.max(session.hitLeft, bounds.left + parent.element.clientLeft);
      session.hitRight = Math.min(session.hitRight, bounds.left + parent.element.clientLeft + parent.element.clientWidth);
    }
    if (parent.clipY) {
      session.hitTop = Math.max(session.hitTop, bounds.top + parent.element.clientTop);
      session.hitBottom = Math.min(session.hitBottom, bounds.top + parent.element.clientTop + parent.element.clientHeight);
    }
  }
}

function isOverTimeline(session: Session, scroller: HTMLDivElement) {
  return session.currentX >= session.hitLeft && session.currentX <= session.hitRight
    && session.currentY >= session.hitTop && session.currentY <= session.hitBottom
    && session.currentY - session.top + scroller.scrollTop >= TIMELINE_RULER_HEIGHT;
}

function edgeSpeed(point: number, low: number, high: number) {
  const edge = 42;
  if (high <= low || point < low - edge || point > high + edge) return 0;
  const band = Math.min(edge, (high - low) / 2);
  if (point < low + band) return -Math.min(18, (low + band - point) / band * 18);
  if (point > high - band) return Math.min(18, (point - high + band) / band * 18);
  return 0;
}

/** Pointer coordinates are adapted here; document rules stay in the controller. */
export function useTimelineGesture(editor: AudioEditorController, scale: number, width: number): TimelineGestureController {
  const scrollRef = useRef<HTMLDivElement>(null);
  const sessionRef = useRef<Session | null>(null);
  const editorRef = useRef(editor);
  editorRef.current = editor;
  const frameRef = useRef<number | null>(null);
  const [viewport, setViewport] = useState<{ scale: number; width: number } | null>(null);
  const [overTimeline, setOverTimeline] = useState(true);
  const [dragging, setDragging] = useState(false);
  const [floating, setFloating] = useState<FloatingSource | null>(null);

  function update(session: Session) {
    const scroller = scrollRef.current;
    if (!scroller || !session.active) return;
    refreshGeometry(session, scroller);
    const over = isOverTimeline(session, scroller);
    setOverTimeline(over);
    if (session.kind === "insert" && !over) {
      const x = session.currentX - session.grabOffset;
      const y = session.currentY - session.grabY;
      setFloating((current) => current?.sourceId === session.id && current.x === x && current.y === y
        && current.width === session.sourceWidth ? current : { sourceId: session.id, x, y, width: session.sourceWidth });
    } else setFloating(null);
    // Keep the last prospective document untouched while outside the drop zone.
    if (!over) return;
    if (!session.gestureStarted) {
      if (!editorRef.current.beginGesture(session.kind, session.id)) { stop(true); return; }
      session.gestureStarted = true;
    }
    const x = session.currentX - session.left + scroller.scrollLeft;
    const y = session.currentY - session.top + scroller.scrollTop - TIMELINE_RULER_HEIGHT;
    const rowHeight = TIMELINE_TRACK_HEIGHT + TIMELINE_GAP_HEIGHT;
    const row = Math.max(0, Math.floor(y / rowHeight));
    const withinRow = y - row * rowHeight;
    const atGap = withinRow < TIMELINE_GAP_HEIGHT || row >= session.tracks.length;
    const trackId = session.tracks[Math.min(row, session.tracks.length - 1)];
    const delta = session.currentX - session.x + session.initialLeft - session.left
      + scroller.scrollLeft - session.scrollLeft;
    const next: GestureUpdate = {
      ...(session.kind === "insert"
        ? { offsetFrame: Math.max(0, Math.round((x - session.grabOffset) / session.scale)) }
        : { deltaFrames: Math.round(delta / session.scale) }),
      ...(session.kind === "insert" || session.kind === "move"
        ? atGap ? { insertTrackIndex: Math.min(row, session.tracks.length) } : { trackId }
        : {}),
      snapThresholdFrames: Math.round(7 / session.scale),
      disableSnap: session.altKey,
    };
    const previous = session.lastUpdate;
    if (previous && previous.offsetFrame === next.offsetFrame && previous.deltaFrames === next.deltaFrames
      && previous.trackId === next.trackId && previous.insertTrackIndex === next.insertTrackIndex
      && previous.disableSnap === next.disableSnap) return;
    session.lastUpdate = next;
    editorRef.current.updateGesture(next);
  }

  const stop = useCallback((cancel: boolean) => {
    const session = sessionRef.current;
    if (!session) return;
    sessionRef.current = null;
    if (frameRef.current !== null) cancelAnimationFrame(frameRef.current);
    frameRef.current = null;
    if (session.gestureStarted) {
      const scroller = scrollRef.current;
      if (scroller) refreshGeometry(session, scroller);
      if (cancel || !scroller || !isOverTimeline(session, scroller)) editorRef.current.cancelGesture();
      else editorRef.current.commitGesture();
    }
    if (session.target.hasPointerCapture(session.pointerId)) session.target.releasePointerCapture(session.pointerId);
    setViewport(null);
    setDragging(false);
    setOverTimeline(true);
    setFloating(null);
  }, []);

  function tick(timestamp: number) {
    frameRef.current = null;
    const session = sessionRef.current;
    const scroller = scrollRef.current;
    if (!session || !scroller || !session.active) return;
    refreshGeometry(session, scroller);
    const step = session.lastTick === null ? 1 : Math.min(2, (timestamp - session.lastTick) / (1000 / 60));
    session.lastTick = timestamp;
    // Scroll the timeline first; a held pointer also reveals an offscreen timeline
    // through its enclosing workspace, without relying on more pointermove events.
    if (session.currentY >= session.hitTop - 42 && session.currentY <= session.hitBottom + 42) {
      scroller.scrollLeft += edgeSpeed(session.currentX, session.hitLeft, session.hitRight) * step;
    }
    if (session.currentX >= session.hitLeft - 42 && session.currentX <= session.hitRight + 42) {
      scroller.scrollTop += edgeSpeed(session.currentY, session.hitTop, session.hitBottom) * step;
    }
    let left = 0;
    let top = 0;
    let right = window.innerWidth;
    let bottom = window.innerHeight;
    // Outer clipping bounds must constrain the edge of each inner scroll parent.
    for (let index = session.scrollParents.length - 1; index >= 0; index--) {
      const parent = session.scrollParents[index];
      if (parent.element !== document.scrollingElement) {
        const rect = parent.element.getBoundingClientRect();
        if (parent.clipX) {
          left = Math.max(left, rect.left + parent.element.clientLeft);
          right = Math.min(right, rect.left + parent.element.clientLeft + parent.element.clientWidth);
        }
        if (parent.clipY) {
          top = Math.max(top, rect.top + parent.element.clientTop);
          bottom = Math.min(bottom, rect.top + parent.element.clientTop + parent.element.clientHeight);
        }
      }
      if (parent.scrollX && session.currentY >= top && session.currentY <= bottom) {
        parent.element.scrollLeft += edgeSpeed(session.currentX, left, right) * step;
      }
      if (parent.scrollY && session.currentX >= left && session.currentX <= right) {
        parent.element.scrollTop += edgeSpeed(session.currentY, top, bottom) * step;
      }
    }
    update(session);
    if (sessionRef.current === session) frameRef.current = requestAnimationFrame(tick);
  }

  function begin(event: PointerEvent<HTMLButtonElement>, kind: GestureKind, id: string) {
    if (editorRef.current.saving || !editorRef.current.desktop || event.button !== 0 || sessionRef.current) return;
    const scroller = scrollRef.current;
    if (!scroller) return;
    const rect = scroller.getBoundingClientRect();
    const targetRect = event.currentTarget.getBoundingClientRect();
    if (kind === "insert" && !editorRef.current.sources.some((item) => item.id === id)) return;
    const grabOffset = event.clientX - targetRect.left;
    if (kind !== "insert") editorRef.current.selectClip(id);
    event.preventDefault();
    event.currentTarget.focus({ preventScroll: true });
    try { event.currentTarget.setPointerCapture(event.pointerId); } catch { return; }
    sessionRef.current = {
      pointerId: event.pointerId, target: event.currentTarget, kind, id,
      x: event.clientX, y: event.clientY, currentX: event.clientX, currentY: event.clientY,
      altKey: event.altKey, scale, scrollLeft: scroller.scrollLeft,
      initialLeft: rect.left + scroller.clientLeft,
      left: rect.left + scroller.clientLeft, top: rect.top + scroller.clientTop,
      right: rect.left + scroller.clientLeft + scroller.clientWidth,
      bottom: rect.top + scroller.clientTop + scroller.clientHeight,
      grabOffset, tracks: editorRef.current.tracks.map((track) => track.id), active: false,
      hitLeft: 0, hitTop: 0, hitRight: 0, hitBottom: 0,
      sourceWidth: targetRect.width, grabY: event.clientY - targetRect.top,
      gestureStarted: false, lastUpdate: null, scrollParents: scrollParentsFor(scroller), lastTick: null,
    };
    refreshGeometry(sessionRef.current, scroller);
    setOverTimeline(isOverTimeline(sessionRef.current, scroller));
    setViewport({ scale, width });
    setDragging(true);
  }

  function move(event: PointerEvent<HTMLButtonElement>) {
    const session = sessionRef.current;
    if (!session || event.pointerId !== session.pointerId) return;
    session.currentX = event.clientX;
    session.currentY = event.clientY;
    session.altKey = event.altKey;
    if (!session.active) {
      if (Math.hypot(event.clientX - session.x, event.clientY - session.y) < 4) return;
      if (editorRef.current.saving) { stop(true); return; }
      session.active = true;
      frameRef.current = requestAnimationFrame(tick);
    }
  }

  function end(event: PointerEvent<HTMLButtonElement>) {
    const session = sessionRef.current;
    if (!session || event.pointerId !== session.pointerId) return;
    move(event); // The release position is authoritative, including its scroll delta.
    if (session.active) update(session);
    stop(false);
  }

  function keyboard(event: KeyboardEvent<HTMLButtonElement>, kind: Exclude<GestureKind, "insert">, id: string) {
    if (sessionRef.current || editorRef.current.saving) return;
    if (event.key === "Delete" || event.key === "Backspace") {
      event.preventDefault();
      editorRef.current.removeClip(id);
      return;
    }
    if (!["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(event.key)) return;
    event.preventDefault();
    const direction = event.key === "ArrowLeft" || event.key === "ArrowDown" ? -1 : 1;
    if (!editorRef.current.beginGesture(kind, id)) return;
    editorRef.current.updateGesture({ deltaFrames: direction * (event.shiftKey ? SAMPLE_RATE : SAMPLE_RATE / 100), disableSnap: true });
    editorRef.current.commitGesture();
  }

  useEffect(() => {
    const keydown = (event: globalThis.KeyboardEvent) => {
      if (event.key === "Escape" && sessionRef.current) { event.preventDefault(); stop(true); return; }
      if ((event.target instanceof HTMLElement && event.target.closest("input, textarea, select, [contenteditable]:not([contenteditable='false']), [role='combobox'], [role='textbox']"))
        || editorRef.current.saving || sessionRef.current) return;
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "d" && editorRef.current.selectedId) {
        event.preventDefault();
        editorRef.current.copyClip(editorRef.current.selectedId);
        return;
      }
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "z") {
        event.preventDefault();
        if (event.shiftKey) editorRef.current.redo(); else editorRef.current.undo();
      }
    };
    const cancel = () => stop(true);
    window.addEventListener("keydown", keydown);
    window.addEventListener("blur", cancel);
    return () => {
      window.removeEventListener("keydown", keydown);
      window.removeEventListener("blur", cancel);
      const session = sessionRef.current;
      sessionRef.current = null;
      if (frameRef.current !== null) cancelAnimationFrame(frameRef.current);
      frameRef.current = null;
      if (session?.gestureStarted) editorRef.current.cancelGesture();
      if (session?.target.hasPointerCapture(session.pointerId)) session.target.releasePointerCapture(session.pointerId);
    };
  }, [stop]);

  return {
    scrollRef, viewport, overTimeline, dragging, floating, begin, keyboard,
    pointerEvents: {
      onPointerMove: move, onPointerUp: end,
      onPointerCancel: (event: PointerEvent<HTMLButtonElement>) => {
        if (event.pointerId === sessionRef.current?.pointerId) stop(true);
      },
      onLostPointerCapture: (event: PointerEvent<HTMLButtonElement>) => {
        if (event.pointerId === sessionRef.current?.pointerId) stop(true);
      },
    },
  };
}
