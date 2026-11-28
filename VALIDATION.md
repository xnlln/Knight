# Validation record — 2026-11-28

## Environment

- Windows 11 Pro x64, build 26200.
- Rust 1.99.1 / Cargo 1.99.1, stable `x86_64-pc-windows-gnu`.
- MinGW GCC and GNU linker. AMD Ryzen 5 5625U, 6 cores / 12 logical CPUs.
- One exposed active 1920×1080 monitor. Multiple physical monitors, mixed DPI,
  hot unplug, HDR, Remote Desktop and protected surfaces were not available for
  end-to-end verification.
- Dependency APIs checked against downloaded crate sources, Microsoft WGC docs,
  docs.rs and the official Stockfish release. Cargo.lock records resolved versions.

## Automated checks

`scripts/Test.ps1 -Integration` runs format, workspace check, Clippy with warnings
denied, workspace tests, actual Stockfish subprocess tests and an interactive GPU
capture test. The ordinary suite has **54 passing tests**, with **4 hardware/engine
tests ignored by default** and run separately during integration validation.

| Area | Evidence |
| --- | --- |
| Settings / SQLite | TOML roundtrip, negative region origin, clamping, history insert/query, evaluation upsert |
| Rules | FEN validation, illegal move rejection, SAN/PV conversion, castling, en passant, underpromotion, mate, stalemate, threefold repetition |
| PGN | Annotated mainline, nested variations/comments, black-to-move FEN start, export/import roundtrip, illegal and truncated input rejection |
| UCI | Fields, Multi-PV, malformed info, mate scores, bound scores, Black-to-move perspective, missing executable and command-injection rejection |
| Terminal positions | Rule-derived result without launching a nonexistent engine or claiming search depth |
| Actual Stockfish 19 | UCI/ready handshakes, two candidates, valid best move, persistent process reuse, new position, active-search stop/restart, process termination and a new handshake |
| Classification | Black perspective, position-sensitive expected-score loss, best/forced evidence, mate loss and delivered mate, no unproven Book/Brilliant label |
| Recognition | Calibration and legal transition, both orientations, resized/recolored synthetic board, invalid crop/untrained rejection and illegal board jump |
| Capture | Negative coordinates and monitor bounds, overflow/empty/cross-monitor rejection; actual 128×128 RGBA readback, alpha, pause/no frames, resume and stop |
| Sessions | Complete legal history, final-position consistency, illegal PV rejection, minimum session key, actual TCP loopback host/guest synchronization |

The first WGC implementation exposed a native access violation when pulling from
an empty frame pool. Fetching is gated by the frame-arrival event. A later stress
run reproduced another timing-sensitive native failure. The capture backend now
retains both native and WinRT device objects explicitly for the entire session,
enables D3D11 immediate-context multithread protection, unregisters events and
closes session/pool before releasing devices. **30 consecutive** non-debugger
startup/pause/resume/stop repetitions passed after this hardening; the full
integration script was then rerun. This does not establish reliability across
untested drivers.

## Native UI observations

Verified by launching the actual egui executable, without a browser frontend:

- Dark native two-panel layout, vector chess pieces and board coordinates.
- Legal e2–e4 drag-and-drop, changed side to move and previous-move highlights.
- Release executable finds bundled Stockfish when launched outside the workspace.
- Actual search completed at depth 20 with a best move, numeric evaluation and NPS.
- Native transparent overlay, click-drag rectangle and Enter confirmation.
- Physical 480×480 region coordinates persisted to TOML.
- Live WGC preview visibly matched the selected native board.
- Orientation selection, calibration save and live recognition: displayed 100%
  template similarity, approximately 4.7 ms inference, and “position matches”.
- Pause released the capture session and displayed Paused / Resume controls.

## Ongoing-game picture reader

The **Knight Capture** update passed 56 workspace tests plus three Stockfish
integration tests and the native Windows capture test. The supplied picture
also passed with an uneven crop, a flipped orientation, and a saved calibration.
In the packaged GUI, drawing a rectangle around a local window displaying the
picture started capture and opened review on mouse release. Clicking **White
to move** loaded the position and started Stockfish. Changing the source to
`Be2` moved the bishop from f1 to e2 on the analyzer, switched to Black and
started a new search automatically.

The original move follower could only explain positions within two legal plies
of the analyzer. It could not initialize the supplied mid-game JPG. The new
independent reader uses standard-piece references built from separate artwork;
the supplied photograph is a held-out regression fixture, never a training board.

Five picture regressions pass: all 64 squares / 27 pieces in the original JPG,
upright pieces on a flipped board, a resized JPG, the asynchronous independent
worker, and a legal bishop move followed after importing/calibrating the picture.
The expected piece placement is:

`r2qkbnr/pp1b1ppp/4p3/3pP3/P7/1P2P3/2P3PP/RN2KBNR`

This verifies piece placement, not missing game metadata. The review requires an
explicit side to move and confirmation; castling defaults off, en passant is
optional, counters reset to 0 / 1 and previous move history is unavailable.
Uncertain template similarities are highlighted for correction. The same review
is available from a live capture and local JPG/PNG loading. Other artwork can
still require matching-board calibration; this is not universal theme accuracy.

