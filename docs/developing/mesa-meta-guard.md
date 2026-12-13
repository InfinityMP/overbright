# Mesa meta guard

`crates/ob-render/src/render/core/meta_guard.rs`, Linux only.

## The driver race

Mesa's shared Vulkan runtime (`src/vulkan/runtime/vk_meta.c`, Mesa 26.3 and its main branch at the
time of writing) caches the pipelines and layouts of a driver's internal work (copies, clears,
resolves, decompressions, query copies) in one hash table per device. `vk_meta_lookup_object`
searches the table under its lock, unlocks, and only then reads the entry's value
(`entry->data`); `vk_meta_cache_object` does the same when it finds an existing entry. An insert
on another thread that grows the table (`_mesa_hash_table_rehash`: at the 33rd, 65th, 129th …
entry) frees the old entries in between, so the lookup can return memory that has been reused.

Observed on RADV (Mesa 26.3.1) in a full run of the game's unit tests on a heavily
loaded machine: a world load's texture arrays, uploaded on several threads at once
(`TextureArrays::new`), faulted in `vkCmdCopyBufferToImage` on a pipeline layout handle of
`0x00ff00ff00ff00ff` (texel bytes) returned by `vk_meta_get_pipeline_layout`. The device's table
held 34 entries with room for 64: it had just grown from 32. Recording command buffers on several
threads at once is valid Vulkan; the race is the driver's. It needs a fresh device (the table grows
only while new internal variants are made) and a thread preempted inside that short window, so it
shows mostly where many devices are opened and loaded under load (the test binary).

## The guard

On a Vulkan device whose driver is Mesa's (`driver_info` names Mesa), the game opens the device as
wgpu-hal's `open` does (the same extensions, features and queue) and wraps the entry points of
the commands that can reach that table: buffer and image copies, blits, fills and updates, image and
attachment clears, resolves, pipeline barriers and event waits (layout transitions can decompress),
query resets and copies, and render pass begin, next subpass and end. Every wrapped call takes one
process-wide lock, so no lookup overlaps an insert. Draws, binds and dispatches are not wrapped.
The wrapped calls are short, so threads that record in parallel (the render jobs, loads) wait on
each other for very little time.

The driver's own entry points are kept per device, not once per process. The hooks come in a few
sets; a guarded device takes the set that already holds its driver's entry points (devices of one
driver share it), or a free one, and `vkDestroyDevice` is wrapped as well so the set is freed with the
last device that uses it. This matters because the Vulkan loader unloads a driver with the last
instance and may load it again at another address: a device opened after that (the test binary opens
and drops many) has new entry points and takes a free set, instead of finding the old ones and being
opened unguarded. Two drivers live at once (RADV and lavapipe, say) each use their own set; only when
every set is held by other drivers is a device opened the plain way, with a warning in the log.

- `NFSU2_VK_META_GUARD=0` opens the device the plain way (for measurement).
- Other drivers and backends (DX12, Metal, GL, non-Mesa Vulkan) are opened as before.
- Not covered: the ray-tracing extension's acceleration-structure builds, which wgpu loads from
  the instance rather than the device table (the experimental Ray Traced tier).
- Tests: `meta_guard::tests::a_mesa_device_records_its_copies_under_the_guard`,
  `a_device_opened_after_the_first_instance_is_dropped_is_guarded_too` (run alone, the driver is
  reloaded in between and often lands at another address) and
  `a_driver_loaded_again_at_another_address_gets_a_hook_set` (the sets, with stand-in entry points).

The fix belongs in Mesa (read `entry->data` before unlocking); the guard stays until the fixed
Mesa is what players have.
