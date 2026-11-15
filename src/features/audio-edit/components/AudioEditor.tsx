import { useEffect, useState } from "react";
import { Alert, Button, Input, Select, Space, Spin, Tooltip } from "antd";
import { SaveOutlined } from "@ant-design/icons";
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
      setPlaybackError({ url: previewUrl, message: "播放未开始，请重试时间线播放按钮或素材试听。" });
    });
  }, [previewUrl, editor.audioRef]);

  useEffect(() => {
    if (!editor.playing) return;
    let frame: number;
    const update = () => { editor.syncPlayback(); frame = requestAnimationFrame(update); };
    frame = requestAnimationFrame(update);
    return () => cancelAnimationFrame(frame);
  }, [editor.playing, editor.syncPlayback]);

  return <section className="edit-workspace" aria-label="音频编辑工作区">
    {!editor.desktop && <Alert type="info" showIcon title="请使用桌面应用编辑音频" />}
    <section className="edit-project-toolbar" aria-label="工程管理">
      <div className="edit-project-actions"><Space wrap>
        <Input aria-label="工程名称" value={editor.projectName} maxLength={80}
          disabled={!editor.desktop || locked || editor.importing} style={{ width: 180 }}
          onChange={(event) => editor.setProjectName(event.target.value)} />
        <Button disabled={!editor.desktop || locked || editor.importing} onClick={() => { void editor.newProject(); }}>新建工程</Button>
        <Select aria-label="打开工程（含自动恢复）" placeholder="打开工程（含自动恢复）" value={null}
          style={{ width: 240 }} disabled={!editor.desktop || locked || editor.importing}
          onOpenChange={(open) => { if (open) void editor.refreshProjects(); }}
          options={editor.projects.map((p) => ({ value: p.id, label: `${p.name} · ${new Date(p.savedAt).toLocaleString()}` }))}
          onChange={(id: string) => { void editor.openProject(id); }} />
        <Button type="primary" disabled={!editor.desktop || locked || editor.importing || editor.invalid || !!editor.missingSources.length}
          loading={editor.projectBusy} onClick={() => { void editor.saveProject(); }}>保存工程</Button>
        <Button icon={<SaveOutlined />} loading={editor.saving}
          disabled={!editor.desktop || locked || editor.importing || editor.invalid || !editor.clips.length}
          onClick={() => { void editor.save(); }}>导出音频</Button>
      </Space></div>
      <p role="status" aria-live="polite">{editor.projectStatus}</p>
      <Tooltip title="素材随工程托管。新建或切换前会自动保存；自动保存间隔 1.5 秒，未完成写入的改动可能丢失。"><span className="edit-project-help" tabIndex={0}>自动保存说明</span></Tooltip>
      {editor.missingSources.length > 0 && <Alert type="error" showIcon title="工程素材丢失或内容校验失败"
        description={<ul>{editor.missingSources.map((source) => <li key={source.assetId}>{source.name} <Button size="small"
          disabled={locked || editor.importing} onClick={() => { void editor.relinkSource(source.assetId); }}>重新定位原文件</Button></li>)}</ul>} />}
    </section>
    <div className="edit-studio-top">
      <AudioLibrary editor={editor} speechRecords={speechRecords} editRecords={editRecords} gesture={viewport.gesture} locked={locked} />
      <section className="edit-inspector" aria-labelledby="edit-inspector-title">
        <div className="edit-library-heading"><h3 id="edit-inspector-title">片段属性</h3></div>
        {selected && selectedSource ? <ClipInspector editor={editor} clip={selected} source={selectedSource} locked={locked} /> : <div className="edit-inspector-placeholder">
          <p>选择时间线片段以调整属性</p>
        </div>}
      </section>
    </div>
    {editor.importErrors.length > 0 && <Alert type="error" showIcon title="部分素材导入失败" description={<ul className="edit-errors">{editor.importErrors.map((error, index) => <li key={index}>{error}</li>)}</ul>} />}
    {editor.notice && <Alert type={editor.notice.type} showIcon title={editor.notice.message} />}
    <AudioTimeline editor={editor} viewport={viewport} locked={locked} />
    {editor.rendering && <div className="edit-rendering-status" role="status"><Spin size="small" /> 正在渲染试听…</div>}
    {previewUrl && <div className="edit-playback-media">
      <audio key={previewUrl} ref={editor.audioRef} src={previewUrl} aria-label="编辑试听"
        onLoadedMetadata={editor.initializePlayback} onTimeUpdate={editor.syncPlayback} onSeeked={editor.syncPlayback}
        onPause={editor.syncPlayback} onEnded={editor.syncPlayback}
        onPlay={() => { editor.syncPlayback(); setPlaybackError(null); onPlay(); }}
        onError={() => { editor.stopPreview(); setPlaybackError({ url: previewUrl, message: "无法播放试听音频，请重新试听。" }); }} />
    </div>}
    {playbackError && (!previewUrl || playbackError.url === previewUrl) && <p role="alert" className="edit-field-error">{playbackError.message}</p>}
    <FloatingSourcePreview editor={editor} gesture={viewport.gesture} />
  </section>;
}

export default AudioEditor;
