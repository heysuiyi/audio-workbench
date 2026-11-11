import { useEffect, useRef, useState } from "react";
import { CustomerServiceOutlined, UploadOutlined } from "@ant-design/icons";
import { Alert, Button, Spin, Tag, Typography } from "antd";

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
      <div className="listening-area">
        <div className="listening-icon"><CustomerServiceOutlined /></div>
        <Typography.Title level={4}>
          {generating ? "正在生成新的声音" : missing ? "音频文件不可用" : error ? "音频暂时无法播放" : audio ? "准备好，开始聆听" : "等待一段好声音"}
        </Typography.Title>
        <Typography.Paragraph type="secondary" aria-live="polite">
          {generating
            ? audio ? "新的音频正在生成，下方保留上一段音频供回听。" : "新的音频正在生成，完成保存后会显示在这里。"
            : missing ? "记录仍然保留，但保存的音频文件已不存在。"
              : error ? "请查看下方错误提示和音频文件路径。"
                : audio ? "使用下方播放器试听这段音频" : "完成生成后，在这里预览你的音频作品"}
        </Typography.Paragraph>
        {generating && <Spin size="small" aria-label="正在等待生成结果" />}
        <Tag bordered={false} color={error ? "error" : missing ? "warning" : audio ? "green" : "default"}>
          {error ? "加载失败" : missing ? "文件缺失" : audio?.kind === "saved" ? "已保存音频" : audio ? "本地音频" : "暂无音频"}
        </Tag>
      </div>

      <div className="player-card">
        <div className="audio-file-info">
          <Typography.Text strong ellipsis title={audio?.fileName}>
            {audio?.fileName ?? "尚未载入音频"}
          </Typography.Text>
          <Typography.Text type="secondary">
            {duration !== null
              ? `${Math.floor(duration / 60)}:${String(Math.floor(duration % 60)).padStart(2, "0")}`
              : "--:--"}
          </Typography.Text>
        </div>
        {audio?.kind === "saved" && (
          <div className="saved-audio-path">
            <Typography.Text type="secondary">保存路径</Typography.Text>
            <Typography.Text className="audio-path">{audio.path}</Typography.Text>
          </div>
        )}
        {missing ? (
          <Alert type="warning" title="找不到音频文件" description="此文件可能已被移动或删除，无法播放。请检查上方保存路径。" showIcon />
        ) : audio ? (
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
                  ? "无法播放已保存的 WAV 文件，请检查上方路径中的文件是否仍然存在且可用。"
                  : "无法播放此文件，请选择支持的音频格式，例如 WAV 或 MP3。",
              );
            }}
          />
        ) : (
          <Typography.Text type="secondary">生成或导入音频后即可播放。</Typography.Text>
        )}
        {error && <Alert type="error" title={error} showIcon />}
      </div>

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
          <Button icon={<UploadOutlined />} disabled={generating} onClick={() => inputRef.current?.click()}>
            {audio ? "更换音频" : "导入本地音频"}
          </Button>
          <Typography.Text type="secondary">仅在本地试听，不会上传文件</Typography.Text>
        </div>
      )}
    </div>
  );
}

export default AudioPreview;
