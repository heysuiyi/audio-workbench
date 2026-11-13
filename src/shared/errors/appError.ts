const ERROR_CODES = [
  "cancelled",
  "invalid_input",
  "record_not_found",
  "audio_not_found",
  "source_not_found",
  "preview_not_found",
  "session_closed",
  "unsafe_path",
  "file_access",
  "file_write",
  "file_cleanup",
  "export_failed",
  "database",
  "authentication",
  "permission_denied",
  "rate_limited",
  "network",
  "invalid_response",
  "unsupported_audio",
  "invalid_audio",
  "audio_limit_exceeded",
  "task_failed",
  "task_ended",
  "task_state",
  "audio_delivery",
  "dialog_failed",
  "configuration",
  "internal",
] as const;

export type ErrorCode = typeof ERROR_CODES[number];

export interface AppErrorPayload {
  code: ErrorCode;
  message: string;
}

const errorCodes: ReadonlySet<string> = new Set(ERROR_CODES);
const DEFAULT_ERROR_MESSAGE = "操作失败，请重试。";

export class AppError extends Error implements AppErrorPayload {
  readonly code: ErrorCode;

  constructor(code: ErrorCode, message: string) {
    super(message);
    this.name = "AppError";
    this.code = code;
  }
}

export function isAppErrorPayload(error: unknown): error is AppErrorPayload {
  if (typeof error !== "object" || error === null || Array.isArray(error)) return false;
  const payload = error as Record<string, unknown>;
  return typeof payload.code === "string" && errorCodes.has(payload.code)
    && typeof payload.message === "string";
}

/** Native diagnostics are never user messages; only the typed IPC payload is trusted. */
export function normalizeAppError(error: unknown): AppError {
  return isAppErrorPayload(error)
    ? new AppError(error.code, error.message)
    : new AppError("internal", DEFAULT_ERROR_MESSAGE);
}

/** Local browser errors (for example playback failures) retain their useful message. */
export function errorMessage(error: unknown, fallback = DEFAULT_ERROR_MESSAGE): string {
  if (isAppErrorPayload(error)) return error.message;
  return error instanceof Error && error.message ? error.message : fallback;
}

export function isCancelled(error: unknown): boolean {
  return isAppErrorPayload(error) && error.code === "cancelled";
}
