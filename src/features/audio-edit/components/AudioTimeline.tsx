import { useState } from "react";
import { PlayCircleOutlined, QuestionCircleOutlined, RedoOutlined, UndoOutlined } from "@ant-design/icons";
import { Button, Tooltip } from "antd";
import type { AudioEditorController } from "../types";
import { formatFrames } from "../timeline";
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
  const { gesture, pixelsPerSecond, viewportWidth, latestEnd, scale, candidate, width, tracks, rowHeight, timelineHeight, scrollLeft, ticks, zoom, onScroll } = viewport;
  const clipProps = { editor, gesture, scale, locked, clipMenuId, setClipMenuId };

  return <section className="edit-timeline-section" aria-labelledby="edit-timeline-title">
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
      onScroll={onScroll}>
      <div className="edit-timeline" style={{ width, height: timelineHeight }}>
        <div className="edit-timeline-ruler" aria-hidden="true">{ticks.map((tick) => <span key={tick} style={{ left: tick * scale }}>{formatFrames(Math.round(tick))}</span>)}</div>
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
          {!tracks.length && <span style={{ left: scrollLeft + Math.max(20, viewportWidth / 2 - 110) }}>将素材拖到这里，创建第一条轨道</span>}
        </div>
        {gesture.overTimeline && editor.gesture?.snapFrame != null && <div className="edit-snap-line" aria-hidden="true" style={{ left: editor.gesture.snapFrame * scale }} />}
      </div>
    </div>
    <div className={`edit-gesture-status${editor.gesture && (!editor.gesture.valid || !gesture.overTimeline) ? " is-invalid" : ""}`} role="status" aria-live="polite">
      {editor.gesture ? !gesture.overTimeline ? "移入时间线后松开以放置；Esc 取消" : editor.gesture.error ?? `${formatFrames(editor.gesture.candidate.offsetFrame)} · 松开放置${editor.gesture.snapFrame != null ? "（已吸附）" : ""}` : `${editor.clips.length} 个片段 · ${editor.tracks.length} 条轨道 · 时长 ${formatFrames(latestEnd)}`}
    </div>
  </section>;
}

export default AudioTimeline;
