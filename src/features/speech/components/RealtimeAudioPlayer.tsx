import { createPortal } from "react-dom";
import { CustomerServiceOutlined, MutedOutlined, SoundOutlined, StopOutlined } from "@ant-design/icons";
import { Button, Slider, Tag, Typography } from "antd";
import type { PcmPlaybackSnapshot, PcmPlaybackState } from "../../../shared/audio/PcmPlayer";
import type { SpeechGenerationPhase } from "../hooks/useSpeechGeneration";
import VinylRecord from "../../../shared/audio/VinylRecord";

const playbackLabels: Record<PcmPlaybackState, string> = {
  waiting: "等待首段音频",
  playing: "正在实时试听",
  draining: "正在播放末尾音频",
  ended: "试听已结束",
  stopped: "试听已停止",
};

const generationLabels: Record<SpeechGenerationPhase, string> = {
  idle: "尚未开始",
  requesting: "正在请求 MiMo",
  streaming: "正在接收音频",
  saving: "正在保存",
  completed: "已保存",
  cancelled: "已取消，未保存",
  failed: "生成失败，未保存",
};

type RealtimeAudioPlayerProps = {
  playback: PcmPlaybackSnapshot;
  phase: SpeechGenerationPhase;
  receivedSeconds: number;
  volume: number;
  muted: boolean;
  generating: boolean;
  cancelling: boolean;
  onStop: () => void;
  onVolumeChange: (volume: number) => void;
  onMutedChange: (muted: boolean) => void;
  transportTarget?: HTMLElement | null;
};

function RealtimeAudioPlayer({
  playback, phase, receivedSeconds, volume, muted, generating, cancelling,
  onStop, onVolumeChange, onMutedChange, transportTarget,
}: RealtimeAudioPlayerProps) {
  const active = playback.state === "waiting" || playback.state === "playing" || playback.state === "draining";
  const transport = (
    <div className="realtime-transport">
      <div className="realtime-heading">
        <Typography.Text strong><CustomerServiceOutlined /> 实时试听</Typography.Text>
        <Tag bordered={false} color={active ? "processing" : "default"}>
          {playback.state === "waiting" && receivedSeconds > 0 ? "等待下一段音频" : playbackLabels[playback.state]}
        </Tag>
      </div>
      <Typography.Paragraph className="realtime-generation" aria-live="polite">
        {cancelling ? "正在取消生成…" : generationLabels[phase]}
      </Typography.Paragraph>
      <dl className="realtime-times">
        <div><dt>已接收</dt><dd>{receivedSeconds.toFixed(1)} 秒</dd></div>
        <div><dt>已试听</dt><dd>{playback.playedSeconds.toFixed(1)} 秒</dd></div>
        <div><dt>待播放</dt><dd>{playback.queuedSeconds.toFixed(1)} 秒</dd></div>
      </dl>
      <div className="realtime-volume">
        <Button
          type="text"
          icon={muted ? <MutedOutlined /> : <SoundOutlined />}
          aria-label={muted ? "取消静音" : "静音"}
          aria-pressed={muted}
          onClick={() => onMutedChange(!muted)}
        />
        <Slider
          min={0}
          max={100}
          value={Math.round(volume * 100)}
          onChange={(value) => onVolumeChange(value / 100)}
          tooltip={{ formatter: (value) => `${value}%` }}
          ariaLabelForHandle="实时试听音量"
        />
        <Button icon={<StopOutlined />} disabled={!active} onClick={onStop}>停止试听</Button>
      </div>
      <Typography.Text type="secondary" className="realtime-hint">
        {playback.state === "stopped" && generating
          ? "试听已停止，生成与保存继续。"
          : phase === "completed" && playback.state === "draining"
            ? "已保存，正在播完末尾音频。"
            : null}
      </Typography.Text>
    </div>
  );
  return (
    <section className="realtime-player" aria-label="实时音频试听">
      <VinylRecord playing={playback.state === "playing" || playback.state === "draining"} />
      {transportTarget ? createPortal(transport, transportTarget) : transport}
    </section>
  );
}

export default RealtimeAudioPlayer;
