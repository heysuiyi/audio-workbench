import { useState } from "react";
import { ArrowUpOutlined, ClearOutlined, DownOutlined, FileTextOutlined, StopOutlined } from "@ant-design/icons";
import { Button, Input, Popover, Select, Typography } from "antd";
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
  const [styleOpen, setStyleOpen] = useState(false);
  const [transportTarget, setTransportTarget] = useState<HTMLDivElement | null>(null);
  const [notificationTarget, setNotificationTarget] = useState<HTMLDivElement | null>(null);
  const livePreview = mode === "stream" && generationMode === "stream" && playback
    && (generating || playback.state === "playing" || playback.state === "draining");
  const cancelAction = mode === "stream" && generating;
  const actionLabel = cancelAction
    ? cancelling ? "正在取消…" : phase === "saving" ? "正在保存…" : "取消生成"
    : generating ? phase === "saving" ? "正在保存…" : "正在生成…" : mode === "stream" ? "生成并实时试听" : "生成音频";
  const actionTitle = cancelAction
    ? cancelling ? "正在取消…" : phase === "saving" ? "正在保存，无法取消" : "取消生成（本次音频不保存）"
    : actionLabel;

  return (
    <div className="workspace">
      <div className="speech-stage">
        <section className="preview-panel" aria-label="音频预览">
          {livePreview && playback ? (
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
              transportTarget={transportTarget}
            />
          ) : (
            <AudioPreview
              key={`${mode}:${audio?.url ?? "empty"}`}
              audio={audio}
              generating={generating}
              onImport={audio ? undefined : onImport}
              onPlay={stopPreview}
              transportTarget={transportTarget}
              notificationTarget={notificationTarget}
            />
          )}
        </section>
        <section className="editor-panel" aria-label="文稿编辑">
          <div className="speech-document">
            <Input.TextArea
              id="speech-text"
              aria-label="配音文稿"
              className="speech-input"
              variant="filled"
              value={text}
              disabled={generating}
              onChange={(event) => onChange({ text: event.target.value })}
              placeholder="写下你想表达的内容……"
            />
            <Typography.Text type="secondary" className="editor-caption" aria-live="polite">
              {Array.from(text).length} 字符
            </Typography.Text>
            <div className="speech-actions">
              <Button type="text" shape="circle" icon={<FileTextOutlined />} aria-label="填入示例" title="填入示例"
                disabled={generating} onClick={() => onChange({ text: EXAMPLE_SPEECH_TEXT })} />
              <Select
                id="speech-voice"
                aria-label="音色"
                variant="borderless"
                value={voice}
                onChange={(value) => onChange({ voice: value })}
                options={SPEECH_VOICE_OPTIONS}
                disabled={generating}
                className="voice-select"
              />
              <Popover
                trigger="click"
                placement="topLeft"
                open={styleOpen}
                onOpenChange={setStyleOpen}
                title={<label htmlFor="speech-style">朗读风格（可选）</label>}
                content={<Input.TextArea
                  id="speech-style"
                  className="speech-style-input"
                  value={style}
                  onChange={(event) => onChange({ style: event.target.value })}
                  disabled={generating}
                  placeholder="可选，如：轻声、舒缓"
                  autoSize={{ minRows: 3, maxRows: 6 }}
                />}
              >
                <Button type="text" className="style-trigger" disabled={generating} aria-expanded={styleOpen}
                  aria-label="朗读风格" icon={<DownOutlined />} iconPlacement="end">风格</Button>
              </Popover>
              <Button type="text" shape="circle" className="clear-button" icon={<ClearOutlined />} aria-label="清空" title="清空"
                disabled={generating || !text} onClick={() => onChange({ text: "" })} />
              <Button
                type="primary"
                shape="circle"
                className="generate-button"
                aria-label={actionLabel}
                title={actionTitle}
                disabled={cancelAction ? !canCancel || cancelling : configuration !== "configured" || !text.trim() || generating}
                loading={cancelAction ? cancelling || phase === "saving" : generating}
                icon={cancelAction ? <StopOutlined /> : <ArrowUpOutlined />}
                onClick={() => {
                  if (cancelAction) void cancelGeneration();
                  else onGenerate();
                }}
              />
            </div>
          </div>
        </section>
        <div className="speech-feedback">
          <div ref={setNotificationTarget} />
          <SpeechServiceStatus configuration={configuration} />
          {generationError && generationMode === mode && (
            <NoticeMessage
              className="generation-error"
              notice={{ type: "error", message: generationError }}
              errorTitle={phase === "completed" ? "实时试听未能完成" : "生成失败"}
            />
          )}
        </div>
      </div>
      <div className="speech-playback-dock" ref={setTransportTarget} role="region" aria-label="播放控制" />
    </div>
  );
}

export default SpeechWorkspace;
