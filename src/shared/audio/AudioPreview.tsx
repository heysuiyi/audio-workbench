import { useCallback, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { MutedOutlined, PauseOutlined, PlayCircleFilled, ReloadOutlined, SoundOutlined, UploadOutlined } from "@ant-design/icons";
import { Alert, Button, Slider, Spin, Typography } from "antd";
import type { PreviewAudio } from "./types";
import VinylRecord from "./VinylRecord";

function formatTime(seconds: number | null) {
  if (seconds === null || !Number.isFinite(seconds)) return "--:--";
  return `${Math.floor(seconds / 60)}:${String(Math.floor(seconds % 60)).padStart(2, "0")}`;
}


type AudioPreviewProps = {
  audio: PreviewAudio | null;
  generating?: boolean;
  onImport?: (file: File) => void;
  onPlay?: () => void;
  transportTarget?: HTMLElement | null;
  notificationTarget?: HTMLElement | null;
  onPositionChange?: (seconds: number) => void;
  onSeekReady?: (seek: ((seconds: number) => void) | null) => void;
};

function AudioPreview({ audio, generating = false, onImport, onPlay, transportTarget, notificationTarget, onPositionChange, onSeekReady }: AudioPreviewProps) {
  const inputRef = useRef<HTMLInputElement>(null);
  const audioRef = useRef<HTMLAudioElement>(null);
  const [duration, setDuration] = useState<number | null>(null);
  const [error, setError] = useState("");
  const [playing, setPlaying] = useState(false);
  const [position, setPosition] = useState(0);
  const [volume, setVolume] = useState(1);
  const [muted, setMuted] = useState(false);
  const missing = audio?.kind === "saved" && !audio.fileExists;
  const positionCallback = useRef(onPositionChange);
  positionCallback.current = onPositionChange;
  const seekBlocked = useRef(false);
  seekBlocked.current = missing || !!error;

  const updatePosition = useCallback((seconds: number) => {
    setPosition(seconds);
    positionCallback.current?.(seconds);
  }, []);

  const seek = useCallback((seconds: number) => {
    const element = audioRef.current;
    if (!element || seekBlocked.current || element.error || element.readyState < 1
      || !Number.isFinite(seconds) || !Number.isFinite(element.duration) || element.duration <= 0) return;
    element.currentTime = Math.min(element.duration, Math.max(0, seconds));
    updatePosition(element.currentTime);
  }, [updatePosition]);

  useEffect(() => {
    const element = audioRef.current;
    setDuration(null);
    setError("");
    setPlaying(false);
    updatePosition(0);
    onSeekReady?.(seek);
    return () => {
      onSeekReady?.(null);
      element?.pause();
    };
  }, [audio?.url, missing, onSeekReady, seek, updatePosition]);

  async function togglePlayback() {
    const element = audioRef.current;
    if (!element) return;
    if (!element.paused) {
      element.pause();
      return;
    }
    try {
      await element.play();
      setError("");
    } catch {
      setError("无法开始播放，请重试或更换音频文件。");
    }
  }
  const transport = (
    <div className="audio-transport">
      {audio && <>
        <div className="audio-file-info">
          <Typography.Text strong title={audio.title || audio.fileName}>{audio.title || audio.fileName}</Typography.Text>
          {audio.description && <Typography.Text type="secondary">{audio.description}</Typography.Text>}
        </div>
        {!missing && (
          <>
          <div className="file-player-progress">
            <Slider min={0} max={duration ?? 0} step={0.1} value={position}
              disabled={!duration || !!error}
              ariaLabelForHandle="播放进度"
              tooltip={{ formatter: (value) => formatTime(value ?? 0) }}
              onChange={seek} />
            <div className="file-player-times"><span>{formatTime(position)}</span><span>{formatTime(duration)}</span></div>
          </div>
          <div className="file-player-controls">
            <Button type="text" shape="circle" icon={<ReloadOutlined />} aria-label="从头播放"
              disabled={!duration || !!error} onClick={() => {
                seek(0);
                if (audioRef.current?.paused) void togglePlayback();
              }} />
            <Button type="primary" shape="circle" className="vinyl-play-button"
              icon={playing ? <PauseOutlined /> : <PlayCircleFilled />}
              aria-label={playing ? "暂停" : "播放"} onClick={() => { void togglePlayback(); }} />
            <Button type="text" shape="circle" icon={muted || volume === 0 ? <MutedOutlined /> : <SoundOutlined />}
              aria-label={muted ? "取消静音" : "静音"} aria-pressed={muted}
              onClick={() => { if (audioRef.current) audioRef.current.muted = !muted; }} />
            <Slider min={0} max={100} value={muted ? 0 : Math.round(volume * 100)}
              ariaLabelForHandle="音量" tooltip={{ formatter: (value) => `${value}%` }}
              onChange={(value) => {
                if (audioRef.current) {
                  audioRef.current.volume = value / 100;
                  audioRef.current.muted = false;
                }
              }} />
          </div>
          </>
        )}
      </>}
    </div>
  );

  const notifications = (generating || missing || error) ? (
    <div className="audio-preview-notices">
      {generating && (
        <Typography.Paragraph type="secondary" className="preview-status" role="status">
          {audio ? "正在生成，仍可回听上一段音频" : "正在生成音频…"}
          {!audio && <Spin size="small" aria-label="正在等待生成结果" />}
        </Typography.Paragraph>
      )}
      {missing && <Alert type="warning" title="音频文件缺失或无效"
        description="文件可能已移动、删除或损坏。请刷新状态，或重新生成／导入完整音频。" showIcon />}
      {error && <Alert type="error" title={error} showIcon />}
    </div>
  ) : null;

  return (
    <div className="audio-preview">
      {!audio && (
        <div className="listening-area">
          <VinylRecord />
          {!generating && !transportTarget && <Typography.Text type="secondary">生成或导入音频后试听</Typography.Text>}
        </div>
      )}
      {audio && <div className="player-card">
        <VinylRecord playing={playing} />
        {!missing && (
          <audio
            ref={audioRef}
            key={audio.url}
            hidden
            preload="metadata"
            src={audio.url}
            aria-label="音频播放器"
            onPlay={() => { setPlaying(true); onPlay?.(); }}
            onPause={() => setPlaying(false)}
            onEnded={(event) => {
              setPlaying(false);
              updatePosition(event.currentTarget.currentTime);
            }}
            onTimeUpdate={(event) => updatePosition(event.currentTarget.currentTime)}
            onSeeked={(event) => updatePosition(event.currentTarget.currentTime)}
            onVolumeChange={(event) => {
              setVolume(event.currentTarget.volume);
              setMuted(event.currentTarget.muted);
            }}
            onLoadedMetadata={(event) => {
              const value = event.currentTarget.duration;
              setDuration(Number.isFinite(value) ? value : null);
              updatePosition(event.currentTarget.currentTime);
            }}
            onError={() => {
              setDuration(null);
              setPlaying(false);
              setError(
                audio.kind === "saved"
                  ? "无法播放 WAV 文件，请刷新历史记录或重新导入音频。"
                  : "无法播放此文件，请选择支持的音频格式，例如 WAV 或 MP3。",
              );
            }}
          />
        )}
      </div>}
      {transportTarget ? createPortal(transport, transportTarget) : transport}
      {notificationTarget ? createPortal(notifications, notificationTarget) : notifications}

      {onImport && (
        <div className="local-import">
          <input
            ref={inputRef}
            type="file"
            accept="audio/*,.wav,.mp3,.m4a,.ogg,.flac"
            aria-label="选择本地音频"
            disabled={generating}
            hidden
            onChange={(event) => {
              const file = event.target.files?.[0];
              if (file) onImport(file);
              event.target.value = "";
            }}
          />
          <Button type="text" title="仅在本地试听，不上传文件" icon={<UploadOutlined />} disabled={generating} onClick={() => inputRef.current?.click()}>
            {audio ? "更换音频" : "导入本地音频"}
          </Button>
        </div>
      )}
    </div>
  );
}

export default AudioPreview;
