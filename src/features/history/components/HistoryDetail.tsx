import { useCallback, useRef, useState } from "react";
import { AimOutlined, InfoCircleOutlined } from "@ant-design/icons";
import { Button, Popover, Spin, Tooltip, Typography } from "antd";
import { convertFileSrc } from "@tauri-apps/api/core";
import AudioPreview from "../../../shared/audio/AudioPreview";
import PlaybackDock from "../../../shared/audio/PlaybackDock";
import VinylRecord from "../../../shared/audio/VinylRecord";
import RecordNotifications from "./RecordNotifications";
import SentenceTranscript from "./SentenceTranscript";
import SpeechAlignmentControl from "./SpeechAlignmentControl";
import { useSpeechAlignment } from "../hooks/useSpeechAlignment";
import { activeSentenceIndex } from "../alignment";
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
  const [transportTarget, setTransportTarget] = useState<HTMLDivElement | null>(null);
  const [notificationTarget, setNotificationTarget] = useState<HTMLDivElement | null>(null);
  const seekRef = useRef<((seconds: number) => void) | null>(null);
  const [position, setPosition] = useState(0);
  const [follow, setFollow] = useState(true);
  const alignment = useSpeechAlignment(record, statusChecked);
  const snapshot = alignment.snapshot;
  const ready = snapshot?.status === "ready";
  let activeIndex = ready ? activeSentenceIndex(snapshot.segments, position) : -1;
  // The actual audio end may follow a final silence. Keep the last played sentence only at EOF.
  if (ready && activeIndex < 0 && snapshot.duration !== null && position >= snapshot.duration) {
    for (let index = snapshot.segments.length - 1; index >= 0; index--) {
      if (snapshot.segments[index].start !== null && snapshot.segments[index].end !== null) {
        activeIndex = index;
        break;
      }
    }
  }
  const registerSeek = useCallback((seek: ((seconds: number) => void) | null) => {
    seekRef.current = seek;
  }, []);
  const seekToSentence = useCallback((seconds: number) => seekRef.current?.(seconds), []);
  const playbackActions = (
        <div className="history-playback-actions">
          {ready && <Tooltip title={follow ? "关闭跟随播放" : "开启跟随播放"}>
            <Button type="text" className={follow ? "is-active" : undefined} aria-label="跟随播放"
              aria-pressed={follow} icon={<AimOutlined />} onClick={() => setFollow((value) => !value)} />
          </Tooltip>}
          {alignment.enabled && !ready && <div className="history-alignment-control" aria-live="polite">
            <SpeechAlignmentControl key={record.id} snapshot={snapshot} loading={alignment.loading} pending={alignment.pending}
              onStart={alignment.start} onCancel={alignment.cancel} />
          </div>}
          {record.kind === "speech" && <Popover trigger="click" placement="topRight" title="配音信息" content={
            <dl className="record-metadata">
              <div><dt>音色</dt><dd>{record.voice ?? "未记录"}</dd></div>
              <div><dt>生成模型</dt><dd>{record.model ?? "未记录"}</dd></div>
              <div className="record-style"><dt>朗读风格</dt><dd>{record.style === null ? "未记录" : record.style || "未指定"}</dd></div>
            </dl>
          }>
            <Button type="text" aria-label="配音信息" title="配音信息" icon={<InfoCircleOutlined />} />
          </Popover>}
        </div>
  );

  return (
    <article className="history-detail" aria-label={record.title}>
      <div className="history-listening-stage">
        <section className="preview-panel history-audio-panel" aria-label="音频回听">
          {statusChecked ? (
            <AudioPreview
              key={`${record.id}:${record.path}:${record.fileExists}`}
              audio={{
                kind: "saved",
                fileName: record.fileName,
                title: record.title,
                description: record.voice ?? undefined,
                path: record.path,
                fileExists: record.fileExists,
                url: record.fileExists ? convertFileSrc(record.path) : "",
              }}
              transportTarget={transportTarget}
              notificationTarget={notificationTarget}
              onPositionChange={setPosition}
              onSeekReady={registerSeek}
              playbackActions={playbackActions}
            />
          ) : <VinylRecord />}
        </section>
        <section className="history-transcript" aria-label={record.kind === "speech" ? "配音原文" : "成品信息"}>
          {record.kind === "speech" ? (
            <>
              {ready ? (
                <SentenceTranscript segments={snapshot.segments} activeIndex={activeIndex} onSeek={seekToSentence} follow={follow} />
              ) : (
                <div className="history-original-scroll" tabIndex={0} aria-label="原始文本">
                  <Typography.Paragraph className="history-original-text" type={record.text === null ? "secondary" : undefined}>
                    {record.text ?? "未记录原文"}
                  </Typography.Paragraph>
                </div>
              )}
            </>
          ) : (
            <Typography.Paragraph type="secondary" className="history-edit-description">已保存的编辑成品，可在下方播放回听。</Typography.Paragraph>
          )}
        </section>
      </div>
      <div className="history-feedback" aria-live="polite">
        <RecordNotifications notice={notice} />
        <div ref={setNotificationTarget} />
        {alignment.notice && <div className="history-alignment-notice" role="status">{alignment.notice}</div>}
        {!statusChecked && <div className="history-status-check" role="status">
          {action === "refresh" && <Spin size="small" />}
          <Typography.Text type="secondary">
            {action === "refresh" ? "正在检查音频文件…" : "请刷新状态后播放或导出音频。"}
          </Typography.Text>
        </div>}
      </div>
      <PlaybackDock className="speech-playback-dock history-playback-dock" ref={setTransportTarget} role="region" aria-label="播放控制" />
    </article>
  );
}

export default HistoryDetail;
