import { useCallback, useRef, useState } from "react";
import { SoundOutlined } from "@ant-design/icons";
import { Typography } from "antd";
import { convertFileSrc } from "@tauri-apps/api/core";
import App from "./App";
import type { SpeechGenerationMode } from "./api/speech";
import HistoryDetail from "./components/HistoryDetail";
import HistoryRecordDialogs from "./components/HistoryRecordDialogs";
import SpeechWorkspace from "./components/SpeechWorkspace";
import WorkbenchSidebar from "./components/WorkbenchSidebar";
import { useSpeechDrafts } from "./hooks/useSpeechDrafts";
import { useSpeechGeneration } from "./hooks/useSpeechGeneration";
import { useSpeechHistory } from "./hooks/useSpeechHistory";
import type { HistoryDialogRequest, SpeechRecord } from "./types";
import "./AudioWorkbench.css";

function AudioWorkbench() {
  const [mode, setMode] = useState<SpeechGenerationMode>("batch");
  const [dialogRequest, setDialogRequest] = useState<HistoryDialogRequest | null>(null);
  const mainContentRef = useRef<HTMLElement>(null);
  const speech = useSpeechGeneration();
  const drafts = useSpeechDrafts();
  const pauseRecord = useCallback((record: SpeechRecord) => {
    const source = convertFileSrc(record.path);
    mainContentRef.current?.querySelectorAll("audio").forEach((element) => {
      if (element.src === source) element.pause();
    });
  }, []);
  const history = useSpeechHistory({
    onRecordsChanged: drafts.syncRecords,
    onDeleted: drafts.removeRecord,
    beforeDelete: pauseRecord,
  });
  const selectedRecord = history.selectedRecord;
  const dialogRecord = dialogRequest
    ? history.records.find((record) => record.id === dialogRequest.recordId)
    : undefined;

  function selectView(id: string | null, nextMode = mode) {
    if (!speech.canNavigate()) return;
    setDialogRequest(null);
    speech.stopPreview();
    history.selectRecord(id);
    if (id === null) setMode(nextMode);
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
    history.addRecord(record);
  }

  return (
    <App className="workbench">
      <nav className="feature-rail" aria-label="功能导航">
        <button
          type="button"
          className="feature-rail-item is-selected"
          aria-label="文生音"
          aria-current="page"
          title="文生音"
          disabled={speech.generating}
          onClick={() => selectView(null)}
        >
          <SoundOutlined aria-hidden="true" />
        </button>
      </nav>
      <WorkbenchSidebar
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
            <Typography.Title level={2}>{selectedRecord ? "历史记录" : mode === "stream" ? "流式配音" : "开始配音"}</Typography.Title>
            {!selectedRecord && <Typography.Text type="secondary" className="workspace-context">mimo-v2.5-tts</Typography.Text>}
          </div>
        </header>
        {selectedRecord ? (
          <HistoryDetail
            key={selectedRecord.id}
            record={selectedRecord}
            action={history.actions[selectedRecord.id]}
            notice={history.notices[selectedRecord.id]}
            statusChecked={history.checkedRecordId === selectedRecord.id}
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
