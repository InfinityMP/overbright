# opus-decoder 0.1.1 with its debug logging removed and one shift made explicit

This is opus-decoder 0.1.1 as published on crates.io (https://github.com/TadeuszWolfGang/Rusopus, MIT or Apache-2.0:
`LICENSE-MIT`, `LICENSE-APACHE`, taken from that repository), used through `[patch.crates-io]` in the workspace's
`Cargo.toml`. Its `tests` folder and the two unit test modules that read the RFC test vectors (`src/packet.rs`,
`src/silk/mod.rs`) are left out, as the vectors are not part of the crate.

**The change** (`src/celt/bands.rs`, `src/celt/mod.rs`, `src/celt/mdct.rs`): the published crate still holds its author's
debug logging. While it decodes, it tries to open a log file at a fixed path in the author's home folder, several times a
packet, and would write to it where that folder exists. All of that is removed. The decoding itself is unchanged: 73
streams (speech, music and low delay; mono and stereo; 12 to 160 kbit/s; 2.5, 20 and 60 ms frames), each also with damaged
packets, give the same samples and the same errors as the published crate.

**Second change** (`src/celt/vq.rs`, `extract_collapse_mask`): `mask |= 1 << i` on a `u8` overflowed (a panic in a debug
build, a wrong bit in release) when a damaged stream gave more than eight blocks. libopus keeps the mask in an unsigned
char, so a block past the eighth drops out; the shift is now `checked_shl(..).unwrap_or(0)`, which gives that. Valid
streams are unaffected (their output is hashed in `valid_opus_streams_decode_to_the_same_samples` and
`valid_movie_soundtracks_decode_to_the_same_samples`).

**When opus-decoder is updated:** if the new version opens no files, delete this folder, the two `[patch.crates-io]`
entries (`Cargo.toml`, `fuzz/Cargo.toml`) and the `exclude` entry. The release scan of the packages reports the path if it
comes back.

**Third change** (`src/celt/bands.rs`, `transform_fill_for_quant` time-divide loop): `fill |= fill << blocks_orig` is `checked_shl(..).unwrap_or(0)`, so a
shift of 32 or more bits (not reachable by the fuzz tests, but not excluded by the code either) drops the bits instead of
panicking in a debug build or wrapping in a release build. Valid streams never shift that far. The tests
`damaged_opus_packets_are_errors_never_panics` and `damaged_real_opus_packets_are_errors_never_panics` (ob-assets) feed
random and damaged packets to the decoder.
