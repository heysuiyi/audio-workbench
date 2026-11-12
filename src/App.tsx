import { useEffect, useRef, useState } from "react";
import { AudioOutlined, FileTextOutlined, ArrowRightOutlined, PlusOutlined, HistoryOutlined, DownOutlined, ReloadOutlined, EditOutlined, DownloadOutlined, DeleteOutlined } from "@ant-design/icons";
import { Alert, Button, Dropdown, Input, Select, Spin, Typography, type MenuProps } from "antd";
import { convertFileSrc, isTauri } from "@tauri-apps/api/core";
import AudioPreview, { type PreviewAudio } from "./components/AudioPreview";
import RealtimeAudioPlayer from "./components/RealtimeAudioPlayer";
import HistoryDetail, { type HistoryAction, type HistoryDialogRequest, type HistoryNotice } from "./components/HistoryDetail";
import {
  deleteSpeechRecord, exportSpeechRecord, getSpeechRecord, listSpeechHistory,
  renameSpeechRecord, type SpeechGenerationMode,
} from "./api/speech";
import { useSpeechGeneration } from "./hooks/useSpeechGeneration";
import type { SpeechRecord } from "./types";
import "./App.css";

const example = "让文字拥有声音。\n\n在这里写下一段想要表达的内容，一句问候、一个故事，或是一闪而过的灵感。";
const defaultStyle = "用自然、亲切的语气朗读，语速适中。";
const voices = ["冰糖", "茉莉", "苏打", "白桦", "Mia", "Chloe", "Milo", "Dean", "mimo_default"];
type HistoryState = "loading" | "ready" | "error" | "browser";

type SpeechDraft = {
  text: string;
  voice: string;
  style: string;
  audio: PreviewAudio | null;
};

const initialDraft: SpeechDraft = { text: "", voice: "苏打", style: defaultStyle, audio: null };

function errorMessage(error: unknown): string {
  return typeof error === "string" ? error : error instanceof Error ? error.message : "操作失败，请重试。";
}

function syncSavedPreviews(
  drafts: Record<SpeechGenerationMode, SpeechDraft>,
  records: SpeechRecord[],
): Record<SpeechGenerationMode, SpeechDraft> {
  let next = drafts;
  for (const mode of ["batch", "stream"] as const) {
    const audio = drafts[mode].audio;
    if (audio?.kind !== "saved") continue;
    const record = records.find((item) => item.path === audio.path);
    if (!record || record.fileExists === audio.fileExists) continue;
    next = {
      ...next,
      [mode]: {
        ...drafts[mode],
        audio: { ...audio, fileExists: record.fileExists, url: record.fileExists ? convertFileSrc(record.path) : "" },
      },
    };
  }
  return next;
}

