# Bundled Stockfish

Official Stockfish 19, x64 universal NNUE build, downloaded from:
https://github.com/official-stockfish/Stockfish/releases/tag/sf_19

Unmodified executable renamed to `stockfish.exe` for a stable local path.
SHA-256: `45bc8e4969147db9c2eb533810637994619bff0eacc81ccfd9854394901bcbd0`

GPL license: `COPYING.txt`. Authors: `AUTHORS`.
The portable release retains the original upstream ZIP with source, scripts and
documentation. For a source checkout, run
`powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\Fetch-Stockfish.ps1`
from the project root to install the verified engine beside this file.
This is a separate UCI subprocess. The app makes no Elo guarantee.
