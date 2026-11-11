import { useRef, useState } from "react";
import { CustomerServiceOutlined, UploadOutlined } from "@ant-design/icons";
import { Alert, Button, Spin, Tag, Typography } from "antd";

export type PreviewAudio =
  | { kind: "generated"; fileName: string; url: string; path: string }
  | { kind: "local"; fileName: string; url: string };

type AudioPreviewProps = {
  audio: PreviewAudio | null;
  generating: boolean;
  onImport: (file: File) => void;
};

function AudioPreview({ audio, generating, onImport }: AudioPreviewProps) {
  const inputRef = useRef<HTMLInputElement>(null);
  const [duration, setDuration] = useState<number | null>(null);
  const [error, setError] = useState("");

  return (
    <div className="audio-preview">
      <div className="listening-area">
        <div className="listening-icon"><CustomerServiceOutlined /></div>
        <Typography.Title level={4}>
          {generating ? "正在生成新的声音" : audio ? "准备好，开始聆听" : "等待一段好声音"}
        </Typography.Title>
        <Typography.Paragraph type="secondary" aria-live="polite">
          {generating
            ? audio ? "正在等待 MiMo 返回音频，可继续试听上一段音频。" : "正在等待 MiMo 返回音频，请稍候。"
            : audio ? "使用下方播放器试听这段音频" : "完成生成后，在这里预览你的音频作品"}
        </Typography.Paragraph>
        {generating && <Spin size="small" aria-label="正在等待生成结果" />}
        <Tag bordered={false} color={error ? "error" : audio ? "green" : "default"}>
          {error ? "加载失败" : audio?.kind === "generated" ? "生成音频 · 已保存" : audio ? "本地音频" : "暂无音频"}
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
        {audio?.kind === "generated" && (
          <div className="saved-audio-path">
            <Typography.Text type="secondary">已保存到</Typography.Text>
            <Typography.Text className="audio-path">{audio.path}</Typography.Text>
          </div>
        )}
        <audio
          key={audio?.url ?? "empty"}
          controls
          preload="metadata"
          src={audio?.url}
          aria-label="音频播放器"
          onLoadedMetadata={(event) => {
            const value = event.currentTarget.duration;
            setDuration(Number.isFinite(value) ? value : null);
          }}
          onError={() => {
            if (audio) setError(
              audio.kind === "generated"
                ? "无法播放生成的 WAV 文件，请检查上方保存路径中的文件是否仍然可用。"
                : "无法播放此文件，请选择支持的音频格式，例如 WAV 或 MP3。",
            );
          }}
        />
        {error && <Alert type="error" title={error} showIcon />}
      </div>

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
    </div>
  );
}

export default AudioPreview;
