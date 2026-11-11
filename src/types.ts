export interface SpeechRecord {
  id: string;
  title: string;
  createdAt: number;
  text: string | null;
  model: string | null;
  voice: string | null;
  style: string | null;
  path: string;
  fileName: string;
  fileExists: boolean;
}
