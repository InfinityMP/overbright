//! Every registered module composes and validates (naga), and the world
//! modules are, text for text, what the string surgery made before the composer
//! (the oracle below; to be deleted with the string surgery).

use super::compose::{self, VariantFlag, VariantFlags};
use super::registry::{self, ShaderId, TextureBinding, WorldKey};
use wgpu::naga;

fn validate(what: &str, src: &str) {
    let module = naga::front::wgsl::parse_str(src).unwrap_or_else(|e| panic!("{what}: {}", e.emit_to_string(src)));
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .unwrap_or_else(|e| panic!("{what}: {e:?}"));
}

/// The pre-S3 world module assembly, verbatim but for its input: the
/// marker-form world.wgsl it read is [`oracle::legacy`] of today's (every
/// `#if` taking its first branch, directive lines dropped), today's taken
/// with its includes put back.
mod oracle {
    use crate::render::temporal;

    pub fn legacy(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut keep: Vec<bool> = Vec::new();
        for line in text.lines() {
            let t = line.trim();
            if t.starts_with("#if ") {
                keep.push(keep.iter().all(|&k| k));
            } else if t == "#else" {
                *keep.last_mut().unwrap() = false;
            } else if t == "#endif" {
                keep.pop();
            } else if t.starts_with("#include ") {
            } else if keep.iter().all(|&k| k) {
                out.push_str(line);
                out.push('\n');
            }
        }
        out
    }

    /// World.wgsl as it was before the split into files (the includes
    /// put back; byte for byte, [`super::world_text_is_the_old_file`]).
    pub fn world_wgsl() -> String {
        legacy(super::registry::text(super::ShaderId::World))
    }

    /// mod.rs's texture blocks for `TextureArrays` (the lamps' module's
    /// carries Surface Detail's map layer and material).
    const TEXTURE_ARRAY_SURFACE_WGSL: &str = "
struct TextureImmediates { scroll: Scroll, layer: u32, surface_layer: u32, surface_material: u32 };
var<immediate> imm: TextureImmediates;
@group(1) @binding(0) var tex: texture_2d_array<f32>;
@group(1) @binding(1) var samp: sampler;
fn sample_tex(uv: vec2<f32>) -> vec4<f32> {
    return textureSample(tex, samp, uv, imm.layer);
}
fn tex_scroll() -> Scroll {
    return imm.scroll;
}
fn surface_slot() -> vec2<u32> {
    return vec2<u32>(imm.surface_layer, imm.surface_material);
}
";

    const TEXTURE_ARRAY_WGSL: &str = "
struct TextureImmediates { scroll: Scroll, layer: u32 };
var<immediate> imm: TextureImmediates;
@group(1) @binding(0) var tex: texture_2d_array<f32>;
@group(1) @binding(1) var samp: sampler;
fn sample_tex(uv: vec2<f32>) -> vec4<f32> {
    return textureSample(tex, samp, uv, imm.layer);
}
fn tex_scroll() -> Scroll {
    return imm.scroll;
}
";

    fn bound_array_wgsl(snippet: &str) -> String {
        let s = snippet
            .replace(
                "@group(1) @binding(0) var tex: texture_2d_array<f32>;",
                &format!(
                    "@group(1) @binding(0) var tex: binding_array<texture_2d_array<f32>, {}>;",
                    crate::render::BOUND_ARRAYS
                ),
            )
            .replace("textureSample(tex, samp, uv, imm.layer)", "textureSample(tex[imm.array], samp, uv, imm.layer)");
        if s.contains("surface_material: u32 };") {
            s.replace("surface_material: u32 };", "surface_material: u32, array: u32 };")
        } else {
            s.replace("layer: u32 };", "layer: u32, unused0: u32, unused1: u32, array: u32 };")
        }
    }

    fn strip(text: &str, begin: &str, end: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut inside = false;
        for line in text.lines() {
            let t = line.trim_start();
            if t.starts_with(begin) {
                inside = true;
            }
            if !inside {
                out.push_str(line);
                out.push('\n');
            }
            if t.starts_with(end) {
                inside = false;
            }
        }
        out
    }

