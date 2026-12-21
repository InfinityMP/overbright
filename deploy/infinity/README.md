# Putting Overbright on Infinity

What the services need for this game, ready to copy. Steps 1 to 3 are live since 2026-12-19.
How it works is in [docs/developing/infinity.md](../../docs/developing/infinity.md).

1. **Beholder**: add `beholder-game.toml` to its `games.toml`. Until then public lobbies are refused and not listed; friends'
   lobbies work without it.
2. **Identity Provider**: add the line of `identity-game.toml`. Until then friends see the id, `overbright`, not the name.
3. **The server**: build `ob-records`, install it with `ob-records.service`, put a TLS proxy in front of
   `127.0.0.1:7300`, and open its meeting server's UDP port (27021) in the firewall. Back up with `ob-records backup`.
   The proxy must pass the player's address in `X-Forwarded-For` for the flood rule (`--flood`, or
   `OVERBRIGHT_FLOOD=off|watch|enforce`; `watch` when unset; docs/developing/infinity.md, "Flooding").
4. **Privacy**: `privacy.md` is a draft for the network's privacy text. The owner approves it before records are kept.
5. **A release** of this fork, made on GitHub by its tag (docs/developing/infinity.md, "Releases"), since the Launcher
   installs a published package with its size and SHA-256.
6. **The Launcher**: a `data/games/overbright/` entry from `launcher/infinity.json` (fill in what is in capitals, and
   the size) and `launcher/recomplauncher.json`. The second differs from this repository's own: its setup step is
   `game --set-root`, which checks the player's folder and keeps it in the data folder, Play starts the game itself, and
   `overbright` is the front end behind the caret. It has no settings to translate; `tools/i18n/game_texts.py` writes its
   `en.lang`. It also needs the art (`cover`, `hero`, `logo`, `square`), which is not in this repository. The Launcher
   refuses the entry until size and SHA-256 are real. The Launcher's own session makes the commit there.

The server's address is `overbright.infinitymp.dev` (HTTPS, and UDP 27021), built into the game
(`crates/ob-infinity/src/lib.rs`): `--url` is `https://overbright.infinitymp.dev`. Step 3 must come before 6: without
the meeting server the game can make no lobbies.
