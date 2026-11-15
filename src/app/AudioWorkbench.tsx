import { useCallback, useRef, useState } from "react";
import { Typography } from "antd";
import { convertFileSrc } from "@tauri-apps/api/core";
import type { SpeechGenerationMode } from "../features/speech/types";
import { createAudioEditPort } from "../features/audio-edit/api";
import AudioEditor from "../features/audio-edit/components/AudioEditor";
import HistoryDetail from "../features/history/components/HistoryDetail";
import HistoryRecordDialogs from "../features/history/components/HistoryRecordDialogs";
import SpeechWorkspace from "../features/speech/components/SpeechWorkspace";
import SpeechSettings from "../features/speech/components/SpeechSettings";
import { useSpeechDraft } from "../features/speech/hooks/useSpeechDraft";
import { useSpeechGeneration } from "../features/speech/hooks/useSpeechGeneration";
import { useAudioHistory } from "../features/history/hooks/useAudioHistory";
import { useAudioEditor } from "../features/audio-edit/hooks/useAudioEditor";
import type { AudioRecord, AudioRecordKind, HistoryDialogRequest } from "../features/history/types";
import FeatureNavigation from "./FeatureNavigation";
import WorkbenchLayout from "./WorkbenchLayout";
import WorkbenchSidebar from "./WorkbenchSidebar";
import "./workbench.css";

function AudioWorkbench() {
  const [feature, setFeature] = useState<AudioRecordKind>("speech");
  const [mode, setMode] = useState<SpeechGenerationMode>("batch");
  const [dialogRequest, setDialogRequest] = useState<HistoryDialogRequest | null>(null);
  const mainContentRef = useRef<HTMLElement>(null);
  const speech = useSpeechGeneration();
  const speechDraft = useSpeechDraft();
  const pauseRecord = useCallback((record: AudioRecord) => {
    const source = convertFileSrc(record.path);
    mainContentRef.current?.querySelectorAll("audio").forEach((element) => {
      if (element.src === source) element.pause();
    });
  }, []);
  const speechHistory = useAudioHistory("speech", {
    onRecordsChanged: speechDraft.syncRecords,
    onDeleted: speechDraft.removeRecord,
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

  function selectView(id: string | null) {
    if (!speech.canNavigate()) return;
    setDialogRequest(null);
    mainContentRef.current?.querySelectorAll("audio").forEach((element) => element.pause());
    speech.stopPreview();
    editor.stopPreview();
    editor.cancelGesture();
    history.selectRecord(id);
    if (feature === "speech" && id === null) {
      speechDraft.reset();
      speech.reset();
    }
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
    const draft = speechDraft.draft;
    if (speech.generating || speech.configuration !== "configured" || !draft.text.trim()) return;
    mainContentRef.current?.querySelectorAll("audio").forEach((element) => element.pause());
    const requestedMode = mode;
    const record = await speech.generate(draft, requestedMode);
    if (!record) return;
    speechDraft.saveGenerated(record);
    speechHistory.addRecord(record);
  }

  return (
    <WorkbenchLayout
      mainRef={mainContentRef}
      navigation={<FeatureNavigation feature={feature} disabled={speech.generating} onSelect={selectFeature} />}
      sidebar={<WorkbenchSidebar
        feature={feature}
        disabled={speech.generating}
        history={history}
        onNavigate={() => selectView(null)}
        onSelectRecord={(id) => selectView(id)}
        onRequestDialog={setDialogRequest}
      />}
      header={feature === "edit" && !selectedRecord ? null : <div>
        {selectedRecord && <Typography.Title level={2}>历史记录</Typography.Title>}
        {feature === "speech" && !selectedRecord &&
          <SpeechSettings
            voice={speechDraft.draft.voice}
            style={speechDraft.draft.style}
            mode={mode}
            disabled={speech.generating}
            onChange={speechDraft.updateDraft}
            onModeChange={(nextMode) => {
              if (!speech.canNavigate()) return;
              speech.stopPreview();
              setMode(nextMode);
            }}
          />
        }
      </div>}
      dialogs={<HistoryRecordDialogs
        record={dialogRecord}
        request={dialogRequest}
        action={dialogRequest ? history.actions[dialogRequest.recordId] : undefined}
        notice={dialogRequest ? history.notices[dialogRequest.recordId] : undefined}
        onClose={() => setDialogRequest(null)}
        onRename={history.renameRecord}
        onDelete={history.deleteRecord}
      />}
    >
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
          draft={speechDraft.draft}
          generation={speech}
          onChange={speechDraft.updateDraft}
          onGenerate={() => { void generateSpeech(); }}
        />
      )}
    </WorkbenchLayout>
  );
}

export default AudioWorkbench;
