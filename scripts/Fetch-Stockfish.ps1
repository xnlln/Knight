$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $root 'resources/stockfish'
$download = Join-Path $dir 'download'
New-Item -ItemType Directory -Force -Path $download | Out-Null
$uri = 'https://github.com/official-stockfish/Stockfish/releases/download/sf_19/stockfish-windows-x86-64-universal.zip'
$archive = Join-Path $download 'stockfish.zip'
Invoke-WebRequest -Uri $uri -OutFile $archive
Expand-Archive -LiteralPath $archive -DestinationPath (Join-Path $download 'unpacked') -Force
$source = Join-Path $download 'unpacked/stockfish'
$exe = Join-Path $source 'stockfish-windows-x86-64-universal.exe'
$expected = '45BC8E4969147DB9C2EB533810637994619BFF0EACC81CCFD9854394901BCBD0'
if ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -ne $expected) { throw 'Stockfish executable checksum mismatch' }
Copy-Item -LiteralPath $exe -Destination (Join-Path $dir 'stockfish.exe')
Copy-Item -LiteralPath (Join-Path $source 'Copying.txt') -Destination (Join-Path $dir 'COPYING.txt')
Copy-Item -LiteralPath (Join-Path $source 'AUTHORS') -Destination (Join-Path $dir 'AUTHORS')
Write-Output 'Installed verified official Stockfish 19 x64 universal build.'
