import { useEffect, useRef, useState } from "react";
import type { AudioRecord, AudioRecordKind, Notice } from "../types";
import type {
  AudioEditPort, AudioEditorController, AudioSource, ClipDraft, ClipField, EditClip,
  EditPreview, GestureKind, GestureUpdate, TimelineDocument, TimelineGesture,
} from "../editor/types";
import {
  beginTimelineGesture, commitSnapshot, commitTimelineGesture, copyTimelineClip, createHistory,
  draftForClip, evaluateDraft, hasErrors, redoTimeline, undoTimeline, updateTimelineGesture,
  type GestureSession, type TimelineHistory, type TimelineSnapshot,
} from "../editor/timeline";

function message(error: unknown): string {
  return typeof error === "string" ? error : error instanceof Error ? error.message : "操作失败，请重试。";
}

/** Owns session state; all native work is supplied by the composition root. */
export function useAudioEditor(port: AudioEditPort, onSaved: (record: AudioRecord) => void): AudioEditorController {
  const [history, setHistory] = useState(() => createHistory("track-0"));
  const historyRef = useRef(history);
  const [sources, setSources] = useState<AudioSource[]>([]);
  const sourcesRef = useRef<AudioSource[]>([]);
  const [gesture, setGesture] = useState<TimelineGesture | null>(null);
  const gestureRef = useRef<{ session: GestureSession; candidate: TimelineGesture } | null>(null);
  const [importing, setImporting] = useState(false);
  const [saving, setSaving] = useState(false);
  const [rendering, setRendering] = useState(false);
  const [previewUrl, setPreviewUrl] = useState<string | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [importErrors, setImportErrors] = useState<string[]>([]);
  const audioRef = useRef<HTMLAudioElement | null>(null);
  const previewRef = useRef<EditPreview | null>(null);
  const mounted = useRef(false);
  const lifetime = useRef(0);
  const revision = useRef(0);
  const nextId = useRef(0);
  const importLock = useRef(false);
  const saveLock = useRef(false);
  const savedCallback = useRef(onSaved);
  savedCallback.current = onSaved;

  function releaseSource(id: string) { void port.releaseSource(id).catch(() => {}); }
  function releasePreview(id: string) { void port.releasePreview(id).catch(() => {}); }

  function stopPreview() {
    revision.current += 1;
    const element = audioRef.current;
    if (element) {
      element.pause();
      element.removeAttribute("src");
      element.load();
    }
    if (previewRef.current) releasePreview(previewRef.current.previewId);
    previewRef.current = null;
    if (mounted.current) { setPreviewUrl(null); setRendering(false); }
  }

  useEffect(() => {
    mounted.current = true;
    lifetime.current += 1;
    return () => {
      mounted.current = false;
      lifetime.current += 1;
      stopPreview();
      sourcesRef.current.forEach((source) => releaseSource(source.id));
      sourcesRef.current = [];
    };
  }, []);

  function publish(next: TimelineHistory) {
    historyRef.current = next;
    setHistory(next);
  }

  function cancelGesture() {
    gestureRef.current = null;
    setGesture(null);
  }


  function commit(next: TimelineSnapshot) {
    cancelGesture();
    stopPreview();
    setNotice(null);
    publish(commitSnapshot(historyRef.current, next));
  }

  function selectClip(id: string | null) {
    if (saveLock.current || (id !== null && !historyRef.current.present.document.clips.some((clip) => clip.id === id))) return;
    publish({ ...historyRef.current, present: { ...historyRef.current.present, selectedId: id } });
  }

  function addSources(added: AudioSource[]) {
    if (!added.length) return;
    // Sources live for the entire editor session, independently of clips and undo history.
    sourcesRef.current = [...sourcesRef.current, ...added];
    setSources(sourcesRef.current);
  }

  async function importFiles() {
    if (!port.available || importLock.current || saveLock.current) return;
    importLock.current = true;
    setImporting(true);
    const generation = lifetime.current;
    try {
      const result = await port.importFiles();
      if (!mounted.current || generation !== lifetime.current) {
        result.sources.forEach((source) => releaseSource(source.id));
        return;
      }
      if (!result.sources.length && !result.errors.length) return;
      setNotice(null);
      addSources(result.sources);
      setImportErrors(result.errors.map((error) => `${error.name}：${error.message}`));
    } catch (error) {
      if (mounted.current && generation === lifetime.current) setImportErrors([message(error)]);
    } finally {
      importLock.current = false;
      if (mounted.current && generation === lifetime.current) setImporting(false);
    }
  }

  async function importHistory(kind: AudioRecordKind, id: string) {
    if (!port.available || !id || importLock.current || saveLock.current) return;
    importLock.current = true;
    setImporting(true); setImportErrors([]); setNotice(null);
    const generation = lifetime.current;
    try {
      const source = await port.importHistory(kind, id);
      if (!mounted.current || generation !== lifetime.current) { releaseSource(source.id); return; }
      addSources([source]);
    } catch (error) {
      if (mounted.current && generation === lifetime.current) setImportErrors([message(error)]);
    } finally {
      importLock.current = false;
      if (mounted.current && generation === lifetime.current) setImporting(false);
    }
  }

  function changeField(id: string, field: ClipField, value: string) {
    if (!port.available || saveLock.current) return;
    const current = historyRef.current.present;
    const clip = current.document.clips.find((item) => item.id === id);
    if (!clip) return;
    const previous = current.drafts[id] ?? draftForClip(clip);
    if (previous[field] === value) return;
    const drafts = { ...current.drafts, [id]: { ...previous, [field]: value } };
    const result = evaluateDraft(clip, drafts[id],
      sourcesRef.current.find((source) => source.id === clip.sourceId), current.document);
    const document = hasErrors(result.errors) ? current.document : {
      ...current.document, clips: current.document.clips.map((item) => item.id === id ? result.clip : item),
    };
    commit({ ...current, document, drafts });
  }

  function removeClip(id: string) {
    if (!port.available || saveLock.current) return;
    const current = historyRef.current.present;
    if (!current.document.clips.some((clip) => clip.id === id)) return;
    const drafts = { ...current.drafts };
    delete drafts[id];
    commit({ document: { ...current.document, clips: current.document.clips.filter((clip) => clip.id !== id) },
      selectedId: current.selectedId === id ? null : current.selectedId, drafts });
  }

  function copyClip(id: string) {
    if (!port.available || saveLock.current) return;
    const current = historyRef.current.present;
    const clip = current.document.clips.find((item) => item.id === id);
    const source = clip && sourcesRef.current.find((item) => item.id === clip.sourceId);
    if (!clip || !source) return;
    const draft = current.drafts[id] ?? draftForClip(clip);
    if (hasErrors(evaluateDraft(clip, draft, source, current.document).errors)) return;
    const newId = `clip-${++nextId.current}`;
    const document = copyTimelineClip(current.document, source, id, newId, `track-${++nextId.current}`);
    if (!document) { setNotice({ type: "error", message: "复制后的片段超出 WAV 输出范围。" }); return; }
    const copy = document.clips.find((item) => item.id === newId)!;
    commit({ document, selectedId: newId, drafts: { ...current.drafts, [newId]: draftForClip(copy) } });
  }

  function beginGesture(kind: GestureKind, id: string): boolean {
    if (!port.available || saveLock.current) return false;
    const session = beginTimelineGesture(historyRef.current.present.document, sourcesRef.current,
      kind, id, `clip-${++nextId.current}`, `track-${++nextId.current}`);
    if (!session) return false;
    gestureRef.current = { session, candidate: session.initial };
    setGesture(session.initial);
    return true;
  }

  function updateGesture(update: GestureUpdate) {
    const active = gestureRef.current;
    if (!active || saveLock.current) return;
    if (active.session.baseline !== historyRef.current.present.document) { cancelGesture(); return; }
    const candidate = updateTimelineGesture(active.session, update);
    gestureRef.current = { ...active, candidate };
    setGesture(candidate);
  }

  function commitGesture(): boolean {
    const active = gestureRef.current;
    if (!active || saveLock.current) return false;
    const current = historyRef.current.present;
    const document = commitTimelineGesture(current.document, active.session, active.candidate);
    cancelGesture();
    if (!document) return false;
    const candidate = active.candidate.candidate;
    const previous = current.drafts[candidate.id] ?? draftForClip(candidate);
    const canonical = draftForClip(candidate);
    const original = active.candidate.original;
    const draft: ClipDraft = { ...previous };
    if (candidate.startFrame !== original.startFrame) draft.start = canonical.start;
    if (candidate.endFrame !== original.endFrame) draft.end = canonical.end;
    if (candidate.offsetFrame !== original.offsetFrame) draft.offset = canonical.offset;
    commit({ document, selectedId: candidate.id, drafts: { ...current.drafts, [candidate.id]: draft } });
    return true;
  }

  function undo() {
    if (!port.available || saveLock.current || !historyRef.current.past.length) return;
    cancelGesture(); stopPreview(); setNotice(null);
    publish(undoTimeline(historyRef.current));
  }
  function redo() {
    if (!port.available || saveLock.current || !historyRef.current.future.length) return;
    cancelGesture(); stopPreview(); setNotice(null);
    publish(redoTimeline(historyRef.current));
  }

  function currentErrors(snapshot = historyRef.current.present) {
    return Object.fromEntries(snapshot.document.clips.map((clip) => [clip.id,
      evaluateDraft(clip, snapshot.drafts[clip.id] ?? draftForClip(clip),
        sourcesRef.current.find((source) => source.id === clip.sourceId), snapshot.document).errors]));
  }
  function renderClips(document: TimelineDocument): EditClip[] {
    return document.clips.map(({ id, sourceId, startFrame, endFrame, offsetFrame, gain }) =>
      ({ id, sourceId, startFrame, endFrame, offsetFrame, gain }))
      .sort((a, b) => a.offsetFrame - b.offsetFrame);
  }

  async function play(id?: string) {
    const current = historyRef.current.present;
    if (!port.available || saveLock.current || !current.document.clips.length
      || Object.values(currentErrors()).some(hasErrors)) return;
    stopPreview(); setNotice(null);
    const request = revision.current;
    const generation = lifetime.current;
    const all = renderClips(current.document);
    const selected = id ? all.filter((clip) => clip.id === id).map((clip) => ({ ...clip, offsetFrame: 0 })) : all;
    if (!selected.length) return;
    setRendering(true);
    try {
      const result = await port.renderPreview(selected);
      if (!mounted.current || generation !== lifetime.current || request !== revision.current) {
        releasePreview(result.previewId); return;
      }
      // Compute the asset URL before taking ownership, so adapter failures also release the file.
      let url: string;
      try { url = port.fileUrl(result.path); } catch (error) { releasePreview(result.previewId); throw error; }
      previewRef.current = result;
      setPreviewUrl(url);
      if (result.clipped) setNotice({ type: "error", message: "试听发生削波，请降低片段音量后重新试听或保存。" });
    } catch (error) {
      if (mounted.current && generation === lifetime.current && request === revision.current)
        setNotice({ type: "error", message: `试听失败：${message(error)}` });
    } finally {
      if (mounted.current && generation === lifetime.current && request === revision.current) setRendering(false);
    }
  }

  async function save() {
    const current = historyRef.current.present;
    if (!port.available || saveLock.current || importLock.current || !current.document.clips.length
      || Object.values(currentErrors()).some(hasErrors)) return;
    saveLock.current = true;
    setSaving(true); cancelGesture(); stopPreview(); setNotice(null);
    const generation = lifetime.current;
    try {
      const result = await port.save(renderClips(current.document));
      if (!mounted.current || generation !== lifetime.current) return;
      savedCallback.current(result.record);
      setNotice({ type: result.clipped ? "error" : "success", message: result.clipped
        ? "已保存到编辑历史，但成品发生削波；可降低片段音量后重新保存。" : "已保存到编辑历史。" });
    } catch (error) {
      if (mounted.current && generation === lifetime.current) setNotice({ type: "error", message: `保存失败：${message(error)}` });
    } finally {
      saveLock.current = false;
      if (mounted.current && generation === lifetime.current) setSaving(false);
    }
  }

  const { document, selectedId, drafts } = history.present;
  const errors = currentErrors(history.present);
  return { ...document, desktop: port.available, sources, selectedId, selectClip, importing, saving,
    rendering, previewUrl, notice, importErrors, audioRef, drafts, errors,
    invalid: Object.values(errors).some(hasErrors), gesture, canUndo: history.past.length > 0,
    canRedo: history.future.length > 0, importFiles, importHistory, changeField, removeClip, copyClip,
    beginGesture, updateGesture, commitGesture, cancelGesture, undo, redo, play, save, stopPreview };
}