    /// modern_light.rs `source_tier`.
    fn source_tier(text: &str, modern: u8) -> String {
        match modern {
            0 => strip(text, "// BEGIN MODERN", "// END MODERN"),
            1 => strip(text, "// BEGIN MLRT", "// END MLRT"),
            _ => format!("enable wgpu_ray_query;\n{text}"),
        }
    }

    pub fn world_source_modern(lamps: bool, modern: u8) -> String {
        let source = world_wgsl();
        let mut out = String::with_capacity(source.len());
        let mut inside = false;
        for line in source.lines() {
            let t = line.trim_start();
            if t.starts_with("// BEGIN LAMPS") {
                inside = true;
            }
            if lamps || !inside {
                out.push_str(line);
                out.push('\n');
            }
            if t.starts_with("// END LAMPS") {
                inside = false;
            }
        }
        if lamps {
            out = out.replace(
                "    @builtin(position) clip: vec4<f32>,",
                "    @builtin(position) @invariant clip: vec4<f32>,",
            );
        }
        out.push_str(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/render/wet_road_world.wgsl")));
        source_tier(&out, if lamps { modern } else { 0 })
    }

    pub fn world_module_source_modern(
        lamps: bool,
        modern: u8,
        arrays: bool,
        multiview: bool,
        biased: bool,
        bound: bool,
    ) -> String {
        let source = world_source_modern(lamps, modern);
        let (rt, source) = match source.strip_prefix("enable wgpu_ray_query;\n") {
            Some(rest) => (true, rest.to_string()),
            None => (false, source),
        };
        let source = if arrays {
            let (head, rest) = source.split_once("// BEGIN TEXTURE BINDING").expect("world.wgsl's texture block");
            let (_, tail) = rest.split_once("// END TEXTURE BINDING").expect("world.wgsl's texture block");
            let block = if lamps { TEXTURE_ARRAY_SURFACE_WGSL } else { TEXTURE_ARRAY_WGSL };
            let block = if bound { bound_array_wgsl(block) } else { block.to_string() };
            format!("{head}{block}{tail}")
        } else {
            source
        };
        let source = if multiview { multiview_wgsl(&source) } else { source };
        let source = if biased { temporal::biased_source(&source) } else { source };
        let source = if bound { format!("enable wgpu_binding_array;\n{source}") } else { source };
        if rt { format!("enable wgpu_ray_query;\n{source}") } else { source }
    }

    fn multiview_wgsl(source: &str) -> String {
        let source = source.replace(
            "@group(0) @binding(0) var<uniform> frame: Frame;",
            "@group(0) @binding(0) var<uniform> frames: array<Frame, 6>;\nvar<private> frame: Frame;",
        );
        let mut out = String::with_capacity(source.len() + 1024);
        let mut entry = false;
        for line in source.lines() {
            let t = line.trim_start();
            if t.starts_with("@vertex") || t.starts_with("@fragment") {
                entry = true;
            }
            if entry
                && t.starts_with("fn ")
                && let Some(open) = line.find('(')
            {
                let close = line[open..].find(')').map(|c| open + c).filter(|&c| c > open + 1).unwrap_or(open);
                let (head, tail) = line.split_at(close);
                let sep = if close == open { "" } else { ", " };
                let head = if close == open { &line[..open + 1] } else { head };
                let tail = if close == open { &line[open + 1..] } else { tail };
                out.push_str(&format!(
                    "{head}{sep}@builtin(view_index) view_index: u32{tail}\n    frame = frames[view_index];\n"
                ));
                entry = false;
                continue;
            }
            out.push_str(line);
            out.push('\n');
        }
        out
    }

    /// rt_shadow.rs `source`'s blocks, from the marker-form text.
    pub fn rtvis_block(name: &str) -> String {
        let world = world_wgsl();
        let begin = format!("// BEGIN RTVIS {name}\n");
        let end = format!("// END RTVIS {name}\n");
        let (_, rest) = world.split_once(begin.as_str()).unwrap_or_else(|| panic!("world.wgsl's RTVIS {name}"));
        rest.split_once(end.as_str()).unwrap_or_else(|| panic!("world.wgsl's RTVIS {name} end")).0.to_string()
    }
}

/// Text identity: every world module the code can ask for — lamps ×
/// Modern tier × texture binding × multiview × mip bias, as
/// `world_module_source_modern`'s arguments — is byte for byte the old
/// assembly's text.
#[test]
fn world_modules_match_the_old_assembly() {
    let mut n = 0;
    for lamps in [false, true] {
        for modern in 0..=2u8 {
            for (arrays, bound) in [(false, false), (true, false), (true, true)] {
                for multiview in [false, true] {
                    for biased in [false, true] {
                        let new =
                            crate::render::world_module_source_modern(lamps, modern, arrays, multiview, biased, bound);
                        let old = oracle::world_module_source_modern(lamps, modern, arrays, multiview, biased, bound);
                        assert!(
                            new == old,
                            "lamps {lamps} modern {modern} arrays {arrays} bound {bound} multiview {multiview} biased {biased}: {}",
                            first_difference(&old, &new)
                        );
                        n += 1;
                    }
                }
            }
        }
    }
    assert_eq!(n, 72);
    // The marker-form text is a WGSL file with balanced markers.
    let legacy = oracle::world_wgsl();
    for m in ["LAMPS", "MODERN", "MLRT", "TEXTURE BINDING"] {
        assert_eq!(
            legacy.matches(&format!("// BEGIN {m}")).count(),
            legacy.matches(&format!("// END {m}")).count(),
            "{m}"
        );
    }
}

fn first_difference(a: &str, b: &str) -> String {
    let line = a.lines().zip(b.lines()).position(|(x, y)| x != y).unwrap_or(a.lines().count().min(b.lines().count()));
    format!("line {}: old {:?} new {:?}", line + 1, a.lines().nth(line), b.lines().nth(line))
}

/// rt_shadow's module takes world.wgsl's RTVIS sections as they were.
#[test]
fn rtvis_sections_match_the_old_blocks() {
    for name in ["FRAME", "LAMP", "A", "B", "C", "D"] {
        assert_eq!(registry::world_section(&format!("RTVIS {name}")), oracle::rtvis_block(name), "RTVIS {name}");
    }
    for depth_ms in [false, true] {
        validate("rt_shadow", &crate::render::rt_shadow::source(depth_ms));
    }
}

/// Every distinct world module parses and validates; the key space is
/// what `WorldShared::mode_modern` can build.
#[test]
fn every_world_key_validates() {
    let keys = WorldKey::all();
    // !lamps: 3 bindings × multiview × bias; lamps: × 3 tiers × the
    // cluster loop's two forms.
    assert_eq!(keys.len(), 12 + 72);
    for key in keys {
        let src = registry::world(key);
        assert!(!src.lines().any(|l| l.trim_start().starts_with('#')), "{key:?}: a directive left");
        validate(&format!("{key:?}"), &src);
    }
}

/// The lamps' cluster loop: the plain form (a device without subgroups:
/// DX12 through FXC, adapters without them) has no subgroup operation and
/// validates without the capability; the subgroup form needs it, in the
/// fragment stage only (wgpu's `Features::SUBGROUP` without
/// `SUBGROUP_VERTEX`). A pipeline constant could not choose between them:
/// wgpu validates the module against the device's capabilities before any
/// constant is set. The two forms differ only in `lamp_light`'s loop head:
/// the per-cluster sum (`cluster_light`) is one text.
#[test]
fn the_cluster_loop_takes_subgroups_only_where_the_device_has_them() {
    use naga::valid::Capabilities as C;
    let without = C::all() - C::SUBGROUP - C::SUBGROUP_BARRIER - C::SUBGROUP_VERTEX_STAGE;
    let fragment_only = C::all() - C::SUBGROUP_VERTEX_STAGE;
    let check = |src: &str, caps: C| {
        let module = naga::front::wgsl::parse_str(src).unwrap_or_else(|e| panic!("{}", e.emit_to_string(src)));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), caps).validate(&module).map(|_| ())
    };
    let mut n = 0;
    for key in WorldKey::all().into_iter().filter(|k| k.lamps && !k.subgroups) {
        let plain = registry::world(key);
        let scalar = registry::world(WorldKey { subgroups: true, ..key });
        assert!(!plain.contains("subgroup"), "{key:?}: a subgroup operation in the plain form");
        check(&plain, without).unwrap_or_else(|e| panic!("{key:?} plain: {e:?}"));
        assert_eq!(scalar.matches("subgroupBroadcastFirst(c)").count(), 1, "{key:?}");
        assert!(check(&scalar, without).is_err(), "{key:?}: the subgroup form validated without subgroups");
        check(&scalar, fragment_only).unwrap_or_else(|e| panic!("{key:?} subgroups: {e:?}"));
        let body = |s: &str| {
            s.split_once("fn cluster_light(").expect("cluster_light").1.split_once("\n}\n").unwrap().0.to_string()
        };
        assert_eq!(body(&plain), body(&scalar), "{key:?}");
        n += 1;
    }
    assert_eq!(n, 36);
    // The native modules: no cluster loop at all, whatever the device.
    for key in WorldKey::all().into_iter().filter(|k| !k.lamps) {
        assert_eq!(registry::world(WorldKey { subgroups: true, ..key }), registry::world(key));
    }
}

