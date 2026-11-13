import test from "node:test";
import assert from "node:assert/strict";
import { activeSentenceIndex } from "./alignment.ts";

const segments = [
  { start: 0.5, end: 1.2 },
  { start: 2, end: 3 },
  { start: null, end: null },
];

test("only actual half-open sentence intervals are active", () => {
  for (const [seconds, expected] of [[0.2, -1], [0.5, 0], [1.2, -1], [1.8, -1], [2, 1], [3, -1]]) {
    assert.equal(activeSentenceIndex(segments, seconds), expected, `at ${seconds}s`);
  }
});

test("backward seeks use the new position rather than retaining the later sentence", () => {
  assert.equal(activeSentenceIndex(segments, 2.5), 1);
  assert.equal(activeSentenceIndex(segments, 0.8), 0);
  assert.equal(activeSentenceIndex(segments, 0), -1);
});

test("unaligned sentences, empty input and nonfinite positions never match", () => {
  assert.equal(activeSentenceIndex([{ start: null, end: null }], 0), -1);
  assert.equal(activeSentenceIndex([], 1), -1);
  assert.equal(activeSentenceIndex(segments, NaN), -1);
  assert.equal(activeSentenceIndex(segments, Infinity), -1);
});
