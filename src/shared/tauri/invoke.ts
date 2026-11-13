import { invoke, type InvokeArgs, type InvokeOptions } from "@tauri-apps/api/core";
import { normalizeAppError } from "../errors/appError";

export async function invokeCommand<T>(command: string, args?: InvokeArgs, options?: InvokeOptions): Promise<T> {
  try {
    return await invoke<T>(command, args, options);
  } catch (error: unknown) {
    throw normalizeAppError(error);
  }
}
