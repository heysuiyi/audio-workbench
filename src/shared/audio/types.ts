export type PreviewAudio =
  | { kind: "saved"; fileName: string; url: string; path: string; fileExists: boolean; title?: string; description?: string }
  | { kind: "local"; fileName: string; url: string; title?: string; description?: string };
