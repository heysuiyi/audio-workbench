import { useEffect, useRef, useState } from "react";
import { CustomerServiceOutlined, UploadOutlined } from "@ant-design/icons";
import { Alert, Button, Tag, Typography } from "antd";

function AudioPreview() {
  const inputRef = useRef<HTMLInputElement>(null);
  const [audio, setAudio] = useState<{ file: File; url: string } | null>(null);
  const [duration, setDuration] = useState<number | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    return () => {
      if (audio) URL.revokeObjectURL(audio.url);
    };
  }, [audio]);

  function selectFile(file: File | undefined) {
    if (!file) return;
    setDuration(null);
    setError("");
    setAudio({ file, url: URL.createObjectURL(file) });
  }

  return (
    <div className="audio-preview">
      <div className="listening-area">
        <div className="listening-icon"><CustomerServiceOutlined /></div>
        <Typography.Title level={4}>{audio ? "准备好，开始聆听" : "等待一段好声音"}</Typography.Title>
        <Typography.Paragraph type="secondary">
          {audio ? "使用下方播放器试听这段音频" : "完成生成后，在这里预览你的音频作品"}
        </Typography.Paragraph>
        <Tag bordered={false} color={error ? "error" : audio ? "green" : "default"}>
          {error ? "加载失败" : duration !== null ? "本地音频" : audio ? "读取中" : "暂无音频"}
        </Tag>
      </div>

      <div className="player-card">
        <div className="audio-file-info">
          <Typography.Text strong ellipsis title={audio?.file.name}>
            {audio?.file.name ?? "尚未载入音频"}
          </Typography.Text>
          <Typography.Text type="secondary">
            {duration !== null
              ? `${Math.floor(duration / 60)}:${String(Math.floor(duration % 60)).padStart(2, "0")}`
              : "--:--"}
          </Typography.Text>
        </div>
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
          onError={() => setError("无法播放此文件，请选择浏览器支持的音频格式，例如 WAV 或 MP3。")}
        />
        {error && <Alert type="error" title={error} showIcon />}
      </div>

      <div className="local-import">
        <input
          ref={inputRef}
          type="file"
          accept="audio/*,.wav,.mp3,.m4a,.ogg,.flac"
          aria-label="选择本地音频"
          hidden
          onChange={(event) => {
            selectFile(event.target.files?.[0]);
            event.target.value = "";
          }}
        />
        <Button icon={<UploadOutlined />} onClick={() => inputRef.current?.click()}>
          {audio ? "更换音频" : "导入本地音频"}
        </Button>
        <Typography.Text type="secondary">仅在本地试听，不会上传文件</Typography.Text>
      </div>
    </div>
  );
}

export default AudioPreview;
