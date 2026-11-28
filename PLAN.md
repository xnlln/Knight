# Native Chess Analyzer implementation plan

Environment checked: Windows 11 Pro, build 26200, x64; Rust/Cargo 1.99.1 stable;
x86_64-pc-windows-gnu and MinGW GCC installed. Empty starting workspace.

1. Native eframe/glow window, resizable analyzer/capture panels, TOML settings and SQLite history.
2. Physical-pixel monitor enumeration, native selection overlay, D3D11/WGC worker,
   GPU region crop, bounded latest-frame delivery, pause/resume and error paths.
3. Calibrated square-template recognition, orientation candidates, confidence and
   legal-transition gates, manual FEN and board editing. Arbitrary untrained artwork
   and perspective detection require a future trained model; never pretend otherwise.
4. One persistent asynchronous UCI process, timeouts, MultiPV, validated positions,
   stale-search rejection, CPU/hash/depth/time settings, real Stockfish integration tests.
5. Legal chessboard interaction, SAN/history/promotion, draw state, evaluation
   perspective and configurable expected-score-loss classification; honest evidence limits.
6. Explicit LAN host/guest synchronization separated from capture and engine;
   bounded protocol messages, revisions, position validation, connection indicators.
7. Relevant automated tests, format/lint/check, release executable, launch/visual QA,
   documented measured results and remaining limitations.

Verification is recorded in VALIDATION.md. No feature is called verified solely
because its UI exists. WGC targets a monitor/window, not an arbitrary rectangle;
only the selected monitor is captured and the rectangle is cropped on the GPU
before CPU readback. A region may not span monitors. Protected content may be blank.

Primary references consulted: docs.rs/eframe, docs.rs/shakmaty,
Microsoft Direct3D11CaptureFramePool.CreateFreeThreaded documentation, and
github.com/official-stockfish/Stockfish/releases. Current crate source is used to
check API signatures and Windows feature requirements.

## Delivered progress

| Phase | Result and verification |
| --- | --- |
| 1 | Native window, resizable panels, TOML and SQLite implemented; check/settings/database tests pass. |
| 2 | Win32 region overlay and WGC GPU ROI crop implemented; visible preview and pause observed; 30 repeated lifecycle tests pass. Multi-monitor/mixed-DPI hardware validation remains. |
| 3 | Calibrated recognition pipeline implemented; synthetic orientation/resize/background/transition tests and live internal-board calibration pass. General detection and perspective recognition remain. |
| 4 | Stockfish 19 UCI, Multi-PV, settings, bounded async actor and restarts implemented; real subprocess tests pass. |
| 5 | Legal click/drag board, promotion, SAN/PGN, move history, sequential post-game review and contextual classification implemented; rules/PGN/classification tests pass and legal drag observed. No unverified Brilliant/Book labels. |
| 6 | Explicit consent-based, one-host/one-guest LAN synchronization implemented; actual loopback position/history synchronization passes. Wider room/relay/reconnect support remains. |
| 7 | Format/check/Clippy/tests and optimized build pass; benchmark and native UI observations recorded. Portable package includes engine, source and docs. Broader hardware profiling remains. |

See VALIDATION.md for precise evidence, measurements and remaining scope. These
results describe a working foundation, not completion of the broader recognition
and multi-participant networking product roadmap.
