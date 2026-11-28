param([switch]$Integration)
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    cargo fmt --all -- --check
    if ($LASTEXITCODE -ne 0) { throw 'Formatting check failed' }
    cargo check --workspace --locked
    if ($LASTEXITCODE -ne 0) { throw 'Cargo check failed' }
    cargo clippy --workspace --all-targets --locked -- -D warnings
    if ($LASTEXITCODE -ne 0) { throw 'Clippy failed' }
    cargo test --workspace --locked
    if ($LASTEXITCODE -ne 0) { throw 'Unit tests failed' }
    if ($Integration) {
        $env:STOCKFISH_PATH = (Resolve-Path 'resources/stockfish/stockfish.exe').Path
        cargo test -p analyzer-engine --locked -- --ignored --nocapture
        if ($LASTEXITCODE -ne 0) { throw 'Stockfish integration tests failed' }
        cargo test -p analyzer-capture --locked -- --ignored --nocapture
        if ($LASTEXITCODE -ne 0) { throw 'WGC integration tests failed' }
    }
} finally { Pop-Location }
