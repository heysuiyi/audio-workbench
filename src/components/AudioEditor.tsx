import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { AudioOutlined, CopyOutlined, DeleteOutlined, PlayCircleOutlined, QuestionCircleOutlined, RedoOutlined, UndoOutlined } from "@ant-design/icons";
import { Alert, Button, Dropdown, Select, Spin, Tooltip } from "antd";
import { SAMPLE_RATE, type AudioEditorController, type AudioSource, type ClipField, type TimelineClip } from "../editor/types";
import { formatFrames } from "../editor/timeline";
import { TIMELINE_GAP_HEIGHT, TIMELINE_RULER_HEIGHT, TIMELINE_TRACK_HEIGHT, useTimelineGesture } from "../hooks/useTimelineGesture";
import type { AudioRecord, AudioRecordKind } from "../types";

type Props = {
  editor: AudioEditorController;
  speechRecords: AudioRecord[];
  editRecords: AudioRecord[];
  onPlay: () => void;
};

const timelineHelp = "拖动移动，两端裁剪；轨道间隙新建轨道，同轨不可重叠。方向键 10ms，Shift 1s；Alt 暂停吸附；Esc 取消。右键或 Shift+F10 打开片段菜单，Ctrl/⌘+D 复制，Delete 删除。";

function ClipWaveform({ source, clip }: { source: AudioSource; clip: TimelineClip }) {
  const path = useMemo(() => {
    const first = Math.floor(clip.startFrame / source.frames * source.peaks.length);
    const last = Math.min(source.peaks.length, Math.ceil(clip.endFrame / source.frames * source.peaks.length));
    const count = Math.max(1, last - first);
    const stride = Math.max(1, Math.ceil(count / 512));
    const commands: string[] = [];
    for (let index = first; index < last; index += stride) {
      let peak = 0;
      for (let sample = index; sample < Math.min(index + stride, last); sample++) peak = Math.max(peak, source.peaks[sample]);
      const x = (index - first + stride / 2) / count * 1000;
      const height = Math.max(1, peak * 43);
      commands.push(`M${x.toFixed(1)} ${(50 - height).toFixed(1)}V${(50 + height).toFixed(1)}`);
    }
    return commands.join("");
  }, [source, clip.startFrame, clip.endFrame]);
  return <svg viewBox="0 0 1000 100" preserveAspectRatio="none" aria-hidden="true"><path d={path} /></svg>;
}

function SourceContents({ source }: { source: AudioSource }) {
  return <>
    <span className="edit-source-icon" aria-hidden="true"><AudioOutlined /></span>
    <span className="edit-source-copy"><strong title={source.name}>{source.name}</strong><small>{formatFrames(source.frames)} · 48 kHz</small></span>
  </>;
}

function ClipInspector({ editor, clip, source, locked }: {
  editor: AudioEditorController; clip: TimelineClip; source: AudioSource; locked: boolean;
}) {
  const error = editor.errors[clip.id];
  const draft = editor.drafts[clip.id];
  if (!draft) return null;
  const prefix = `edit-${clip.id}`;
  const fields: { field: ClipField; label: string; invalid: boolean }[] = [
    { field: "start", label: "素材起点", invalid: error?.range ?? false },
    { field: "end", label: "素材终点", invalid: error?.range ?? false },
    { field: "offset", label: "时间线起点", invalid: (error?.offset || error?.collision) ?? false },
    { field: "gain", label: "音量（0–2）", invalid: error?.gain ?? false },
  ];
  return <>
    <div className="edit-clip-header"><strong title={source.name}>{source.name}</strong></div>
    <div className="edit-fields">{fields.map(({ field, label, invalid }) => <label key={field} htmlFor={`${prefix}-${field}`}>
      {label}
      <input id={`${prefix}-${field}`} value={draft[field]} disabled={locked}
        type={field === "gain" ? "number" : "text"} min={field === "gain" ? 0 : undefined} max={field === "gain" ? 2 : undefined}
        step={field === "gain" ? 0.05 : undefined} placeholder={field === "gain" ? "1" : "mm:ss.SSS"}
        aria-invalid={invalid} aria-describedby={invalid ? `${prefix}-error` : undefined}
        onChange={(event) => editor.changeField(clip.id, field, event.target.value)} />
    </label>)}</div>
    {(error?.range || error?.offset || error?.gain || error?.collision) && <div id={`${prefix}-error`} className="edit-field-error" role="alert">
      {error.range && <p>素材起止须为有效的 mm:ss.SSS 时间，起点早于终点且不超过 {formatFrames(source.frames)}。</p>}
      {error.offset && <p>时间线起点须为非负的 mm:ss.SSS 时间。</p>}
      {error.gain && <p>音量须在 0 到 2 之间。</p>}
      {error.collision && <p>同轨片段不能重叠，请调整位置或拖至其他轨道。</p>}
    </div>}
  </>;
}

