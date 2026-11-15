# AUD-13 review

Follow-up UI refinements: remove the redundant zoom controls, ordinary autosave status and help entry; keep Ctrl+wheel zoom and autosave, with failures still surfaced. Center the playhead triangle and line on the same 50% axis, extend the line through the visible timeline, and use the standard system horizontal-resize cursor (`ew-resize`), without changing cursor color. Browser verification of the real component with two mock tracks confirmed equal centers/colors, a 495.6 px timeline filled to its bottom, and dragging the line below the tracks from 2 s to 4.003 s. The CSS-only follow-up passed the frontend build and diff check; native cursor rendering was not separately checked on Windows.

Based on master `697b0c1` and the three-pane reference attached to AUD-13.

- Keep global navigation and history sidebar; use project controls above a compact material/inspector row and timeline.
- Put project play/pause, return to start, position and duration in the timeline toolbar. The media element has no second progress bar. Click/drag the ruler or drag the red playhead horizontally; use Home/End or Left/Right (10 ms, Shift 1 s) to seek. A 13 px hit area and pointer capture keep mouse/touch dragging active outside the line, with positions clamped to project bounds.
- Keep positions as integer 48 kHz frames. Native media time drives the pointer; pausing/resuming reuses the same render. Editing invalidates old preview audio. Source and selected-clip auditions do not change the project pointer; material audition is available before insertion.
- Generate new speech names from text before the first `。！？!?`, normalize whitespace, take at most 20 Unicode scalar values, and use `未命名音频` if empty. Commas and periods are not boundaries. Streaming and ordinary generation share this function. Existing records and local import names are unchanged; existing rename keeps the ID.
- Reuse AUD-7 project persistence and current import/drag/Enter/undo/export paths. Export retains the editable document and session undo. Single-sentence regeneration/replacement remains AUD-8; no replacement feature is claimed here.

## Executed verification

- `npm ci`: 0 audit vulnerabilities.
- `npm test`: 34 passed. New transport tests cover exact frame seek, metadata initialization, pause/resume without another render, native time updates, end replay, stale preview invalidation, standalone source audition and export retaining undo.
- `cargo test --lib`: 101 passed, 1 ignored (existing child-process entry called by its parent test). Includes ordinary/streamed title equality, all five sentence terminators, 20-character limit, Unicode, empty first sentence, existing rename identity and three-track cold reopen/export regression.
- `npm run build` and Windows debug Tauri build without installer passed; `git diff --check` passed.
- Browser 1280×720 empty-project layout checked against the attached reference: project row, material/inspector row, timeline transport; no native project progress bar.
- Additional user request: actual browser pointer drags against the real AudioTimeline component in a temporary fixture (mock controller, 10-second duration): right from 1 s to 4.002 s, left to 2.002 s, and outside the left boundary to exactly 0 s; both accessible slider values and toolbar position updated. This verifies UI dragging, not native audible seek.

## Remaining review and limits

- Isolated desktop identifier `com.audio-workbench.aud13-review` built and launched. Desktop input failed twice with `coordinate input geometry is unavailable`; actual file dialog import, audible playback/seek, desktop export and manual cold reopen were **not** completed this run. Hook tests use mock media and do not replace these checks.
- No real model generation, listening assessment, cross-platform, large-project or narrow-window acceptance in this run. Existing bundle-size and react-test-renderer warnings remain.
- Full project audio is rendered before playback, then native seeking reuses that WAV. No latency/performance claim.
- dafeiyu's comment mentioned uncommitted layout code but did not give a location; the registered repository/worktrees did not expose that implementation. This isolated branch implements the confirmed reference without modifying the original repository or other worktrees.
- Open AUD-9 PR #11 also touches transport files. Integrate both with explicit conflict review; this branch neither imports its unreviewed quality changes nor resolves its separate review feedback. Retain AUD-9 range/fade/peak behavior when reconciling.

Reviewer: import a short WAV, audition before insertion, press Enter to create a track, play/pause/seek via ruler and keyboard, edit gain and replay, export then undo, save/reopen; verify title rules and right-click rename in the generated history. Confirm sound and pointer stay aligned and source audition stays independent.
