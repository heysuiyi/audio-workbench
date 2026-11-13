import { useCallback, useEffect, useRef, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import {
  deleteAudioRecord,
  exportAudioRecord,
  getAudioRecord,
  listEditHistory,
  listSpeechHistory,
  renameAudioRecord,
} from "../api/speech";
import type { AudioRecord, AudioRecordKind, HistoryAction, HistoryLoadState, Notice } from "../types";
import { useRecordNotifications } from "./useRecordNotifications";

export interface AudioHistoryOptions {
  onRecordsChanged?: (records: AudioRecord[]) => void;
  onDeleted?: (record: AudioRecord) => void;
  beforeDelete?: (record: AudioRecord) => void;
}

export interface AudioHistoryController {
  records: AudioRecord[];
  state: HistoryLoadState;
  error: string;
  selectedId: string | null;
  selectedRecord: AudioRecord | undefined;
  checkedRecordId: string | null;
  actions: Record<string, HistoryAction | undefined>;
  notices: Record<string, Notice | undefined>;
  selectRecord: (id: string | null) => void;
  reload: () => void;
  addRecord: (record: AudioRecord) => void;
  refreshRecord: (id: string) => Promise<boolean>;
  renameRecord: (id: string, title: string) => Promise<boolean>;
  exportRecord: (id: string) => Promise<void>;
  deleteRecord: (record: AudioRecord) => Promise<boolean>;
}

function errorMessage(error: unknown): string {
  return typeof error === "string" ? error : error instanceof Error ? error.message : "操作失败，请重试。";
}

export function useAudioHistory(kind: AudioRecordKind, options?: AudioHistoryOptions): AudioHistoryController {
  const [records, setRecords] = useState<AudioRecord[]>([]);
  const [state, setState] = useState<HistoryLoadState>("loading");
  const [error, setError] = useState("");
  const [loadAttempt, setLoadAttempt] = useState(0);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [checkedRecordId, setCheckedRecordId] = useState<string | null>(null);
  const [actions, setActions] = useState<Record<string, HistoryAction | undefined>>({});
  const { notices, setNotice, clearNotice } = useRecordNotifications();
  const callbacks = useRef(options);
  const mounted = useRef(false);
  const selectedIdRef = useRef<string | null>(null);
  const checkedRecordIdRef = useRef<string | null>(null);
  const actionLocks = useRef(new Map<string, HistoryAction>());
  const revision = useRef(0);
  const reloadPending = useRef(true);
  const deletedIds = useRef(new Set<string>());
  callbacks.current = options;

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const applyRecord = useCallback((record: AudioRecord): boolean => {
    if (record.kind !== kind || !mounted.current || deletedIds.current.has(record.id)) return false;
    revision.current += 1;
    setRecords((current) => {
      if (!current.some((item) => item.id === record.id)) return current;
      return current.map((item) => item.id === record.id ? record : item);
    });
    callbacks.current?.onRecordsChanged?.([record]);
    return true;
  }, [kind]);

  const beginRecordAction = useCallback((id: string, action: HistoryAction): boolean => {
    if (!mounted.current || actionLocks.current.has(id) || deletedIds.current.has(id)) return false;
    actionLocks.current.set(id, action);
    setActions((current) => ({ ...current, [id]: action }));
    clearNotice(id);
    return true;
  }, [clearNotice]);

  const finishRecordAction = useCallback((id: string): void => {
    actionLocks.current.delete(id);
    if (mounted.current) setActions((current) => ({ ...current, [id]: undefined }));
  }, []);

  const readCurrentRecord = useCallback(async (id: string): Promise<boolean> => {
    while (mounted.current && !deletedIds.current.has(id)) {
      const startedAtRevision = revision.current;
      const record = await getAudioRecord(kind, id);
      if (!mounted.current || deletedIds.current.has(id)) return false;
      // A list or another record update makes this native snapshot stale.
      if (startedAtRevision !== revision.current) continue;
      if (!applyRecord(record) || !mounted.current) return false;
      if (selectedIdRef.current === id) {
        checkedRecordIdRef.current = id;
        setCheckedRecordId(id);
      }
      return true;
    }
    return false;
  }, [applyRecord, kind]);

  const refreshRecord = useCallback(async (id: string): Promise<boolean> => {
    if (!beginRecordAction(id, "refresh")) return false;
    try {
      return await readCurrentRecord(id);
    } catch (error: unknown) {
      setNotice(id, { type: "error", message: `无法刷新记录：${errorMessage(error)}` });
      return false;
    } finally {
      finishRecordAction(id);
    }
  }, [beginRecordAction, finishRecordAction, readCurrentRecord, setNotice]);

  const finishMutation = useCallback((id: string): void => {
    finishRecordAction(id);
    // Selecting a record while its mutation is pending still requires a fresh read.
    if (mounted.current && selectedIdRef.current === id && checkedRecordIdRef.current !== id) {
      void refreshRecord(id);
    }
  }, [finishRecordAction, refreshRecord]);

  const refreshAfterFailure = useCallback(async (id: string, error: unknown): Promise<void> => {
    if (!mounted.current) return;
    let message = errorMessage(error);
    try {
      await readCurrentRecord(id);
    } catch (refreshError: unknown) {
      message += `\n刷新文件状态失败：${errorMessage(refreshError)}`;
    }
    setNotice(id, { type: "error", message });
  }, [readCurrentRecord, setNotice]);

  const selectRecord = useCallback((id: string | null): void => {
    if (!mounted.current) return;
    const previousId = selectedIdRef.current;
    selectedIdRef.current = id;
    if (id !== previousId) {
      checkedRecordIdRef.current = null;
      setCheckedRecordId(null);
    } else if (id !== null) {
      void refreshRecord(id);
    }
    setSelectedId(id);
  }, [refreshRecord]);

  const reload = useCallback((): void => {
    if (!mounted.current || reloadPending.current || !isTauri()) return;
    reloadPending.current = true;
    setLoadAttempt((attempt) => attempt + 1);
  }, []);

  const addRecord = useCallback((record: AudioRecord): void => {
    if (record.kind !== kind || !mounted.current || deletedIds.current.has(record.id)) return;
    revision.current += 1;
    setRecords((current) => [record, ...current.filter((item) => item.id !== record.id)]
      .sort((left, right) => right.createdAt - left.createdAt));
    setState("ready");
    setError("");
    callbacks.current?.onRecordsChanged?.([record]);
  }, [kind]);

  const renameRecord = useCallback(async (id: string, title: string): Promise<boolean> => {
    if (!beginRecordAction(id, "rename")) return false;
    try {
      const record = await renameAudioRecord(kind, id, title);
      if (!applyRecord(record) || !mounted.current) return false;
      setNotice(id, { type: "success", message: "已重命名。" });
      return true;
    } catch (error: unknown) {
      setNotice(id, { type: "error", message: `重命名失败：${errorMessage(error)}` });
      return false;
    } finally {
      finishMutation(id);
    }
  }, [applyRecord, beginRecordAction, finishMutation, kind, setNotice]);

  const exportRecord = useCallback(async (id: string): Promise<void> => {
    if (!beginRecordAction(id, "export")) return;
    try {
      const path = await exportAudioRecord(kind, id);
      if (path !== null) setNotice(id, { type: "success", message: `音频已导出至：\n${path}` });
    } catch (error: unknown) {
      await refreshAfterFailure(id, `导出失败：${errorMessage(error)}`);
    } finally {
      finishMutation(id);
    }
  }, [beginRecordAction, finishMutation, kind, refreshAfterFailure, setNotice]);

  const deleteRecord = useCallback(async (record: AudioRecord): Promise<boolean> => {
    const { id } = record;
    if (record.kind !== kind || !beginRecordAction(id, "delete")) return false;
    try {
      callbacks.current?.beforeDelete?.(record);
      await deleteAudioRecord(kind, id);
      if (!mounted.current) return false;
      deletedIds.current.add(id);
      revision.current += 1;
      setRecords((current) => current.filter((item) => item.id !== id));
      if (selectedIdRef.current === id) selectRecord(null);
      callbacks.current?.onDeleted?.(record);
      return true;
    } catch (error: unknown) {
      await refreshAfterFailure(id, `删除失败：${errorMessage(error)}`);
      return false;
    } finally {
      finishMutation(id);
    }
  }, [beginRecordAction, finishMutation, kind, refreshAfterFailure, selectRecord]);

  useEffect(() => {
    if (!isTauri()) {
      reloadPending.current = false;
      setState("browser");
      return;
    }

    let active = true;
    reloadPending.current = true;
    setState("loading");
    setError("");
    void (async () => {
      while (active) {
        const startedAtRevision = revision.current;
        try {
          const loadedRecords = await (kind === "speech" ? listSpeechHistory() : listEditHistory());
          if (!active) return;
          // Mutations and fresher record reads invalidate the complete list snapshot.
          if (startedAtRevision !== revision.current) continue;
          const currentRecords = loadedRecords.filter((record) => !deletedIds.current.has(record.id));
          revision.current += 1;
          setRecords(currentRecords);
          const currentId = selectedIdRef.current;
          if (currentId !== null && !currentRecords.some((record) => record.id === currentId)) {
            selectRecord(null);
          }
          setState("ready");
          callbacks.current?.onRecordsChanged?.(currentRecords);
          break;
        } catch (error: unknown) {
          if (!active) return;
          if (startedAtRevision !== revision.current) continue;
          setError(errorMessage(error));
          setState("error");
          break;
        }
      }
      if (active) reloadPending.current = false;
    })();
    return () => {
      active = false;
    };
  }, [kind, loadAttempt, selectRecord]);

  useEffect(() => {
    if (selectedId !== null) void refreshRecord(selectedId);
  }, [refreshRecord, selectedId]);

  return {
    records,
    state,
    error,
    selectedId,
    selectedRecord: records.find((record) => record.id === selectedId),
    checkedRecordId,
    actions,
    notices,
    selectRecord,
    reload,
    addRecord,
    refreshRecord,
    renameRecord,
    exportRecord,
    deleteRecord,
  };
}

