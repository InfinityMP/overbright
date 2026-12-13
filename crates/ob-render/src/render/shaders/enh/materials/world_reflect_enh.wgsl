// Optional clone shading of the native capture, not a new planar camera,
// SSR or ray tracing. A triangle normal follows each receiving surface,
// including slopes and bridges. The bounded spatial kernel softens aliasing
// without history. Authored alpha still determines where reflections exist.
fn filtered_road_reflection(screen: vec2<f32>, centre: vec3<f32>, mask: f32, ndotv: f32) -> vec3<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(reflected_tex));
    // Keep wet/grazing highlights relatively crisp. Drier surfaces have
    // a wider footprint, at most 1.25 capture texels in each direction.
    let radius = mix(1.25, 0.45, clamp(mask, 0.0, 1.0)) * mix(0.65, 1.0, ndotv);
    let d = texel * radius;
    var sum = centre * 4.0;
    sum += textureSampleLevel(reflected_tex, reflected_samp, screen + vec2<f32>(d.x, 0.0), 0.0).rgb * 2.0;
    sum += textureSampleLevel(reflected_tex, reflected_samp, screen - vec2<f32>(d.x, 0.0), 0.0).rgb * 2.0;
    sum += textureSampleLevel(reflected_tex, reflected_samp, screen + vec2<f32>(0.0, d.y), 0.0).rgb * 2.0;
    sum += textureSampleLevel(reflected_tex, reflected_samp, screen - vec2<f32>(0.0, d.y), 0.0).rgb * 2.0;
    sum += textureSampleLevel(reflected_tex, reflected_samp, screen + d, 0.0).rgb;
    sum += textureSampleLevel(reflected_tex, reflected_samp, screen - d, 0.0).rgb;
    sum += textureSampleLevel(reflected_tex, reflected_samp, screen + vec2<f32>(d.x, -d.y), 0.0).rgb;
    sum += textureSampleLevel(reflected_tex, reflected_samp, screen + vec2<f32>(-d.x, d.y), 0.0).rgb;
    // Artistic Schlick weight: retain a 35% floor for the game's baked
    // lighting, approaching the native intensity at grazing angles.
    let fresnel = 0.35 + 0.65 * pow(1.0 - ndotv, 5.0);
    return sum * (fresnel / 16.0);
}


// Enhanced Reflections' capture mirrors the world about one level plane, the road's height under
// the player (frame.forward.w; frame.clip.x 2, or 3 with the main view's depth reversed). Its own
// pixel is the reflection only for a receiver on that plane and level. A receiver above or below
// it (a ramp, a dip, a tunnel's slope) or tilted takes the capture's pixel where its own reflected
// ray meets what the capture holds: the ray, mirrored as the capture is, marched against the
// capture's depth. Without a hit (the sky, past the reach) the ray's direction at infinity.
// The road's colour pipelines and the SSR mask's made with Enhanced Reflections on set
// `PLANAR_RECEIVERS` (`SceneMode::planar`, the mask pipelines' `planar`); with it false the road's
// colour function is the native lookup alone, its code unchanged, and the mask's entries
// (world_masks.wgsl) take the same pixel as it.
override PLANAR_RECEIVERS: bool = false;
const PLANAR_REACH: f32 = 160.0;
const PLANAR_STEPS: i32 = 16;
fn planar_screen(world: vec3<f32>, n_in: vec3<f32>, screen: vec2<f32>) -> vec2<f32> {
    if frame.clip.x < 1.5 {
        return screen;
    }
    let h = frame.forward.w;
    let v = normalize(world - frame.camera.xyz);
    var n = normalize(n_in);
    if dot(n, v) > 0.0 {
        n = -n;
    }
    // A road's small tilts (camber, drainage, the facets of its mesh: up to 2.5 degrees) keep the
    // level mirror the capture is, as natively; a ramp's (from 5 degrees) its own.
    let level = vec3<f32>(0.0, 0.0, select(-1.0, 1.0, n.z >= 0.0));
    n = normalize(mix(level, n, smoothstep(0.99905, 0.99619, abs(n.z))));
    // On the plane and level (within 5 cm): the capture's own pixel.
    if abs(world.z - h) < 0.05 && abs(n.z) > 0.99999 {
        return screen;
    }
    let r = reflect(v, n);
    // The mirrored ray in the capture's clip space: c0 + s c1 at s metres from the surface.
    let c0 = frame.view_proj * vec4<f32>(world.xy, 2.0 * h - world.z, 1.0);
    let c1 = frame.view_proj * vec4<f32>(r.xy, -r.z, 0.0);
    // The capture's depth is the unreversed projection's: its view depth w = b / (d + a), with
    // a and b from the matrix's z and w rows (the reversed z row is w minus the unreversed one).
    let vp = frame.view_proj;
    let row_w = vec4<f32>(vp[0].w, vp[1].w, vp[2].w, vp[3].w);
    var row_z = vec4<f32>(vp[0].z, vp[1].z, vp[2].z, vp[3].z);
    if frame.clip.x > 2.5 {
        row_z = row_w - row_z;
    }
    let a = -dot(row_z.xyz, row_w.xyz) / max(dot(row_w.xyz, row_w.xyz), 1e-12);
    let b = row_z.w + a * row_w.w;
    let size = vec2<f32>(textureDimensions(reflected_depth));
    // The direction at infinity (the capture's pixel for anything far away).
    var far = screen;
    if c1.w > 1e-4 {
        far = vec2<f32>(c1.x, -c1.y) / c1.w * 0.5 + 0.5;
    }
    var prev = 0.0;
    // The ray has been in front of the capture once: the receiver's own mirrored surface, which
    // lies on the ray's start, is no hit.
    var escaped = false;
    for (var i = 1; i <= PLANAR_STEPS; i = i + 1) {
        let f = f32(i) / f32(PLANAR_STEPS);
        let s = PLANAR_REACH * f * f;
        let c = c0 + c1 * s;
        if c.w <= 0.05 {
            break;
        }
        let uv = vec2<f32>(c.x, -c.y) / c.w * 0.5 + 0.5;
        if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) {
            // Off the capture: what lies that way is not in it.
            return clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0));
        }
        let d = textureLoad(reflected_depth, vec2<i32>(min(uv * size, size - 1.0)), 0);
        let behind = c.w - b / (d + a);
        // Thick enough for the step's own length along the view.
        let thick = max(0.6, abs(c1.w) * (s - prev) + 0.05 * c.w);
        if behind < 0.0 {
            escaped = true;
        } else if escaped && behind < thick {
            // Bisected between the last step in front and this one.
            var lo = prev;
            var hi = s;
            for (var k = 0; k < 4; k = k + 1) {
                let m = 0.5 * (lo + hi);
                let cm = c0 + c1 * m;
                let um = vec2<f32>(cm.x, -cm.y) / cm.w * 0.5 + 0.5;
                let dm = textureLoad(reflected_depth, vec2<i32>(clamp(um * size, vec2<f32>(0.0), size - 1.0)), 0);
                if cm.w - b / (dm + a) < 0.0 {
                    lo = m;
                } else {
                    hi = m;
                }
            }
            let ch = c0 + c1 * hi;
            return vec2<f32>(ch.x, -ch.y) / ch.w * 0.5 + 0.5;
        }
        prev = s;
    }
    return far;
}
