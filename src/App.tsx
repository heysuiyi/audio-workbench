import { useEffect, useRef, useState } from "react";
import { AudioOutlined, FileTextOutlined, ArrowRightOutlined, PlusOutlined, HistoryOutlined, DownOutlined } from "@ant-design/icons";
import { Alert, Button, Input, Select, Spin, Tag, Typography } from "antd";
import { convertFileSrc, isTauri } from "@tauri-apps/api/core";
import AudioPreview, { type PreviewAudio } from "./components/AudioPreview";
import RealtimeAudioPlayer from "./components/RealtimeAudioPlayer";
import HistoryDetail from "./components/HistoryDetail";
import { listSpeechHistory, type SpeechGenerationMode } from "./api/speech";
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
  const mainContentRef = useRef<HTMLElement>(null);
  const selectedRecord = history.find((record) => record.id === selectedId);

  useEffect(() => {
    if (!isTauri()) {
      setHistoryState("browser");
      return;
    }

    let active = true;
    setHistoryState("loading");
    setHistoryError("");
    listSpeechHistory()
      .then((records) => {
        if (!active) return;
        setHistory((current) => {
          const recordsById = new Map(current.map((record) => [record.id, record]));
          for (const record of records) recordsById.set(record.id, record);
          return [...recordsById.values()].sort((left, right) => right.createdAt - left.createdAt);
        });
        setHistoryState("ready");
      })
      .catch((error: unknown) => {
        if (!active) return;
        setHistoryError(
          typeof error === "string"
            ? error
            : error instanceof Error
              ? error.message
              : "无法读取本地历史记录，请重试。",
        );
        setHistoryState("error");
      });
    return () => {
      active = false;
    };
  }, [historyLoadAttempt]);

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
    stopPreview();
    setSelectedId(id);
    if (id === null) setMode(nextMode);
    mainContentRef.current?.scrollTo({ top: 0 });
  }

  return (
    <div className="workbench">
      <aside className="sidebar" aria-label="工作台侧栏">
        <div className="brand">
          <span className="brand-icon"><AudioOutlined /></span>
          <div className="brand-copy">
            <Typography.Title level={4}>Audio Workbench</Typography.Title>
            <Typography.Text type="secondary">声音，从文字开始</Typography.Text>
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
            <div id="speech-history-list" className="history-list" hidden={!historyExpanded}>
              {historyState === "loading" && (
                <div className="sidebar-status" role="status">
                  <Spin size="small" />
                  <span>正在读取历史记录…</span>
                </div>
              )}
              {historyState === "browser" && (
                <p className="sidebar-message">历史记录仅在桌面应用中可用，浏览器预览不会读取本地记录。</p>
              )}
              {historyState === "error" && (
                <div className="sidebar-message sidebar-error" role="alert">
                  <strong>无法读取历史记录</strong>
                  <p>{historyError}</p>
                  <Button size="small" disabled={generating} onClick={() => setHistoryLoadAttempt((attempt) => attempt + 1)}>重试</Button>
                </div>
              )}
              {historyState === "ready" && history.length === 0 && (
                <p className="sidebar-message">还没有配音记录。生成的音频会保存在这里。</p>
              )}
              {history.length > 0 && (
                <ul className="history-items">
                  {history.map((record) => (
                    <li key={record.id}>
                      <button
                        type="button"
                        className={`history-item${selectedId === record.id ? " is-selected" : ""}`}
                        title={record.title}
                        aria-current={selectedId === record.id ? "page" : undefined}
                        disabled={generating}
                        onClick={() => selectView(record.id)}
                      >
                        <FileTextOutlined aria-hidden="true" />
                        <span>{record.title}</span>
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </div>
        </nav>
        <div className="sidebar-footer">桌面工作台 · 本地保存</div>
      </aside>

      <main ref={mainContentRef} className="main-content">
        <header className="workbench-header">
          <div>
            <Typography.Title level={2}>{selectedRecord ? "历史记录" : mode === "stream" ? "流式配音" : "开始配音"}</Typography.Title>
            <Typography.Text type="secondary">
              {selectedRecord ? "回听已保存的声音，查看这段配音的记录。" : mode === "stream" ? "边生成边聆听，完成后保存完整音频。" : "把想说的话，变成可以听见的声音。"}
            </Typography.Text>
          </div>
          <Tag bordered={false}>{selectedRecord ? "本地音频" : mode === "stream" ? "实时语音" : "文本转语音"}</Tag>
        </header>

        {selectedRecord ? (
          <HistoryDetail key={selectedRecord.id} record={selectedRecord} />
        ) : (
          <div className="workspace">
            <section className="editor-panel" aria-labelledby="editor-title">
              <div className="section-heading">
                <div>
                  <span className="eyebrow">01 / INPUT</span>
                  <Typography.Title level={3} id="editor-title">写下你想说的</Typography.Title>
                </div>
                <FileTextOutlined className="section-icon" />
              </div>
              <Typography.Paragraph type="secondary">
                输入文字，选择音色，让想法变成可以听见的声音。
              </Typography.Paragraph>

              <div className="editor-toolbar">
                <label htmlFor="speech-text">文本内容</label>
                <div>
                  <Button type="link" size="small" disabled={generating} onClick={() => updateDraft({ text: example })}>填入示例</Button>
                  <Button type="text" size="small" disabled={generating || !text} onClick={() => updateDraft({ text: "" })}>清空</Button>
                </div>
              </div>
              <Input.TextArea
                id="speech-text"
                className="speech-input"
                value={text}
                disabled={generating}
                onChange={(event) => updateDraft({ text: event.target.value })}
                placeholder="在这里输入你的文字……"
              />
              <div className="editor-caption">
                <Typography.Text type="secondary">支持多行文本</Typography.Text>
                <Typography.Text type="secondary" aria-live="polite">{Array.from(text).length} 字符</Typography.Text>
              </div>

              <div className="model-settings">
                <div className="setting-label">
                  <Typography.Text strong>生成模型</Typography.Text>
                  <Typography.Text code>mimo-v2.5-tts</Typography.Text>
                </div>
                <div className="setting-field">
                  <div className="setting-label">
                    <label htmlFor="speech-voice">音色</label>
                    <Tag bordered={false}>MiMo</Tag>
                  </div>
                  <Select
                    id="speech-voice"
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
                    value={style}
                    onChange={(event) => updateDraft({ style: event.target.value })}
                    disabled={generating}
                    placeholder="留空则不附加朗读风格指令"
                    autoSize={{ minRows: 2, maxRows: 4 }}
                  />
                </div>
              </div>
              <div className="generation-status" aria-live="polite">
                {configuration === "checking" && (
                  <Typography.Text type="secondary">正在检查桌面语音服务配置…</Typography.Text>
                )}
                {configuration === "configured" && (
                  <Tag color="success" bordered={false}>MiMo 已配置</Tag>
                )}
                {configuration === "missing" && (
                  <Alert type="warning" showIcon title="尚未配置 MiMo 凭据" description="请设置 MIMO_API_KEY 系统用户环境变量，并重新启动桌面应用。密钥无需在此输入。" />
                )}
                {configuration === "browser" && (
                  <Alert type="info" showIcon title="当前为浏览器预览" description="语音生成仅在桌面应用内可用；仍可导入本地音频试听。" />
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
                {generating ? phase === "saving" ? "正在保存音频…" : "正在生成，请稍候…" : mode === "stream" ? "生成并实时试听" : "生成音频"}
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
                <div>
                  <span className="eyebrow">02 / OUTPUT</span>
                  <Typography.Title level={3} id="preview-title">听见你的表达</Typography.Title>
                </div>
                <Tag bordered={false}>音频预览</Tag>
              </div>
              <Typography.Paragraph type="secondary">
                {mode === "stream" ? "实时试听与生成分别控制；也可回听已保存或本地音频。" : "生成完成后手动播放，也可以导入本地音频试听。"}
              </Typography.Paragraph>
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
        <footer className="workbench-footer">文本输入 → 模型生成 → 音频播放</footer>
      </main>
    </div>
  );
}

export default App;
