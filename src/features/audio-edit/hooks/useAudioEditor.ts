import { useEffect, useRef, useState } from "react";
import { errorMessage } from "../../../shared/errors/appError";
import type { Notice } from "../../../shared/types";
import type { AudioRecord, AudioRecordKind } from "../../history/types";
import type {
  AudioEditPort, AudioEditorController, AudioSource, ClipCutAction, ClipDraft, ClipField, EditClip,
  EditPreview, GestureKind, GestureUpdate, TimelineDocument, TimelineGesture,
  ProjectSummary, MissingSource, AudioAnalysis, PreviewRange,
} from "../types";
import {
  beginTimelineGesture, commitSnapshot, commitTimelineGesture, copyTimelineClip, createHistory,
  clipAtPlayhead, draftForClip, evaluateDraft, hasErrors, redoTimeline, undoTimeline, updateTimelineGesture,
  type GestureSession, type TimelineHistory, type TimelineSnapshot,
} from "../timeline";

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
  const previewRange = useRef<PreviewRange | null>(null);
  const [analysis, setAnalysis] = useState<AudioAnalysis | null>(null);
  const [checking, setChecking] = useState(false);
  const analysisRevision = useRef(0);
  const [previewUrl, setPreviewUrl] = useState<string | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [importErrors, setImportErrors] = useState<string[]>([]);
  const audioRef = useRef<HTMLAudioElement | null>(null);
  const [playhead, setPlayhead] = useState(0);
  const playheadRef = useRef(0);
  const [playing, setPlaying] = useState(false);
  const projectPreview = useRef(false);
  const [previewSourceId, setPreviewSourceId] = useState<string | null>(null);
  const previewRef = useRef<EditPreview | null>(null);
  const mounted = useRef(false);
  const lifetime = useRef(0);
  const revision = useRef(0);
  const nextId = useRef(0);
  const importLock = useRef(false);
  const saveLock = useRef(false);
  const savedCallback = useRef(onSaved);
  savedCallback.current = onSaved;
  const projectId = useRef<string>(crypto.randomUUID());
  const [projectName, setProjectNameState] = useState("未命名工程");
  const projectNameRef = useRef(projectName);
  const [projectStatus, setProjectStatus] = useState("工程尚未保存；打开工程可恢复上次自动保存");
  const [projectBusy, setProjectBusy] = useState(false);
  const [projects, setProjects] = useState<ProjectSummary[]>([]);
  const [missingSources, setMissingSources] = useState<MissingSource[]>([]);
  const missingRef = useRef<MissingSource[]>([]);
  const dirty = useRef(false);
  const persistenceVersion = useRef(0);

  function setProjectName(name: string) {
    if (saveLock.current) return;
    projectNameRef.current = name;
    setProjectNameState(name);
    markDirty();
  }

  function markDirty() {
    dirty.current = true;
    persistenceVersion.current += 1;
    setProjectStatus("有改动，等待自动保存…");
  }

  async function refreshProjects() {
    if (!port.available) return;
    try {
      const result = await port.listProjects();
      if (mounted.current) setProjects(result);
    } catch (error) {
      if (mounted.current) setProjectStatus(`工程列表读取失败：${errorMessage(error)}`);
    }
  }

  async function persistProject(autosave: boolean): Promise<boolean> {
    if (!port.available || saveLock.current || importLock.current || gestureRef.current) return false;
    if (missingRef.current.length || Object.values(currentErrors()).some(hasErrors) || !projectNameRef.current.trim()) {
      setProjectStatus("工程尚未保存：请补齐素材、名称并修正片段参数");
      return false;
    }
    const generation = lifetime.current;
    const version = persistenceVersion.current;
    saveLock.current = true;
    setProjectBusy(true);
    setProjectStatus(autosave ? "正在自动保存…" : "正在保存工程…");
    try {
      const saved = await port.saveProject({ id: projectId.current, name: projectNameRef.current,
        document: historyRef.current.present.document, sources: sourcesRef.current, autosave });
      if (!mounted.current || generation !== lifetime.current) return false;
      if (version === persistenceVersion.current) dirty.current = false;
      setProjectStatus(`${autosave ? "已自动保存，可恢复" : "工程已保存"} · ${new Date(saved.savedAt).toLocaleTimeString()}`);
      setProjects((current) => [saved, ...current.filter((p) => p.id !== saved.id)]);
      return true;
    } catch (error) {
      if (mounted.current && generation === lifetime.current) setProjectStatus(`工程保存失败：${errorMessage(error)}`);
      return false;
    } finally {
      saveLock.current = false;
      if (mounted.current && generation === lifetime.current) setProjectBusy(false);
    }
  }

  async function switchProject(id?: string) {
    if (!port.available || saveLock.current || importLock.current) return;
    // Preserve the current work before switching. A failed save blocks navigation.
    if (dirty.current && !await persistProject(true)) return;
    const generation = lifetime.current;
    saveLock.current = true;
    setProjectBusy(true);
    cancelGesture(); stopPreview(); invalidateAnalysis();
    try {
      const loaded = id ? await port.openProject(id) : null;
      if (!mounted.current || generation !== lifetime.current) {
        loaded?.sources.forEach((source) => releaseSource(source.id));
        return;
      }
      sourcesRef.current.forEach((source) => releaseSource(source.id));
      sourcesRef.current = loaded?.sources ?? [];
      setSources(sourcesRef.current);
      const document = loaded?.document ?? createHistory("track-0").present.document;
      const drafts = Object.fromEntries(document.clips.map((clip) => [clip.id, draftForClip(clip)]));
      publish({ present: { document, selectedId: null, drafts }, past: [], future: [] });
      // IDs used by subsequent edits must never collide with reopened IDs.
      nextId.current = Math.max(0, ...[...document.clips, ...document.tracks]
        .map((item) => Number(/(?:clip|track)-(\d+)$/.exec(item.id)?.[1] ?? 0)));
      projectId.current = loaded?.id ?? crypto.randomUUID();
      playheadRef.current = 0;
      setPlayhead(0);
      projectNameRef.current = loaded?.name ?? "未命名工程";
      setProjectNameState(projectNameRef.current);
      missingRef.current = loaded?.missing ?? [];
      setMissingSources(missingRef.current);
      dirty.current = false;
      persistenceVersion.current += 1;
      setImportErrors([]); setNotice(null);
      setProjectStatus(!loaded ? "新工程尚未保存" : loaded.missing.length ? "素材丢失或校验失败，已暂停保存与导出"
        : loaded.recovered ? "已恢复最近有效自动保存，可继续编辑" : "工程已打开");
      if (loaded?.warnings.length) setNotice({ type: "error", message: loaded.warnings.join(" ") });
    } catch (error) {
      if (mounted.current && generation === lifetime.current) setProjectStatus(`工程打开失败，当前作品保留：${errorMessage(error)}`);
    } finally {
      saveLock.current = false;
      if (mounted.current && generation === lifetime.current) setProjectBusy(false);
    }
  }

  async function relinkSource(assetId: string) {
    if (!port.available || saveLock.current || importLock.current) return;
    const missing = missingRef.current.find((source) => source.assetId === assetId);
    if (!missing) return;
    const generation = lifetime.current;
    saveLock.current = true; setProjectBusy(true);
    try {
      const source = await port.relinkSource(projectId.current, assetId);
      if (!source) return;
      if (!mounted.current || generation !== lifetime.current) { releaseSource(source.id); return; }
      sourcesRef.current = [...sourcesRef.current, source];
      setSources(sourcesRef.current);
      const current = historyRef.current.present;
      const document = { ...current.document, clips: current.document.clips.map((clip) =>
        clip.sourceId === missing.sourceId ? { ...clip, sourceId: source.id } : clip) };
      publish({ present: { ...current, document }, past: [], future: [] });
      missingRef.current = missingRef.current.filter((item) => item.assetId !== assetId);
      setMissingSources(missingRef.current);
      markDirty();
    } catch (error) {
      if (mounted.current && generation === lifetime.current) setProjectStatus(`重新定位失败：${errorMessage(error)}`);
    } finally {
      saveLock.current = false;
      if (mounted.current && generation === lifetime.current) setProjectBusy(false);
    }
  }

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
    previewRange.current = null;
    projectPreview.current = false;
    if (mounted.current) { setPreviewUrl(null); setRendering(false); setPlaying(false); setPreviewSourceId(null); }
  }

  function invalidateAnalysis() {
    analysisRevision.current += 1;
    setAnalysis(null); setChecking(false);
  }

  function durationFrames() {
    return historyRef.current.present.document.clips.reduce((end, clip) =>
      Math.max(end, clip.offsetFrame + clip.endFrame - clip.startFrame), 0);
  }

  function seek(frame: number) {
    if (!Number.isFinite(frame) || !port.available || saveLock.current) return;
    const next = Math.max(0, Math.min(durationFrames(), Math.round(frame)));
    playheadRef.current = next;
    setPlayhead(next);
    const audio = audioRef.current;
    const range = previewRange.current;
    if (projectPreview.current && range && audio && audio.readyState >= 1
      && next >= range.startFrame && next <= range.endFrame) audio.currentTime = (next - range.startFrame) / 48000;
    else if (previewRef.current) stopPreview();
  }

  function initializePlayback() {
    const range = previewRange.current;
    if (projectPreview.current && range && audioRef.current)
      audioRef.current.currentTime = (playheadRef.current - range.startFrame) / 48000;
  }

  function syncPlayback() {
    const audio = audioRef.current;
    const range = previewRange.current;
    if (!audio || !previewRef.current) { setPlaying(false); return; }
    setPlaying(projectPreview.current && !audio.paused && !audio.ended);
    if (audio.ended) setPreviewSourceId(null);
    if (projectPreview.current && range && Number.isFinite(audio.currentTime)) {
      const next = Math.max(range.startFrame, Math.min(range.endFrame, range.startFrame + Math.round(audio.currentTime * 48000)));
      playheadRef.current = next;
      setPlayhead(next);
    }
  }

  async function togglePlayback() {
    const audio = audioRef.current;
    const range = previewRange.current;
    if (audio && previewRef.current && projectPreview.current && range) {
      if (!audio.paused) { audio.pause(); syncPlayback(); return; }
      if (playheadRef.current >= range.endFrame) seek(range.startFrame);
      try { await audio.play(); syncPlayback(); }
      catch (error) { setNotice({ type: "error", message: `播放失败：${errorMessage(error)}` }); }
      return;
    }
    if (playheadRef.current >= durationFrames()) seek(0);
    await play();
  }

  useEffect(() => {
    mounted.current = true;
    lifetime.current += 1;
    void refreshProjects();
    return () => {
      mounted.current = false;
      lifetime.current += 1;
      stopPreview();
      sourcesRef.current.forEach((source) => releaseSource(source.id));
      sourcesRef.current = [];
    };
  }, []);

  // Periodic retry also covers an import/export that briefly held the session lock.
  // Persist only committed valid timeline state; pointer previews are never snapshots.
  useEffect(() => {
    if (!port.available) return;
    const timer = setInterval(() => { if (dirty.current) void persistProject(true); }, 1500);
    return () => clearInterval(timer);
  }, [port]);

  useEffect(() => {
    const warn = (event: BeforeUnloadEvent) => {
      if (dirty.current || saveLock.current || importLock.current) event.preventDefault();
    };
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, []);

  function publish(next: TimelineHistory) {
    if (next.present.document !== historyRef.current.present.document) {
      markDirty();
      const end = next.present.document.clips.reduce((last, c) => Math.max(last, c.offsetFrame + c.endFrame - c.startFrame), 0);
      setPlayhead((position) => Math.min(position, end));
    }
    historyRef.current = next;
    const end = durationFrames();
    if (playheadRef.current > end) { playheadRef.current = end; setPlayhead(end); }
    setHistory(next);
  }

  function cancelGesture() {
    gestureRef.current = null;
    setGesture(null);
  }


  function commit(next: TimelineSnapshot) {
    cancelGesture();
    stopPreview();
    invalidateAnalysis();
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
    markDirty();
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
      if (mounted.current && generation === lifetime.current) setImportErrors([errorMessage(error)]);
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
      if (mounted.current && generation === lifetime.current) setImportErrors([errorMessage(error)]);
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

  function cutSelectedClip(action: ClipCutAction) {
    if (!port.available || saveLock.current || importLock.current || gestureRef.current
      || Object.values(currentErrors()).some(hasErrors)) return;
    const current = historyRef.current.present;
    const position = playheadRef.current;
    const clip = clipAtPlayhead(current.document.clips, position, current.selectedId);
    if (!clip) return;
    const cutFrame = clip.startFrame + position - clip.offsetFrame;
    const leftLength = cutFrame - clip.startFrame;
    const rightLength = clip.endFrame - cutFrame;
    const left = { ...clip, endFrame: cutFrame,
      fadeInFrames: Math.min(clip.fadeInFrames ?? 0, leftLength),
      fadeOutFrames: action === "split" ? 0 : Math.min(clip.fadeOutFrames ?? 0, leftLength) };
    const right = { ...clip, startFrame: cutFrame, offsetFrame: position,
      fadeInFrames: action === "split" ? 0 : Math.min(clip.fadeInFrames ?? 0, rightLength),
      fadeOutFrames: Math.min(clip.fadeOutFrames ?? 0, rightLength) };
    if (action === "split") right.id = `clip-${++nextId.current}`;
    const replacements = action === "split" ? [left, right] : [action === "trim-left" ? right : left];
    const clips = current.document.clips.flatMap((item) => item.id === clip.id ? replacements : [item]);
    const drafts = { ...current.drafts };
    for (const replacement of replacements) drafts[replacement.id] = draftForClip(replacement);
    commit({ document: { ...current.document, clips }, selectedId: clip.id, drafts });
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
    if (candidate.fadeInFrames !== original.fadeInFrames) draft.fadeIn = canonical.fadeIn;
    if (candidate.fadeOutFrames !== original.fadeOutFrames) draft.fadeOut = canonical.fadeOut;
    commit({ document, selectedId: candidate.id, drafts: { ...current.drafts, [candidate.id]: draft } });
    return true;
  }

  function undo() {
    if (!port.available || saveLock.current || !historyRef.current.past.length) return;
    cancelGesture(); stopPreview(); invalidateAnalysis(); setNotice(null);
    publish(undoTimeline(historyRef.current));
  }
  function redo() {
    if (!port.available || saveLock.current || !historyRef.current.future.length) return;
    cancelGesture(); stopPreview(); invalidateAnalysis(); setNotice(null);
    publish(redoTimeline(historyRef.current));
  }

  function currentErrors(snapshot = historyRef.current.present) {
    return Object.fromEntries(snapshot.document.clips.map((clip) => [clip.id,
      evaluateDraft(clip, snapshot.drafts[clip.id] ?? draftForClip(clip),
        sourcesRef.current.find((source) => source.id === clip.sourceId), snapshot.document).errors]));
  }
  function renderClips(document: TimelineDocument): EditClip[] {
    return document.clips.map(({ id, sourceId, startFrame, endFrame, offsetFrame, gain, fadeInFrames, fadeOutFrames }) =>
      ({ id, sourceId, startFrame, endFrame, offsetFrame, gain, fadeInFrames: fadeInFrames ?? 0, fadeOutFrames: fadeOutFrames ?? 0 }))
      .sort((a, b) => a.offsetFrame - b.offsetFrame);
  }

  async function play(id?: string, requestedRange?: PreviewRange, sourceId?: string) {
    const current = historyRef.current.present;
    if (!port.available || saveLock.current || (!sourceId && (!current.document.clips.length
      || Object.values(currentErrors()).some(hasErrors)))) return;
    stopPreview(); setNotice(null);
    const request = revision.current;
    const generation = lifetime.current;
    const all = renderClips(current.document);
    const source = sourcesRef.current.find((item) => item.id === sourceId);
    const selected = sourceId ? source ? [{ id: "source-preview", sourceId: source.id,
      startFrame: 0, endFrame: source.frames, offsetFrame: 0, gain: 1, fadeInFrames: 0, fadeOutFrames: 0 }] : []
      : id ? all.filter((clip) => clip.id === id) : all;
    if (!selected.length) return;
    const end = selected.reduce((last, c) => Math.max(last, c.offsetFrame + c.endFrame - c.startFrame), 0);
    const range = requestedRange ?? { startFrame: id ? selected[0].offsetFrame : 0, endFrame: end };
    if (!Number.isSafeInteger(range.startFrame) || !Number.isSafeInteger(range.endFrame)
      || range.startFrame < 0 || range.startFrame >= range.endFrame || range.endFrame > end) {
      setNotice({ type: "error", message: "试听范围须在时间线内且起点早于终点。" }); return;
    }
    setRendering(true);
    try {
      const result = await port.renderPreview(selected, range);
      if (!mounted.current || generation !== lifetime.current || request !== revision.current) {
        releasePreview(result.previewId); return;
      }
      // Compute the asset URL before taking ownership, so adapter failures also release the file.
      let url: string;
      try { url = port.fileUrl(result.path); } catch (error) { releasePreview(result.previewId); throw error; }
      previewRef.current = result;
      previewRange.current = range;
      projectPreview.current = !sourceId;
      setPreviewSourceId(sourceId ?? null);
      if (!sourceId && (id || requestedRange)) { playheadRef.current = range.startFrame; setPlayhead(range.startFrame); }
      setPreviewUrl(url);
      if (result.clipped) setNotice({ type: "error", message: "试听发生削波，请降低片段音量后重新试听或保存。" });
    } catch (error) {
      if (mounted.current && generation === lifetime.current && request === revision.current)
        setNotice({ type: "error", message: `试听失败：${errorMessage(error)}` });
    } finally {
      if (mounted.current && generation === lifetime.current && request === revision.current) setRendering(false);
    }
  }

  async function checkAudio() {
    const current = historyRef.current.present;
    if (!port.available || saveLock.current || !current.document.clips.length || Object.values(currentErrors()).some(hasErrors)) return;
    const request = ++analysisRevision.current;
    const generation = lifetime.current;
    setChecking(true); setAnalysis(null);
    try {
      const result = await port.analyze(renderClips(current.document));
      if (mounted.current && generation === lifetime.current && request === analysisRevision.current) setAnalysis(result);
    } catch (error) {
      if (mounted.current && generation === lifetime.current && request === analysisRevision.current)
        setNotice({ type: "error", message: `峰值检查失败：${errorMessage(error)}` });
    } finally {
      if (mounted.current && generation === lifetime.current && request === analysisRevision.current) setChecking(false);
    }
  }

  async function save() {
    const current = historyRef.current.present;
    if (!port.available || saveLock.current || importLock.current || !current.document.clips.length
      || Object.values(currentErrors()).some(hasErrors)) return;
    saveLock.current = true;
    setSaving(true); cancelGesture(); stopPreview(); setNotice(null);
    invalidateAnalysis();
    const generation = lifetime.current;
    try {
      const clips = renderClips(current.document);
      const checked = await port.analyze(clips);
      if (!mounted.current || generation !== lifetime.current) return;
      setAnalysis(checked);
      if (checked.clippedSamples > 0) {
        setNotice({ type: "error", message: "导出前检查发现削波风险，请降低片段音量并重新检查后导出。" }); return;
      }
      const result = await port.save(clips);
      if (!mounted.current || generation !== lifetime.current) return;
      savedCallback.current(result.record);
      const destination = await port.exportAudio(result.record.id);
      if (!mounted.current || generation !== lifetime.current) return;
      setNotice({ type: result.clipped ? "error" : "success", message: result.clipped
        ? "音频已生成，但发生削波；请降低音量后重新导出。"
        : destination ? "音频已导出；可编辑工程请单独保存。" : "已取消导出，音频保留在编辑历史；可编辑工程请单独保存。" });
    } catch (error) {
      if (mounted.current && generation === lifetime.current) setNotice({ type: "error", message: `音频导出失败：${errorMessage(error)}` });
    } finally {
      saveLock.current = false;
      if (mounted.current && generation === lifetime.current) setSaving(false);
    }
  }

  const { document, selectedId, drafts } = history.present;
  const errors = currentErrors(history.present);
  return { ...document, desktop: port.available, sources, selectedId, selectClip, importing, saving: saving || projectBusy,
    projectName, setProjectName, projectStatus, projectBusy, projects, missingSources, refreshProjects,
    newProject: () => switchProject(), openProject: (id) => switchProject(id),
    saveProject: async () => { await persistProject(false); }, relinkSource,
    rendering, previewUrl, notice, importErrors, audioRef, drafts, errors,
    playhead, seek, syncPlayback, analysis, checking, checkAudio,
    playing, initializePlayback, togglePlayback, previewSourceId, playSource: (id) => play(undefined, undefined, id),
    playRange: (start, end) => play(undefined, { startFrame: start, endFrame: end }),
    invalid: Object.values(errors).some(hasErrors), gesture, canUndo: history.past.length > 0,
    canRedo: history.future.length > 0, importFiles, importHistory, changeField, removeClip, copyClip, cutSelectedClip,
    beginGesture, updateGesture, commitGesture, cancelGesture, undo, redo, play, save, stopPreview };
}
