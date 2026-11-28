# Third-party components

Knight uses Rust crates under their respective upstream licenses. Cargo.lock pins
the exact dependency graph; `cargo metadata --locked --format-version 1` lists
license identifiers, repository URLs and local source paths. `cargo vendor --locked`
can prepare dependency sources for an offline source distribution.

Principal direct dependencies:

| Component | License |
| --- | --- |
| egui / eframe | MIT OR Apache-2.0 |
| windows-rs | MIT OR Apache-2.0 |
| shakmaty | GPL-3.0-or-later |
| image | MIT OR Apache-2.0 |
| Tokio | MIT |
| serde / serde_json | MIT OR Apache-2.0 |
| TOML | MIT OR Apache-2.0 |
| rusqlite | MIT |
| SQLite amalgamation | Public domain |
| thiserror | MIT OR Apache-2.0 |
| Stockfish 19 | GPL-3.0; see resources/stockfish/COPYING.txt |
| Inter 4.1 (Regular and SemiBold) | SIL Open Font License 1.1; see crates/ui/fonts/LICENSE.txt |

Displayed chess pieces are original vector drawing code in `crates/ui/src/board.rs`.
The independent recognition templates in `resources/recognition/wikipedia.json`
derive from Cburnett's standard chess artwork (CC BY-SA 3.0), distributed as PNGs
by chessboardjs (MIT). See `resources/recognition/README.md` and the adjacent
license notices for source, attribution, transformations and rebuilding.
The UI fonts are embedded from the [upstream Inter release](https://github.com/rsms/inter/releases/tag/v4.1).
