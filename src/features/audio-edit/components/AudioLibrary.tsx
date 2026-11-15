import { createPortal } from "react-dom";
import { AudioOutlined, PlusOutlined, CaretRightOutlined, StopOutlined } from "@ant-design/icons";
import { Button, Select, Tooltip } from "antd";
import type { AudioRecord, AudioRecordKind } from "../../history/types";
import type { AudioEditorController, AudioSource } from "../types";
import { formatFrames } from "../timeline";
import type { TimelineGestureController } from "../hooks/useTimelineGesture";

function SourceContents({ source }: { source: AudioSource }) {
  return <>
    <span className="edit-source-icon" aria-hidden="true"><AudioOutlined /></span>
    <span className="edit-source-copy"><strong title={source.name}>{source.name}</strong><small>{formatFrames(source.frames)} · 48 kHz</small></span>
  </>;
}

type Props = {
  editor: AudioEditorController;
  speechRecords: AudioRecord[];
  editRecords: AudioRecord[];
  gesture: TimelineGestureController;
  locked: boolean;
};

function AudioLibrary({ editor, speechRecords, editRecords, gesture, locked }: Props) {
  const historyOptions = [
    { label: "配音历史", options: speechRecords.map((record) => ({ value: `speech:${record.id}`, label: record.title })) },
    { label: "编辑历史", options: editRecords.map((record) => ({ value: `edit:${record.id}`, label: record.title })) },
  ];

  return <section className="edit-library" aria-labelledby="edit-library-title">
    <div className="edit-library-heading"><h3 id="edit-library-title">音频素材 ({editor.sources.length})</h3></div>
    <div className="edit-imports">
      <Button icon={<PlusOutlined />} disabled={!editor.desktop || locked || editor.importing} loading={editor.importing} onClick={() => { void editor.importFiles(); }}>导入音频</Button>
      <Select aria-label="从历史导入音频" placeholder="从历史导入" variant="filled" value={null}
        onChange={(value: string) => {
          const separator = value.indexOf(":");
          void editor.importHistory(value.slice(0, separator) as AudioRecordKind, value.slice(separator + 1));
        }}
        options={historyOptions} disabled={!editor.desktop || locked || editor.importing} showSearch optionFilterProp="label" />
    </div>
    {editor.sources.length === 0 ? <div className="edit-library-placeholder">
      <span className="edit-empty-icon" aria-hidden="true"><AudioOutlined /></span>
      <p>让声音在这里汇集</p>
      <span>导入 WAV、MP3 或 M4A，再拖入下方时间线</span>
    </div> : <ul className="edit-source-list">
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
      </button>
      <Tooltip title={editor.previewSourceId === source.id ? "停止素材试听" : "试听素材"}>
        <Button type="text" size="small" className="edit-source-preview" aria-label={`${editor.previewSourceId === source.id ? "停止试听" : "试听素材"}：${source.name}`}
          icon={editor.previewSourceId === source.id ? <StopOutlined /> : <CaretRightOutlined />}
          disabled={!editor.desktop || locked || editor.rendering}
          onClick={() => { if (editor.previewSourceId === source.id) editor.stopPreview(); else void editor.playSource(source.id); }} />
      </Tooltip></li>)}
    </ul>}
  </section>;
}

export function FloatingSourcePreview({ editor, gesture }: { editor: AudioEditorController; gesture: TimelineGestureController }) {
  const floatingSource = gesture.floating && editor.sources.find((source) => source.id === gesture.floating?.sourceId);
  return gesture.floating && floatingSource ? createPortal(
    <div className="edit-source-item edit-source-floating" aria-hidden="true"
      style={{ left: gesture.floating.x, top: gesture.floating.y, width: gesture.floating.width }}>
      <SourceContents source={floatingSource} />
      <span className="edit-source-copy-badge">+</span>
    </div>, document.body,
  ) : null;
}

export default AudioLibrary;
