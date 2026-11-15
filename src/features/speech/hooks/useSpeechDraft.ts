import { useCallback, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import type { SpeechDraft } from "../types";
import { DEFAULT_SPEECH_STYLE } from "../defaults";
import type { AudioRecord } from "../../history/types";

export type DraftFields = Partial<Pick<SpeechDraft, "text" | "voice" | "style">>;

export interface SpeechDraftController {
  draft: SpeechDraft;
  updateDraft: (changes: DraftFields) => void;
  reset: () => void;
  saveGenerated: (record: AudioRecord) => void;
  syncRecords: (records: AudioRecord[]) => void;
  removeRecord: (record: AudioRecord) => void;
}

function createDraft(): SpeechDraft {
  return { text: "", voice: "苏打", style: DEFAULT_SPEECH_STYLE, audio: null };
}

export function useSpeechDraft(): SpeechDraftController {
  const [draft, setDraft] = useState(createDraft);
  const updateDraft = useCallback((changes: DraftFields) => {
    setDraft((current) => ({ ...current, ...changes }));
  }, []);
  const reset = useCallback(() => {
    setDraft((current) => ({ ...current, text: "", audio: null }));
  }, []);

  const saveGenerated = useCallback((record: AudioRecord) => {
    const audio = {
      kind: "saved" as const,
      url: convertFileSrc(record.path),
      fileName: record.fileName,
      title: record.title,
      description: record.voice ?? undefined,
      path: record.path,
      fileExists: record.fileExists,
    };
    setDraft((current) => ({ ...current, audio }));
  }, []);

  const syncRecords = useCallback((records: AudioRecord[]) => {
    setDraft((current) => {
      const audio = current.audio;
      if (audio?.kind !== "saved") return current;
      const record = records.find((item) => item.path === audio.path);
      if (!record || (record.fileExists === audio.fileExists && record.title === audio.title)) return current;
      return {
        ...current,
        audio: {
          ...audio, title: record.title, description: record.voice ?? undefined,
          fileExists: record.fileExists, url: record.fileExists ? convertFileSrc(record.path) : "",
        },
      };
    });
  }, []);

  const removeRecord = useCallback((record: AudioRecord) => {
    setDraft((current) => current.audio?.kind === "saved" && current.audio.path === record.path
      ? { ...current, audio: null }
      : current);
  }, []);

  return { draft, updateDraft, reset, saveGenerated, syncRecords, removeRecord };
}
