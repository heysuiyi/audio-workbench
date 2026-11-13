import test from "node:test";
import assert from "node:assert/strict";
import { AppError, errorMessage, isAppErrorPayload, isCancelled, normalizeAppError } from "./appError.ts";

test("typed native errors retain their code and safe message, not diagnostic fields", () => {
  const payload = {
    code: "file_access",
    message: "无法读取音频",
    source: "token=secret /private/audio.wav SQL SELECT",
    path: "/private/audio.wav",
  };
  const error = normalizeAppError(payload);
  assert.ok(error instanceof AppError);
  assert.ok(error instanceof Error);
  assert.equal(error.code, "file_access");
  assert.equal(errorMessage(error), payload.message);
  assert.equal(error.source, undefined);
  assert.equal(error.path, undefined);
  assert.equal(error.cause, undefined);
  assert.doesNotMatch(JSON.stringify(error), /secret|private|SQL/);
  assert.equal(isAppErrorPayload(error), true);
});

test("unknown and malformed native rejections become safe internal errors without legacy parsing", () => {
  const diagnostic = "token=secret /private/audio.wav SQL SELECT";
  const baseline = normalizeAppError(undefined);
  for (const value of [
    undefined, null, false, 42, [], diagnostic,
    JSON.stringify({ code: "cancelled", message: diagnostic }),
    new Error(diagnostic),
    { message: diagnostic },
    { code: "cancelled" },
    { code: "cancelled", message: null },
    { code: "network", message: { detail: diagnostic } },
    { code: "unknown_backend_code", message: diagnostic },
    { code: 123, message: diagnostic },
  ]) {
    assert.equal(isAppErrorPayload(value), false);
    const error = normalizeAppError(value);
    assert.equal(error.code, "internal");
    assert.equal(errorMessage(error), baseline.message);
    assert.equal(isCancelled(error), false);
    assert.doesNotMatch(error.message + JSON.stringify(error), /secret|private|SQL/);
  }
});

test("cancellation follows the code, never message wording", () => {
  assert.equal(isCancelled({ code: "cancelled", message: "任意文案" }), true);
  assert.equal(isCancelled(normalizeAppError({ code: "cancelled", message: "different wording" })), true);
  assert.equal(isCancelled({ code: "network", message: "已取消生成" }), false);
  assert.equal(isCancelled(new AppError("internal", "已取消生成")), false);
  assert.equal(isCancelled(new Error("已取消生成")), false);
  assert.equal(isCancelled("已取消生成"), false);
  assert.equal(isCancelled({ code: "cancelled" }), false);
});

test("local browser errors remain useful while native Error diagnostics are redacted", () => {
  const playbackError = new Error("Playback was interrupted by a call to pause().");
  assert.equal(errorMessage(playbackError), playbackError.message);
  assert.notEqual(errorMessage(normalizeAppError(playbackError)), playbackError.message);
  assert.equal(errorMessage({ code: "audio_not_found", message: "音频文件已不存在" }), "音频文件已不存在");
  assert.equal(errorMessage("unstructured diagnostic", "本地操作失败"), "本地操作失败");
  assert.equal(errorMessage(new Error(""), "本地操作失败"), "本地操作失败");
  assert.equal(errorMessage({ message: "unstructured diagnostic" }, "本地操作失败"), "本地操作失败");
});
