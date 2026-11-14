import test from "node:test";
import assert from "node:assert/strict";
import {
  MAX_OUTPUT_FRAMES, beginTimelineGesture, clipEnd, clipErrors, clipsOverlap,
  commitSnapshot, commitTimelineGesture, copyTimelineClip, createHistory, draftForClip,
  evaluateDraft, formatFrames, hasErrors, parseFrameTime, redoTimeline,
  undoTimeline, updateTimelineGesture,
} from "./timeline.ts";

const source = { id: "source", name: "tone.wav", frames: 480_000, peaks: [0.5] };
const makeClip = (id, offsetFrame = 0, trackId = "a", extra = {}) => ({
  id, sourceId: source.id, startFrame: 0, endFrame: 48_000,
  offsetFrame, gain: 1, trackId, ...extra,
});
const makeDocument = (...clips) => ({ tracks: [{ id: "a" }, { id: "b" }], clips });
const begin = (document, kind, id) => {
  const session = beginTimelineGesture(document, [source], kind, id, "inserted", "new-track");
  assert.ok(session);
  return session;
};

test("touching clips are legal; same-track overlap is rejected", () => {
  const a = makeClip("a");
  const touching = makeClip("b", 48_000);
  const overlapping = makeClip("c", 47_999);
  assert.equal(clipsOverlap(a, touching), false);
  assert.equal(clipsOverlap(a, overlapping), true);
  assert.equal(clipErrors(a, source, makeDocument(a, touching)).collision, false);
  assert.equal(clipErrors(a, source, makeDocument(a, overlapping)).collision, true);
});

test("cross-track overlap is legal", () => {
  const a = makeClip("a");
  const b = makeClip("b", 0, "b");
  assert.equal(clipsOverlap(a, b), false);
  assert.equal(hasErrors(clipErrors(b, source, makeDocument(a, b))), false);
});

test("fade durations validate exact frames, clamp with trim, and copy intact", () => {
  const original = makeClip("a", 0, "a", { fadeInFrames: 12000, fadeOutFrames: 24000 });
  const document = makeDocument(original);
  for (const fadeInFrames of [-1, 0.5, NaN, 48001]) {
    assert.equal(clipErrors({ ...original, fadeInFrames }, source, document).fade, true);
  }
  assert.equal(clipErrors(makeClip("legacy"), source, makeDocument()).fade, false);
  const bad = evaluateDraft(original, { ...draftForClip(original), fadeIn: "00:01.001" }, source, document);
  assert.equal(bad.errors.fade, true);
  const session = begin(document, "trim-end", "a");
  const trimmed = updateTimelineGesture(session, { deltaFrames: -47000, disableSnap: true });
  assert.equal(trimmed.valid, true);
  assert.equal(trimmed.candidate.fadeInFrames, 1000);
  assert.equal(trimmed.candidate.fadeOutFrames, 1000);
  const copied = copyTimelineClip(document, source, "a", "copy", "fresh");
  assert.equal(copied.clips[1].fadeInFrames, 12000);
  assert.equal(copied.clips[1].fadeOutFrames, 24000);
});

test("integer frames, source bounds, gain and RIFF bounds are enforced", () => {
  for (const extra of [
    { startFrame: 0.5 }, { endFrame: source.frames + 1 }, { endFrame: 0 },
    { offsetFrame: -1 }, { offsetFrame: 0.5 }, { gain: Infinity }, { gain: 2.01 },
    { offsetFrame: MAX_OUTPUT_FRAMES - 47_999 }, { trackId: "missing" },
  ]) {
    const clip = makeClip("clip", 0, "a", extra);
    assert.equal(hasErrors(clipErrors(clip, source, makeDocument(clip))), true, JSON.stringify(extra));
  }
  const last = makeClip("last", MAX_OUTPUT_FRAMES - 48_000);
  assert.equal(hasErrors(clipErrors(last, source, makeDocument(last))), false);
});

