# Knight — Native Rust Chess Analyzer

A native Windows chess analyzer for practice and game review. Knight combines
Stockfish evaluation, a visual best-move guide, and optional screen capture that
reads a chessboard and follows legal moves.

## Quick start on Windows

1. Download **Knight-windows-x64.zip** from the [latest release](https://github.com/xnlln/Knight/releases/latest).
2. Extract the whole ZIP into a folder. Keep `resources` next to `chess-analyzer.exe`.
3. Open **chess-analyzer.exe**. Choose a search preset in the header or play a
   move on the board to analyze it with the selected preset.

The portable build requires Windows 11 x64 and an OpenGL-capable graphics
driver. Screen capture also uses Direct3D 11 and Windows Graphics Capture.
Stockfish 19 is included in the ZIP. The app launches it from
`resources/stockfish/stockfish.exe`; if the engine is missing, re-extract the
whole archive or set the engine path under **Settings → Advanced**.

| Preset | Search per position | Candidate lines |
| --- | ---: | ---: |
| Bullet | Up to 250 ms | 1 |
| Blitz (default) | Up to 900 ms | 1 |
| 10 min | Up to 2.5 seconds | 2 |

These are analysis presets for practice and review. Knight shows an early move,
then updates it as Stockfish searches deeper. Reached depth varies with the
position and hardware. Hover over any preset to see what it does.

## Analyze a position

The board toolbar contains Analyze/Stop, Undo and the Board menu, which includes
**Flip board**. Use the inspector tabs for engine lines, move history and FEN/PGN.
**Capture** brings screen capture to the top of the workspace. **More → Compact**
stacks the workspace in a narrower window. The app embeds Inter for interface text.

- Click a piece and its legal destination, or drag and drop it. Promotion opens a
  choice dialog. Castling uses the king's standard destination square.
- **Show best move** is enabled by default. Red hollow square outlines mark the
  source and destination, a red arrow shows the move, and a hollow red piece
  previews the destination. Knights use an L-shaped arrow. Captured pieces are
  faded beneath the preview. The heading spells out moves such as **Black knight:
  g8 → f6**, so SAN knowledge is optional. These guides follow board orientation
  and are drawn only from legal analysis for the displayed position. They always
  show the primary best move, even when the lower-Elo training choice differs.
- **Analyze** starts a search. **Settings → Auto-analyze** does this when the
  board changes. **Stop** cancels the current search.
- **Settings → Custom search & training** contains manual search limits and
  the optional **Target Elo** control (1320–3190). Choose **Use Custom** to
  apply them. With the Elo limit on, Stockfish can choose a different training
  move. The arrow and scores show the strongest analysis line.
- Scores are always from White's perspective. `M3` means White has a forced mate
  in three; `M-3` means Black does. Terminal results display as game results and
  are derived from rules, without inventing a search depth.
- The **FEN / PGN** tab supports paste, validation and copy. **Board → Edit position** lets
  you place/remove pieces and explicitly set turn, castling, en passant and clocks.
- Import one PGN mainline using **Load PGN**. Comments, NAGs and nested
  variations are skipped; variations are not retained. **Copy PGN** exports the
  active mainline. **Moves → Analyze game** searches every position sequentially.
- Move labels require completed searches before and after the move, depth ≥ 8
  (or a terminal result). They use configurable logistic expected-score loss from
  the mover's perspective. This is a transparent training heuristic, not a
  calibrated win probability. It accounts for starting evaluation, side and mate
  transitions. Different search depths/times can introduce evaluation noise.
  Book and Brilliant are reserved for verified external book/tactical evidence;
  the current application does not award those labels without that evidence.

## Capture and recognize a board

1. Keep the source board visible. Click **Capture board**, then drag from one
   corner of the board to the opposite corner. Release to start capturing.
2. A clearly recognized starting board links automatically. For an ongoing game,
   compare the detected board with the capture and click **White to move** or
   **Black to move**. Use **Correct pieces** or **Flip orientation** if needed.
3. The analyzer follows confident legal moves and starts analysis on each
   position. If the connection falls behind, choose **Scan again**. Choose
   **Select another board** to change the capture region.

Drop a cropped JPG or PNG to read a still position. **More capture options**
contains a picture path field, the last region, pause and manual calibration.
For an unfamiliar theme, make the analyzer show the captured position using
PGN, FEN or the board editor, then use **Learn matching board** and choose which
color is at the bottom. Future scans can use that saved calibration.

The reader fits a square grid within small margins and supports the standard
piece style in the supplied screenshot and previously learned themes. Keep all
64 squares visible and the board level. A new crop or a different theme can need
a rescan or calibration. For an ongoing image, the selected turn initializes the
position without previous moves. When following a live capture, Knight can
confirm kingside or queenside castling from the visible move. Enter known
castling rights and the en passant square in the review if available.
Move counters begin at 0 / 1.

WGC captures the selected monitor because Windows exposes window/monitor capture
items, not arbitrary rectangle items. D3D11 crops the ROI on the GPU before CPU
readback; the rest of the desktop is never read into CPU image buffers. A rectangle
must fit on one monitor. Negative monitor origins are supported. Display changes
require reselecting the region. Protected content may appear blank. No capture
permission or security settings are modified by the application.

## Share analysis

Open **More → Share**, enter an address and an 8+ character session key, and
confirm participant consent. The host controls the board; one guest follows the
position, complete move history, visible engine-active flag and finished candidate
moves. Both participants see connection status. Disconnect returns to local mode.

`127.0.0.1:7531` is useful for two local instances. For another computer, the host
binds to its own LAN IP and the guest enters that address. This initial protocol
uses unencrypted TCP and is intended for trusted LANs or authenticated tunnels.
It has bounded messages, a versioned consent handshake, legal history/PV checking,
strict revisions, timeouts and heartbeats. There is no cloud relay, automatic
firewall configuration, public matchmaking, multi-guest room or automatic guest
reconnect. The host accepts a new guest after disconnection.

## Local data

`%LOCALAPPDATA%\KnightAnalyzer\` contains:

- `settings.toml`: engine/capture settings and the last region.
- `classification.toml`: expected-score classification thresholds.
- `recognition.json`: calibrated theme templates.
- `history.db`: SQLite position history and finished primary evaluations.

Saved positions can be reopened from **More → Saved**. The current game mainline is not
automatically restored on launch; export PGN to keep it. No data is sent anywhere
unless you explicitly create or join a shared session.

## Build from source

Install [Rust with rustup](https://rustup.rs/) using Rust 1.97 or newer, [Git](https://git-scm.com/),
and a Windows x64 C/C++ toolchain. Use the MSVC Rust toolchain with the **Desktop
development with C++** workload and a Windows SDK, or use the GNU Rust toolchain
with MinGW-w64 GCC on your PATH. Run these commands in PowerShell:

```powershell
git clone https://github.com/xnlln/Knight.git
Set-Location Knight
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\Fetch-Stockfish.ps1
cargo run --release --locked -p chess-analyzer
```

The fetch script downloads and verifies the pinned Stockfish build. The
recognition templates and Inter fonts are already in the source tree.

## Development

```powershell
cargo check --workspace --locked
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all -- --check
cargo build --release --locked -p chess-analyzer
```

Run the hardware-dependent tests explicitly on an unlocked desktop:

```powershell
$env:STOCKFISH_PATH = (Resolve-Path resources/stockfish/stockfish.exe).Path
cargo test -p analyzer-engine -- --ignored --nocapture
cargo test -p analyzer-capture -- --ignored --nocapture
```

`scripts/Test.ps1` runs these checks, with `-Integration` for engine/GPU tests.
`scripts/Package.ps1` builds and assembles `dist/Knight/` and `dist/Knight-windows-x64.zip`.
`scripts/Fetch-Stockfish.ps1` retrieves the pinned official engine archive.
See [VALIDATION.md](VALIDATION.md) for actual results and untested hardware cases.

## Workspace

| Crate | Responsibility |
| --- | --- |
| `app` | Native executable and viewport |
| `ui` | egui panels, vector chess pieces, board input and orchestration |
| `capture` | Win32 selector, monitor geometry, WGC/D3D11 worker and latest frame |
| `board_recognition` | Calibration, segmentation, confidence, orientation and transition gates |
| `chess_core` | FEN, legal moves, SAN, PGN, repetition/draw status |
| `engine` | Async UCI actor, one subprocess, parsing, Multi-PV and cancellation |
| `analysis` | Evaluation perspective and evidence-based training labels |
| `networking` | Versioned host/guest LAN protocol and synchronization |
| `storage` | TOML configuration and SQLite persistence |

The capture frame mailbox and recognition job/result mailboxes each hold one
replaceable item. Engine commands are bounded to two; engine/session snapshots use
Tokio watch channels. Slow consumers do not accumulate obsolete frames. Recognition
skips unchanged frames after temporal stabilization. GPU textures are reused;
CPU capture buffers currently allocate once per delivered frame. Further buffer
pooling and real-world recognition benchmarking remain optimization work.

## License and references

Application source: GPL-3.0-or-later; see `LICENSE`. Stockfish retains its own
copyright, GPL license, authors and source. The portable package includes the
unmodified upstream Stockfish archive as well as application source.

- [egui/eframe](https://docs.rs/eframe/0.37.0/eframe/)
- [shakmaty](https://docs.rs/shakmaty/0.30.3/shakmaty/)
- [Microsoft WGC free-threaded frame pool](https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.direct3d11captureframepool.createfreethreaded)
- [Official Stockfish 19 release](https://github.com/official-stockfish/Stockfish/releases/tag/sf_19)
- [Rust for Windows](https://github.com/microsoft/windows-rs)
