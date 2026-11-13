import { useCallback, useEffect, useRef, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { normalizeAppError } from "../../../shared/errors/appError";
import { cancelSpeechAlignment, getSpeechAlignment, startSpeechAlignment } from "../api";
import type { AudioRecord, SpeechAlignmentSnapshot } from "../types";

type RequestAction = "get" | "start" | "cancel";
type AlignmentView = {
  id: string;
  snapshot: SpeechAlignmentSnapshot | null;
  loading: boolean;
  pending: boolean;
  notice: string;
};
type AlignmentSession = { request: (action: RequestAction) => void };

export function useSpeechAlignment(record: AudioRecord, statusChecked: boolean) {
  const enabled = statusChecked && record.kind === "speech" && record.fileExists
    && !!record.text?.trim() && isTauri();
  const sessionRef = useRef<AlignmentSession | null>(null);
  const [view, setView] = useState<AlignmentView>({
    id: record.id, snapshot: null, loading: enabled, pending: false, notice: "",
  });

  useEffect(() => {
    const id = record.id;
    setView({ id, snapshot: null, loading: enabled, pending: false, notice: "" });
    if (!enabled) return;
    let disposed = false;
    let token = 0;
    let timer: number | undefined;
    let chain = Promise.resolve();
    let actionPending = false;
    const session: AlignmentSession = {
      request(action) {
        if (disposed || (action !== "get" && actionPending)) return;
        const requestToken = ++token;
        clearTimeout(timer);
        if (action !== "get") actionPending = true;
        setView((previous) => ({ ...previous, pending: action !== "get", notice: "" }));
        // Serialize both polling and user actions; a superseded response cannot publish or reschedule.
        chain = chain.then(async () => {
          if (disposed || requestToken !== token) return;
          let snapshot: SpeechAlignmentSnapshot;
          let notice = "";
          try {
            if (action === "cancel") {
              await cancelSpeechAlignment(id);
              notice = "已取消时间轴分析";
            }
            snapshot = action === "start" ? await startSpeechAlignment(id) : await getSpeechAlignment(id);
            if (snapshot.id !== id) throw new Error("Mismatched alignment response");
          } catch (error) {
            const safeError = normalizeAppError(error);
            snapshot = {
              id, status: "failed", segments: [], duration: null,
              error: safeError.code === "cancelled"
                ? { code: "cancelled", message: "已取消时间轴分析" } : safeError,
            };
          }
          if (disposed || requestToken !== token) return;
          actionPending = false;
          setView({ id, snapshot, loading: false, pending: false, notice });
          if (snapshot.status === "queued" || snapshot.status === "running") {
            timer = window.setTimeout(() => session.request("get"), 500);
          }
        });
      },
    };
    sessionRef.current = session;
    session.request("get");
    return () => {
      disposed = true;
      ++token;
      clearTimeout(timer);
      if (sessionRef.current === session) sessionRef.current = null;
      // Leaving the detail only stops polling, never the user's background analysis.
    };
  }, [record.id, record.path, record.text, enabled]);

  const start = useCallback(() => sessionRef.current?.request("start"), []);
  const cancel = useCallback(() => sessionRef.current?.request("cancel"), []);
  const current = view.id === record.id && enabled;
  return {
    enabled,
    snapshot: current ? view.snapshot : null,
    loading: enabled && (!current || view.loading),
    pending: current && view.pending,
    notice: current ? view.notice : "",
    start,
    cancel,
  };
}