test("time parsing is deterministic at 48 kHz and rejects incomplete input", () => {
  assert.equal(parseFrameTime("00:00.001"), 48);
  assert.equal(parseFrameTime("02:03.250"), 5_916_000);
  assert.equal(formatFrames(48_000), "00:01.000");
  for (const value of ["", "00:", "00:00.", "00:60.000", "-1:00", "00:00.0001", "9".repeat(500) + ":00"]) {
    assert.equal(parseFrameTime(value), null, value);
  }
});

test("editing another field never rounds exact frames through displayed milliseconds", () => {
  const clip = makeClip("exact", 17, "a", { startFrame: 1, endFrame: 48_001 });
  const document = makeDocument(clip);
  const draft = { ...draftForClip(clip), gain: "1.25" };
  const result = evaluateDraft(clip, draft, source, document);
  assert.equal(hasErrors(result.errors), false);
  assert.equal(result.clip.startFrame, 1);
  assert.equal(result.clip.endFrame, 48_001);
  assert.equal(result.clip.offsetFrame, 17);
  assert.equal(result.clip.gain, 1.25);
});

test("invalid drafts are returned as errors without mutating the clip or input text", () => {
  const clip = makeClip("clip");
  const draft = { ...draftForClip(clip), start: "00:", gain: "1." };
  const result = evaluateDraft(clip, draft, source, makeDocument(clip));
  assert.equal(result.errors.range, true);
  assert.equal(result.errors.gain, true);
  assert.equal(draft.start, "00:");
  assert.equal(draft.gain, "1.");
  assert.equal(clip.startFrame, 0);
});

test("typed offsets and range expansion both detect collisions", () => {
  const clip = makeClip("clip");
  const other = makeClip("other", 72_000);
  const document = makeDocument(clip, other);
  assert.equal(evaluateDraft(clip, { ...draftForClip(clip), offset: "00:00.750" }, source, document).errors.collision, true);
  assert.equal(evaluateDraft(clip, { ...draftForClip(clip), end: "00:02.000" }, source, document).errors.collision, true);
  assert.equal(evaluateDraft(clip, { ...draftForClip(clip), end: "00:01.500" }, source, document).errors.collision, false);
});

test("move updates use the immutable baseline, not accumulated candidates", () => {
  const clip = makeClip("moving", 48_000);
  const document = makeDocument(clip);
  const session = begin(document, "move", clip.id);
  assert.equal(updateTimelineGesture(session, { deltaFrames: 100 }).candidate.offsetFrame, 48_100);
  assert.equal(updateTimelineGesture(session, { deltaFrames: 200 }).candidate.offsetFrame, 48_200);
  assert.equal(updateTimelineGesture(session, { deltaFrames: 100 }).candidate.offsetFrame, 48_100);
  assert.equal(document.clips[0], clip);
  assert.equal(clip.offsetFrame, 48_000);
});

test("move snaps the nearest edge and never snaps to its own baseline", () => {
  const moving = makeClip("moving", 0);
  const target = makeClip("target", 144_000, "b");
  const session = begin(makeDocument(moving, target), "move", moving.id);
  const snapped = updateTimelineGesture(session, { deltaFrames: 95_995, snapThresholdFrames: 10 });
  assert.equal(snapped.candidate.offsetFrame, 96_000);
  assert.equal(snapped.snapFrame, 144_000);
  const free = updateTimelineGesture(session, { deltaFrames: 95_995, snapThresholdFrames: 10, disableSnap: true });
  assert.equal(free.candidate.offsetFrame, 95_995);
  assert.equal(free.snapFrame, null);
  assert.equal(updateTimelineGesture(session, { deltaFrames: 48_005, snapThresholdFrames: 10 }).candidate.offsetFrame, 48_005);
});

test("snap ties resolve deterministically and repeated updates do not drift", () => {
  const moving = makeClip("moving", 0, "a", { endFrame: 11 });
  const left = makeClip("left", 100, "b", { endFrame: 1 });
  const right = makeClip("right", 120, "b", { endFrame: 1 });
  const session = begin(makeDocument(moving, left, right), "move", moving.id);
  const update = { deltaFrames: 105, snapThresholdFrames: 5 };
  const first = updateTimelineGesture(session, update);
  assert.deepEqual(updateTimelineGesture(session, update), first);
  assert.equal(first.candidate.offsetFrame, 101);
});

