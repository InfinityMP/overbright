# Third-party notices

Overbright is licensed under the GNU General Public License v3.0 or later (see LICENSE). It contains code derived from the following third-party work, each under its own license (all GPL-3-compatible), whose notices are kept below.

## AMD FidelityFX Super Resolution 1.0 (FSR 1)

Used in `crates/ob-render/src/render/fsr.wgsl` and `crates/ob-render/src/render/enh/post/fsr.rs` (EASU and RCAS passes,
ported to WGSL). Upstream: AMD GPUOpen, FidelityFX Super Resolution 1.0.

Copyright (c) 2021 Advanced Micro Devices, Inc. All rights reserved.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## Sofia Sans Semi Condensed (fonts)

Used by the launcher and Studio through the shared look crate (`crates/ob-look/fonts/SofiaSansSemiCondensed-*.ttf`,
embedded in `overbright` and `overbright-studio`). Upstream: https://github.com/lettersoup/Sofia-Sans (the
variable fonts `SofiaSansSemiCondensed[wght].ttf` and
`SofiaSansSemiCondensed-Italic[wght].ttf`, as distributed by Google Fonts).
The embedded files are modified versions: static instances at weights 450,
600 (upright and italic), 700 and 800 (italic), subset to Latin, with the
pair kerning moved into a `kern` table and renamed "Sofia Sans Semi Condensed
Overbright"; `tools/cut_fonts.py` makes them. Licence: SIL Open Font License
1.1 (full text in `crates/ob-look/fonts/OFL.txt`; the launcher embeds it as
`font::LICENCE`):

```
Copyright 2019 The Sofia Sans Project Authors (https://github.com/lettersoup/Sofia-Sans)

This Font Software is licensed under the SIL Open Font License, Version 1.1.
```

## egui, egui-winit, egui-wgpu (Studio and map editor UI)

