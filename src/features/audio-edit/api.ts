import { convertFileSrc, isTauri } from "@tauri-apps/api/core";
import { invokeCommand } from "../../shared/tauri/invoke";
import type { AudioAnalysis, AudioEditPort, AudioImportResult, AudioSource, EditPreview, SavedAudioEdit, ProjectSummary, OpenProject } from "./types";

export function createAudioEditPort(): AudioEditPort {
  return {
    available: isTauri(),
    importFiles: () => invokeCommand<AudioImportResult>("import_edit_files"),
    importHistory: (kind, id) => invokeCommand<AudioSource>("import_history_audio", { kind, id }),
    releaseSource: (sourceId) => invokeCommand<void>("release_edit_source", { sourceId }),
    renderPreview: (clips, range) => invokeCommand<EditPreview>("render_edit_preview", { clips, range: range ?? null }),
    analyze: (clips) => invokeCommand<AudioAnalysis>("analyze_audio_edit", { clips }),
    releasePreview: (previewId) => invokeCommand<void>("release_edit_preview", { previewId }),
    save: (clips) => invokeCommand<SavedAudioEdit>("save_audio_edit", { clips }),
    fileUrl: convertFileSrc,
    listProjects: () => invokeCommand<ProjectSummary[]>("list_edit_projects"),
    saveProject: (request) => invokeCommand<ProjectSummary>("save_edit_project", { request }),
    openProject: (id) => invokeCommand<OpenProject>("open_edit_project", { id }),
    relinkSource: (id, assetId) => invokeCommand<AudioSource | null>("relink_edit_project_source", { id, assetId }),
    exportAudio: (id) => invokeCommand<string | null>("export_audio_record", { kind: "edit", id }),
  };
}
