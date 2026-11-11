import { useState } from "react";
import { AudioOutlined, FileTextOutlined, ArrowRightOutlined } from "@ant-design/icons";
import { Button, Input, Select, Tag, Tooltip, Typography } from "antd";
import AudioPreview from "./components/AudioPreview";
import "./App.css";

const example = "让文字拥有声音。\n\n在这里写下一段想要表达的内容，一句问候、一个故事，或是一闪而过的灵感。";

function App() {
  const [text, setText] = useState("");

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
            输入文字，选择模型，让想法变成可以听见的声音。
          </Typography.Paragraph>

          <div className="editor-toolbar">
            <label htmlFor="speech-text">文本内容</label>
            <div>
              <Button type="link" size="small" onClick={() => setText(example)}>填入示例</Button>
              <Button type="text" size="small" disabled={!text} onClick={() => setText("")}>清空</Button>
            </div>
          </div>
          <Input.TextArea
            id="speech-text"
            className="speech-input"
            value={text}
            onChange={(event) => setText(event.target.value)}
            placeholder="在这里输入你的文字……"
          />
          <div className="editor-caption">
            <Typography.Text type="secondary">支持多行文本</Typography.Text>
            <Typography.Text type="secondary" aria-live="polite">{Array.from(text).length} 字符</Typography.Text>
          </div>

          <div className="model-settings">
            <div className="setting-label">
              <label htmlFor="speech-model">生成模型</label>
              <Tag color="default" bordered={false}>待接入</Tag>
            </div>
            <Select
              id="speech-model"
              value="xiaomi"
              options={[{ value: "xiaomi", label: "小米 TTS" }]}
              disabled
              className="model-select"
            />
            <Typography.Paragraph type="secondary" className="model-note">
              模型接口尚未连接，当前仅可编辑文本和试听本地音频。
            </Typography.Paragraph>
          </div>
          <Tooltip title="接入模型 API 后开放生成">
            <span className="generate-button">
              <Button type="primary" size="large" block disabled icon={<ArrowRightOutlined />}>
                生成音频
              </Button>
            </span>
          </Tooltip>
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
            生成的声音将在这里播放。现在也可以导入音频试听。
          </Typography.Paragraph>
          <AudioPreview />
        </section>
      </div>
      <footer className="workbench-footer">文本输入 → 模型生成 → 音频播放</footer>
    </main>
  );
}

export default App;
