import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { pathToFileURL } from "node:url";
import React from "react";
import { act, create } from "react-test-renderer";
import ts from "typescript";

const require = createRequire(import.meta.url);
globalThis.IS_REACT_ACT_ENVIRONMENT = true;
const dataUrl = (code) => `data:text/javascript;base64,${Buffer.from(code).toString("base64")}`;
async function loadHook(file, imports) {
  const source = await readFile(new URL(file, import.meta.url), "utf8");
  let code = ts.transpileModule(source, { compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext } }).outputText;
  for (const [name, url] of Object.entries(imports)) code = code.replaceAll(`from "${name}"`, `from ${JSON.stringify(url)}`);
  return import(dataUrl(code));
}
const react = pathToFileURL(require.resolve("react")).href;
const core = pathToFileURL(require.resolve("@tauri-apps/api/core")).href;
const { useSpeechDraft } = await loadHook("./useSpeechDraft.ts", {
  react, "@tauri-apps/api/core": core,
  "../defaults": dataUrl('export const DEFAULT_SPEECH_STYLE = "默认风格";'),
});
const { useSpeechGeneration } = await loadHook("./useSpeechGeneration.ts", {
  react,
  "@tauri-apps/api/core": dataUrl("export const isTauri = () => true;"),
  "../../../shared/errors/appError": pathToFileURL(require.resolve("../../../shared/errors/appError.ts")).href,
  "../api": dataUrl(`
    export const getTtsStatus = async () => ({configured: true});
    export const generateSpeech = () => globalThis.resetTestRequest();
    export const generateSpeechStream = generateSpeech;
    export const cancelSpeech = async () => false;
    export const acknowledgeSpeechAudio = async () => {};
  `),
  "../../../shared/audio/PcmPlayer": dataUrl("export class PcmPlayer {}"),
});

async function harness(hook) {
  let current;
  function Probe() { current = hook(); return null; }
  let root;
  await act(async () => { root = create(React.createElement(Probe)); });
  return { get current() { return current; }, close: () => act(async () => root.unmount()) };
}

test("new speech clears manuscript and saved preview but preserves voice and style", async () => {
  const h = await harness(useSpeechDraft);
  try {
    globalThis.window = { __TAURI_INTERNALS__: { convertFileSrc: (path) => path } };
    await act(async () => {
      h.current.updateDraft({ text: "旧文稿", voice: "Mia", style: "轻快" });
      h.current.saveGenerated({ path: "old.wav", title: "旧成品", fileExists: true });
    });
    assert.equal(h.current.draft.audio.title, "旧成品");
    await act(async () => h.current.reset());
    assert.deepEqual(h.current.draft, { text: "", voice: "Mia", style: "轻快", audio: null });
  } finally { delete globalThis.window; await h.close(); }
});

test("new speech clears a failed request and allows the next generation", async () => {
  const h = await harness(useSpeechGeneration);
  const input = { text: "文稿", voice: "苏打", style: "" };
  try {
    globalThis.resetTestRequest = async () => { throw new Error("网络失败"); };
    await act(async () => { await h.current.generate(input, "batch"); });
    assert.equal(h.current.phase, "failed");
    assert.match(h.current.generationError, /网络失败/);
    await act(async () => h.current.reset());
    assert.equal(h.current.phase, "idle");
    assert.equal(h.current.generationError, "");
    assert.equal(h.current.generationMode, null);
    assert.equal(h.current.configuration, "configured");
    globalThis.resetTestRequest = async () => ({ id: "next" });
    let result;
    await act(async () => { result = await h.current.generate(input, "batch"); });
    assert.equal(result.id, "next");
    assert.equal(h.current.phase, "completed");
  } finally { delete globalThis.resetTestRequest; await h.close(); }
});

test("reset cannot detach an in-flight request or enable concurrent generation", async () => {
  const h = await harness(useSpeechGeneration);
  let finish;
  let pending;
  try {
    globalThis.resetTestRequest = () => new Promise((resolve) => { finish = resolve; });
    await act(async () => { pending = h.current.generate({ text: "文稿" }, "batch"); });
    await act(async () => h.current.reset());
    assert.equal(h.current.canNavigate(), false);
    assert.equal(h.current.phase, "requesting");
    let second;
    await act(async () => { second = await h.current.generate({ text: "另一篇" }, "batch"); });
    assert.equal(second, null);
    await act(async () => { finish({ id: "original" }); assert.equal((await pending).id, "original"); });
    assert.equal(h.current.generating, false);
  } finally { delete globalThis.resetTestRequest; await h.close(); }
});