Studio and its map editor (`overbright-studio`, `crates/ob-studio-gui/`) draw their window with egui 0.37
(https://github.com/emilk/egui), used as Rust crates, unmodified: MIT OR Apache-2.0,
by Emil Ernerfeldt and the egui contributors. Their licence texts,
with those of every other crate, are in THIRD-PARTY-LICENSES.txt of a release. egui's
bundled default fonts are not built in (Studio uses the Sofia Sans faces above).

## windows (DirectInput bindings)

The Windows force-feedback output (`crates/ob-pad/src/pad/ff_out/dinput.rs`) calls DirectInput 8 through Microsoft's
`windows` crate 0.62 (https://github.com/microsoft/windows-rs), used as a Rust crate, unmodified:
MIT OR Apache-2.0, by Microsoft. Its licence texts are in THIRD-PARTY-LICENSES.txt of a release.

## QUIC transport, TLS and message encoding (online play)

The online crates (`crates/ob-net-proto`, `crates/ob-net`, `crates/ob-server`) use, as Rust crates, unmodified:
`quinn`, `quinn-proto` and `quinn-udp` (QUIC; MIT OR Apache-2.0, by the quinn contributors,
https://github.com/quinn-rs/quinn), `rustls` and `rustls-webpki` (TLS 1.3 with the `ring` provider; Apache-2.0 OR ISC OR MIT,
https://github.com/rustls/rustls), `rcgen` (the server's self-signed certificate; MIT OR Apache-2.0,
https://github.com/rustls/rcgen), `spake2` with `curve25519-dalek` and `hkdf` (the room code's password-authenticated
key exchange; MIT OR Apache-2.0 / BSD-3-Clause, by the RustCrypto and dalek-cryptography contributors,
https://github.com/RustCrypto/PAKEs), `postcard` (message encoding; MIT OR Apache-2.0, https://github.com/jamesmunns/postcard),
`tokio` (the async runtime; MIT, https://github.com/tokio-rs/tokio), and, in the `ob-server` program only,
`rusqlite` and `libsqlite3-sys` (the verified-play server's store; MIT, https://github.com/rusqlite/rusqlite) with
SQLite itself built in (public domain, https://sqlite.org/copyright.html), with the crates they bring in (`x509-parser`,
`asn1-rs`, `der-parser`, `yasna`, `socket2`, `time` and others, all MIT, Apache-2.0, BSD or ISC). All are
GPL-3-compatible. Their licence texts are in THIRD-PARTY-LICENSES.txt of a release, which
`scripts/release/crate_licenses.py` writes for the programs that link them.

## HTTP, SQLite and signatures (Infinity)

Used as Rust crates, unmodified; their licence texts, with those of every other crate, are in THIRD-PARTY-LICENSES.txt of
a release. By `crates/ob-infinity` (in the game): ureq 3.5.0 (https://github.com/algesten/ureq, MIT OR Apache-2.0), ring
0.17.14 (https://github.com/briansmith/ring, Apache-2.0 AND ISC) and base64 0.23.1 (https://github.com/marshallpierce/rust-base64,
MIT OR Apache-2.0). By the server `crates/ob-records` (not in the game): axum 0.8.9 (https://github.com/tokio-rs/axum, MIT) and
rusqlite 0.37.0 (https://github.com/rusqlite/rusqlite, MIT) with SQLite (public domain).

## Symphonia (WAV, MP3, Ogg Vorbis and FLAC decoding)

The player's own music (`crates/ob-audio/src/audio/trax/own.rs`), FLAC engine recordings of mod packs
(`crates/ob-assets/src/engine_sounds.rs`) and the sounds, speech lines and movie soundtracks of mod packs
(`crates/ob-assets/src/media/`) are decoded with Symphonia 0.5.5 (https://github.com/pdeljanov/Symphonia),
used as Rust crates, unmodified, with only the WAV, PCM, MP3, Ogg, Vorbis and FLAC features built in (`symphonia`,
`symphonia-core`, `symphonia-metadata`, `symphonia-utils-xiph`, `symphonia-bundle-mp3`, `symphonia-bundle-flac`,
`symphonia-codec-vorbis`, `symphonia-codec-pcm`, `symphonia-format-ogg`, `symphonia-format-riff`): MPL-2.0, by Philip
Deljanov and the Symphonia contributors. The
Mozilla Public License 2.0 is compatible with the GPL-3.0 (its section 3.3); the source of these crates is
https://crates.io/crates/symphonia. They bring `encoding_rs` ((Apache-2.0 OR MIT) AND BSD-3-Clause), `extended` (MIT) and
`multiversion_no_op` (Apache-2.0 OR MIT). Their licence texts are in THIRD-PARTY-LICENSES.txt of a release.

## rav1d, matroska-demuxer and opus-decoder (AV1 movies, Opus sound)

The game and Studio play replacement movies of mod packs in AV1 and read sounds in Opus, with these Rust crates
(`crates/ob-assets/src/media/`, feature `av1`): `rav1d` 1.1.0, the Rust port of the dav1d AV1 decoder
(https://github.com/memorysafety/rav1d; BSD-2-Clause, Copyright (c) 2018-2019 VideoLAN and the dav1d authors,
2023-2024 VideoLAN, the dav1d authors and the Internet Security Research Group), with `assert_matches`, `atomig`, `paste`, `raw-cpuid`, `strum`, `to_method` (CC0-1.0) and
`zerocopy` (MIT, Apache-2.0 or BSD-2-Clause); `matroska-demuxer` 0.8.2 (Matroska and WebM files;
Zlib OR MIT OR Apache-2.0, https://github.com/hasenbanck/matroska-demuxer); `opus-decoder` 0.1.1 (a pure-Rust Opus
decoder; MIT OR Apache-2.0, https://github.com/TadeuszWolfGang/Rusopus). rav1d and opus-decoder are changed copies in
`third_party/` (their `OVERBRIGHT.md` describes the change); the others are unmodified. All are GPL-3-compatible. Their licence texts
are in THIRD-PARTY-LICENSES.txt of a release. The review (alternatives, build requirements) is
docs/developing/media-licences.md.

## ruzstd (compressed images of open files)

The importer and the game pack and unpack the pictures of open files (KTX2 with Zstandard) with `ruzstd` 0.9.1, a
pure-Rust Zstandard (https://github.com/KillingSpark/zstd-rs; MIT, Copyright (c) 2019 Moritz Borcherding), unmodified.
Its licence text is in THIRD-PARTY-LICENSES.txt of a release.

## landlock and seccompiler (the verify worker's sandbox on Linux)

The program that re-drives uploaded runs on a server locks itself down with `landlock` (MIT OR Apache-2.0,
https://github.com/landlock-lsm/rust-landlock) and `seccompiler` (Apache-2.0 OR BSD-3-Clause,
https://github.com/rust-vmm/seccompiler), unmodified. Their licence texts are in THIRD-PARTY-LICENSES.txt of a release.

## openxr, openxr-sys and the OpenXR loader (VR, opt-in)

In every release build (the `vr` feature is compiled in; VR stays off until the game is started with `--vr`; `crates/ob-render/src/render/xr/`): the `openxr` crate 0.22 and
`openxr-sys` 0.14 (https://github.com/Ralith/openxrs), used as Rust crates, unmodified: MIT OR Apache-2.0, by
Benjamin Saunders and the openxrs contributors. With their `static` feature they compile the Khronos OpenXR
loader from the OpenXR-SDK sources bundled in `openxr-sys` (https://github.com/KhronosGroup/OpenXR-SDK):
Apache-2.0, Copyright The Khronos Group Inc.; the loader compiles in JsonCpp (bundled in the same sources,
`src/external/jsoncpp`): MIT or public domain, by Baptiste Lepilleur and the JsonCpp authors. `ash` 0.38
(MIT OR Apache-2.0), already in the tree through wgpu, is named directly for the Vulkan handles. The released
builds include the feature and carry these licence texts in THIRD-PARTY-LICENSES.txt.

## FFmpeg (VP6 and MPEG audio tables)

Used in `src/exe_tables/third_party/ffmpeg_vp6.rs` and
`src/exe_tables/third_party/ffmpeg_mpegaudio.rs`: the VP6 decoder's tables
(libavcodec `vp56data.c`, at revision 83386a1f62c0, and
`vp6data.h`, revision 492a3b4b895c) and the MPEG-1 layer III Huffman code tables
and synthesis window of ISO/IEC 11172-3 (libavcodec `mpegaudiodec_common.c`,
revision 24914d60df9d, and `mpegaudiodsp_data.c`, revision 15a0fb58a329),
transcribed to Rust as tables only; no decoder code is taken. Upstream:
https://ffmpeg.org (https://github.com/FFmpeg/FFmpeg). Licence: GNU Lesser
General Public License, version 2.1 or (at your option) any later version.
The LGPL-2.1-or-later permits distribution under the GNU GPL version 3 (its
section 3), which is how these tables are distributed in Overbright.

```
Copyright (C) 2006  Aurelien Jacobs <aurel@gnuage.org>
copyright (c) 2002 Fabrice Bellard

FFmpeg is free software; you can redistribute it and/or
modify it under the terms of the GNU Lesser General Public
License as published by the Free Software Foundation; either
version 2.1 of the License, or (at your option) any later version.

FFmpeg is distributed in the hope that it will be useful,
but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the GNU
Lesser General Public License for more details.
```

## vgmstream (MicroTalk tables)

Used in `src/exe_tables/third_party/vgmstream_utk.rs`: the MicroTalk (UTK)
decoder's reflection coefficients, codebooks and pulse commands from
`src/coding/libs/utkdec.c` (at revision 9cb615c990f1), transcribed
to Rust as tables only. Upstream: https://github.com/vgmstream/vgmstream.
Licence: ISC (vgmstream's `COPYING`):

```
Copyright (c) 2008-2025 Adam Gashlin, Fastelbja, Ronny Elfert, bnnm,
                        Christopher Snowhill, NicknineTheEagle, bxaimc,
                        Thealexbarney, CyberBotX, EdnessP, et al

Portions Copyright (c) 2004-2008, Marko Kreen
Portions Copyright 2001-2007  jagarl / Kazunori Ueno <jagarl@creator.club.ne.jp>
Portions Copyright (c) 1998, Justin Frankel/Nullsoft Inc.
Portions Copyright (C) 2006 Nullsoft, Inc.
Portions Copyright (c) 2005-2007 Paul Hsieh
Portions Copyright (C) 2000-2004 Leshade Entis, Entis-soft.
Portions Public Domain originating with Sun Microsystems

Permission to use, copy, modify, and distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
```

## naga (changed copy)

`third_party/naga` is naga 30.0.1 (https://github.com/gfx-rs/wgpu, MIT or Apache-2.0; its licence texts are in that
folder) with one change to its SPIR-V writer, described in `third_party/naga/OVERBRIGHT.md`.

## SDL (PlayStation pad output reports)

`crates/ob-pad/src/pad/hid_rumble.rs` writes the DualShock 4 and DualSense rumble output reports. The report layouts (ids,
lengths, flag bits, motor offsets, the Bluetooth CRC) follow the public descriptions in SDL 3's HIDAPI drivers
(`SDL_hidapi_ps4.c`, `SDL_hidapi_ps5.c`, https://github.com/libsdl-org/SDL, zlib license). No SDL code is copied.

## SDL (racing wheel product list)

Used in `crates/ob-pad/src/pad/host.rs` (`WHEELS`): the vendor and product ids of the racing wheels SDL 2 lists in
`src/joystick/SDL_joystick.c` (`initial_wheel_devices`), the devices Overbright presents as wheels.
Upstream: https://github.com/libsdl-org/SDL. Licence: zlib.

Copyright (C) 1997-2026 Sam Lantinga <slouken@libsdl.org>

This software is provided 'as-is', without any express or implied
warranty.  In no event will the authors be held liable for any damages
arising from the use of this software.

Permission is granted to anyone to use this software for any purpose,
including commercial applications, and to alter it and redistribute it
freely, subject to the following restrictions:

1. The origin of this software must not be misrepresented; you must not
   claim that you wrote the original software. If you use this software
   in a product, an acknowledgment in the product documentation would be
   appreciated but is not required.
2. Altered source versions must be plainly marked as such, and must not be
   misrepresented as being the original software.
3. This notice may not be removed or altered from any source distribution.

## Format references (no code taken)

These mod formats are read by Overbright's own code, written from the public
sources named here; nothing of them is copied into the tree:

* TexWizard by R-033 (https://github.com/R-033/texwizard, GNU GPL v3.0; release
  1.3 and its wiki): the pack layout (`meta.json` pairs, `textures.bin`,
  `scripts/TexWizard.json`, the `TexturePacks` scan) from `TexWizard.h`. Read by
  `src/formats/texwizard.rs` (docs/modding/texture-packs.md, "TexWizard packs").
* retex by Depth118 (https://github.com/Depth118/retex, MIT OR Apache-2.0):
  its notes on TexMod's `.tpf` container, `docs/texmod-format.md`. Read by
  `src/formats/tpf.rs` (docs/modding/texmod-import.md).
* Darius by nlgxzef (https://github.com/nlgxzef/Darius, MIT; copyright (c) 2020 MaxHwoy): the names, offsets and
  sizes of the car type fields (`CarTypeInfo`, `EngineInfo`, `RigidBodyInfo`, `TireInfo`) that the community's script
  language uses, read in the public source. Overbright's script importer (`crates/ob-studio/src/import/script.rs`)
  keeps a name only when its offset and size equal a field of Overbright's own car record; no code is copied. The
  MIT notice of the library follows, as a courtesy for the names taken from it.

  > Copyright (c) 2020 MaxHwoy
  >
  > Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
  > documentation files (the "Software"), to deal in the Software without restriction, including without limitation
  > the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and
  > to permit persons to whom the Software is furnished to do so, subject to the following conditions: The above
  > copyright notice and this permission notice shall be included in all copies or substantial portions of the
  > Software. THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT
  > LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
  > SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
  > OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
  > DEALINGS IN THE SOFTWARE.
