import { useEffect, useRef, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { errorMessage, isCancelled } from "../../../shared/errors/appError";
import {
  acknowledgeSpeechAudio,
  cancelSpeech,
  generateSpeech,
  generateSpeechStream,
  getTtsStatus,
} from "../api";
import type { SpeechGenerationInput, SpeechGenerationMode } from "../types";
import { PcmPlayer, type PcmPlaybackSnapshot } from "../../../shared/audio/PcmPlayer";
import type { AudioRecord } from "../../history/types";

export type SpeechConfiguration = "checking" | "configured" | "missing" | "browser" | "error";
export type SpeechGenerationPhase = "idle" | "requesting" | "streaming" | "saving" | "completed" | "cancelled" | "failed";

export interface SpeechGenerationView {
  configuration: SpeechConfiguration;
  generating: boolean;
  generationMode: SpeechGenerationMode | null;
  phase: SpeechGenerationPhase;
  generationError: string;
  canCancel: boolean;
  cancelling: boolean;
  cancelGeneration: () => Promise<boolean>;
  playback: PcmPlaybackSnapshot | null;
  receivedSeconds: number;
  stopPreview: () => void;
  volume: number;
  muted: boolean;
  setVolume: (value: number) => void;
  setMuted: (value: boolean) => void;
}

export interface SpeechGenerationController extends SpeechGenerationView {
  generate: (input: SpeechGenerationInput, mode: SpeechGenerationMode) => Promise<AudioRecord | null>;
  canNavigate: () => boolean;
  reset: () => void;
}

type GenerationSession = {
  mode: SpeechGenerationMode;
  phase: SpeechGenerationPhase;
  player: PcmPlayer | null;
  taskId: string | null;
  taskIdReady: Promise<string | null>;
  resolveTaskId: (taskId: string | null) => void;
  audioQueue: Promise<void>;
  sequence: number;
  receivedSeconds: number;
  previewStopped: boolean;
  nativeSettled: boolean;
  cancelRequested: boolean;
  cancelAccepted: boolean;
  cancelPromise: Promise<boolean> | null;
  error: string;
};

const GENERATION_ERROR_FALLBACK = "生成失败，请检查 MiMo 服务配置及网络连接。";

function createSession(mode: SpeechGenerationMode): GenerationSession {
  let resolveTaskId!: (taskId: string | null) => void;
  const taskIdReady = new Promise<string | null>((resolve) => { resolveTaskId = resolve; });
  return {
    mode,
    phase: "requesting",
    player: null,
    taskId: null,
    taskIdReady,
    resolveTaskId,
    audioQueue: Promise.resolve(),
    sequence: 0,
    receivedSeconds: 0,
    previewStopped: false,
    nativeSettled: false,
    cancelRequested: false,
    cancelAccepted: false,
    cancelPromise: null,
    error: "",
  };
}

export function useSpeechGeneration(): SpeechGenerationController {
  const [configuration, setConfiguration] = useState<SpeechConfiguration>("checking");
  const [generating, setGenerating] = useState(false);
  const [generationMode, setGenerationMode] = useState<SpeechGenerationMode | null>(null);
  const [phase, setPhase] = useState<SpeechGenerationPhase>("idle");
  const [generationError, setGenerationError] = useState("");
  const [canCancel, setCanCancel] = useState(false);
  const [cancelling, setCancelling] = useState(false);
  const [playback, setPlayback] = useState<PcmPlaybackSnapshot | null>(null);
  const [receivedSeconds, setReceivedSeconds] = useState(0);
  const [volume, setVolumeState] = useState(0.8);
  const [muted, setMutedState] = useState(false);
  const volumeRef = useRef(0.8);
  const mutedRef = useRef(false);
  const mounted = useRef(false);
  const requestInFlight = useRef(false);
  const activeSession = useRef<GenerationSession | null>(null);

  function isCurrent(session: GenerationSession): boolean {
    return mounted.current && activeSession.current === session;
  }

  function cancelSession(session: GenerationSession): Promise<boolean> {
    session.cancelRequested = true;
    session.previewStopped = true;
    session.player?.stop();
    if (session.cancelPromise) return session.cancelPromise;
    if (isCurrent(session)) {
      setCancelling(true);
      setCanCancel(false);
    }
    session.cancelPromise = session.taskIdReady
      .then((taskId) => taskId && !session.nativeSettled ? cancelSpeech(taskId) : false)
      .then((accepted) => {
        session.cancelAccepted = accepted;
        if (accepted && !session.nativeSettled) {
          session.phase = "cancelled";
          if (isCurrent(session)) setPhase("cancelled");
        }
        return accepted;
      })
      .catch((error: unknown) => {
        if (isCurrent(session)) {
          setGenerationError(session.error || `取消生成失败：${errorMessage(error, GENERATION_ERROR_FALLBACK)}`);
        }
        return false;
      })
      .finally(() => {
        if (isCurrent(session)) setCancelling(false);
      });
    return session.cancelPromise;
  }

  function failPreview(session: GenerationSession, error: unknown): void {
    if (session.error || session.nativeSettled) return;
    session.error = errorMessage(error, GENERATION_ERROR_FALLBACK);
    if (isCurrent(session)) setGenerationError(session.error);
    void cancelSession(session);
  }

  useEffect(() => {
    let active = true;
    mounted.current = true;

    if (!isTauri()) {
      setConfiguration("browser");
    } else {
      getTtsStatus()
        .then((status) => {
          if (active) setConfiguration(status.configured ? "configured" : "missing");
        })
        .catch(() => {
          if (active) setConfiguration("error");
        });
    }

    return () => {
      active = false;
      mounted.current = false;
      const session = activeSession.current;
      activeSession.current = null;
      if (session) {
        session.player?.stop();
        if (!session.nativeSettled && session.mode === "stream") void cancelSession(session);
      }
    };
  }, []);

  async function generate(
    input: SpeechGenerationInput,
    mode: SpeechGenerationMode,
  ): Promise<AudioRecord | null> {
    const text = input.text.trim();
    if (!mounted.current || requestInFlight.current || configuration !== "configured" || !text) {
      return null;
    }

    requestInFlight.current = true;
    activeSession.current?.player?.stop();
    const session = createSession(mode);
    activeSession.current = session;
    setGenerating(true);
    setGenerationMode(mode);
    setPhase("requesting");
    setGenerationError("");
    setCanCancel(false);
    setCancelling(false);
    setPlayback(null);
    setReceivedSeconds(0);
    const request = { text, voice: input.voice, style: input.style?.trim() ?? "" };

    try {
      let record: AudioRecord;
      if (mode === "stream") {
        session.player = new PcmPlayer((snapshot) => {
          if (isCurrent(session)) setPlayback(snapshot);
        });
        session.player.setVolume(volumeRef.current, mutedRef.current);
        // resume() runs in the original click's user activation, not after IPC.
        await session.player.start();
        if (!isCurrent(session)) return null;
        record = await generateSpeechStream(request, {
          onEvent: (event) => {
            if (session.nativeSettled) return;
            if (session.taskId !== null && session.taskId !== event.taskId) {
              failPreview(session, new Error("实时语音任务标识不一致。"));
              return;
            }
            session.taskId = event.taskId;
            session.resolveTaskId(event.taskId);
            if (session.cancelAccepted) return;
            session.phase = event.phase;
            if (isCurrent(session)) {
              setPhase(event.phase);
              setCanCancel(event.phase !== "saving" && !session.cancelRequested);
            }
          },
          onAudio: (pcm) => {
            if (session.nativeSettled) return;
            const sequence = ++session.sequence;
            session.receivedSeconds += pcm.byteLength / (24_000 * 2);
            if (isCurrent(session)) setReceivedSeconds(session.receivedSeconds);
            // The two channels can arrive in either order. Keep packet 1 until
            // requesting supplies the task id, then enqueue and ACK serially.
            session.audioQueue = session.audioQueue.then(async () => {
              const taskId = await session.taskIdReady;
              if (!taskId || session.nativeSettled) return;
              if (isCurrent(session) && !session.previewStopped && !session.cancelRequested) {
                await session.player!.enqueue(pcm);
              }
              // A stopped preview deliberately drops packets but still ACKs:
              // model generation and its pending WAV must keep moving.
              if (!session.nativeSettled && !session.cancelAccepted) {
                try {
                  await acknowledgeSpeechAudio(taskId, sequence);
                } catch (error) {
                  // Accepted cancellation can remove the native task before an
                  // in-flight ACK resolves; that is not a preview failure.
                  if (session.cancelRequested && await session.cancelPromise) return;
                  throw error;
                }
              }
            }).catch((error: unknown) => failPreview(session, error));
          },
        });
        await session.audioQueue;
        session.player.finish();
      } else {
        record = await generateSpeech(request);
      }
      session.phase = "completed";
      if (isCurrent(session)) setPhase("completed");
      return isCurrent(session) && !session.cancelAccepted ? record : null;
    } catch (error) {
      const cancelled = isCancelled(error) || session.cancelAccepted;
      session.phase = session.error || !cancelled ? "failed" : "cancelled";
      session.player?.stop();
      if (isCurrent(session)) {
        setPhase(session.phase);
        setGenerationError(session.error || (cancelled ? "" : errorMessage(error, GENERATION_ERROR_FALLBACK)));
      }
      return null;
    } finally {
      session.nativeSettled = true;
      session.resolveTaskId(null);
      if (activeSession.current === session) {
        requestInFlight.current = false;
        if (mounted.current) {
          setGenerating(false);
          setCanCancel(false);
          setCancelling(false);
        }
      }
    }
  }

  function stopPreview(): void {
    const session = activeSession.current;
    if (!session) return;
    session.previewStopped = true;
    session.player?.stop();
  }

  async function cancelGeneration(): Promise<boolean> {
    const session = activeSession.current;
    if (!session || session.mode !== "stream" || session.nativeSettled || !session.taskId
      || session.phase === "saving") return false;
    return cancelSession(session);
  }

  function setVolume(value: number): void {
    volumeRef.current = Math.min(1, Math.max(0, value));
    setVolumeState(volumeRef.current);
    activeSession.current?.player?.setVolume(volumeRef.current, mutedRef.current);
  }

  function setMuted(value: boolean): void {
    mutedRef.current = value;
    setMutedState(value);
    activeSession.current?.player?.setVolume(volumeRef.current, value);
  }

  function canNavigate(): boolean {
    return !requestInFlight.current;
  }

  function reset(): void {
    if (requestInFlight.current) return;
    const session = activeSession.current;
    activeSession.current = null;
    session?.player?.stop();
    setGenerationMode(null);
    setPhase("idle");
    setGenerationError("");
    setCanCancel(false);
    setCancelling(false);
    setPlayback(null);
    setReceivedSeconds(0);
  }

  return {
    configuration, generating, generationMode, phase, generationError, generate, canNavigate, reset,
    canCancel, cancelling, cancelGeneration, playback, receivedSeconds, stopPreview,
    volume, muted, setVolume, setMuted,
  };
}
