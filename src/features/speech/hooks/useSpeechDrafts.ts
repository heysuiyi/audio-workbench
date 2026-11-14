import { useCallback, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import type { SpeechDraft, SpeechGenerationMode } from "../types";
import { DEFAULT_SPEECH_STYLE } from "../defaults";
import type { AudioRecord } from "../../history/types";

export type DraftFields = Partial<Pick<SpeechDraft, "text" | "voice" | "style">>;

export interface SpeechDraftController {
  drafts: Record<SpeechGenerationMode, SpeechDraft>;
  updateDraft: (mode: SpeechGenerationMode, changes: DraftFields) => void;
  saveGenerated: (mode: SpeechGenerationMode, record: AudioRecord) => void;
  syncRecords: (records: AudioRecord[]) => void;
  removeRecord: (record: AudioRecord) => void;
}

function createDraft(): SpeechDraft {
  return { text: "", voice: "苏打", style: DEFAULT_SPEECH_STYLE, audio: null };
}

export function useSpeechDrafts(): SpeechDraftController {
  const [drafts, setDrafts] = useState<Record<SpeechGenerationMode, SpeechDraft>>(() => ({
    batch: createDraft(),
    stream: createDraft(),
  }));
  const updateDraft = useCallback((mode: SpeechGenerationMode, changes: DraftFields) => {
    setDrafts((current) => ({ ...current, [mode]: { ...current[mode], ...changes } }));
  }, []);

  const saveGenerated = useCallback((mode: SpeechGenerationMode, record: AudioRecord) => {
    const audio = {
      kind: "saved" as const,
      url: convertFileSrc(record.path),
      fileName: record.fileName,
      title: record.title,
      description: record.voice ?? undefined,
      path: record.path,
      fileExists: record.fileExists,
    };
    setDrafts((current) => ({ ...current, [mode]: { ...current[mode], audio } }));
  }, []);

  const syncRecords = useCallback((records: AudioRecord[]) => {
    setDrafts((current) => {
      let next = current;
      for (const mode of ["batch", "stream"] as const) {
        const audio = current[mode].audio;
        if (audio?.kind !== "saved") continue;
        const record = records.find((item) => item.path === audio.path);
        if (!record || (record.fileExists === audio.fileExists && record.title === audio.title)) continue;
        next = {
          ...next,
          [mode]: {
            ...current[mode],
            audio: {
              ...audio, title: record.title, description: record.voice ?? undefined,
              fileExists: record.fileExists, url: record.fileExists ? convertFileSrc(record.path) : "",
            },
          },
        };
      }
      return next;
    });
  }, []);

  const removeRecord = useCallback((record: AudioRecord) => {
    setDrafts((current) => {
      let next = current;
      for (const mode of ["batch", "stream"] as const) {
        const audio = current[mode].audio;
        if (audio?.kind === "saved" && audio.path === record.path) {
          next = { ...next, [mode]: { ...current[mode], audio: null } };
        }
      }
      return next;
    });
  }, []);

  return { drafts, updateDraft, saveGenerated, syncRecords, removeRecord };
}
