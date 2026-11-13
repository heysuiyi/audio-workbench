import { useCallback, useEffect, useRef, useState } from "react";
import type { Notice } from "../../../shared/types";

export interface RecordNotificationsController {
  notices: Record<string, Notice | undefined>;
  setNotice: (id: string, notice: Notice) => void;
  clearNotice: (id: string) => void;
}

export function useRecordNotifications(): RecordNotificationsController {
  const [notices, setNotices] = useState<Record<string, Notice | undefined>>({});
  const mounted = useRef(false);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const setNotice = useCallback((id: string, notice: Notice): void => {
    if (!mounted.current) return;
    setNotices((current) => ({ ...current, [id]: notice }));
  }, []);

  const clearNotice = useCallback((id: string): void => {
    if (!mounted.current) return;
    setNotices((current) => {
      if (current[id] === undefined) return current;
      const next = { ...current };
      delete next[id];
      return next;
    });
  }, []);

  return { notices, setNotice, clearNotice };
}