/// Every module's every flag combination composes: balanced `#if`s,
/// known flag names, includes found once (the include set does not depend
/// on the flags).
#[test]
fn every_source_composes() {
    for id in ShaderId::ALL {
        for bits in 0..1u32 << VariantFlag::ALL.len() {
            let flags: VariantFlags =
                VariantFlag::ALL.into_iter().enumerate().filter(|(i, _)| bits >> i & 1 != 0).map(|(_, f)| f).collect();
            registry::compose(id, flags).unwrap_or_else(|e| panic!("{id:?} {flags:?}: {e}"));
        }
    }
}

/// The lamps' sections hold everything that is not native: with LAMPS off
/// the feature flags inside them add nothing (MODERN and MLRT only ever
/// reach the lamps' module; MLRT only inside MODERN).
#[test]
fn feature_sections_nest_in_the_lamps() {
    let c = |f: &[VariantFlag]| {
        registry::compose(ShaderId::World, f.iter().copied().chain([VariantFlag::TextureBindingPlain]).collect())
            .unwrap()
    };
    use VariantFlag::*;
    let native = c(&[]);
    for f in [Modern, Mlrt] {
        assert_eq!(c(&[f]), native, "{f:?} outside LAMPS");
    }
    assert_eq!(c(&[Lamps, Mlrt]), c(&[Lamps]), "MLRT outside MODERN");
    let lamps = c(&[Lamps]);
    for s in ["lamp_light", "contact_visibility", "shadow_maps", "frame.lamps", "// BEGIN LAMPS"] {
        assert!(!native.contains(s) && lamps.contains(s), "{s}");
    }
    let modern = c(&[Lamps, Modern]);
    assert!(!lamps.contains("ml_relight") && !lamps.contains("MODERN") && modern.contains("ml_relight"));
}

