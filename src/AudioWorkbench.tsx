import { useCallback, useRef, useState } from "react";
import { ScissorOutlined, SoundOutlined } from "@ant-design/icons";
import { Typography } from "antd";
import { convertFileSrc } from "@tauri-apps/api/core";
import App from "./App";
import type { SpeechGenerationMode } from "./api/speech";
import { createAudioEditPort } from "./api/audioEdit";
import AudioEditor from "./components/AudioEditor";
import HistoryDetail from "./components/HistoryDetail";
import HistoryRecordDialogs from "./components/HistoryRecordDialogs";
import SpeechWorkspace from "./components/SpeechWorkspace";
import WorkbenchSidebar from "./components/WorkbenchSidebar";
import { useSpeechDrafts } from "./hooks/useSpeechDrafts";
import { useSpeechGeneration } from "./hooks/useSpeechGeneration";
import { useAudioHistory } from "./hooks/useAudioHistory";
import { useAudioEditor } from "./hooks/useAudioEditor";
import type { AudioRecord, AudioRecordKind, HistoryDialogRequest } from "./types";
import "./AudioWorkbench.css";

function AudioWorkbench() {
  const [feature, setFeature] = useState<AudioRecordKind>("speech");
  const [mode, setMode] = useState<SpeechGenerationMode>("batch");
  const [dialogRequest, setDialogRequest] = useState<HistoryDialogRequest | null>(null);
  const mainContentRef = useRef<HTMLElement>(null);
  const speech = useSpeechGeneration();
  const drafts = useSpeechDrafts();
  const pauseRecord = useCallback((record: AudioRecord) => {
    const source = convertFileSrc(record.path);
    mainContentRef.current?.querySelectorAll("audio").forEach((element) => {
      if (element.src === source) element.pause();
    });
  }, []);
  const speechHistory = useAudioHistory("speech", {
    onRecordsChanged: drafts.syncRecords,
    onDeleted: drafts.removeRecord,
    beforeDelete: pauseRecord,
  });
  const editHistory = useAudioHistory("edit", { beforeDelete: pauseRecord });
  const [audioEditPort] = useState(createAudioEditPort);
  const editor = useAudioEditor(audioEditPort, editHistory.addRecord);
  const history = feature === "speech" ? speechHistory : editHistory;
  const selectedRecord = history.selectedRecord;
  const dialogRecord = dialogRequest
    ? history.records.find((record) => record.id === dialogRequest.recordId)
    : undefined;

  function selectView(id: string | null, nextMode = mode) {
    if (!speech.canNavigate()) return;
    setDialogRequest(null);
    mainContentRef.current?.querySelectorAll("audio").forEach((element) => element.pause());
    speech.stopPreview();
    editor.stopPreview();
    editor.cancelGesture();
    history.selectRecord(id);
    if (id === null && feature === "speech") setMode(nextMode);
    mainContentRef.current?.scrollTo({ top: 0 });
  }

  function selectFeature(nextFeature: AudioRecordKind) {
    if (!speech.canNavigate()) return;
    setDialogRequest(null);
    mainContentRef.current?.querySelectorAll("audio").forEach((element) => element.pause());
    speech.stopPreview();
    editor.stopPreview();
    editor.cancelGesture();
    (nextFeature === "speech" ? speechHistory : editHistory).selectRecord(null);
    setFeature(nextFeature);
    mainContentRef.current?.scrollTo({ top: 0 });
  }

  async function generateSpeech() {
    const draft = drafts.drafts[mode];
    if (speech.generating || speech.configuration !== "configured" || !draft.text.trim()) return;
    mainContentRef.current?.querySelectorAll("audio").forEach((element) => element.pause());
    const requestedMode = mode;
    const record = await speech.generate(draft, requestedMode);
    if (!record) return;
    drafts.saveGenerated(requestedMode, record);
    speechHistory.addRecord(record);
  }

  return (
    <App className="workbench">
      <nav className="feature-rail" aria-label="功能导航">
        <button
          type="button"
          className={`feature-rail-item${feature === "speech" ? " is-selected" : ""}`}
          aria-label="文生音"
          aria-current={feature === "speech" ? "page" : undefined}
          title="文生音"
          disabled={speech.generating}
          onClick={() => selectFeature("speech")}
        >
          <SoundOutlined aria-hidden="true" />
        </button>
        <button
          type="button"
          className={`feature-rail-item${feature === "edit" ? " is-selected" : ""}`}
          aria-label="音频编辑"
          aria-current={feature === "edit" ? "page" : undefined}
          title="音频编辑"
          disabled={speech.generating}
          onClick={() => selectFeature("edit")}
        >
          <ScissorOutlined aria-hidden="true" />
        </button>
      </nav>
      <WorkbenchSidebar
        feature={feature}
        mode={mode}
        disabled={speech.generating}
        history={history}
        onNavigate={(nextMode) => selectView(null, nextMode)}
        onSelectRecord={(id) => selectView(id)}
        onRequestDialog={setDialogRequest}
      />
      <main ref={mainContentRef} className="main-content">
        <header className="workbench-header">
          <div>
            <Typography.Title level={2}>{selectedRecord ? "历史记录" : feature === "edit" ? "音频编辑" : mode === "stream" ? "流式配音" : "开始配音"}</Typography.Title>
            {feature === "speech" && !selectedRecord && <Typography.Text type="secondary" className="workspace-context">mimo-v2.5-tts</Typography.Text>}
          </div>
        </header>
        {selectedRecord ? (
          <HistoryDetail
            key={`${feature}:${selectedRecord.id}`}
            record={selectedRecord}
            action={history.actions[selectedRecord.id]}
            notice={history.notices[selectedRecord.id]}
            statusChecked={history.checkedRecordId === selectedRecord.id}
          />
        ) : feature === "edit" ? (
          <AudioEditor
            editor={editor}
            speechRecords={speechHistory.records}
            editRecords={editHistory.records}
            onPlay={() => {
              speech.stopPreview();
              mainContentRef.current?.querySelectorAll("audio").forEach((element) => {
                if (element !== editor.audioRef.current) element.pause();
              });
            }}
          />
        ) : (
          <SpeechWorkspace
            mode={mode}
            draft={drafts.drafts[mode]}
            generation={speech}
            onChange={(changes) => drafts.updateDraft(mode, changes)}
            onGenerate={() => { void generateSpeech(); }}
            onImport={(file) => {
              speech.stopPreview();
              drafts.importAudio(mode, file);
            }}
          />
        )}
      </main>
      <HistoryRecordDialogs
        record={dialogRecord}
        request={dialogRequest}
        action={dialogRequest ? history.actions[dialogRequest.recordId] : undefined}
        notice={dialogRequest ? history.notices[dialogRequest.recordId] : undefined}
        onClose={() => setDialogRequest(null)}
        onRename={history.renameRecord}
        onDelete={history.deleteRecord}
      />
    </App>
  );
}

export default AudioWorkbench;
