import type { PreviewAudio } from "../../shared/audio/types";

export interface SpeechDraft {
  text: string;
  voice: string;
  style: string;
  audio: PreviewAudio | null;
}

export interface TtsStatus {
  configured: boolean;
}

export interface SpeechGenerationInput {
  text: string;
  voice: string;
  style?: string;
}

export type SpeechGenerationMode = "stream" | "batch";

export interface SpeechStreamEvent {
  taskId: string;
  phase: "requesting" | "streaming" | "saving";
}

export interface SpeechStreamHandlers {
  onAudio: (pcm: ArrayBuffer) => void;
  onEvent: (event: SpeechStreamEvent) => void;
}