`scripts/Build-Recognition.ps1` was run against pinned independent PNG references;
the regenerated JSON matched the shipped model byte-for-byte. The complete
format/check/Clippy/test script passed with **54 ordinary tests and four explicit
Stockfish/GPU integration tests** after these changes.

Native QA also exposed disabled clipboard integration in the previous minimal
eframe feature set. Enabling `clipboard` restored Windows text paste in the
picture path field and supports the existing Copy FEN/PGN controls. The actual
JPG was opened through that field and the review showed the expected pieces.
The enlarged review showed the complete board and confirmation controls. Keyboard
navigation reached both turn choices and the confirmation checkbox. With White
explicitly selected for this test, Use position and follow imported the exact
piece placement, enabled Board sync, started real Stockfish analysis and drew
the red hollow destination / best-move arrow on the imported native board.

UI tests exposed and led to fixes for default engine-path resolution, unsupported
button glyphs, selector targeting, post-selection status and stale paused FPS.
Not every UI path has been exhaustively exercised. Promotion, FEN legality, PGN,
classification and synchronization have automated coverage at their module boundary.

## Measurements

These are local samples, not guarantees or cross-machine benchmarks:

| Measurement | Observed |
| --- | --- |
| GUI executable, initial optimized build | 11,915,710 bytes (about 11.4 MiB); final build size may differ slightly |
| Official Stockfish 19 universal executable | 103,046,300 bytes; NNUE engine is a separate process |
| WGC benchmark | 480×480 RGBA, 32 frames, 8 FPS target: **7.56 observed FPS** |
| CPU readback + BGRA/RGBA conversion | **1.518 ms p50**, **5.260 ms p95**, same 32-frame sample |
| Native UI live recognition sample | About 4.7 ms; calibrated internal vector artwork only |
| Pre-final-optimization GUI sample, live capture and stable recognition | 146.2 MiB working set; 9.28% of one CPU core over 3 seconds; excludes Stockfish process memory |
| Executable imports | Windows system DLLs only; no separate MinGW runtime DLL required on this machine |

Reproduce ROI timing with:

```powershell
cargo run --release --locked -p analyzer-capture --example benchmark
```

## Scope remaining

- General board-boundary detection, perspective correction and a pretrained piece
  recognizer remain future work. Current calibrated templates are intentionally
  confidence-gated and do not establish arbitrary-theme accuracy.
- Multiple monitors and mixed DPI are supported in geometry/API design but still
  need hardware validation. Cross-monitor rectangles are explicitly rejected.
- Shared sessions currently support one following guest, unencrypted trusted-LAN
  TCP, no cloud relay, and no guest automatic reconnect or collaborative edits.
- Book lookup and independently verified brilliancy evidence are not bundled.
- PGN variations are ignored; current game mainlines are exported manually.
- More CPU buffer reuse, broader driver tests and longer performance profiling
  remain. No Elo or universal latency/memory guarantee is made.

## Capture-follow and Elo update

The updated suite has **40 ordinary tests** and **4 explicit integration tests**.
New regressions cover small crop margins, a move plus a quick reply, gaps beyond
two plies, ambiguous artwork, old settings migration, Elo bounds and exact UCI
strength commands. Real Stockfish searches exercised 1320, 1800, 3190 and full
strength in the same worker.

The user-supplied screenshot was tested locally using the optional
`analyzer-recognition` example `check_capture` (the screenshot is not bundled).
Its verified `e4 e5` position was recognized, as were reconstructed starting and
knight-move frames. Grid fitting corrected the supplied padded capture rectangle.
These controlled image checks are not a claim of universal theme accuracy.

A visible native `capture_source` example was used without touching the user's
browser game. The updated analyzer captured its actual screen rectangle, linked
from the matching starting board, automatically replayed an immediate `e4 e5`,
updated its left board and started/completed Stockfish analysis. Enabling Target
Elo at 1800 and dragging the slider to 3000 visibly restarted the search. The
next captured `Nf3` also synchronized and completed a new engine search. The
user's older analyzer instance and its open mainline were left running.

New UI controls link recognition, move following and auto-analysis together;
Board sync ON/OFF is shown above the preview. Starting capture reuses an existing
calibration. Linking relearns a theme after explicitly matching the two boards.
Confidence similarity now incorporates learned within-piece variation across
square colors, while near-tied labels remain rejected. Small grid margins are
fitted at calibration time; arbitrary perspective remains unsupported.

## Visual best-move guide

The suite now includes four visual-hint regressions: Black's `g8f6` is explained
as a knight move and mapped correctly in both orientations; an L-shaped path has
the correct endpoints; stale/illegal/missing PVs are rejected; castling uses the
king destination, promotions preview the promoted piece, and en passant is
described. A separate check ensures the primary candidate is displayed even if
the weaker Elo training move differs. All **44 ordinary tests and four explicit
engine/GPU integration tests** passed, along with formatting, check and Clippy.

The board guide is enabled by default and can be toggled with Show best move.
Red hollow outlines mark source/destination; a red arrow and hollow piece preview
show where to move. Occupied destinations retain a faded captured piece beneath
the guide. All marks are on the native analyzer board and do not alter the
captured application or the actual position.

Native release QA confirmed the red arrow, hollow pawn preview, source/destination
outlines, correct rotation after Flip board, and hide/show behavior. A missing
font glyph in the explanatory text was replaced with the word “to”, so the label
reads “Black knight: g8 to f6” reliably with the bundled font.
