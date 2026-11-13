import { useEffect, useState } from "react";
import { Alert, Spin } from "antd";
import { SlidersOutlined } from "@ant-design/icons";
import type { AudioRecord } from "../../history/types";
import type { AudioEditorController } from "../types";
import { useTimelineViewport } from "../hooks/useTimelineViewport";
import AudioLibrary, { FloatingSourcePreview } from "./AudioLibrary";
import ClipInspector from "./ClipInspector";
import AudioTimeline from "./AudioTimeline";

type Props = {
  editor: AudioEditorController;
  speechRecords: AudioRecord[];
  editRecords: AudioRecord[];
  onPlay: () => void;
};

function AudioEditor({ editor, speechRecords, editRecords, onPlay }: Props) {
  const [playbackError, setPlaybackError] = useState<{ url: string; message: string } | null>(null);
  const viewport = useTimelineViewport(editor);
  const locked = editor.saving || viewport.gesture.dragging;
  const selected = editor.clips.find((clip) => clip.id === editor.selectedId);
  const selectedSource = editor.sources.find((source) => source.id === selected?.sourceId);
  const previewUrl = editor.previewUrl;

  useEffect(() => {
    if (!previewUrl || !editor.audioRef.current) return;
    void editor.audioRef.current.play().catch(() => {
      setPlaybackError({ url: previewUrl, message: "请点击播放器的播放按钮开始试听。" });
    });
  }, [previewUrl, editor.audioRef]);

  return <section className="edit-workspace" aria-label="音频编辑工作区">
    {!editor.desktop && <Alert type="info" showIcon title="请使用桌面应用编辑音频" />}
    <div className="edit-studio-top">
      <AudioLibrary editor={editor} speechRecords={speechRecords} editRecords={editRecords} gesture={viewport.gesture} locked={locked} />
      <section className="edit-inspector" aria-labelledby="edit-inspector-title">
        <div className="edit-library-heading"><h3 id="edit-inspector-title">片段属性</h3><span>{selected ? "精细调整每一段声音" : "等待选择片段"}</span></div>
        {selected && selectedSource ? <ClipInspector editor={editor} clip={selected} source={selectedSource} locked={locked} /> : <div className="edit-inspector-placeholder">
          <span className="edit-empty-icon" aria-hidden="true"><SlidersOutlined /></span>
          <p>选择片段，雕琢细节</p>
          <span>点击时间线中的片段<br />调整起止时间、位置与音量</span>
        </div>}
      </section>
    </div>
    {editor.importErrors.length > 0 && <Alert type="error" showIcon title="部分素材导入失败" description={<ul className="edit-errors">{editor.importErrors.map((error, index) => <li key={index}>{error}</li>)}</ul>} />}
    {editor.notice && <Alert type={editor.notice.type} showIcon title={editor.notice.message} />}
    <AudioTimeline editor={editor} viewport={viewport} locked={locked} />
    {editor.rendering && <div className="edit-rendering-status" role="status"><Spin size="small" /> 正在渲染试听…</div>}
    {previewUrl && <div className="edit-preview">
      <audio key={previewUrl} ref={editor.audioRef} controls autoPlay src={previewUrl} aria-label="编辑试听"
        onPlay={() => { setPlaybackError(null); onPlay(); }} onError={() => setPlaybackError({ url: previewUrl, message: "无法播放试听音频，请重新试听。" })} />
      {playbackError?.url === previewUrl && <p role="alert" className="edit-field-error">{playbackError.message}</p>}
    </div>}
    <FloatingSourcePreview editor={editor} gesture={viewport.gesture} />
  </section>;
}

export default AudioEditor;