function App() {
  const [mode, setMode] = useState<SpeechGenerationMode>("batch");
  const [drafts, setDrafts] = useState<Record<SpeechGenerationMode, SpeechDraft>>({
    batch: initialDraft,
    stream: initialDraft,
  });
  const { text, voice, style, audio } = drafts[mode];
  const batchAudio = drafts.batch.audio;
  const streamAudio = drafts.stream.audio;
  const {
    configuration, generating, generationMode, phase, generationError, generate, canNavigate,
    canCancel, cancelling, cancelGeneration, playback, receivedSeconds, stopPreview,
    volume, muted, setVolume, setMuted,
  } = useSpeechGeneration();
  const [history, setHistory] = useState<SpeechRecord[]>([]);
  const [historyState, setHistoryState] = useState<HistoryState>("loading");
  const [historyError, setHistoryError] = useState("");
  const [historyLoadAttempt, setHistoryLoadAttempt] = useState(0);
  const [historyExpanded, setHistoryExpanded] = useState(true);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const selectedIdRef = useRef<string | null>(null);
  const [checkedRecordId, setCheckedRecordId] = useState<string | null>(null);
  const checkedRecordIdRef = useRef<string | null>(null);
  const [recordActions, setRecordActions] = useState<Record<string, HistoryAction | undefined>>({});
  const recordActionLocks = useRef(new Map<string, HistoryAction>());
  const [recordNotices, setRecordNotices] = useState<Record<string, HistoryNotice | undefined>>({});
  const [historyDialog, setHistoryDialog] = useState<HistoryDialogRequest | null>(null);
  const historyRevision = useRef(0);
  const historyReloadPending = useRef(true);
  const deletedRecordIds = useRef(new Set<string>());
  const mainContentRef = useRef<HTMLElement>(null);
  const selectedRecord = history.find((record) => record.id === selectedId);

  useEffect(() => {
    if (!isTauri()) {
      historyReloadPending.current = false;
      setHistoryState("browser");
      return;
    }

    let active = true;
    historyReloadPending.current = true;
    setHistoryState("loading");
    setHistoryError("");
    void (async () => {
      while (active) {
        const revision = historyRevision.current;
        try {
          const records = await listSpeechHistory();
          if (!active) return;
          // A mutation or fresher record read invalidates this entire list snapshot.
          if (revision !== historyRevision.current) continue;
          const currentRecords = records.filter((record) => !deletedRecordIds.current.has(record.id));
          historyRevision.current += 1;
          setHistory(currentRecords);
          setDrafts((current) => syncSavedPreviews(current, currentRecords));
          const currentId = selectedIdRef.current;
          if (currentId !== null && !currentRecords.some((record) => record.id === currentId)) {
            selectedIdRef.current = null;
            checkedRecordIdRef.current = null;
            setSelectedId(null);
            setCheckedRecordId(null);
          }
          setHistoryState("ready");
          break;
        } catch (error: unknown) {
          if (!active) return;
          if (revision !== historyRevision.current) continue;
          setHistoryError(errorMessage(error));
          setHistoryState("error");
          break;
        }
      }
      if (active) historyReloadPending.current = false;
    })();
    return () => {
      active = false;
    };
  }, [historyLoadAttempt]);

  useEffect(() => {
    if (selectedId !== null) void refreshRecord(selectedId);
  }, [selectedId]);

  useEffect(() => {
    return () => {
      if (batchAudio?.kind === "local") URL.revokeObjectURL(batchAudio.url);
    };
  }, [batchAudio]);

  useEffect(() => {
    return () => {
      if (streamAudio?.kind === "local") URL.revokeObjectURL(streamAudio.url);
    };
  }, [streamAudio]);

  function updateDraft(changes: Partial<SpeechDraft>) {
    setDrafts((current) => ({ ...current, [mode]: { ...current[mode], ...changes } }));
  }

  function reloadHistory() {
    if (historyReloadPending.current || !isTauri()) return;
    historyReloadPending.current = true;
    setHistoryLoadAttempt((attempt) => attempt + 1);
  }

  function applyRecord(record: SpeechRecord) {
    if (deletedRecordIds.current.has(record.id)) return;
    historyRevision.current += 1;
    setHistory((records) => {
      const index = records.findIndex((item) => item.id === record.id);
      if (index < 0) return records;
      return records.map((item) => item.id === record.id ? record : item);
    });
    setDrafts((current) => syncSavedPreviews(current, [record]));
  }

  function setRecordNotice(id: string, notice?: HistoryNotice) {
    setRecordNotices((current) => ({ ...current, [id]: notice }));
  }

  function beginRecordAction(id: string, action: HistoryAction): boolean {
    if (recordActionLocks.current.has(id) || deletedRecordIds.current.has(id)) return false;
    recordActionLocks.current.set(id, action);
    setRecordActions((current) => ({ ...current, [id]: action }));
    setRecordNotice(id);
    return true;
  }

  function finishRecordAction(id: string, action: HistoryAction) {
    recordActionLocks.current.delete(id);
    setRecordActions((current) => ({ ...current, [id]: undefined }));
    // A selection made while another action was pending still needs its own fresh read.
    if (action !== "refresh" && selectedIdRef.current === id && checkedRecordIdRef.current !== id) {
      void refreshRecord(id);
    }
  }

  async function readCurrentRecord(id: string) {
    while (!deletedRecordIds.current.has(id)) {
      const revision = historyRevision.current;
      const record = await getSpeechRecord(id);
      if (deletedRecordIds.current.has(id)) return;
      if (revision !== historyRevision.current) continue;
      applyRecord(record);
      if (selectedIdRef.current === id) {
        checkedRecordIdRef.current = id;
        setCheckedRecordId(id);
      }
      return;
    }
  }

  async function refreshRecord(id: string): Promise<boolean> {
    if (!beginRecordAction(id, "refresh")) return false;
    try {
      await readCurrentRecord(id);
      return true;
    } catch (error: unknown) {
      setRecordNotice(id, { type: "error", message: `无法刷新记录：${errorMessage(error)}` });
      return false;
    } finally {
      finishRecordAction(id, "refresh");
    }
  }

  async function refreshAfterFailure(id: string, error: unknown) {
    let message = errorMessage(error);
    try {
      await readCurrentRecord(id);
    } catch (refreshError: unknown) {
      message += `\n刷新文件状态失败：${errorMessage(refreshError)}`;
    }
    setRecordNotice(id, { type: "error", message });
  }

  async function renameRecord(id: string, title: string): Promise<boolean> {
    if (!beginRecordAction(id, "rename")) return false;
    try {
      applyRecord(await renameSpeechRecord(id, title));
      setRecordNotice(id, { type: "success", message: "已重命名。" });
      return true;
    } catch (error: unknown) {
      setRecordNotice(id, { type: "error", message: `重命名失败：${errorMessage(error)}` });
      return false;
    } finally {
      finishRecordAction(id, "rename");
    }
  }

  async function exportRecord(id: string) {
    if (!beginRecordAction(id, "export")) return;
    try {
      const path = await exportSpeechRecord(id);
      if (path !== null) setRecordNotice(id, { type: "success", message: `音频已导出至：\n${path}` });
    } catch (error: unknown) {
      await refreshAfterFailure(id, `导出失败：${errorMessage(error)}`);
    } finally {
      finishRecordAction(id, "export");
    }
  }

  async function deleteRecord(record: SpeechRecord): Promise<boolean> {
    const { id, path } = record;
    if (!beginRecordAction(id, "delete")) return false;
    const source = convertFileSrc(path);
    mainContentRef.current?.querySelectorAll("audio").forEach((element) => {
      if (element.src === source) element.pause();
    });
    try {
      await deleteSpeechRecord(id);
      deletedRecordIds.current.add(id);
      historyRevision.current += 1;
      setHistory((records) => records.filter((item) => item.id !== id));
      setDrafts((current) => {
        const next = { ...current };
        for (const draftMode of ["batch", "stream"] as const) {
          const preview = current[draftMode].audio;
          if (preview?.kind === "saved" && preview.path === path) {
            next[draftMode] = { ...current[draftMode], audio: null };
          }
        }
        return next;
      });
      if (selectedIdRef.current === id) {
        selectedIdRef.current = null;
        checkedRecordIdRef.current = null;
        setSelectedId(null);
        setCheckedRecordId(null);
      }
      return true;
    } catch (error: unknown) {
      await refreshAfterFailure(id, `删除失败：${errorMessage(error)}`);
      return false;
    } finally {
      finishRecordAction(id, "delete");
    }
  }

  async function generateSpeech() {
    if (generating || configuration !== "configured" || !text.trim()) return;
    mainContentRef.current?.querySelectorAll("audio").forEach((element) => element.pause());
    const requestedMode = mode;
    const result = await generate({ text, voice, style }, requestedMode);
    if (!result) return;

    setDrafts((current) => ({
      ...current,
      [requestedMode]: {
        ...current[requestedMode],
        audio: {
          kind: "saved",
          url: convertFileSrc(result.path),
          fileName: result.fileName,
          path: result.path,
          fileExists: result.fileExists,
        },
      },
    }));
    historyRevision.current += 1;
    setHistory((records) => [result, ...records.filter((record) => record.id !== result.id)]
      .sort((left, right) => right.createdAt - left.createdAt));
    setHistoryState("ready");
    setHistoryError("");
  }

  function importAudio(file: File) {
    stopPreview();
    updateDraft({ audio: { kind: "local", fileName: file.name, url: URL.createObjectURL(file) } });
  }

  function selectView(id: string | null, nextMode = mode) {
    if (!canNavigate()) return;
    setHistoryDialog(null);
    stopPreview();
    selectedIdRef.current = id;
    if (id !== selectedId) {
      checkedRecordIdRef.current = null;
      setCheckedRecordId(null);
    } else if (id !== null) {
      void refreshRecord(id);
    }
    setSelectedId(id);
    if (id === null) setMode(nextMode);
    mainContentRef.current?.scrollTo({ top: 0 });
  }

  function historyMenu(record: SpeechRecord): MenuProps {
    const busy = generating || recordActions[record.id] !== undefined;
    return {
      items: [
        { key: "rename", label: "重命名", icon: <EditOutlined />, disabled: busy },
        {
          key: "export", label: "导出音频", icon: <DownloadOutlined />,
          disabled: busy || checkedRecordId !== record.id || !record.fileExists,
        },
        { key: "delete", label: "删除", icon: <DeleteOutlined />, danger: true, disabled: busy },
        { type: "divider" },
        { key: "refresh", label: "刷新状态", icon: <ReloadOutlined />, disabled: busy },
      ],
      onClick: ({ key }) => {
        if (busy) return;
        if (key === "rename" || key === "delete") {
          setHistoryDialog({ recordId: record.id, action: key });
        } else if (key === "export") {
          void exportRecord(record.id);
        } else if (key === "refresh") {
          void refreshRecord(record.id);
        }
      },
    };
  }

  return (
    <div className="workbench">
      <aside className="sidebar" aria-label="工作台侧栏">
        <div className="brand">
          <span className="brand-icon"><AudioOutlined /></span>
          <div className="brand-copy">
            <Typography.Title level={4}>Audio Workbench</Typography.Title>
          </div>
        </div>
        <nav className="sidebar-navigation" aria-label="配音导航">
          <Button
            type="text"
            block
            icon={<PlusOutlined />}
            className={`sidebar-home${selectedId === null && mode === "batch" ? " is-selected" : ""}`}
            aria-current={selectedId === null && mode === "batch" ? "page" : undefined}
            disabled={generating}
            onClick={() => selectView(null, "batch")}
          >
            开始配音
          </Button>
          <Button
            type="text"
            block
            icon={<AudioOutlined />}
            className={`sidebar-home${selectedId === null && mode === "stream" ? " is-selected" : ""}`}
            aria-current={selectedId === null && mode === "stream" ? "page" : undefined}
            disabled={generating}
            onClick={() => selectView(null, "stream")}
          >
            流式配音
          </Button>
          <div className="history-group">
            <div className="history-group-heading">
              <Button
                type="text"
                block
                icon={<HistoryOutlined />}
                className="history-toggle"
                aria-expanded={historyExpanded}
                aria-controls="speech-history-list"
                disabled={generating}
                onClick={() => setHistoryExpanded((expanded) => !expanded)}
              >
                <span className="sidebar-label">历史记录</span>
                <DownOutlined className={`history-chevron${historyExpanded ? " is-expanded" : ""}`} />
              </Button>
              <Button
                type="text"
                size="small"
                icon={<ReloadOutlined />}
                className="history-refresh"
                aria-label="刷新历史记录"
                title="刷新历史记录"
                loading={historyState === "loading"}
                disabled={generating || historyState === "browser" || historyState === "loading"}
                onClick={reloadHistory}
              />
            </div>
            <div id="speech-history-list" className="history-list" hidden={!historyExpanded}>
              {historyState === "loading" && (
                <div className="sidebar-status" role="status">
                  <Spin size="small" />
                  <span>读取中…</span>
                </div>
              )}
              {historyState === "browser" && (
                <p className="sidebar-message">桌面应用中可查看历史</p>
              )}
              {historyState === "error" && (
                <div className="sidebar-message sidebar-error" role="alert">
                  <strong>无法读取历史记录</strong>
                  <p>{historyError}</p>
                  <Button size="small" disabled={generating} onClick={reloadHistory}>重试</Button>
                </div>
              )}
              {historyState === "ready" && history.length === 0 && (
                <p className="sidebar-message">暂无记录</p>
              )}
              {history.length > 0 && (
                <ul className="history-items">
                  {history.map((record) => (
                    <li key={record.id}>
                      <Dropdown
                        trigger={["contextMenu"]}
                        menu={historyMenu(record)}
                        disabled={generating}
                        onOpenChange={(open) => {
                          if (open) selectView(record.id);
                        }}
                      >
                        <button
                          type="button"
                          className={`history-item${selectedId === record.id ? " is-selected" : ""}`}
                          title={record.title}
                          aria-current={selectedId === record.id ? "page" : undefined}
                          aria-haspopup="menu"
                          disabled={generating}
                          onClick={() => selectView(record.id)}
                          onContextMenu={(event) => event.preventDefault()}
                        >
                          <FileTextOutlined aria-hidden="true" />
                          <span>{record.title}</span>
                        </button>
                      </Dropdown>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </div>
        </nav>
      </aside>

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
            action={recordActions[selectedRecord.id]}
            notice={recordNotices[selectedRecord.id]}
            statusChecked={checkedRecordId === selectedRecord.id}
            dialogRequest={historyDialog ?? undefined}
            onRename={renameRecord}
            onDelete={deleteRecord}
          />
        ) : (
          <div className="workspace">
            <section className="editor-panel" aria-labelledby="speech-text-label">
              <div className="editor-toolbar">
                <label id="speech-text-label" htmlFor="speech-text">文本</label>
                <div>
                  <Button type="link" size="small" disabled={generating} onClick={() => updateDraft({ text: example })}>填入示例</Button>
                  <Button type="text" size="small" disabled={generating || !text} onClick={() => updateDraft({ text: "" })}>清空</Button>
                </div>
              </div>
              <Input.TextArea
                id="speech-text"
                className="speech-input"
                variant="filled"
                value={text}
                disabled={generating}
                onChange={(event) => updateDraft({ text: event.target.value })}
                placeholder="在这里输入你的文字……"
              />
              <div className="editor-caption">
                <Typography.Text type="secondary" aria-live="polite">{Array.from(text).length} 字符</Typography.Text>
              </div>

              <div className="model-settings">
                <div className="setting-field">
                  <div className="setting-label">
                    <label htmlFor="speech-voice">音色</label>
                  </div>
                  <Select
                    id="speech-voice"
                    variant="filled"
                    value={voice}
                    onChange={(value) => updateDraft({ voice: value })}
                    options={voices.map((value) => ({ value, label: value }))}
                    disabled={generating}
                    className="voice-select"
                  />
                </div>
                <div className="setting-field">
                  <div className="setting-label">
                    <label htmlFor="speech-style">朗读风格（可选）</label>
                  </div>
                  <Input.TextArea
                    id="speech-style"
                    variant="filled"
                    value={style}
                    onChange={(event) => updateDraft({ style: event.target.value })}
                    disabled={generating}
                    placeholder="可选，如：轻声、舒缓"
                    autoSize={{ minRows: 2, maxRows: 4 }}
                  />
                </div>
              </div>
              <div className="generation-status" aria-live="polite">
                {configuration === "checking" && (
                  <Typography.Text type="secondary">检查语音服务…</Typography.Text>
                )}
                {configuration === "missing" && (
                  <Alert type="warning" showIcon title="未配置 MiMo 凭据" description="设置 MIMO_API_KEY 用户环境变量后重启应用。" />
                )}
                {configuration === "browser" && (
                  <Typography.Text type="secondary" className="environment-note">浏览器仅支持本地试听，生成请使用桌面应用。</Typography.Text>
                )}
                {configuration === "error" && (
                  <Alert type="error" showIcon title="无法检查语音服务配置" description="请关闭并重新打开桌面应用后再试。" />
                )}
              </div>
              <Button
                type="primary"
                size="large"
                block
                className="generate-button"
                disabled={configuration !== "configured" || !text.trim() || generating}
                loading={generating}
                icon={<ArrowRightOutlined />}
                onClick={generateSpeech}
              >
                {generating ? phase === "saving" ? "正在保存…" : "正在生成…" : mode === "stream" ? "生成并实时试听" : "生成音频"}
              </Button>
              {mode === "stream" && generating && (
                <div className="generation-cancel">
                  <Button
                    danger
                    disabled={!canCancel || cancelling}
                    loading={cancelling}
                    onClick={() => { void cancelGeneration(); }}
                  >
                    取消生成
                  </Button>
                  <Typography.Text type="secondary">
                    {phase === "saving" ? "正在保存，已不能取消。" : "取消后不会保存本次音频。"}
                  </Typography.Text>
                </div>
              )}
              {generationError && generationMode === mode && (
                <Alert className="generation-error" type="error" showIcon title={phase === "completed" ? "实时试听未能完成" : "生成失败"} description={generationError} />
              )}
            </section>

            <section className="preview-panel" aria-labelledby="preview-title">
              <div className="section-heading">
                <Typography.Title level={3} id="preview-title">试听</Typography.Title>
              </div>
              {mode === "stream" && generationMode === "stream" && playback && (
                <RealtimeAudioPlayer
                  playback={playback}
                  phase={phase}
                  receivedSeconds={receivedSeconds}
                  volume={volume}
                  muted={muted}
                  generating={generating}
                  cancelling={cancelling}
                  onStop={stopPreview}
                  onVolumeChange={setVolume}
                  onMutedChange={setMuted}
                />
              )}
              <AudioPreview
                key={`${mode}:${audio?.url ?? "empty"}`}
                audio={audio}
                generating={generating}
                onImport={importAudio}
                onPlay={stopPreview}
              />
            </section>
          </div>
        )}
      </main>
    </div>
  );
}

export default App;
