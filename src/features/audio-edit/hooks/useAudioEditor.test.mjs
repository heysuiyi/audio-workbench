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
    analyze: async () => ({ peak: 0.5, clippedSamples: 0, frames: 40017 }),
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

test("fades persist, survive undo, and range preview retains original timeline envelope", async () => {
  const previews = [];
  const h = await harness({ renderPreview: async (clips, range) => {
    previews.push({ clips, range }); return { previewId: "preview", path: "preview.wav", clipped: false };
  } });
  try {
    await act(async () => { await h.editor.openProject("project"); });
    await act(async () => h.editor.changeField("clip-50", "fadeIn", "00:00.100"));
    await act(async () => h.editor.changeField("clip-50", "fadeOut", "00:00.200"));
    assert.equal(h.editor.clips[0].fadeInFrames, 4800);
    assert.equal(h.editor.clips[0].fadeOutFrames, 9600);
    await act(async () => h.editor.undo());
    assert.equal(h.editor.clips[0].fadeOutFrames, 0);
    await act(async () => h.editor.redo());
    await act(async () => { await h.editor.saveProject(); });
    assert.equal(h.calls.saves[0].document.clips[0].fadeOutFrames, 9600);
    await act(async () => { await h.editor.playRange(480, 12000); });
    assert.deepEqual(previews[0].range, { startFrame: 480, endFrame: 12000 });
    assert.equal(previews[0].clips[0].offsetFrame, 17);
    assert.equal(previews[0].clips[0].fadeInFrames, 4800);
    assert.equal(h.editor.playhead, 480);
    h.editor.audioRef.current = { currentTime: 0.1 };
    await act(async () => h.editor.syncPlayback());
    assert.equal(h.editor.playhead, 5280);
    h.editor.audioRef.current = null;
    await act(async () => { await h.editor.playRange(12000, 100); });
    assert.equal(previews.length, 1);
  } finally { h.editor.audioRef.current = null; await h.close(); }
});

test("pre-export clipping blocks save and rechecks after gain correction", async () => {
  let saves = 0, exports = 0;
  const h = await harness({ analyze: async (clips) => ({ peak: clips[0].gain * 2, clippedSamples: clips[0].gain > 0.5 ? 20 : 0, frames: 40017 }),
    save: async () => { saves++; return { record: { id: "saved" }, clipped: false }; },
    exportAudio: async () => { exports++; return "output.wav"; } });
  try {
    await act(async () => { await h.editor.openProject("project"); await h.editor.save(); });
    assert.equal(saves, 0); assert.equal(exports, 0);
    assert.equal(h.editor.analysis.clippedSamples, 20);
    assert.match(h.editor.notice.message, /削波风险/);
    await act(async () => h.editor.changeField("clip-50", "gain", "0.4"));
    assert.equal(h.editor.analysis, null);
    await act(async () => { await h.editor.save(); });
    assert.equal(saves, 1); assert.equal(exports, 1);
    assert.equal(h.editor.analysis.peak, 0.8);
  } finally { await h.close(); }
});

