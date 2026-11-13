import { convertFileSrc, invoke, isTauri } from "@tauri-apps/api/core";
import type { AudioEditPort, AudioImportResult, AudioSource, EditPreview, SavedAudioEdit } from "../editor/types";

export function createAudioEditPort(): AudioEditPort {
  return {
    available: isTauri(),
    importFiles: () => invoke<AudioImportResult>("import_edit_files"),
    importHistory: (kind, id) => invoke<AudioSource>("import_history_audio", { kind, id }),
    releaseSource: (sourceId) => invoke<void>("release_edit_source", { sourceId }),
    renderPreview: (clips) => invoke<EditPreview>("render_edit_preview", { clips }),
    releasePreview: (previewId) => invoke<void>("release_edit_preview", { previewId }),
    save: (clips) => invoke<SavedAudioEdit>("save_audio_edit", { clips }),
    fileUrl: convertFileSrc,
  };
}
