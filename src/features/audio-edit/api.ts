import { convertFileSrc, isTauri } from "@tauri-apps/api/core";
import { invokeCommand } from "../../shared/tauri/invoke";
import type { AudioEditPort, AudioImportResult, AudioSource, EditPreview, SavedAudioEdit } from "./types";

export function createAudioEditPort(): AudioEditPort {
  return {
    available: isTauri(),
    importFiles: () => invokeCommand<AudioImportResult>("import_edit_files"),
    importHistory: (kind, id) => invokeCommand<AudioSource>("import_history_audio", { kind, id }),
    releaseSource: (sourceId) => invokeCommand<void>("release_edit_source", { sourceId }),
    renderPreview: (clips) => invokeCommand<EditPreview>("render_edit_preview", { clips }),
    releasePreview: (previewId) => invokeCommand<void>("release_edit_preview", { previewId }),
    save: (clips) => invokeCommand<SavedAudioEdit>("save_audio_edit", { clips }),
    fileUrl: convertFileSrc,
  };
}
