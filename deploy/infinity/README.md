# Putting Overbright on Infinity

What the services need for this game, ready to copy. Nothing here is live: each step changes somebody's running service.
How it works is in [docs/developing/infinity.md](../../docs/developing/infinity.md).

1. **Beholder**: add `beholder-game.toml` to its `games.toml`. Until then public lobbies are refused and not listed; friends'
   lobbies work without it.
2. **Identity Provider**: add the line of `identity-game.toml`. Until then friends see the id, `overbright`, not the name.
3. **The server**: build `ob-records`, install it with `ob-records.service`, put a TLS proxy in front of
   `127.0.0.1:7300`, and open its meeting server's UDP port (27021) in the firewall. Back up with `ob-records backup`.
4. **Privacy**: `privacy.md` is a draft for the network's privacy text. The owner approves it before records are kept.
5. **A release** of this fork, since the Launcher installs a published package with its size and SHA-256.
6. **The Launcher**: a `data/games/overbright/` entry from `launcher/infinity.json` (fill in what is in capitals, and
   the size) and `launcher/recomplauncher.json`. That one is this repository's own without the game language row, which
   Overbright's launcher has too, so it has no settings to translate; `tools/i18n/game_texts.py` writes its `en.lang`. It
   also needs the art (`cover`, `hero`, `logo`, `square`). The Launcher refuses the entry until size and SHA-256 are real.

Step 3 must come before 6: without a meeting server the game can make no lobbies.
