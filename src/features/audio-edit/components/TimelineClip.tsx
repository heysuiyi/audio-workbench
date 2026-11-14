import { CopyOutlined, DeleteOutlined, PlayCircleOutlined } from "@ant-design/icons";
import { Dropdown } from "antd";
import type { AudioEditorController, TimelineClip } from "../types";
import { formatFrames } from "../timeline";
import type { TimelineGestureController } from "../hooks/useTimelineGesture";
import ClipWaveform from "./ClipWaveform";

type Props = {
  editor: AudioEditorController;
  clip: TimelineClip;
  ghost?: boolean;
  gesture: TimelineGestureController;
  scale: number;
  locked: boolean;
  clipMenuId: string | null;
  setClipMenuId: (id: string | null) => void;
};

function TimelineClipView({ editor, clip, ghost = false, gesture, scale, locked, clipMenuId, setClipMenuId }: Props) {
  const source = editor.sources.find((item) => item.id === clip.sourceId);
  if (!source) return <div className="edit-timeline-clip is-invalid" role="alert"
    style={{ left: clip.offsetFrame * scale, width: Math.max(30, (clip.endFrame - clip.startFrame) * scale) }}>
    素材缺失：{editor.missingSources.find((item) => item.sourceId === clip.sourceId)?.name ?? clip.sourceId}
  </div>;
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

export default TimelineClipView;
