param([string]$Name='Knight')
$ErrorActionPreference = 'Stop'
if ($Name -notmatch '^[A-Za-z0-9._-]+$') { throw 'Package name must be a simple directory name' }
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    cargo build --release --locked -p chess-analyzer
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed' }
    $metadata = cargo metadata --no-deps --locked --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or -not $metadata.target_directory) { throw 'Could not locate the Cargo build directory' }
    $executable = Join-Path $metadata.target_directory 'release/chess-analyzer.exe'
    if (-not (Test-Path 'resources/stockfish/stockfish.exe') -or -not (Test-Path 'resources/stockfish/download/stockfish.zip')) {
        & "$PSScriptRoot/Fetch-Stockfish.ps1"
    }
    $out = Join-Path $root "dist/$Name"
    New-Item -ItemType Directory -Force -Path "$out/resources/stockfish", "$out/resources/fonts", "$out/source/resources" | Out-Null
    Copy-Item -LiteralPath $executable -Destination $out
    Copy-Item -LiteralPath 'README.md','VALIDATION.md','LICENSE','PLAN.md','THIRD_PARTY.md' -Destination $out
    Copy-Item -LiteralPath 'resources/stockfish/stockfish.exe','resources/stockfish/COPYING.txt','resources/stockfish/AUTHORS','resources/stockfish/README.md' -Destination "$out/resources/stockfish"
    Copy-Item -LiteralPath 'resources/stockfish/download/stockfish.zip' -Destination "$out/resources/stockfish/upstream-stockfish-19.zip"
    Copy-Item -LiteralPath 'crates','scripts','config' -Destination "$out/source" -Recurse -Force
    Copy-Item -LiteralPath 'resources/recognition' -Destination "$out/source/resources" -Recurse -Force
    Copy-Item -LiteralPath 'resources/recognition' -Destination "$out/resources" -Recurse -Force
    Copy-Item -LiteralPath 'crates/ui/fonts/LICENSE.txt' -Destination "$out/resources/fonts/Inter-LICENSE.txt"
    Copy-Item -LiteralPath 'Cargo.toml','Cargo.lock','README.md','LICENSE','PLAN.md','THIRD_PARTY.md' -Destination "$out/source"
    Compress-Archive -Path "$out/*" -DestinationPath (Join-Path $root "dist/$Name-windows-x64.zip") -Force
    Write-Output "Portable release: $out/chess-analyzer.exe"
} finally { Pop-Location }
