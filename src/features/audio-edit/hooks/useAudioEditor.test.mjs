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
globalThis.window = { addEventListener() {}, removeEventListener() {} };
const sourceCode = await readFile(new URL("./useAudioEditor.ts", import.meta.url), "utf8");
const compiled = ts.transpileModule(sourceCode, { compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext } }).outputText
  .replace('from "react"', `from ${JSON.stringify(pathToFileURL(require.resolve("react")).href)}`)
  .replace('from "../../../shared/errors/appError"', `from ${JSON.stringify(new URL("../../../shared/errors/appError.ts", import.meta.url).href)}`)
  .replace('from "../timeline"', `from ${JSON.stringify(new URL("../timeline.ts", import.meta.url).href)}`);
const { useAudioEditor } = await import(`data:text/javascript;base64,${Buffer.from(compiled).toString("base64")}`);
const source = { id: "session-source", name: "旁白.wav", frames: 48000, peaks: [0.5] };
const document = { tracks: [{ id: "track-30" }], clips: [{ id: "clip-50", trackId: "track-30",
  sourceId: source.id, startFrame: 3, endFrame: 40000, offsetFrame: 17, gain: 0.6 }] };
const loaded = () => ({ id: crypto.randomUUID(), name: "恢复的工程", document: structuredClone(document),
  sources: [source], missing: [], recovered: true, warnings: [] });

function media() {
  return { currentTime: 0, readyState: 1, paused: true, ended: false,
    async play() { this.paused = false; }, pause() { this.paused = true; },
    removeAttribute() {}, load() {} };
}

test("project transport seeks exact frames, initializes native media and resumes without rerendering", async () => {
  let renders = 0;
  const h = await harness({ renderPreview: async () => { renders++; return { previewId: "p", path: "p.wav", clipped: false }; } });
  try {
    await act(async () => h.editor.openProject("p"));
    await act(async () => { h.editor.seek(17001); await h.editor.togglePlayback(); });
    const audio = media(); h.editor.audioRef.current = audio;
    await act(async () => h.editor.initializePlayback());
    assert.equal(audio.currentTime, 17001 / 48000);
    await act(async () => { await audio.play(); h.editor.syncPlayback(); });
    assert.equal(h.editor.playing, true);
    audio.currentTime = 0.5;
    await act(async () => h.editor.syncPlayback());
    assert.equal(h.editor.playhead, 24000);
    await act(async () => h.editor.togglePlayback());
    assert.equal(audio.paused, true);
    assert.equal(h.editor.playing, false);
    await act(async () => h.editor.togglePlayback());
    assert.equal(audio.paused, false);
    assert.equal(renders, 1);
    await act(async () => h.editor.seek(Number.NaN));
    assert.equal(h.editor.playhead, 24000);
    await act(async () => h.editor.seek(999999));
    assert.equal(h.editor.playhead, 40014);
    assert.equal(audio.currentTime, 40014 / 48000);
    await act(async () => h.editor.togglePlayback()); // pause
    await act(async () => h.editor.togglePlayback()); // replay from start
    assert.equal(audio.currentTime, 0);
    await act(async () => h.editor.changeField("clip-50", "gain", "0.25"));
    assert.equal(h.editor.previewUrl, null);
    assert.equal(h.editor.playing, false);
  } finally { await h.close(); }
});

test("source audition needs no timeline clips and never moves the project playhead", async () => {
  let clips;
  const h = await harness({ renderPreview: async (request) => { clips = request; return { previewId: "s", path: "s.wav", clipped: false }; } });
  try {
    await act(async () => h.editor.importFiles());
    await act(async () => h.editor.playSource(source.id));
    assert.equal(h.editor.clips.length, 0);
    assert.equal(clips[0].endFrame, source.frames);
    assert.equal(h.editor.previewSourceId, source.id);
    const audio = media(); audio.currentTime = 0.5; audio.paused = false; h.editor.audioRef.current = audio;
    await act(async () => { h.editor.initializePlayback(); h.editor.syncPlayback(); });
    assert.equal(audio.currentTime, 0.5);
    assert.equal(h.editor.playhead, 0);
    assert.equal(h.editor.playing, false);
    await act(async () => h.editor.stopPreview());
    assert.equal(h.editor.previewSourceId, null);
  } finally { await h.close(); }
});

