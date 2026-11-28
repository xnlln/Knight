# Independent piece references

`wikipedia.json` contains CPU silhouette templates compiled from twelve standard
chess piece PNGs. They are independent of the user's ongoing-game test picture.
The JSON is embedded in the executable; no network connection is used to read a board.

Artwork: standard chess pieces by **Cburnett**, Wikimedia Commons, licensed here
under **CC BY-SA 3.0**. Original set and author:

- https://commons.wikimedia.org/wiki/Category:SVG_chess_pieces/Standard_transparent
- https://commons.wikimedia.org/wiki/User:Cburnett
- https://commons.wikimedia.org/wiki/File:Chess_plt45.svg
- https://creativecommons.org/licenses/by-sa/3.0/

The PNG rasterizations are from the `wikipedia` set in **chessboardjs** by Chris
Oakman (MIT), pinned to commit `bfb9315cd44d22c4a3ccc883ab4c0b42e902557e`:

https://github.com/oakmac/chessboardjs/tree/bfb9315cd44d22c4a3ccc883ab4c0b42e902557e/website/img/chesspieces/wikipedia

Changes: resized to 80/81-pixel squares, composited over normal and highlighted
brown-board colors, background-normalized and reduced to silhouette feature
vectors. The derived template data remains CC BY-SA 3.0. Full notices are in
`ARTWORK-LICENSE.txt` and `REFERENCE-LICENSE.txt`.

To reproduce from independent references, run `scripts/Build-Recognition.ps1`.
It downloads the twelve pinned PNGs to `target/wikipedia-reference`, then runs
the Rust `build_reference` example. The real JPG regression fixture is used only
to test the model, never to build it.

This model supports the standard artwork tested in Screenshot.jpg. Other piece
artwork may need corrections or the existing matching-board calibration flow.
