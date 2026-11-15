import { MutedOutlined, PauseOutlined, CaretRightFilled, SoundOutlined } from "@ant-design/icons";
import { Popover, Slider } from "antd";
import "./audio-playback-controls.css";

type AudioPlaybackControlsProps = {
  title?: string;
  description?: string;
  controlsHidden?: boolean;
  playing: boolean;
  position: number;
  duration: number | null;
  volume: number;
  muted: boolean;
  disabled?: boolean;
  onTogglePlayback: () => void;
  onSeek: (seconds: number) => void;
  onVolumeChange: (volume: number) => void;
  onMutedChange: (muted: boolean) => void;
};

function formatTime(seconds: number | null) {
  if (seconds === null || !Number.isFinite(seconds)) return "--:--";
  const whole = Math.max(0, Math.floor(seconds));
  return `${String(Math.floor(whole / 60)).padStart(2, "0")}:${String(whole % 60).padStart(2, "0")}`;
}

/** Controlled transport: the caller owns the media element or playback engine. */
function AudioPlaybackControls({
  title, description, controlsHidden = false,
  playing, position, duration, volume, muted, disabled = false,
  onTogglePlayback, onSeek, onVolumeChange, onMutedChange,
}: AudioPlaybackControlsProps) {
  const end = duration !== null && Number.isFinite(duration) && duration > 0 ? duration : 0;
  const current = Number.isFinite(position) ? Math.min(end, Math.max(0, position)) : 0;
  const seekDisabled = disabled || end === 0;
  return (
    <section className={`audio-playback-controls${title || description ? " has-info" : ""}`} aria-label="音频播放控制">
      {(title || description) && (
        <div className="audio-playback-info">
          {title && <strong className="audio-playback-title" title={title}>{title}</strong>}
          {description && <span className="audio-playback-description">{description}</span>}
        </div>
      )}
      {!controlsHidden && <>
      <div className="audio-playback-buttons">
        <button type="button" className="audio-playback-button audio-playback-toggle" aria-label={playing ? "暂停" : "播放"}
          title={playing ? "暂停" : "播放"} disabled={disabled} onClick={onTogglePlayback}>
          {playing ? <PauseOutlined /> : <CaretRightFilled />}
        </button>
        <Popover trigger="click" placement="top" content={
          <div className="audio-playback-volume">
            <button type="button" className="audio-playback-button" aria-label={muted ? "取消静音" : "静音"}
              aria-pressed={muted} onClick={() => onMutedChange(!muted)}>{muted || volume === 0 ? <MutedOutlined /> : <SoundOutlined />}</button>
            <Slider min={0} max={100} value={muted ? 0 : Math.round(volume * 100)} ariaLabelForHandle="音量"
              tooltip={{ formatter: (value) => `${value}%` }} onChange={(value) => onVolumeChange(value / 100)} />
          </div>
        }>
          <button type="button" className="audio-playback-button" aria-label="调整音量" title="调整音量">
            {muted || volume === 0 ? <MutedOutlined /> : <SoundOutlined />}
          </button>
        </Popover>
      </div>
      <div className="audio-playback-progress">
        <span>{formatTime(current)}</span>
        <Slider min={0} max={end || 1} step={0.1} value={current} disabled={seekDisabled}
          ariaLabelForHandle="播放进度" tooltip={{ formatter: (value) => formatTime(value ?? 0) }} onChange={onSeek} />
        <span>{formatTime(duration)}</span>
      </div>
      </>}
    </section>
  );
}

export default AudioPlaybackControls;