/// The bound arrays' size in the shader is the renderer's.
#[test]
fn bound_array_size_matches() {
    let key = WorldKey {
        lamps: false,
        modern: 0,
        binding: TextureBinding::Bound,
        multiview: false,
        biased: false,
        subgroups: false,
    };
    assert!(
        registry::world(key)
            .contains(&format!("binding_array<texture_2d_array<f32>, {}>", crate::render::BOUND_ARRAYS))
    );
}

/// A section must stay plain WGSL; the composer rejects a directive in one.
#[test]
fn sections_are_plain() {
    let e = compose::section("w", "// BEGIN X\n#if LAMPS\n// END X\n", "X").unwrap_err();
    assert_eq!(e.line, 2);
}

/// FNV-1a 64 of `s`'s bytes.
fn fnv1a(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// Text identity: `id`'s source with its includes put back is byte for
/// byte the file it was cut from (that file's length and FNV-1a 64 before
/// the split; re-pinned once when only the comments changed, the parsed
/// modules identical), and where the module has no `#if` the composed
/// module is that text too (what the renderer embedded before).
fn assert_old_text(id: ShaderId, len: usize, fnv: u64) {
    let text = registry::text(id);
    assert_eq!((text.len(), fnv1a(text)), (len, fnv), "{id:?}: not the pre-split text");
    if id != ShaderId::World {
        assert_eq!(registry::compose(id, VariantFlags::NONE).unwrap(), text, "{id:?}");
    }
}

/// world.wgsl (split): the S3 oracle above reads this text.
#[test]
fn world_text_is_the_old_file() {
    // Re-pinned for one wetness (a logic change in the wet branch, `wetness.wgsl` included; the native path's
    // functions unchanged, gate-proven byte-identical): was 109_313, 0x6b9c_b239_7f8b_6696; then 112_286,
    // 0x25a3_7cd7_add9_ae3d before a comment-only rewrite of `wetness.wgsl` and `world_wet.wgsl`; then
    // 112_241, 0x0b65_3435_20cf_2975 before the de-lit texture option's `#if` blocks were removed (every
    // composed world module without them unchanged, byte for byte); then 111_658, 0xc50f_7c60_523f_c252 before
    // the light-cluster loop's subgroup form (`#if !SUBGROUPS`, and the per-cluster sum moved from
    // `lamp_light` into `cluster_light` for both forms: the same operations; the native modules unchanged); then
    // 112_837, 0xe5fb_dd21_26a5_33a1 before the cars and lamps culled per light cluster (docs/notes/graphics/lamps-shadows.md) and the SSR mask from the main view's entries (`world_masks.wgsl`: new
    // entry points and their one binding only); then 122_409, 0xaebe_c9e7_6e96_b63a before the traced shadows'
    // steps, made in parallel from 111_658 (there: 114_001, 0x15b1_5077_1229_66a9; 116_653, 0x719f_eb19_7d8b_d114;
    // 117_249, 0xfbcb_61e4_6fd5_6c42; 117_718, 0xe375_ee4a_fa27_9b69): Modern + RT's gather moved to the top of the
    // colour functions (`ml_vis_early`; the native and the lamps' modules unchanged, Modern's by two comment lines),
    // the gather's two exact short cuts (`ml_vis_taps`: uniform blocks, no light; Modern + RT's module only), the
    // blocks' grid scale (`ml_vis_grid`; Modern + RT's module only) and the road's dry-road override (`D9_WET`; the
    // lamps' modules only); then 128_469, 0xe290_d4d5_ea1d_c825 before the lamps' module's alpha-0 entries
    // (`fs_world_clear` / `fs_nofog_clear`) and the falling rain lit at its drops' corners (`rain_lit.wgsl`): new
    // entry points inside the LAMPS blocks only, the native modules unchanged (made in parallel from 122_409:
    // 129_099, 0x5e49_6c40_8c8c_df4d there); then 135_159, 0xbb99_edb7_338b_e7e0 before Modern + RT's lamp shadow
    // rays took instance mask 3 instead of 0xFF (the reflections' glowing instance, mask 4, is not theirs; the
    // scene had no instance outside masks 1 and 2 before, so the same hits; made in parallel from 128_469:
    // 128_469, 0xf89a_25b6_4c4f_91bc there); then 135_159, 0x4b8a_8e57_54bc_3fc1 before Modern + RT's blocks
    // took the emitters' resampled rest, their history and a 2 x 2 gather (`mlrt.wgsl`, the light loop's rest
    // lookup; Modern + RT's module only, docs/notes/graphics/shadow-softness.md "Every light: the rest resampled").
    // Re-pinned for a comment-only change (the docs pages' new paths): was 137_115, 0x4d83_640d_2de8_4e80.
    // Re-pinned for LOD Fade's discard (`world_fade.wgsl`, `world_masks.wgsl`, `shadow_depth.wgsl`,
    // `world_coverage.wgsl`: the fade entry points drop the pixel instead of writing the sample mask, which naga
    // writes as invalid Vulkan SPIR-V; the native entry points unchanged): was 137_568, 0xaa2c_efe2_d293_1f1b.
    // Re-pinned for LOD Fade's MSAA forms (`*_fade_ms`: the per-sample mask kept with MSAA, the discard only at
    // 1 sample): was 138_301, 0xd7d6_7130_ecaa_583e.
    // Re-pinned for the road kept dry under the cover zones (`wet_cover` in `wet_road_world.wgsl`; its readers in
    // `world_wet.wgsl`, `world_masks.wgsl` and `modern.wgsl`, all inside wet branches; the native entry points
    // unchanged): was 142_987, 0xabe3_d30d_c789_ea72.
    // Re-pinned for Enhanced Reflections' plane followed per receiver (`planar_screen` in
    // `world_reflect_enh.wgsl`, the capture's depth in group 2; its callers return the receiver's own pixel
    // unless the frame's clip.x says the plane is on, so the native entry points sample as before): was
    // 144_425, 0x66e0_5a8a_d8a8_df6b. Then for the road's colour function taking the plane only in the
    // pipelines made with Enhanced Reflections on (`PLANAR_RECEIVERS`; with it off the native lookup alone,
    // the native pipelines' code as before): was 149_138, 0x9019_f7e8_5f43_59c6. Then for the SSR mask's
    // entries (`wet_mask`, `reflect_mrt`) taking it the same way, so the mask from the main view keeps the
    // mask pass's frames: was 149_961, 0xefc3_ad2e_1e23_fdde.
    // Re-pinned for a comment-only change (`world_fade.wgsl`, the sample mask valid now, #865): was 150_351,
    // 0x0a71_4515_5862_bd8c.
    // Re-pinned for the road's profile on hills (#1076: `Frame.road`, `road_profile` and the march reaching
    // the capture in `world_reflect_enh.wgsl`; the native modules' code unchanged, gate-proven
    // byte-identical): was 150_238, 0x953d_6ab0_99c1_1ae3.
    // Re-pinned for the capture's clip following the road down (#1076, the second report: `planar_clip_height`
    // in `world_reflect_enh.wgsl`, called from the planar capture's `planar_colour`; the mirror back at the road
    // under the player; the native entry points unchanged): was 153_533, 0x2f81_ab79_9756_57be.
    // Re-pinned for the walls in the planar capture (#1076: `planar_upright` and its two entry points in
    // `fragment.wgsl`; the existing entry points unchanged): was 155_004, 0x4116_5b15_298e_c1db.
    assert_old_text(ShaderId::World, 156_106, 0xce17_8741_0027_d4d9);
}

#[test]
fn postfx_text_is_the_old_file() {
    // Re-pinned for SSAA's resolve to the screen's size (`post_scale.wgsl`'s compute resolve and its last pass,
    // docs/notes/graphics/ssaa.md "Effect and post passes at the screen's size under SSAA": new entry points only; every older entry point unchanged, the shots without SSAA
    // byte-identical): was 19_324, 0x7dcc_3c3e_3dc0_2856. Then for the glow skip (High Precision Post's two
    // prefilters each split into a function and its entry, which the flagging entries in `glow_skip.wgsl` call;
    // `native/post/post.wgsl` unchanged, the native gate byte-identical): was 25_013, 0x741f_c83a_0cec_45cc.
    // Re-pinned for a comment-only change (the docs pages' new paths): was 25_189, 0x931f_0f74_33c6_4cb7.
    assert_old_text(ShaderId::PostFx, 25_330, 0xf029_6d15_702b_06cc);
}

#[test]
fn weather_fx_text_is_the_old_file() {
    // Re-pinned for one wetness (Rain Next-Gen's puddles from `wetness.wgsl`): was 41_646, 0xa9d9_bf4b_5b76_2251;
    // then 43_159, 0xc4ce_c134_9d32_7eca before a comment-only rewrite of `wetness.wgsl` and `rain_ng.wgsl`;
    // then 43_130, 0x9704_be26_8974_e403 before the haze left the lamps and cones to the one volume.
    // Re-pinned for a comment-only change (the docs pages' new paths): was 43_263, 0x76e2_1d93_4279_1d8f.
    assert_old_text(ShaderId::WeatherFx, 43_321, 0xd94b_30aa_9dce_cd3c);
}

#[test]
fn volume_fx_text_is_the_old_file() {
    // Re-pinned for the resolve per workgroup (`resolve.wgsl`; `volume_common.wgsl`'s note on `look6`): was
    // 47_830, 0x8619_fbfa_114f_aaaa; then 50_744, 0xa3cc_c427_5cb7_e236 before the march's override constants
    // (`march.wgsl`: the branches a renderer's look never takes left out of its program).
    // Re-pinned for a comment-only change (the docs pages' new paths): was 51_215, 0x6d83_3066_17fc_6c06.
    assert_old_text(ShaderId::VolumeFx, 51_275, 0x9372_63ab_9802_85d5);
}

#[test]
fn gpu_particles_text_is_the_old_file() {
    // Re-pinned for a comment-only change (the docs pages' new paths): was 14_333, 0x1550_8ad6_6c56_18d9.
    assert_old_text(ShaderId::GpuParticles, 14_399, 0x7e69_1777_4a47_480e);
}

#[test]
fn smoke_cinematic_text_is_the_old_file() {
    // Re-pinned for a comment-only change (the docs pages' new paths): was 21_392, 0x4815_1d6c_317c_e77e.
    // Re-pinned for code changes (the Cinematic smoke's native timing and far field, then the far
    // field's gains): was 21_461, 0xfe7b_e841_df69_eaf1.
    assert_old_text(ShaderId::SmokeCinematic, 23_403, 0x6ff0_87d8_ef16_13bf);
}

#[test]
fn fsr2_text_is_the_old_file() {
    // Re-pinned for a comment-only change (the docs pages' new paths): was 41_038, 0x1a09_e7ac_5930_924c.
    assert_old_text(ShaderId::Fsr2, 41_128, 0x64bf_b83c_4ac2_dcf6);
}

#[test]
fn ui_text_is_the_old_file() {
    // Re-pinned for a comment-only change (the docs pages' new paths): was 6_891, 0xe2b5_2d35_6812_b3b9.
    assert_old_text(ShaderId::Ui, 6_899, 0x5efb_dee6_3b20_0c8a);
}

/// Vulkan SPIR-V: every module the renderer builds, written to SPIR-V by the
/// same naga the Vulkan backend uses (its writer options as wgpu-hal sets them
/// for a Vulkan 1.1 device), passes `spirv-val --target-env vulkan1.1`. A
/// driver may crash on a module that is not valid (#155, #682: a written
/// `@builtin(sample_mask)` as a scalar, VUID-SampleMask-SampleMask-04359,
/// gfx-rs/wgpu#7311; third_party/naga writes it as the array Vulkan wants).
/// Skipped (with a note) where `spirv-val` is not installed;
/// [`sample_mask_is_written_as_an_array`] needs no tool.
#[test]
fn every_module_is_valid_vulkan_spirv() {
    use naga::back::spv;
    let have = std::process::Command::new("spirv-val").arg("--version").output().map(|o| o.status.success());
    if !matches!(have, Ok(true)) {
        eprintln!("every_module_is_valid_vulkan_spirv: spirv-val not found, skipped");
        return;
    }
    let mut sources: Vec<(String, String)> = Vec::new();
    for key in WorldKey::all() {
        sources.push((format!("{key:?}"), registry::world(key)));
    }
    for id in ShaderId::ALL.into_iter().filter(|&id| id != ShaderId::World) {
        sources.push((format!("{id:?}"), registry::compose(id, VariantFlags::NONE).unwrap()));
    }
    use crate::render::native::car;
    for paint in [false, true] {
        for wet in [false, true] {
            for surface in [false, true] {
                sources.push((
                    format!("car paint={paint} wet={wet} surface={surface}"),
                    car::source_for_tests(paint, wet, surface),
                ));
            }
        }
    }
    for surface in [false, true] {
        sources.push((format!("car ssr mask surface={surface}"), car::ssr_mask_source(surface).unwrap()));
    }
    for depth_ms in [false, true] {
        sources.push((format!("rt_shadow depth_ms={depth_ms}"), crate::render::rt_shadow::source(depth_ms)));
    }
    // Every other standalone .wgsl file (the include-only pieces have `#` directives, no entry point or do not parse alone).
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "wgsl") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")), &mut files);
    files.sort();
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap();
        if text.lines().any(|l| l.trim_start().starts_with('#')) {
            continue;
        }
        sources.push((f.strip_prefix(env!("CARGO_MANIFEST_DIR")).unwrap().display().to_string(), text));
    }

    let dir = std::env::temp_dir().join(format!("overbright-spirv-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let options = spv::Options {
        lang_version: (1, 3),
        flags: spv::WriterFlags::LABEL_VARYINGS | spv::WriterFlags::FORCE_POINT_SIZE,
        force_loop_bounding: true,
        ..Default::default()
    };
    let (mut checked, mut failures) = (0, Vec::new());
    for (what, src) in &sources {
        let Ok(module) = naga::front::wgsl::parse_str(src) else { continue };
        if module.entry_points.is_empty() {
            continue; // a library piece another module includes
        }
        let caps = naga::valid::Capabilities::all();
        let Ok(info) = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), caps).validate(&module) else {
            continue;
        };
        let (module, info) =
            naga::back::pipeline_constants::process_overrides(&module, &info, None, &Default::default())
                .unwrap_or_else(|e| panic!("{what}: overrides: {e:?}"));
        let words = spv::write_vec(&module, &info, &options, None).unwrap_or_else(|e| panic!("{what}: spv: {e:?}"));
        let path = dir.join(format!("m{checked}.spv"));
        std::fs::write(&path, words.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
        let out =
            std::process::Command::new("spirv-val").args(["--target-env", "vulkan1.1"]).arg(&path).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
        // Known and not a sample mask: naga gives workgroup arrays an ArrayStride
        // (VUID-StandaloneSpirv-None-10684, a newer spirv-val rule) in two compute
        // modules (Ray Traced shadows' and the atmosphere's); left for a naga fix.
        let known = text.contains("VUID-StandaloneSpirv-None-10684")
            && text.matches("error:").count() == 1
            && (what.starts_with("rt_shadow") || what.ends_with("atmosphere.wgsl"));
        if !out.status.success() && !known {
            failures.push(format!("{what}: {text}"));
        } else {
            std::fs::remove_file(&path).ok();
        }
        checked += 1;
    }
    if failures.is_empty() {
        std::fs::remove_dir_all(&dir).ok();
    }
    eprintln!("every_module_is_valid_vulkan_spirv: {checked} modules checked");
    assert!(checked >= 84 + 7 + 12, "only {checked} modules reached SPIR-V");
    assert!(failures.is_empty(), "{} invalid:\n{}", failures.len(), failures.join("\n"));
}

