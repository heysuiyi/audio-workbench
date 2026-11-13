import { Spin, Typography } from "antd";
import { convertFileSrc } from "@tauri-apps/api/core";
import AudioPreview from "../../../shared/audio/AudioPreview";
import RecordNotifications from "./RecordNotifications";
import type { HistoryAction, AudioRecord } from "../types";
import type { Notice } from "../../../shared/types";

type HistoryDetailProps = {
  record: AudioRecord;
  action?: HistoryAction;
  notice?: Notice;
  statusChecked: boolean;
};

function HistoryDetail({
  record, action, notice, statusChecked,
}: HistoryDetailProps) {
  const recordedAt = new Date(record.createdAt).toLocaleString("zh-CN", {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
  });

  return (
    <article className="history-detail" aria-labelledby="history-record-title">
      <header className="history-detail-header">
        <Typography.Title level={3} id="history-record-title">{record.title}</Typography.Title>
        <Typography.Text type="secondary">
          记录时间 · <time dateTime={new Date(record.createdAt).toISOString()}>{recordedAt}</time>
        </Typography.Text>
      </header>
      <RecordNotifications fileExists={record.fileExists} notice={notice} />
      <div className={`history-detail-grid${record.kind === "edit" ? " is-edit" : ""}`}>
        {record.kind === "speech" && <section className="history-metadata-panel" aria-labelledby="record-metadata-title">
          <Typography.Title level={4} id="record-metadata-title">配音信息</Typography.Title>
          <dl className="record-metadata">
            <div>
              <dt>音色</dt>
              <dd>{record.voice ?? "未记录"}</dd>
            </div>
            <div>
              <dt>生成模型</dt>
              <dd>{record.model ?? "未记录"}</dd>
            </div>
            <div className="record-style">
              <dt>朗读风格</dt>
              <dd>{record.style === null ? "未记录" : record.style || "未指定"}</dd>
            </div>
          </dl>
          <div className="record-original">
            <Typography.Title level={4}>原始文本</Typography.Title>
            {record.text === null ? (
              <Typography.Paragraph type="secondary">未记录原文</Typography.Paragraph>
            ) : (
              <Typography.Paragraph className="history-original-text">{record.text}</Typography.Paragraph>
            )}
          </div>
        </section>}
        <section className="preview-panel history-audio-panel" aria-labelledby="history-player-title">
          <Typography.Title level={4} id="history-player-title">音频回听</Typography.Title>
          {statusChecked ? (
            <AudioPreview
              key={`${record.id}:${record.path}:${record.fileExists}`}
              audio={{
                kind: "saved",
                fileName: record.fileName,
                path: record.path,
                fileExists: record.fileExists,
                url: record.fileExists ? convertFileSrc(record.path) : "",
              }}
            />
          ) : (
            <div className="history-status-check" role="status">
              {action === "refresh" && <Spin size="small" />}
              <Typography.Text type="secondary">
                {action === "refresh" ? "正在检查音频文件…" : "请刷新状态后播放或导出音频。"}
              </Typography.Text>
            </div>
          )}
        </section>
      </div>
    </article>
  );
}

export default HistoryDetail;
