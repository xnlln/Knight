$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$commit = 'bfb9315cd44d22c4a3ccc883ab4c0b42e902557e'
$refs = Join-Path $root 'target/wikipedia-reference'
New-Item -ItemType Directory -Force -Path $refs | Out-Null
foreach ($color in @('w','b')) {
    foreach ($role in @('K','Q','R','B','N','P')) {
        $url = "https://raw.githubusercontent.com/oakmac/chessboardjs/$commit/website/img/chesspieces/wikipedia/$color$role.png"
        $file = Join-Path $refs ($color + $role.ToLowerInvariant() + '.png')
        Invoke-WebRequest -Uri $url -OutFile $file
    }
}
Push-Location $root
try {
    cargo run --locked -p analyzer-recognition --example build_reference -- $refs 'resources/recognition/wikipedia.json'
    if ($LASTEXITCODE -ne 0) { throw 'Reference compilation failed' }
} finally { Pop-Location }
