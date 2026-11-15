import { useState, type KeyboardEvent, type PointerEvent } from "react";
import { CaretRightOutlined, PauseOutlined, StepBackwardOutlined, QuestionCircleOutlined, RedoOutlined, UndoOutlined } from "@ant-design/icons";
import { Button, Tooltip } from "antd";
import type { AudioEditorController } from "../types";
import { SAMPLE_RATE } from "../types";
import { clipAtPlayhead, formatFrames } from "../timeline";
import { TIMELINE_GAP_HEIGHT, TIMELINE_RULER_HEIGHT, TIMELINE_TRACK_HEIGHT } from "../hooks/useTimelineGesture";
import type { TimelineViewport } from "../hooks/useTimelineViewport";
import TimelineClipView from "./TimelineClip";

const timelineHelp = "拖动移动，两端裁剪；轨道间隙新建轨道，同轨不可重叠。方向键 10ms，Shift 1s；Alt 暂停吸附；Esc 取消。右键或 Shift+F10 打开片段菜单，Ctrl/⌘+D 复制，Delete 删除。";

const clipCutTools = [
  { action: "split", label: "在播放头处分割片段", path: "M7 4h3v16H7M17 4h-3v16h3" },
  { action: "trim-left", label: "裁掉播放头左侧片段内容", path: "M17 4h-5v16h5", removed: "M6 4v16" },
  { action: "trim-right", label: "裁掉播放头右侧片段内容", path: "M7 4h5v16H7", removed: "M18 4v16" },
] as const;

function AudioTimeline({ editor, viewport, locked }: {
  editor: AudioEditorController;
  viewport: TimelineViewport;
  locked: boolean;
}) {
  const [clipMenuId, setClipMenuId] = useState<string | null>(null);
  const { gesture, viewportWidth, latestEnd, scale, candidate, width, tracks, rowHeight, timelineHeight, scrollLeft, ticks, onScroll } = viewport;
  const clipProps = { editor, gesture, scale, locked, clipMenuId, setClipMenuId };
  const seekDisabled = locked || !editor.desktop;
  const cutTarget = clipAtPlayhead(editor.clips, editor.playhead, editor.selectedId);
  const cutDisabled = !editor.desktop || locked || editor.importing || editor.invalid || !cutTarget;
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

  return <section className="edit-timeline-section" aria-label="音频编辑时间线">
    <div className="edit-timeline-toolbar" role="toolbar" aria-label="音频编辑工具栏">
      <div className="edit-tool-group edit-tool-history">
      <div className="edit-history-actions" role="group" aria-label="编辑历史">
        <Tooltip title="撤销 · Ctrl / ⌘ + Z"><Button type="text" size="small" icon={<UndoOutlined />} aria-label="撤销"
          disabled={locked || !editor.canUndo} onClick={editor.undo} /></Tooltip>
        <Tooltip title="重做 · Ctrl / ⌘ + Shift + Z"><Button type="text" size="small" icon={<RedoOutlined />} aria-label="重做"
          disabled={locked || !editor.canRedo} onClick={editor.redo} /></Tooltip>
      </div>
      <div className="edit-history-actions" role="group" aria-label="片段分割与裁剪">
        {clipCutTools.map((tool) => <Tooltip key={tool.action}
          title={cutTarget ? tool.label : `${tool.label}：将播放头移入片段；多轨重叠时选择目标片段`}>
          <Button type="text" size="small" aria-label={tool.label} disabled={cutDisabled}
            onClick={() => editor.cutSelectedClip(tool.action)}
            icon={<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden="true">
              <path d={tool.path} />
              {"removed" in tool && <path d={tool.removed} strokeDasharray="2 2" opacity=".5" />}
            </svg>} />
        </Tooltip>)}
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
      <div className="edit-timeline-heading">
        <Tooltip title={timelineHelp}><Button type="text" size="small" icon={<QuestionCircleOutlined />} aria-label="时间线操作帮助" /></Tooltip>
      </div>
    </div>
    {!!editor.analysis?.clippedSamples && <p role="alert" className="edit-field-error">
      峰值 {(20 * Math.log10(editor.analysis.peak)).toFixed(2)} dBFS · {editor.analysis.clippedSamples} 个声道采样超出范围，请降低音量后重新导出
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