test("same-track invalid drop is a no-op; moving to a different track succeeds", () => {
  const clip = makeClip("moving");
  const document = makeDocument(clip, makeClip("other", 96_000));
  const session = begin(document, "move", clip.id);
  const invalid = updateTimelineGesture(session, { deltaFrames: 72_000 });
  assert.equal(invalid.valid, false);
  assert.equal(invalid.candidate.offsetFrame, 72_000);
  assert.equal(commitTimelineGesture(document, session, invalid), null);
  const valid = updateTimelineGesture(session, { deltaFrames: 72_000, trackId: "b" });
  assert.equal(valid.valid, true);
  assert.equal(commitTimelineGesture(document, session, valid).clips[0].trackId, "b");
});

test("new-track gesture candidates use a stable ID without changing committed tracks", () => {
  const document = makeDocument(makeClip("moving"));
  const session = begin(document, "move", "moving");
  const first = updateTimelineGesture(session, { deltaFrames: 10, insertTrackIndex: 0 });
  const second = updateTimelineGesture(session, { deltaFrames: 20, insertTrackIndex: 2 });
  assert.equal(first.candidate.trackId, "new-track");
  assert.equal(second.candidate.trackId, "new-track");
  assert.equal(first.tracks[0].id, "new-track");
  assert.equal(second.tracks[2].id, "new-track");
  assert.equal(document.tracks.length, 2);
  assert.equal(commitTimelineGesture(document, session, second).tracks.length, 3);
});

test("insert into an empty timeline adds only its committed candidate and track", () => {
  const document = { tracks: [], clips: [] };
  const session = begin(document, "insert", source.id);
  assert.equal(document.clips.length, 0);
  assert.equal(commitTimelineGesture(document, session, session.initial), null);
  const candidate = updateTimelineGesture(session, { offsetFrame: 123, insertTrackIndex: 0, disableSnap: true });
  assert.equal(candidate.valid, true);
  const result = commitTimelineGesture(document, session, candidate);
  assert.equal(result.clips[0].offsetFrame, 123);
  assert.equal(result.clips[0].endFrame, source.frames);
  assert.deepEqual(result.tracks, [{ id: "new-track" }]);
  assert.equal(document.tracks.length, 0);
});

test("left trim preserves the timeline right edge and clamps to source start", () => {
  const clip = makeClip("trim", 96_000, "a", { startFrame: 24_000, endFrame: 96_000 });
  const session = begin(makeDocument(clip), "trim-start", clip.id);
  const extended = updateTimelineGesture(session, { deltaFrames: -100_000, disableSnap: true });
  assert.equal(extended.candidate.startFrame, 0);
  assert.equal(extended.candidate.offsetFrame, 72_000);
  assert.equal(clipEnd(extended.candidate), clipEnd(clip));
  const shortened = updateTimelineGesture(session, { deltaFrames: 100_000, disableSnap: true });
  assert.equal(shortened.candidate.endFrame - shortened.candidate.startFrame, 1);
  assert.equal(clipEnd(shortened.candidate), clipEnd(clip));
});

test("left trim clamps to zero timeline and preceding same-track boundary", () => {
  const clip = makeClip("trim", 48_000, "a", { startFrame: 96_000, endFrame: 144_000 });
  const previous = makeClip("previous", 0, "a", { endFrame: 36_000 });
  const session = begin(makeDocument(previous, clip), "trim-start", clip.id);
  const candidate = updateTimelineGesture(session, { deltaFrames: -96_000, disableSnap: true });
  assert.equal(candidate.candidate.offsetFrame, 36_000);
  assert.equal(candidate.candidate.startFrame, 84_000);
  assert.equal(candidate.valid, true);
  const alone = begin(makeDocument(clip), "trim-start", clip.id);
  assert.equal(updateTimelineGesture(alone, { deltaFrames: -96_000, disableSnap: true }).candidate.offsetFrame, 0);
});