test("stale peak checks are discarded after edits and check failures block export", async () => {
  let resolve;
  let saves = 0;
  const h = await harness({ analyze: () => new Promise((done) => { resolve = done; }), save: async () => { saves++; } });
  try {
    await act(async () => { await h.editor.openProject("project"); });
    let pending;
    await act(async () => { pending = h.editor.checkAudio(); });
    await act(async () => h.editor.changeField("clip-50", "gain", "0.4"));
    await act(async () => { resolve({ peak: 1.2, clippedSamples: 100, frames: 1 }); await pending; });
    assert.equal(h.editor.analysis, null);
    h.port.analyze = async () => { throw new Error("read failed"); };
    await act(async () => { await h.editor.save(); });
    assert.equal(saves, 0);
    assert.match(h.editor.notice.message, /read failed/);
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

for (const action of ["split", "trim-left", "trim-right"]) {
  test(`${action} uses source-relative frames, preserves neighbors, and supports undo/redo and saving`, async () => {
    const original = { ...document.clips[0], fadeInFrames: 30000, fadeOutFrames: 35000 };
    const neighbor = { ...original, id: "clip-60", offsetFrame: 40014 };
    const initial = { tracks: document.tracks, clips: [original, neighbor] };
    const h = await harness({ openProject: async () => ({ ...loaded(), document: structuredClone(initial) }) });
    try {
      await act(async () => { await h.editor.openProject("project"); });
      await act(async () => { h.editor.selectClip(neighbor.id); h.editor.seek(20017); });
      await act(async () => h.editor.cutSelectedClip(action));
      const left = { ...original, endFrame: 20003, fadeInFrames: 20000,
        fadeOutFrames: action === "split" ? 0 : 20000 };
      const right = { ...original, id: action === "split" ? "clip-61" : original.id,
        startFrame: 20003, offsetFrame: 20017, fadeInFrames: action === "split" ? 0 : 19997, fadeOutFrames: 19997 };
      const expected = [...(action === "split" ? [left, right] : [action === "trim-left" ? right : left]), neighbor];
      assert.deepEqual(h.editor.clips, expected);
      assert.equal(h.editor.invalid, false);
      assert.equal(h.editor.selectedId, original.id);
      await act(async () => h.editor.undo());
      assert.deepEqual(h.editor.clips, initial.clips);
      assert.equal(h.editor.canUndo, false);
      await act(async () => h.editor.redo());
      assert.deepEqual(h.editor.clips, expected);
      await act(async () => { await h.editor.saveProject(); });
      assert.deepEqual(h.calls.saves[0].document, { tracks: initial.tracks, clips: expected });
    } finally { await h.close(); }
  });
}

test("playhead cuts reject endpoints, outside positions and invalid drafts", async () => {
  const h = await harness();
  try {
    await act(async () => { await h.editor.openProject("project"); });
    for (const position of [0, 17, 40014]) {
      for (const action of ["split", "trim-left", "trim-right"]) {
        await act(async () => { h.editor.seek(position); h.editor.cutSelectedClip(action); });
        assert.deepEqual(h.editor.clips, document.clips);
        assert.equal(h.editor.canUndo, false);
      }
    }
    await act(async () => { h.editor.changeField("clip-50", "gain", "invalid"); h.editor.seek(100); });
    for (const action of ["split", "trim-left", "trim-right"]) {
      await act(async () => h.editor.cutSelectedClip(action));
      assert.deepEqual(h.editor.clips, document.clips);
      assert.equal(h.editor.drafts["clip-50"].gain, "invalid");
    }
    await act(async () => h.editor.undo());
    assert.equal(h.editor.canUndo, false);
    await act(async () => { h.editor.seek(18); h.editor.cutSelectedClip("split"); });
    assert.equal(h.editor.clips[0].endFrame - h.editor.clips[0].startFrame, 1);
    assert.equal(h.editor.clips[1].startFrame, 4);
    assert.equal(h.editor.invalid, false);
  } finally { await h.close(); }
});

test("playhead targeting cuts a unique clip without selection and requires disambiguation across tracks", async () => {
  const other = { ...document.clips[0], id: "clip-60", trackId: "track-31" };
  const h = await harness({ openProject: async (id) => ({ ...loaded(),
    document: id === "multiple" ? { tracks: [...document.tracks, { id: "track-31" }],
      clips: [...document.clips, other] } : structuredClone(document) }) });
  try {
    await act(async () => { await h.editor.openProject("single"); });
    assert.equal(h.editor.selectedId, null);
    await act(async () => { h.editor.seek(100); h.editor.cutSelectedClip("split"); });
    assert.equal(h.editor.clips[0].endFrame, 86);
    assert.equal(h.editor.clips[1].offsetFrame, 100);
    await act(async () => h.editor.undo());
    assert.deepEqual(h.editor.clips, document.clips);
    assert.equal(h.editor.selectedId, null);
    await act(async () => { await h.editor.openProject("multiple"); });
    for (const action of ["split", "trim-left", "trim-right"]) {
      await act(async () => { h.editor.seek(100); h.editor.cutSelectedClip(action); });
      assert.deepEqual(h.editor.clips, [...document.clips, other]);
      assert.equal(h.editor.canUndo, false);
    }
    await act(async () => { h.editor.selectClip(other.id); h.editor.cutSelectedClip("trim-left"); });
    assert.deepEqual(h.editor.clips[0], document.clips[0]);
    assert.equal(h.editor.clips[1].startFrame, 86);
    assert.equal(h.editor.clips[1].offsetFrame, 100);
    await act(async () => h.editor.undo());
    assert.deepEqual(h.editor.clips, [...document.clips, other]);
  } finally { await h.close(); }
});
