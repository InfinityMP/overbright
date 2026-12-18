# Media decoders: licence review

Pack movies in AV1, pack sounds in open formats and the soundtracks of those movies need decoders. This page is the
review that came before any code (#96): what was chosen, what was refused and why, what each choice adds to the build.
The rule for every new dependency is the one of the whole project: its licence must be compatible with
GPL-3.0-or-later, it is credited in `THIRD-PARTY-NOTICES.md`, and `scripts/release/crate_licenses.py` must accept it for
the Linux and the Windows build (it fails the release otherwise, and puts the licence text in `THIRD-PARTY-LICENSES.txt`).

Checked on 2026-12-17 against crates.io and the projects' repositories. `crate_licenses.py` was run on the tree with these
crates for `x86_64-unknown-linux-gnu` and `x86_64-pc-windows-gnu`: both pass with 0 problems.

## What is used

| Purpose | Crate | Licence | Why this one |
|---|---|---|---|
| AV1 video | `rav1d` 1.1.0 (memorysafety/rav1d, Prossimo / ISRG) | BSD-2-Clause | The Rust port of dav1d, the AV1 decoder everyone ships. Bit-exact with dav1d on its conformance streams. Published 2025-05-06, the repository is active (last push 2026-12-13). No C code. |
| Matroska / WebM container | `matroska-demuxer` 0.8.2 | Zlib OR MIT OR Apache-2.0 | Pure Rust, no dependencies of its own, released 2026-12-13. Reads blocks of any track type (Symphonia's MKV reader is for audio tracks). |
| IVF container | none: 32-byte header + 12-byte frame headers, read by `media::container` | – | Too small for a dependency. |
| WAV, FLAC, Ogg Vorbis, MP3 | `symphonia` 0.5.5 (already used for the player's music and FLAC engine recordings) | MPL-2.0 | Only the `wav`, `pcm`, `flac`, `ogg`, `vorbis` and `mp3` features are built in. MPL-2.0 is compatible with GPL-3.0 (its section 3.3); the files are used unmodified. |
| Opus | `opus-decoder` 0.1.1 | MIT OR Apache-2.0 | Pure Rust, `#![forbid(unsafe_code)]`, passes the 12 RFC 8251 test vectors, one dependency (`thiserror`, already in the tree). Built from a copy in `third_party/opus-decoder` without the author's debug logging, which opened files while decoding (its `OVERBRIGHT.md`). Young (March 2026) but has 180,000 downloads a month; a broken Opus file is only a file that does not play (see "Untrusted input"). Opus is what WebM files from ffmpeg and browsers carry, so leaving it out would reject most movies. |

New crates they bring in (all permissive, all already accepted by `crate_licenses.py`): `assert_matches`, `atomig`
(+ `atomig-macro`), `paste`, `raw-cpuid` (MIT), `strum` (+ `strum_macros`, `heck`; MIT), `to_method` (CC0-1.0),
`zerocopy` 0.7 (the tree had 0.8 before; BSD-2-Clause OR Apache-2.0 OR MIT), and Symphonia's `symphonia-format-riff`,
`symphonia-codec-pcm` (MPL-2.0) with `extended` (MIT).

## What was refused

| Candidate | Why not |
|---|---|
| `rav1d-safe` (a "safe SIMD" fork) | AGPL-3.0-only OR a commercial licence. AGPL-3.0 is not on the list the release script accepts and would add network-use terms to a GPL-3.0-or-later program. |
| `dav1d` crate / libdav1d | BSD-2-Clause, but the C library: needs meson, ninja and nasm at build time, or a system library the player may not have, and a second C toolchain path for the Windows cross build. |
| libaom, `libgav1`, FFmpeg bindings | C/C++ libraries, patents and licence notes (FFmpeg's builds are often GPL-2-only or LGPL with exceptions), huge build. |
| `opus` / `audiopus` (libopus bindings) | C library plus cmake in the image; the pure-Rust decoder does the job. |
| `re_rav1d` (Rerun's fork of rav1d) | Same code and licence, a fork with its own release rhythm; the upstream crate is current. |
| Symphonia 0.6 | Not needed: 0.5.5 decodes every format listed; moving the player's music decoder to a new major version is not part of this change. |
| MP4/MKV audio through Symphonia's `mkv` | It cannot give video blocks. |

## What it adds to the build

- **No assembler needed.** `rav1d`'s `asm` feature compiles its x86-64 and ARM64 kernels with `nasm` (≥ 2.14, through
  `nasm-rs`) and `cc`. The release image (`scripts/release/container/Containerfile`: Ubuntu 22.04, gcc, mingw-w64) has
  no nasm, and the determinism cross build (musl and Windows) must stay buildable anywhere. So the default build uses
  rav1d without `asm`: pure Rust, builds for glibc, musl and Windows-gnu with the same toolchain as everything else.
  The feature `av1-asm` of `ob-assets` turns the kernels on for a build that has nasm (`apt install nasm` in the image is
  the whole change). The feature builds and is unmeasured: this machine has no nasm, so every decode time in the docs is the default pure-Rust build.
- **Only the game and Studio carry it.** AV1 sits behind the `av1` feature of `ob-assets`, which the game (`nfsu2`) and
  `ob-studio` switch on. `ob-world`, the verification worker and the servers do not link rav1d, and their build and
  the cross-build determinism gate are unchanged.
- **Size.** rav1d is 263,000 lines of Rust (a 1.4 MB crate download). The game binary (dev-harness release, the fast
  profile without LTO) is 58.34 MB with the `av1` feature and 56.34 MB without it: 2.0 MB (3.5 %).
- **A patched copy.** rav1d 1.1.0 panics on some damaged streams (an error path unwraps a frame header already dropped)
  and its C entry points cannot unwind, so the panic aborts the process. The workspace therefore builds rav1d from
  `third_party/rav1d` (`[patch.crates-io]`; BSD-2-Clause, `COPYING` kept): the error path is fixed and the entry points
  and worker threads catch panics. `third_party/rav1d/OVERBRIGHT.md` says exactly what differs and when to drop it. The ARM
  assembly is left out of the copy (the game ships for x86-64).
- **Open Rust-version.** rav1d needs Rust 1.79; the project's toolchain is 1.98.

## Untrusted input

Media in a pack is another person's file. Every reader here: reads through size and dimension limits
(`media::Limits`), never trusts a count or length field for an allocation, returns an error instead of panicking, and
runs the decoders inside `catch_unwind` (rav1d's patch included), so a bug in a decoder means "this file does not play" (the log says why and
the original movie or sound plays), not a crash. `fuzz/` has targets for the container readers and the audio reader, and
the test suites mutate valid files.
