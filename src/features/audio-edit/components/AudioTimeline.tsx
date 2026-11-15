import { useState, type KeyboardEvent, type PointerEvent } from "react";
import { CaretRightOutlined, PauseOutlined, StepBackwardOutlined, QuestionCircleOutlined, RedoOutlined, UndoOutlined } from "@ant-design/icons";
import { Button, Input, Tooltip } from "antd";
import type { AudioEditorController } from "../types";
import { SAMPLE_RATE } from "../types";
import { formatFrames, parseFrameTime } from "../timeline";
import { TIMELINE_GAP_HEIGHT, TIMELINE_RULER_HEIGHT, TIMELINE_TRACK_HEIGHT } from "../hooks/useTimelineGesture";
import type { TimelineViewport } from "../hooks/useTimelineViewport";
import TimelineClipView from "./TimelineClip";

const timelineHelp = "拖动移动，两端裁剪；轨道间隙新建轨道，同轨不可重叠。方向键 10ms，Shift 1s；Alt 暂停吸附；Esc 取消。右键或 Shift+F10 打开片段菜单，Ctrl/⌘+D 复制，Delete 删除。";

function AudioTimeline({ editor, viewport, locked }: {
  editor: AudioEditorController;
  viewport: TimelineViewport;
  locked: boolean;
}) {
  const [clipMenuId, setClipMenuId] = useState<string | null>(null);
  const { gesture, viewportWidth, latestEnd, scale, candidate, width, tracks, rowHeight, timelineHeight, scrollLeft, ticks, onScroll } = viewport;
  const clipProps = { editor, gesture, scale, locked, clipMenuId, setClipMenuId };
  const [rangeStart, setRangeStart] = useState("00:00.000");
  const [rangeEnd, setRangeEnd] = useState("");
  const start = parseFrameTime(rangeStart);
  const end = rangeEnd.trim() ? parseFrameTime(rangeEnd) : latestEnd;
  const rangeValid = start !== null && end !== null && start < end && end <= latestEnd;
  const unavailable = !editor.desktop || locked || editor.invalid || editor.rendering || !editor.clips.length;
  const seekDisabled = locked || !editor.desktop;
  function seekPointer(event: PointerEvent<HTMLDivElement>) {
    if (seekDisabled) return;
    const timeline = event.currentTarget.parentElement;
    if (timeline) editor.seek(Math.round((event.clientX - timeline.getBoundingClientRect().left) / scale));
  }
  function beginSeek(event: PointerEvent<HTMLDivElement>) {
    if (seekDisabled || event.button !== 0 || !event.isPrimary) return;
    event.preventDefault();
    event.stopPropagation();
    event.currentTarget.setPointerCapture(event.pointerId);
    seekPointer(event);
  }
  function moveSeek(event: PointerEvent<HTMLDivElement>) {
    if (event.currentTarget.hasPointerCapture(event.pointerId)) seekPointer(event);
  }
  function endSeek(event: PointerEvent<HTMLDivElement>) {
    if (!event.currentTarget.hasPointerCapture(event.pointerId)) return;
    if (event.type !== "pointercancel") seekPointer(event);
    event.currentTarget.releasePointerCapture(event.pointerId);
  }
  function seekKey(event: KeyboardEvent<HTMLDivElement>) {
    if (seekDisabled || !["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
    event.preventDefault();
    editor.seek(event.key === "Home" ? 0 : event.key === "End" ? latestEnd :
      editor.playhead + (event.key === "ArrowLeft" ? -1 : 1) * SAMPLE_RATE * (event.shiftKey ? 1 : 0.01));
  }
  const seekEvents = { onPointerDown: beginSeek, onPointerMove: moveSeek, onPointerUp: endSeek,
    onPointerCancel: endSeek, onKeyDown: seekKey };

  return <section className="edit-timeline-section" aria-labelledby="edit-timeline-title">
    <div className="edit-timeline-toolbar" role="toolbar" aria-label="音频编辑工具栏">
      <div className="edit-tool-group edit-tool-history">
      <div className="edit-timeline-heading">
        <h3 id="edit-timeline-title">编辑工作台</h3>
        <Tooltip title={timelineHelp}><Button type="text" size="small" icon={<QuestionCircleOutlined />} aria-label="时间线操作帮助" /></Tooltip>
      </div>
      <div className="edit-history-actions" role="group" aria-label="编辑历史">
        <Tooltip title="撤销 · Ctrl / ⌘ + Z"><Button type="text" size="small" icon={<UndoOutlined />} aria-label="撤销"
          disabled={locked || !editor.canUndo} onClick={editor.undo} /></Tooltip>
        <Tooltip title="重做 · Ctrl / ⌘ + Shift + Z"><Button type="text" size="small" icon={<RedoOutlined />} aria-label="重做"
          disabled={locked || !editor.canRedo} onClick={editor.redo} /></Tooltip>
      </div>
      </div>
      <div className="edit-transport" role="group" aria-label="工程播放">
        <Tooltip title="回到开头"><Button type="text" size="small" icon={<StepBackwardOutlined />} aria-label="回到开头"
          disabled={!editor.desktop || locked} onClick={() => editor.seek(0)} /></Tooltip>
        <Tooltip title={editor.playing ? "暂停工程" : "播放工程"}><Button type="text" size="small"
          icon={editor.playing ? <PauseOutlined /> : <CaretRightOutlined />} aria-label={editor.playing ? "暂停工程" : "播放工程"}
          loading={editor.rendering} disabled={!editor.desktop || locked || editor.invalid || editor.rendering || !editor.clips.length}
          onClick={() => { void editor.togglePlayback(); }} /></Tooltip>
        <output aria-label="工程播放位置">{formatFrames(editor.playhead)} / {formatFrames(latestEnd)}</output>
      </div>
      <Button loading={editor.checking} disabled={unavailable || editor.checking}
        onClick={() => { void editor.checkAudio(); }}>检查峰值</Button>
    </div>
    <div className="edit-range-toolbar" role="group" aria-label="局部试听范围">
      <output aria-label="播放头位置">{formatFrames(editor.playhead)}</output>
      <Button size="small" disabled={unavailable} onClick={() => setRangeStart(formatFrames(editor.playhead))}>设为起点</Button>
      <Input aria-label="局部试听起点" value={rangeStart} disabled={locked} placeholder="mm:ss.SSS"
        status={start === null ? "error" : undefined} onChange={(event) => setRangeStart(event.target.value)} />
      <span>至</span>
      <Input aria-label="局部试听终点" value={rangeEnd} disabled={locked} placeholder={formatFrames(latestEnd)}
        status={rangeEnd.trim() && (end === null || (start !== null && end <= start) || end > latestEnd) ? "error" : undefined} onChange={(event) => setRangeEnd(event.target.value)} />
      <Button size="small" disabled={unavailable} onClick={() => setRangeEnd(formatFrames(editor.playhead))}>设为终点</Button>
      <Button disabled={unavailable || !rangeValid} onClick={() => { if (start !== null && end !== null) void editor.playRange(start, end); }}>试听选区</Button>
      {editor.previewUrl && <Button onClick={editor.stopPreview}>停止试听</Button>}
    </div>
    {editor.analysis && <p role="status" className={editor.analysis.clippedSamples ? "edit-field-error" : "edit-quality-result"}>
      峰值 {editor.analysis.peak === 0 ? "−∞" : (20 * Math.log10(editor.analysis.peak)).toFixed(2)} dBFS · {editor.analysis.clippedSamples
        ? `${editor.analysis.clippedSamples} 个声道采样超出范围，请降低音量后重新检查`
        : "未发现采样峰值削波；导出时会重新检查"}
    </p>}
    <span id="edit-timeline-help" className="edit-visually-hidden">{timelineHelp}</span>
    <div className="edit-timeline-scroll" ref={gesture.scrollRef} aria-label="可滚动音频时间线" aria-describedby="edit-timeline-help" tabIndex={0}
      onScroll={onScroll}>
      <div className="edit-timeline" style={{ width, height: timelineHeight }}>
        <div className="edit-timeline-ruler" role="slider" tabIndex={0} aria-label="播放头定位"
          aria-valuemin={0} aria-valuemax={latestEnd} aria-valuenow={editor.playhead} aria-valuetext={formatFrames(editor.playhead)}
          aria-disabled={seekDisabled} {...seekEvents}>
          {ticks.map((tick) => <span key={tick} style={{ left: tick * scale }}>{formatFrames(Math.round(tick))}</span>)}
        </div>
        {tracks.map((track, index) => {
          const prospective = !editor.tracks.some((committed) => committed.id === track.id);
          return <div key={track.id} className={`edit-timeline-row${prospective ? " is-prospective" : ""}`} style={{ top: TIMELINE_RULER_HEIGHT + index * rowHeight, height: rowHeight }}>
            <div className="edit-track-gap" style={{ height: TIMELINE_GAP_HEIGHT }} aria-hidden="true" />
            <div className="edit-timeline-track" aria-label={`轨道 ${index + 1}${prospective ? "（新轨道）" : ""}`} style={{ height: TIMELINE_TRACK_HEIGHT }}>
              <span className="edit-track-label" style={{ left: scrollLeft + 7 }} aria-hidden="true">{prospective ? "+ 新轨道" : `轨道 ${index + 1}`}</span>
              {editor.clips.filter((clip) => clip.trackId === track.id).map((clip) => <TimelineClipView key={clip.id} {...clipProps} clip={clip} />)}
              {candidate?.trackId === track.id && <TimelineClipView key={`ghost-${candidate.id}`} {...clipProps} clip={candidate} ghost />}
            </div>
          </div>;
        })}
        <div className="edit-track-drop-zone" style={{ top: TIMELINE_RULER_HEIGHT + tracks.length * rowHeight, height: tracks.length ? TIMELINE_GAP_HEIGHT : rowHeight }}>
        </div>
        {!editor.clips.length && !candidate && <div className="edit-timeline-placeholder" style={{ left: scrollLeft, width: viewportWidth }}>
            <span className="edit-empty-wave" aria-hidden="true">{[12, 22, 34, 18, 42, 28, 18, 34, 22, 12].map((height, index) => <i key={index} style={{ height }} />)}</span>
            <strong>给声音一个新的排列</strong>
            <span>将素材拖到这里，创建第一条轨道</span>
          </div>}
        {gesture.overTimeline && editor.gesture?.snapFrame != null && <div className="edit-snap-line" aria-hidden="true" style={{ left: editor.gesture.snapFrame * scale }} />}
        <div className="edit-playhead" role="slider" tabIndex={0} aria-label="拖动播放头"
          aria-valuemin={0} aria-valuemax={latestEnd} aria-valuenow={editor.playhead}
          aria-valuetext={formatFrames(editor.playhead)} aria-disabled={seekDisabled}
          title="左右拖动播放头" style={{ left: editor.playhead * scale }} {...seekEvents} />
      </div>
    </div>
    <div className={`edit-gesture-status${editor.gesture && (!editor.gesture.valid || !gesture.overTimeline) ? " is-invalid" : ""}`} role="status" aria-live="polite">
      {editor.gesture ? !gesture.overTimeline ? "移入时间线后松开以放置；Esc 取消" : editor.gesture.error ?? `${formatFrames(editor.gesture.candidate.offsetFrame)} · 松开放置${editor.gesture.snapFrame != null ? "（已吸附）" : ""}` : `${editor.clips.length} 个片段 · ${editor.tracks.length} 条轨道 · 时长 ${formatFrames(latestEnd)}`}
    </div>
  </section>;
}

export default AudioTimeline;