test("right trim clamps to source end, following neighbor and RIFF end", () => {
  const clip = makeClip("trim", 48_000);
  const neighbor = makeClip("next", 120_000);
  const session = begin(makeDocument(clip, neighbor), "trim-end", clip.id);
  const extended = updateTimelineGesture(session, { deltaFrames: source.frames, disableSnap: true });
  assert.equal(clipEnd(extended.candidate), neighbor.offsetFrame);
  const alone = begin(makeDocument(clip), "trim-end", clip.id);
  assert.equal(updateTimelineGesture(alone, { deltaFrames: source.frames, disableSnap: true }).candidate.endFrame, source.frames);
  const last = makeClip("last", MAX_OUTPUT_FRAMES - 48_000);
  const bounded = updateTimelineGesture(begin(makeDocument(last), "trim-end", last.id), { deltaFrames: 1_000, disableSnap: true });
  assert.equal(clipEnd(bounded.candidate), MAX_OUTPUT_FRAMES);
});

test("copy appends without overlap or creates a fresh track at the original position", () => {
  const original = makeClip("original");
  const appended = copyTimelineClip(makeDocument(original), source, original.id, "copy", "fresh");
  assert.equal(appended.clips[1].offsetFrame, 48_000);
  assert.equal(appended.clips[1].trackId, "a");
  const blocker = makeClip("blocker", 48_000);
  const separated = copyTimelineClip(makeDocument(original, blocker), source, original.id, "copy", "fresh");
  assert.equal(separated.clips[2].trackId, "fresh");
  assert.equal(separated.clips[2].offsetFrame, original.offsetFrame);
  assert.deepEqual(separated.tracks.map((track) => track.id), ["a", "fresh", "b"]);
  const atLimit = makeClip("last", MAX_OUTPUT_FRAMES - 48_000);
  const limitCopy = copyTimelineClip(makeDocument(atLimit), source, atLimit.id, "copy", "fresh");
  assert.equal(limitCopy.clips[1].trackId, "fresh");
  assert.equal(limitCopy.clips[1].offsetFrame, atLimit.offsetFrame);
});

test("discarding a gesture leaves the document and undo history untouched", () => {
  const history = createHistory("a");
  const session = begin(history.present.document, "insert", source.id);
  updateTimelineGesture(session, { offsetFrame: 400, insertTrackIndex: 1 });
  updateTimelineGesture(session, { offsetFrame: 800, insertTrackIndex: 0 });
  assert.deepEqual(history.present.document, { tracks: [{ id: "a" }], clips: [] });
  assert.equal(history.past.length, 0);
  assert.equal(undoTimeline(history), history);
});

test("many gesture updates commit one undo snapshot including document and selection", () => {
  let history = createHistory("a");
  const before = history.present;
  const session = begin(before.document, "insert", source.id);
  let candidate;
  for (let frame = 1; frame <= 100; frame += 1) {
    candidate = updateTimelineGesture(session, { offsetFrame: frame, trackId: "a", disableSnap: true });
  }
  const document = commitTimelineGesture(before.document, session, candidate);
  history = commitSnapshot(history, { document, selectedId: "inserted", drafts: { inserted: draftForClip(candidate.candidate) } });
  assert.equal(history.past.length, 1);
  assert.equal(history.present.document.clips[0].offsetFrame, 100);
  const undone = undoTimeline(history);
  assert.equal(undone.present, before);
  assert.equal(undone.present.selectedId, null);
  const redone = redoTimeline(undone);
  assert.equal(redone.present.document, document);
  assert.equal(redone.present.selectedId, "inserted");
  const branched = commitSnapshot(undone, { ...before, selectedId: null, drafts: {} });
  assert.equal(branched.future.length, 0);
});

test("stale and unchanged gestures cannot commit", () => {
  const document = makeDocument(makeClip("moving"));
  const session = begin(document, "move", "moving");
  const changed = updateTimelineGesture(session, { deltaFrames: 10, disableSnap: true });
  assert.equal(commitTimelineGesture({ ...document }, session, changed), null);
  const unchanged = updateTimelineGesture(session, { deltaFrames: 0, disableSnap: true });
  assert.equal(commitTimelineGesture(document, session, unchanged), null);
});