/// The `SampleMask` built-in is a 32-bit integer array in the SPIR-V, read
/// and written (VUID-SampleMask-SampleMask-04359; naga's own writer makes it
/// a scalar, gfx-rs/wgpu#7311). Read from the words, so it runs on every
/// machine: every form that writes the mask is given to all drivers but
/// AMD's own (#865: Intel's on Windows too).
#[test]
fn sample_mask_is_written_as_an_array() {
    use naga::back::spv;
    let world = WorldKey::all().into_iter().map(|k| (format!("{k:?}"), registry::world(k)));
    let car = crate::render::native::car::source_for_tests(false, false, false);
    let input = "@fragment fn fs(@builtin(sample_mask) m: u32) -> @builtin(sample_mask) u32 { return m & 5u; }";
    let mut masks = 0;
    for (what, src) in world.chain([("car".into(), car), ("input".into(), input.into())]) {
        let module = naga::front::wgsl::parse_str(&src).unwrap_or_else(|e| panic!("{what}: {e}"));
        let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .unwrap();
        let (module, info) =
            naga::back::pipeline_constants::process_overrides(&module, &info, None, &Default::default()).unwrap();
        let options = spv::Options { lang_version: (1, 3), ..Default::default() };
        let words = spv::write_vec(&module, &info, &options, None).unwrap();
        // (opcode, operands) of every instruction after the five header words.
        let mut instructions = Vec::new();
        let mut at = 5;
        while at < words.len() {
            let n = (words[at] >> 16) as usize;
            instructions.push((words[at] & 0xFFFF, &words[at + 1..at + n]));
            at += n;
        }
        const DECORATE: u32 = 71;
        const VARIABLE: u32 = 59;
        const TYPE_POINTER: u32 = 32;
        const TYPE_ARRAY: u32 = 28;
        const BUILT_IN: u32 = 11;
        const SAMPLE_MASK: u32 = 20;
        for (_, d) in instructions.iter().filter(|(op, a)| *op == DECORATE && a[1..] == [BUILT_IN, SAMPLE_MASK]) {
            let (_, var) = instructions.iter().find(|(op, a)| *op == VARIABLE && a[1] == d[0]).unwrap();
            let (_, pointer) = instructions.iter().find(|(op, a)| *op == TYPE_POINTER && a[0] == var[0]).unwrap();
            assert!(
                instructions.iter().any(|(op, a)| *op == TYPE_ARRAY && a[0] == pointer[2]),
                "{what}: a SampleMask variable is no array (invalid Vulkan SPIR-V, wgpu#7311)"
            );
            masks += 1;
        }
    }
    assert!(masks > 10, "only {masks} SampleMask variables seen");
}
