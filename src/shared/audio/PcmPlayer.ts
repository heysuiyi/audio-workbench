const SAMPLE_RATE = 24_000;
const MAX_PACKET_BYTES = 48_000;
const MAX_QUEUED_SECONDS = 3;
const SCHEDULE_LEAD_SECONDS = 0.03;

export type PcmPlaybackState = "waiting" | "playing" | "draining" | "ended" | "stopped";

export interface PcmPlaybackSnapshot {
  state: PcmPlaybackState;
  playedSeconds: number;
  queuedSeconds: number;
}

type ScheduledAudio = { start: number; duration: number };

export class PcmPlayer {
  private readonly context: AudioContext;
  private readonly gain: GainNode;
  private readonly sources = new Map<AudioBufferSourceNode, ScheduledAudio>();
  private readonly wakeups = new Set<() => void>();
  private readonly onChange: (snapshot: PcmPlaybackSnapshot) => void;
  private timer: number | undefined;
  private nextStart = 0;
  private completedSeconds = 0;
  private stoppedSeconds = 0;
  private stopped = false;
  private finished = false;

  constructor(onChange: (snapshot: PcmPlaybackSnapshot) => void) {
    this.onChange = onChange;
    this.context = new AudioContext();
    this.gain = this.context.createGain();
    this.gain.connect(this.context.destination);
  }

  // Call directly from the generate click, before awaiting the native request.
  async start(): Promise<void> {
    await this.context.resume();
    if (this.stopped) return;
    if (this.context.state !== "running") {
      throw new Error("无法启动实时音频播放，请检查系统音频设备。");
    }
    this.timer = window.setInterval(() => this.publish(), 100);
    this.publish();
  }

  setVolume(volume: number, muted: boolean): void {
    if (!this.stopped && this.context.state !== "closed") {
      this.gain.gain.value = muted ? 0 : Math.min(1, Math.max(0, volume));
    }
  }

  async enqueue(pcm: ArrayBuffer): Promise<void> {
    if (this.stopped) return;
    if (this.finished) throw new Error("实时音频已结束，不能继续接收数据。");
    if (!pcm.byteLength || pcm.byteLength % 2 !== 0 || pcm.byteLength > MAX_PACKET_BYTES) {
      throw new Error("收到无效的 PCM16 实时音频数据。");
    }
    const sampleCount = pcm.byteLength / 2;
    const duration = sampleCount / SAMPLE_RATE;
    while (!this.stopped) {
      if (this.context.state !== "running") {
        throw new Error("实时音频播放已被系统中断，请重新生成。");
      }
      const now = this.context.currentTime;
      const start = Math.max(this.nextStart, now + SCHEDULE_LEAD_SECONDS);
      const excess = start + duration - now - MAX_QUEUED_SECONDS;
      if (excess <= 0) break;
      await this.waitForSpace(Math.min(100, Math.max(10, excess * 1000)));
    }
    if (this.stopped) return;

    const buffer = this.context.createBuffer(1, sampleCount, SAMPLE_RATE);
    const samples = buffer.getChannelData(0);
    const view = new DataView(pcm);
    for (let index = 0; index < sampleCount; index += 1) {
      samples[index] = view.getInt16(index * 2, true) / 32768;
    }
    const source = this.context.createBufferSource();
    source.buffer = buffer;
    source.connect(this.gain);
    const start = Math.max(this.nextStart, this.context.currentTime + SCHEDULE_LEAD_SECONDS);
    source.onended = () => {
      const scheduled = this.sources.get(source);
      if (!scheduled) return;
      this.completedSeconds += scheduled.duration;
      this.sources.delete(source);
      source.disconnect();
      this.wakeWaiters();
      this.publish();
      this.closeIfDrained();
    };
    this.sources.set(source, { start, duration });
    try {
      source.start(start);
    } catch (error) {
      this.sources.delete(source);
      source.disconnect();
      throw error;
    }
    this.nextStart = start + duration;
    this.publish();
  }

  finish(): void {
    if (this.stopped) return;
    this.finished = true;
    this.publish();
    this.closeIfDrained();
  }

  stop(): void {
    if (this.stopped) return;
    this.stoppedSeconds = this.playedSeconds();
    this.stopped = true;
    this.clearTimer();
    for (const source of this.sources.keys()) {
      source.onended = null;
      source.stop();
      source.disconnect();
    }
    this.sources.clear();
    this.wakeWaiters();
    this.gain.disconnect();
    this.closeContext();
    this.publish();
  }

  snapshot(): PcmPlaybackSnapshot {
    const playedSeconds = this.stopped ? this.stoppedSeconds : this.playedSeconds();
    let queuedSeconds = 0;
    if (!this.stopped) {
      for (const scheduled of this.sources.values()) {
        queuedSeconds += scheduled.duration - Math.min(
          scheduled.duration,
          Math.max(0, this.context.currentTime - scheduled.start),
        );
      }
    }
    return {
      state: this.stopped ? "stopped"
        : this.finished ? this.sources.size ? "draining" : "ended"
          : this.sources.size ? "playing" : "waiting",
      playedSeconds,
      queuedSeconds,
    };
  }

  private playedSeconds(): number {
    let played = this.completedSeconds;
    for (const scheduled of this.sources.values()) {
      played += Math.min(scheduled.duration, Math.max(0, this.context.currentTime - scheduled.start));
    }
    return played;
  }

  private publish(): void {
    this.onChange(this.snapshot());
  }

  private waitForSpace(milliseconds: number): Promise<void> {
    return new Promise<void>((resolve) => {
      const wake = () => {
        clearTimeout(timer);
        this.wakeups.delete(wake);
        resolve();
      };
      const timer = setTimeout(wake, milliseconds);
      this.wakeups.add(wake);
    });
  }

  private wakeWaiters(): void {
    for (const wake of this.wakeups) wake();
  }

  private closeIfDrained(): void {
    if (!this.finished || this.sources.size || this.stopped) return;
    this.clearTimer();
    this.gain.disconnect();
    this.closeContext();
  }

  private clearTimer(): void {
    clearInterval(this.timer);
    this.timer = undefined;
  }

  private closeContext(): void {
    if (this.context.state !== "closed") void this.context.close().catch(() => undefined);
  }
}
