import type { AudioEditorController, AudioSource, ClipField, TimelineClip } from "../types";
import { formatFrames } from "../timeline";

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
    { field: "fadeIn", label: "淡入时长", invalid: error?.fade ?? false },
    { field: "fadeOut", label: "淡出时长", invalid: error?.fade ?? false },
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
    {(error?.range || error?.offset || error?.gain || error?.collision || error?.fade) && <div id={`${prefix}-error`} className="edit-field-error" role="alert">
      {error.range && <p>素材起止须为有效的 mm:ss.SSS 时间，起点早于终点且不超过 {formatFrames(source.frames)}。</p>}
      {error.offset && <p>时间线起点须为非负的 mm:ss.SSS 时间。</p>}
      {error.gain && <p>音量须在 0 到 2 之间。</p>}
      {error.fade && <p>淡入淡出须为有效的 mm:ss.SSS 时长，不能超过片段时长。</p>}
      {error.collision && <p>同轨片段不能重叠，请调整位置或拖至其他轨道。</p>}
    </div>}
  </>;
}
export default ClipInspector;
