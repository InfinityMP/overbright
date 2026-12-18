# naga 30.0.1 with one change

This is naga 30.0.1 as published on crates.io (https://github.com/gfx-rs/wgpu, MIT or Apache-2.0: `LICENSE.MIT`,
`LICENSE.APACHE`), used through `[patch.crates-io]` in the workspace's `Cargo.toml`.

**The change** (`src/back/spv/mod.rs`, `src/back/spv/writer.rs`; marked "Overbright patch"): the SPIR-V writer declares
the `SampleMask` built-in, read or written, as `array<u32, 1>` and loads and stores element 0. naga declares it as a
plain `u32`, which Vulkan does not allow (VUID-SampleMask-SampleMask-04359,
[gfx-rs/wgpu#7311](https://github.com/gfx-rs/wgpu/issues/7311)) and which AMD's own driver crashes on. Nothing else a
module holds changes.

**When wgpu is updated:** if the new naga writes the array itself, delete this folder, the `[patch.crates-io]` entry and
the `exclude` entry. Otherwise copy the new naga here and make the change again. The test
`every_module_is_valid_vulkan_spirv` (crates/ob-render) fails without it.
