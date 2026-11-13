import { ArrowRightOutlined } from "@ant-design/icons";
import { Button, Input, Select, Typography } from "antd";
import type { SpeechDraft, SpeechGenerationMode } from "../types";
import type { SpeechGenerationView } from "../hooks/useSpeechGeneration";
import { EXAMPLE_SPEECH_TEXT, SPEECH_VOICE_OPTIONS } from "../defaults";
import AudioPreview from "../../../shared/audio/AudioPreview";
import NoticeMessage from "../../../shared/components/NoticeMessage";
import RealtimeAudioPlayer from "./RealtimeAudioPlayer";
import SpeechServiceStatus from "./SpeechServiceStatus";

interface SpeechWorkspaceProps {
  mode: SpeechGenerationMode;
  draft: SpeechDraft;
  generation: SpeechGenerationView;
  onChange: (changes: Partial<Pick<SpeechDraft, "text" | "voice" | "style">>) => void;
  onGenerate: () => void;
  onImport: (file: File) => void;
}

function SpeechWorkspace({ mode, draft, generation, onChange, onGenerate, onImport }: SpeechWorkspaceProps) {
  const { text, voice, style, audio } = draft;
  const {
    configuration, generating, generationMode, phase, generationError,
    canCancel, cancelling, cancelGeneration, playback, receivedSeconds, stopPreview,
    volume, muted, setVolume, setMuted,
  } = generation;

  return (
    <div className="workspace">
      <section className="editor-panel" aria-labelledby="speech-text-label">
        <div className="editor-toolbar">
          <label id="speech-text-label" htmlFor="speech-text">文本</label>
          <div>
            <Button type="link" size="small" disabled={generating} onClick={() => onChange({ text: EXAMPLE_SPEECH_TEXT })}>填入示例</Button>
            <Button type="text" size="small" disabled={generating || !text} onClick={() => onChange({ text: "" })}>清空</Button>
          </div>
        </div>
        <Input.TextArea
          id="speech-text"
          className="speech-input"
          variant="filled"
          value={text}
          disabled={generating}
          onChange={(event) => onChange({ text: event.target.value })}
          placeholder="在这里输入你的文字……"
        />
        <div className="editor-caption">
          <Typography.Text type="secondary" aria-live="polite">{Array.from(text).length} 字符</Typography.Text>
        </div>
        <div className="model-settings">
          <div className="setting-field">
            <div className="setting-label"><label htmlFor="speech-voice">音色</label></div>
            <Select
              id="speech-voice"
              variant="filled"
              value={voice}
              onChange={(value) => onChange({ voice: value })}
              options={SPEECH_VOICE_OPTIONS}
              disabled={generating}
              className="voice-select"
            />
          </div>
          <div className="setting-field">
            <div className="setting-label"><label htmlFor="speech-style">朗读风格（可选）</label></div>
            <Input.TextArea
              id="speech-style"
              variant="filled"
              value={style}
              onChange={(event) => onChange({ style: event.target.value })}
              disabled={generating}
              placeholder="可选，如：轻声、舒缓"
              autoSize={{ minRows: 2, maxRows: 4 }}
            />
          </div>
        </div>
        <SpeechServiceStatus configuration={configuration} />
        <Button
          type="primary"
          size="large"
          block
          className="generate-button"
          disabled={configuration !== "configured" || !text.trim() || generating}
          loading={generating}
          icon={<ArrowRightOutlined />}
          onClick={onGenerate}
        >
          {generating ? phase === "saving" ? "正在保存…" : "正在生成…" : mode === "stream" ? "生成并实时试听" : "生成音频"}
        </Button>
        {mode === "stream" && generating && (
          <div className="generation-cancel">
            <Button danger disabled={!canCancel || cancelling} loading={cancelling} onClick={() => { void cancelGeneration(); }}>
              取消生成
            </Button>
            <Typography.Text type="secondary">
              {phase === "saving" ? "正在保存，已不能取消。" : "取消后不会保存本次音频。"}
            </Typography.Text>
          </div>
        )}
        {generationError && generationMode === mode && (
          <NoticeMessage
            className="generation-error"
            notice={{ type: "error", message: generationError }}
            errorTitle={phase === "completed" ? "实时试听未能完成" : "生成失败"}
          />
        )}
      </section>
      <section className="preview-panel" aria-labelledby="preview-title">
        <div className="section-heading"><Typography.Title level={3} id="preview-title">试听</Typography.Title></div>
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
          onImport={onImport}
          onPlay={stopPreview}
        />
      </section>
    </div>
  );
}

export default SpeechWorkspace;