function AudioEditor({ editor, speechRecords, editRecords, onPlay }: Props) {
  const [playbackError, setPlaybackError] = useState<{ url: string; message: string } | null>(null);
  const [clipMenuId, setClipMenuId] = useState<string | null>(null);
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
  const locked = editor.saving || gesture.dragging;
  const selected = editor.clips.find((clip) => clip.id === editor.selectedId);
  const selectedSource = editor.sources.find((source) => source.id === selected?.sourceId);
  const floatingSource = gesture.floating && editor.sources.find((source) => source.id === gesture.floating?.sourceId);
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
  const previewUrl = editor.previewUrl;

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

  useEffect(() => {
    if (!previewUrl || !editor.audioRef.current) return;
    void editor.audioRef.current.play().catch(() => {
      setPlaybackError({ url: previewUrl, message: "请点击播放器的播放按钮开始试听。" });
    });
  }, [previewUrl, editor.audioRef]);

  function zoom(next: number) {
    const scroller = gesture.scrollRef.current;
    if (!scroller || gesture.dragging) return;
    const pixel = scroller.clientWidth / 2;
    zoomAnchor.current = { frame: (scroller.scrollLeft + pixel) / baseScale, pixel };
    setPixelsPerSecond(Math.max(8, Math.min(640, next)));
  }

  function renderClip(clip: TimelineClip, ghost = false) {
    const source = editor.sources.find((item) => item.id === clip.sourceId);
    if (!source) return null;
    const invalid = ghost && (!editor.gesture?.valid || !gesture.overTimeline);
    const duration = clip.endFrame - clip.startFrame;
    const clipElement = <div key={ghost ? `ghost-${clip.id}` : clip.id}
      className={`edit-timeline-clip${editor.selectedId === clip.id && !ghost ? " is-selected" : ""}${ghost ? " is-ghost" : ""}${invalid ? " is-invalid" : ""}${!ghost && editor.gesture?.original.id === clip.id ? " is-original" : ""}`}
      aria-hidden={ghost || undefined}
      onContextMenu={(event) => {
        event.preventDefault();
        if (!ghost && !locked && editor.desktop) editor.selectClip(clip.id);
      }}
      onKeyDown={(event) => {
        if (event.key !== "ContextMenu" && !(event.shiftKey && event.key === "F10")) return;
        event.preventDefault();
        if (!ghost && !locked && editor.desktop) {
          editor.selectClip(clip.id);
          setClipMenuId(clip.id);
        }
      }}
      style={{ left: clip.offsetFrame * scale, width: Math.max(1, duration * scale) }}>
      {ghost ? <div className="edit-timeline-ghost-body"><span className="edit-timeline-clip-name">{source.name}</span><ClipWaveform clip={clip} source={source} /></div> : <>
        <button type="button" className="edit-timeline-clip-body" disabled={editor.saving || !editor.desktop}
          id={`edit-clip-${clip.id}`}
          title={`${source.name} · ${formatFrames(clip.offsetFrame)} · 时长 ${formatFrames(duration)} · 右键或 Shift+F10 打开菜单`}
          aria-label={`${source.name}，时间线起点 ${formatFrames(clip.offsetFrame)}，方向键移动，Delete 删除`}
          aria-pressed={editor.selectedId === clip.id} onFocus={() => editor.selectClip(clip.id)}
          onPointerDown={(event) => gesture.begin(event, "move", clip.id)} {...gesture.pointerEvents}
          aria-haspopup="menu" aria-expanded={clipMenuId === clip.id}
          onKeyDown={(event) => gesture.keyboard(event, "move", clip.id)}>
          <span className="edit-timeline-clip-name">{source.name}</span><ClipWaveform clip={clip} source={source} />
        </button>
        {(["start", "end"] as const).map((field) => <button key={field} type="button" role="slider"
          className={`edit-timeline-trim is-${field}`} disabled={editor.saving || !editor.desktop}
          aria-label={`${source.name} ${field === "start" ? "裁剪起点" : "裁剪终点"}`}
          aria-valuemin={field === "start" ? Math.max(0, clip.startFrame - clip.offsetFrame) : clip.startFrame + 1}
          aria-valuemax={field === "start" ? clip.endFrame - 1 : source.frames}
          aria-valuenow={field === "start" ? clip.startFrame : clip.endFrame}
          aria-valuetext={formatFrames(field === "start" ? clip.startFrame : clip.endFrame)}
          onFocus={() => editor.selectClip(clip.id)} onPointerDown={(event) => gesture.begin(event, `trim-${field}`, clip.id)}
          {...gesture.pointerEvents} onKeyDown={(event) => gesture.keyboard(event, `trim-${field}`, clip.id)} />)}
      </>}
    </div>;
    if (ghost) return clipElement;
    const unavailable = locked || !editor.desktop;
    const previewUnavailable = unavailable || editor.invalid || editor.rendering;
    return <Dropdown key={clip.id} trigger={["contextMenu"]} disabled={unavailable} autoFocus
      open={!unavailable && clipMenuId === clip.id}
      onOpenChange={(open) => {
        if (open) editor.selectClip(clip.id);
        setClipMenuId(open ? clip.id : null);
      }}
      menu={{
        onKeyDown: (event) => {
          if (event.key === "Escape") {
            setClipMenuId(null);
            document.getElementById(`edit-clip-${clip.id}`)?.focus({ preventScroll: true });
          }
        },
        items: [
          { key: "preview", icon: <PlayCircleOutlined />, label: "试听片段", disabled: previewUnavailable },
          { key: "copy", icon: <CopyOutlined />, label: "复制片段", extra: "Ctrl / ⌘ + D", disabled: unavailable },
          { key: "delete", icon: <DeleteOutlined />, label: "删除片段", extra: "Delete", danger: true, disabled: unavailable },
        ],
        onClick: ({ key }) => {
          if (key !== "delete") document.getElementById(`edit-clip-${clip.id}`)?.focus({ preventScroll: true });
          setClipMenuId(null);
          if (unavailable) return;
          if (key === "preview" && !previewUnavailable) void editor.play(clip.id);
          else if (key === "copy") editor.copyClip(clip.id);
          else if (key === "delete") editor.removeClip(clip.id);
        },
      }}>
      {clipElement}
    </Dropdown>;
  }

  const historyOptions = [
    { label: "配音历史", options: speechRecords.map((record) => ({ value: `speech:${record.id}`, label: record.title })) },
    { label: "编辑历史", options: editRecords.map((record) => ({ value: `edit:${record.id}`, label: record.title })) },
  ];

  return <section className="edit-workspace" aria-label="音频编辑工作区">
    {!editor.desktop && <Alert type="info" showIcon title="请使用桌面应用编辑音频" />}
    <div className="edit-studio-top">
    <section className="edit-library" aria-labelledby="edit-library-title">
      <div className="edit-library-heading"><h3 id="edit-library-title">音频素材</h3><span>拖入时间线 · 不改动原文件</span></div>
      <div className="edit-imports">
        <Button disabled={!editor.desktop || locked || editor.importing} loading={editor.importing} onClick={() => { void editor.importFiles(); }}>导入音频</Button>
        <Select aria-label="从历史导入音频" placeholder="从历史导入" variant="filled" value={null}
          onChange={(value: string) => {
            const separator = value.indexOf(":");
            void editor.importHistory(value.slice(0, separator) as AudioRecordKind, value.slice(separator + 1));
          }}
          options={historyOptions} disabled={!editor.desktop || locked || editor.importing} showSearch optionFilterProp="label" />
      </div>
      {editor.sources.length === 0 ? <p className="edit-library-empty">导入 WAV、MP3 或 M4A，再将素材拖入下方时间线。</p> : <ul className="edit-source-list">
        {editor.sources.map((source) => <li key={source.id}><button type="button"
          className={`edit-source-item${gesture.floating?.sourceId === source.id || (editor.gesture?.kind === "insert" && editor.gesture.original.sourceId === source.id) ? " is-dragging" : ""}`}
          disabled={editor.saving || !editor.desktop} aria-label={`${source.name}，${formatFrames(source.frames)}。拖入时间线，或按 Enter 添加到新轨道。`}
          onPointerDown={(event) => gesture.begin(event, "insert", source.id)} {...gesture.pointerEvents}
          onKeyDown={(event) => {
            if ((event.key !== "Enter" && event.key !== " ") || locked) return;
            event.preventDefault();
            if (!editor.beginGesture("insert", source.id)) return;
            editor.updateGesture({ offsetFrame: 0, insertTrackIndex: editor.tracks.length, disableSnap: true });
            editor.commitGesture();
          }}>
          <SourceContents source={source} />
        </button></li>)}
      </ul>}
    </section>
    <section className="edit-inspector" aria-labelledby="edit-inspector-title">
      <h3 id="edit-inspector-title">片段属性</h3>
      {selected && selectedSource ? <ClipInspector editor={editor} clip={selected} source={selectedSource} locked={locked} /> : <p className="edit-library-empty">选择时间线片段以精确设置素材起止、时间线位置和音量。</p>}
    </section>
    </div>
    {editor.importErrors.length > 0 && <Alert type="error" showIcon title="部分素材导入失败" description={<ul className="edit-errors">{editor.importErrors.map((error, index) => <li key={index}>{error}</li>)}</ul>} />}
    {editor.notice && <Alert type={editor.notice.type} showIcon title={editor.notice.message} />}
    <section className="edit-timeline-section" aria-labelledby="edit-timeline-title">
      <div className="edit-timeline-toolbar">
        <div className="edit-timeline-heading">
          <h3 id="edit-timeline-title">时间线</h3>
          <Tooltip title={timelineHelp}><Button type="text" size="small" icon={<QuestionCircleOutlined />} aria-label="时间线操作帮助" /></Tooltip>
        </div>
        <div className="edit-timeline-tools">
          <Tooltip title="撤销 · Ctrl / ⌘ + Z"><Button type="text" size="small" icon={<UndoOutlined />} aria-label="撤销"
            disabled={locked || !editor.canUndo} onClick={editor.undo} /></Tooltip>
          <Tooltip title="重做 · Ctrl / ⌘ + Shift + Z"><Button type="text" size="small" icon={<RedoOutlined />} aria-label="重做"
            disabled={locked || !editor.canRedo} onClick={editor.redo} /></Tooltip>
          <label className="edit-zoom">缩放 <input type="range" min="8" max="640" step="1" value={pixelsPerSecond} disabled={gesture.dragging}
            aria-label="时间线缩放" aria-valuetext={`${Math.round(pixelsPerSecond)} 像素每秒`} onChange={(event) => zoom(Number(event.target.value))} /></label>
          <Button size="small" icon={<PlayCircleOutlined />} disabled={!editor.desktop || locked || editor.invalid || editor.rendering || !editor.clips.length}
            onClick={() => { void editor.play(); }}>试听全部</Button>
          <Button type="primary" size="small" loading={editor.saving}
            disabled={!editor.desktop || locked || editor.importing || editor.invalid || !editor.clips.length}
            onClick={() => { void editor.save(); }}>保存</Button>
        </div>
      </div>
      <span id="edit-timeline-help" className="edit-visually-hidden">{timelineHelp}</span>
      <div className="edit-timeline-scroll" ref={gesture.scrollRef} aria-label="可滚动音频时间线" aria-describedby="edit-timeline-help" tabIndex={0}
        onScroll={(event) => { visibleLeft.current = event.currentTarget.scrollLeft; setScrollLeft(event.currentTarget.scrollLeft); }}>
        <div className="edit-timeline" style={{ width, height: timelineHeight }}>
          <div className="edit-timeline-ruler" aria-hidden="true">{ticks.map((tick) => <span key={tick} style={{ left: tick * scale }}>{formatFrames(Math.round(tick))}</span>)}</div>
          {tracks.map((track, index) => {
            const prospective = !editor.tracks.some((committed) => committed.id === track.id);
            return <div key={track.id} className={`edit-timeline-row${prospective ? " is-prospective" : ""}`} style={{ top: TIMELINE_RULER_HEIGHT + index * rowHeight, height: rowHeight }}>
              <div className="edit-track-gap" style={{ height: TIMELINE_GAP_HEIGHT }} aria-hidden="true" />
              <div className="edit-timeline-track" aria-label={`轨道 ${index + 1}${prospective ? "（新轨道）" : ""}`} style={{ height: TIMELINE_TRACK_HEIGHT }}>
                <span className="edit-track-label" style={{ left: scrollLeft + 7 }} aria-hidden="true">{prospective ? "+ 新轨道" : `轨道 ${index + 1}`}</span>
                {editor.clips.filter((clip) => clip.trackId === track.id).map((clip) => renderClip(clip))}
                {candidate?.trackId === track.id && renderClip(candidate, true)}
              </div>
            </div>;
          })}
          <div className="edit-track-drop-zone" style={{ top: TIMELINE_RULER_HEIGHT + tracks.length * rowHeight, height: tracks.length ? TIMELINE_GAP_HEIGHT : rowHeight }}>
            {!tracks.length && <span style={{ left: scrollLeft + Math.max(20, viewportWidth / 2 - 110) }}>将素材拖到这里，创建第一条轨道</span>}
          </div>
          {gesture.overTimeline && editor.gesture?.snapFrame != null && <div className="edit-snap-line" aria-hidden="true" style={{ left: editor.gesture.snapFrame * scale }} />}
        </div>
      </div>
      <div className={`edit-gesture-status${editor.gesture && (!editor.gesture.valid || !gesture.overTimeline) ? " is-invalid" : ""}`} role="status" aria-live="polite">
        {editor.gesture ? !gesture.overTimeline ? "移入时间线后松开以放置；Esc 取消" : editor.gesture.error ?? `${formatFrames(editor.gesture.candidate.offsetFrame)} · 松开放置${editor.gesture.snapFrame != null ? "（已吸附）" : ""}` : `${editor.clips.length} 个片段 · ${editor.tracks.length} 条轨道 · 时长 ${formatFrames(latestEnd)}`}
      </div>
    </section>
    {editor.rendering && <div className="edit-rendering-status" role="status"><Spin size="small" /> 正在渲染试听…</div>}
    {previewUrl && <div className="edit-preview">
      <audio key={previewUrl} ref={editor.audioRef} controls autoPlay src={previewUrl} aria-label="编辑试听"
        onPlay={() => { setPlaybackError(null); onPlay(); }} onError={() => setPlaybackError({ url: previewUrl, message: "无法播放试听音频，请重新试听。" })} />
      {playbackError?.url === previewUrl && <p role="alert" className="edit-field-error">{playbackError.message}</p>}
    </div>}
    {gesture.floating && floatingSource && createPortal(
      <div className="edit-source-item edit-source-floating" aria-hidden="true"
        style={{ left: gesture.floating.x, top: gesture.floating.y, width: gesture.floating.width }}>
        <SourceContents source={floatingSource} />
        <span className="edit-source-copy-badge">+</span>
      </div>, document.body,
    )}
  </section>;
}

export default AudioEditor;
