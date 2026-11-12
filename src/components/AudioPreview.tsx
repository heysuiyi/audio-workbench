import { useEffect, useRef, useState } from "react";
import { CustomerServiceOutlined, UploadOutlined } from "@ant-design/icons";
import { Alert, Button, Spin, Typography } from "antd";

export type PreviewAudio =
  | { kind: "saved"; fileName: string; url: string; path: string; fileExists: boolean }
  | { kind: "local"; fileName: string; url: string };

type AudioPreviewProps = {
  audio: PreviewAudio | null;
  generating?: boolean;
  onImport?: (file: File) => void;
  onPlay?: () => void;
};

function AudioPreview({ audio, generating = false, onImport, onPlay }: AudioPreviewProps) {
  const inputRef = useRef<HTMLInputElement>(null);
  const audioRef = useRef<HTMLAudioElement>(null);
  const [duration, setDuration] = useState<number | null>(null);
  const [error, setError] = useState("");
  const missing = audio?.kind === "saved" && !audio.fileExists;

  useEffect(() => {
    const element = audioRef.current;
    return () => element?.pause();
  }, [audio?.url, missing]);

  return (
    <div className="audio-preview">
      {!audio && (
        <div className="listening-area">
          <div className="listening-icon"><CustomerServiceOutlined /></div>
          <Typography.Text type="secondary" role="status">
            {generating ? "正在生成音频…" : "生成或导入音频后试听"}
          </Typography.Text>
          {generating && <Spin size="small" aria-label="正在等待生成结果" />}
        </div>
      )}
      {audio && generating && (
        <Typography.Paragraph type="secondary" className="preview-status" role="status">
          正在生成，仍可回听上一段音频
        </Typography.Paragraph>
      )}
      {audio && <div className="player-card">
        <div className="audio-file-info">
          <Typography.Text strong ellipsis title={audio?.fileName}>
            {audio.fileName}
          </Typography.Text>
          <Typography.Text type="secondary">
            {duration !== null
              ? `${Math.floor(duration / 60)}:${String(Math.floor(duration % 60)).padStart(2, "0")}`
              : "--:--"}
          </Typography.Text>
        </div>
        {audio.kind === "saved" && (
          <details className="saved-audio-path" open={missing || undefined}>
            <summary>保存位置</summary>
            <Typography.Text className="audio-path">{audio.path}</Typography.Text>
          </details>
        )}
        {missing ? (
          <Alert type="warning" title="音频文件缺失" description="文件可能已移动或删除，请检查保存位置。" showIcon />
        ) : (
          <audio
            ref={audioRef}
            key={audio.url}
            controls
            preload="metadata"
            src={audio.url}
            aria-label="音频播放器"
            onPlay={onPlay}
            onLoadedMetadata={(event) => {
              const value = event.currentTarget.duration;
              setDuration(Number.isFinite(value) ? value : null);
            }}
            onError={() => {
              setDuration(null);
              setError(
                audio.kind === "saved"
                  ? "无法播放 WAV 文件，请检查保存位置中的文件。"
                  : "无法播放此文件，请选择支持的音频格式，例如 WAV 或 MP3。",
              );
            }}
          />
        )}
        {error && <Alert type="error" title={error} showIcon />}
      </div>}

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
