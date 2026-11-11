import { useEffect, useRef, useState } from "react";
import { AudioOutlined, FileTextOutlined, ArrowRightOutlined } from "@ant-design/icons";
import { Alert, Button, Input, Select, Tag, Typography } from "antd";
import { convertFileSrc, invoke, isTauri } from "@tauri-apps/api/core";
import AudioPreview, { type PreviewAudio } from "./components/AudioPreview";
import "./App.css";

const example = "让文字拥有声音。\n\n在这里写下一段想要表达的内容，一句问候、一个故事，或是一闪而过的灵感。";
const defaultStyle = "用自然、亲切的语气朗读，语速适中。";
const voices = ["冰糖", "茉莉", "苏打", "白桦", "Mia", "Chloe", "Milo", "Dean", "mimo_default"];
type Configuration = "checking" | "configured" | "missing" | "browser" | "error";

function App() {
  const [text, setText] = useState("");
  const [voice, setVoice] = useState("苏打");
  const [style, setStyle] = useState(defaultStyle);
  const [configuration, setConfiguration] = useState<Configuration>("checking");
  const [generating, setGenerating] = useState(false);
  const [generationError, setGenerationError] = useState("");
  const [audio, setAudio] = useState<PreviewAudio | null>(null);
  const requestInFlight = useRef(false);

  useEffect(() => {
    if (!isTauri()) {
      setConfiguration("browser");
      return;
    }

    let active = true;
    invoke<{ configured: boolean }>("get_tts_status")
      .then((status) => {
        if (active) setConfiguration(status.configured ? "configured" : "missing");
      })
      .catch(() => {
        if (active) setConfiguration("error");
      });
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    return () => {
      if (audio?.kind === "local") URL.revokeObjectURL(audio.url);
    };
  }, [audio]);

  async function generateSpeech() {
    const submittedText = text.trim();
    if (requestInFlight.current || configuration !== "configured" || !submittedText) return;

    requestInFlight.current = true;
    setGenerating(true);
    setGenerationError("");
    try {
      const result = await invoke<{ path: string; fileName: string }>("generate_speech", {
        text: submittedText,
        voice,
        style: style.trim(),
      });
      setAudio({
        kind: "generated",
        url: convertFileSrc(result.path),
        fileName: result.fileName,
        path: result.path,
      });
    } catch (error) {
      setGenerationError(
        typeof error === "string"
          ? error
          : error instanceof Error
            ? error.message
            : "生成失败，请检查 MiMo 服务配置及网络连接。",
      );
    } finally {
      requestInFlight.current = false;
      setGenerating(false);
    }
  }

  function importAudio(file: File) {
    setAudio({ kind: "local", fileName: file.name, url: URL.createObjectURL(file) });
  }

  return (
    <main className="workbench">
      <header className="workbench-header">
        <div className="brand">
          <span className="brand-icon"><AudioOutlined /></span>
          <div>
            <Typography.Title level={4}>Audio Workbench</Typography.Title>
            <Typography.Text type="secondary">声音，从文字开始</Typography.Text>
          </div>
        </div>
        <Tag bordered={false}>文本转语音</Tag>
      </header>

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
              <Button type="link" size="small" disabled={generating} onClick={() => setText(example)}>填入示例</Button>
              <Button type="text" size="small" disabled={generating || !text} onClick={() => setText("")}>清空</Button>
            </div>
          </div>
          <Input.TextArea
            id="speech-text"
            className="speech-input"
            value={text}
            disabled={generating}
            onChange={(event) => setText(event.target.value)}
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
                onChange={setVoice}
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
                onChange={(event) => setStyle(event.target.value)}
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
            {generating ? "正在生成，请稍候…" : "生成音频"}
          </Button>
          {generationError && (
            <Alert className="generation-error" type="error" showIcon title="生成失败" description={generationError} />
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
            生成完成后手动播放，也可以导入本地音频试听。
          </Typography.Paragraph>
          <AudioPreview
            key={audio?.url ?? "empty"}
            audio={audio}
            generating={generating}
            onImport={importAudio}
          />
        </section>
      </div>
      <footer className="workbench-footer">文本输入 → 模型生成 → 音频播放</footer>
    </main>
  );
}

export default App;
