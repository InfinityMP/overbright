# Saved races in Quick Race: the list's shot

The `qrsaved` shot shows the saved-race strip in Quick Race: the "Quick Race Mode Select" screen with one entry, the
fixture pack's preset "Docs sprint", its mode's icon in the strip and its name under it. The picture holds the game's
art and is kept out of the repository.

Regenerate it with a sandboxed data folder (never the player's):

1. Write the fixture pack into a maps folder of the sandbox:
   `SAVED_RACES_FIXTURE_DIR=<sandbox>/data/maps cargo test --release --features dev-harness --bin game -- --ignored saved_race_shot_fixture`
2. `NFSU2_DATA_DIR=<sandbox>/data NFSU2_AUDIO_HOST=none game --shot qrsaved <out>.png`

With no pack enabled the target writes this fixture itself when the data folder is under the temp folder (a checks run); elsewhere it stops with "no race preset is enabled". The `qrmode` shot is the same with or without the pack.
