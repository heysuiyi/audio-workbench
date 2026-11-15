import { useState } from "react";
import { Button, Input, Popover, Select, Switch } from "antd";
import type { SpeechDraft, SpeechGenerationMode } from "../types";
import { SPEECH_VOICE_OPTIONS } from "../defaults";

type SpeechSettingsProps = Pick<SpeechDraft, "voice" | "style"> & {
  mode: SpeechGenerationMode;
  onModeChange: (mode: SpeechGenerationMode) => void;
  disabled: boolean;
  onChange: (changes: Partial<Pick<SpeechDraft, "voice" | "style">>) => void;
};

function SpeechSettings({ voice, style, mode, disabled, onChange, onModeChange }: SpeechSettingsProps) {
  const [styleOpen, setStyleOpen] = useState(false);
  return (
    <div className="speech-settings" role="group" aria-label="配音设置">
      <div className="speech-sound-settings" role="group" aria-label="声音设置">
        <span className="speech-model" aria-label="模型 mimo-v2.5-tts">mimo-v2.5-tts</span>
        <div className="speech-setting">
          <label htmlFor="speech-voice">音色</label>
          <Select
            id="speech-voice"
            aria-label="音色"
            variant="filled"
            suffixIcon={null}
            value={voice}
            onChange={(value) => onChange({ voice: value })}
            options={SPEECH_VOICE_OPTIONS}
            disabled={disabled}
            className="voice-select"
          />
        </div>
      </div>
      <div className="speech-setting speech-style-setting">
        <span id="speech-style-label">风格</span>
        <Popover
          trigger="click"
          placement="bottomLeft"
          open={styleOpen && !disabled}
          onOpenChange={setStyleOpen}
          destroyOnHidden
          title={<label htmlFor="speech-style">朗读风格（可选）</label>}
          content={<Input.TextArea
            id="speech-style"
            className="speech-style-editor"
            value={style}
            onChange={(event) => onChange({ style: event.target.value })}
            onKeyDown={(event) => {
              if (event.key === "Escape") setStyleOpen(false);
            }}
            disabled={disabled}
            placeholder="如：用自然、亲切的语气朗读，语速适中。"
            autoSize={{ minRows: 4, maxRows: 8 }}
            autoFocus
          />}
        >
          <Button
            className="speech-style-trigger"
            disabled={disabled}
            aria-labelledby="speech-style-label"
            aria-expanded={styleOpen && !disabled}
            aria-controls={styleOpen && !disabled ? "speech-style" : undefined}
          >
            <span className={style.trim() ? "speech-style-summary" : "speech-style-summary is-empty"}>
              {style.trim() || "添加朗读风格…"}
            </span>
          </Button>
        </Popover>
      </div>
      <label className="speech-generation-mode">
        <span>流式生成</span>
        <Switch size="small" aria-label="流式生成" checked={mode === "stream"} disabled={disabled}
          onChange={(checked) => onModeChange(checked ? "stream" : "batch")} />
      </label>
    </div>
  );
}

export default SpeechSettings;
