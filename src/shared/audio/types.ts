export type PreviewAudio =
  | { kind: "saved"; fileName: string; url: string; path: string; fileExists: boolean }
  | { kind: "local"; fileName: string; url: string };