test("export preserves the editable project and session undo history", async () => {
  const h = await harness({ save: async () => ({ record: { id: "export" }, clipped: false }), exportAudio: async () => "out.wav" });
  try {
    await act(async () => h.editor.openProject("p"));
    await act(async () => h.editor.changeField("clip-50", "gain", "0.25"));
    await act(async () => h.editor.save());
    assert.equal(h.editor.clips[0].gain, 0.25);
    assert.equal(h.editor.canUndo, true);
    await act(async () => h.editor.undo());
    assert.equal(h.editor.clips[0].gain, 0.6);
  } finally { await h.close(); }
});

async function harness(overrides = {}) {
  const calls = { saves: [], releases: [] };
  let editor;
  const port = {
    available: true, listProjects: async () => [],
    saveProject: async (request) => { calls.saves.push(structuredClone(request)); return { id: request.id, name: request.name, savedAt: Date.now() }; },
    openProject: async () => loaded(), relinkSource: async () => null,
    releaseSource: async (id) => { calls.releases.push(id); }, releasePreview: async () => {},
    importFiles: async () => ({ sources: [source], errors: [] }), fileUrl: (path) => path,
    ...overrides,
  };
  function Host() { editor = useAudioEditor(port, () => {}); return null; }
  let root;
  await act(async () => { root = create(React.createElement(Host)); });
  return { get editor() { return editor; }, port, calls, close: () => act(async () => root.unmount()) };
}

test("reopening restores committed state, clears undo and allocates collision-free edit IDs", async () => {
  const h = await harness();
  try {
    await act(async () => { await h.editor.openProject("project"); });
    assert.deepEqual(h.editor.clips, document.clips);
    assert.equal(h.editor.canUndo, false);
    assert.match(h.editor.projectStatus, /已恢复/);
    await act(async () => h.editor.copyClip("clip-50"));
    assert.equal(h.editor.clips.length, 2);
    assert.equal(new Set(h.editor.clips.map((c) => c.id)).size, 2);
    assert.equal(h.editor.clips[1].id, "clip-51");
    await act(async () => { await h.editor.saveProject(); });
    assert.equal(h.calls.saves[0].autosave, false);
    assert.equal(h.calls.saves[0].document.clips.length, 2);
  } finally { await h.close(); }
});

test("failed save blocks project navigation and preserves current work", async () => {
  let opens = 0;
  const h = await harness({ saveProject: async () => { throw new Error("disk full"); },
    openProject: async () => { opens++; return loaded(); } });
  try {
    await act(async () => { await h.editor.importFiles(); });
    await act(async () => { await h.editor.openProject("other"); });
    assert.equal(opens, 0);
    assert.equal(h.editor.sources[0].id, source.id);
    assert.match(h.editor.projectStatus, /保存失败/);
  } finally { await h.close(); }
});

test("autosave persists edits and new-project navigation saves the pending current document", async () => {
  const h = await harness();
  try {
    await act(async () => { await h.editor.openProject("project"); });
    await act(async () => h.editor.changeField("clip-50", "gain", "0.25"));
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 1600)); });
    assert.equal(h.calls.saves.length, 1);
    assert.equal(h.calls.saves[0].document.clips[0].gain, 0.25);
    assert.equal(h.calls.saves[0].autosave, true);
    await act(async () => h.editor.changeField("clip-50", "gain", "0.4"));
    await act(async () => { await h.editor.newProject(); });
    assert.equal(h.calls.saves[1].document.clips[0].gain, 0.4);
    assert.equal(h.editor.clips.length, 0);
    assert.ok(h.calls.releases.includes(source.id));
  } finally { await h.close(); }
});

test("missing assets block save/export until exact relink remaps every affected clip", async () => {
  const missing = { sourceId: "missing-asset", assetId: "asset", name: "旁白.wav" };
  const h = await harness({ openProject: async () => ({ ...loaded(), sources: [], missing: [missing],
    document: { ...structuredClone(document), clips: document.clips.map((c) => ({ ...c, sourceId: missing.sourceId })) } }),
    relinkSource: async () => ({ ...source, id: "new-session-source" }) });
  try {
    await act(async () => { await h.editor.openProject("project"); });
    assert.equal(h.editor.invalid, true);
    await act(async () => { await h.editor.saveProject(); });
    assert.equal(h.calls.saves.length, 0);
    await act(async () => { await h.editor.relinkSource("asset"); });
    assert.equal(h.editor.missingSources.length, 0);
    assert.equal(h.editor.invalid, false);
    assert.equal(h.editor.clips[0].sourceId, "new-session-source");
  } finally { await h.close(); }
});
