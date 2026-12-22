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
// `ROAD_PROFILE_AT` (reflection.rs): where the CPU sampled the road's heights ahead.
const ROAD_AT = array<f32, 12>(0.0, 4.0, 8.0, 13.0, 19.0, 26.0, 34.0, 43.0, 53.0, 64.0, 76.0, 90.0);
fn road_at_height(i: i32) -> f32 {
    return frame.road[1 + i / 4][i % 4];
}
// The road's slope where a receiver lies (`Frame.road`, the heights the CPU sampled along the view):
// a hill's road is drawn in flat triangles, and each one's own tilt jumps by a degree or more at its
// edges, which a reflected ray turns into a tear across the road. The profile's slope runs smoothly
// instead: the slope of each stretch between two samples, taken at its middle and linear between
// the middles. xyz the upward normal, w how much it applies: 1 on the profiled road (within 1 m of
// its height there), none from 2 m off it (another road, a bridge) or with no profile.
fn road_profile(world: vec3<f32>) -> vec4<f32> {
    let count = i32(frame.road[0].w);
    if count < 2 {
        return vec4<f32>(0.0, 0.0, 1.0, 0.0);
    }
    let dir = vec2<f32>(cos(frame.road[0].z), sin(frame.road[0].z));
    let s = dot(world.xy - frame.road[0].xy, dir);
    let last = count - 1;
    // The stretch holding s (the first one before the profile, the last one past it).
    var i = 0;
    for (var k = 1; k < last; k = k + 1) {
        if s >= ROAD_AT[k] {
            i = k;
        }
    }
    let grade = (road_at_height(i + 1) - road_at_height(i)) / (ROAD_AT[i + 1] - ROAD_AT[i]);
    let height = road_at_height(i) + grade * (s - ROAD_AT[i]);
    // The slope between the middles of this stretch and its neighbour on s's side.
    let mid = 0.5 * (ROAD_AT[i] + ROAD_AT[i + 1]);
    var g = grade;
    if s < mid && i > 0 {
        let gp = (road_at_height(i) - road_at_height(i - 1)) / (ROAD_AT[i] - ROAD_AT[i - 1]);
        let mp = 0.5 * (ROAD_AT[i - 1] + ROAD_AT[i]);
        g = mix(gp, grade, (s - mp) / (mid - mp));
    } else if s > mid && i + 1 < last {
        let gn = (road_at_height(i + 2) - road_at_height(i + 1)) / (ROAD_AT[i + 2] - ROAD_AT[i + 1]);
        let mn = 0.5 * (ROAD_AT[i + 1] + ROAD_AT[i + 2]);
        g = mix(grade, gn, (s - mid) / (mn - mid));
    }
    let weight = 1.0 - smoothstep(1.0, 2.0, abs(world.z - height));
    return vec4<f32>(normalize(vec3<f32>(-g * dir, 1.0)), weight);
}
// The capture's clip height at a point (`RoadPlane::clip_height`, reflection.rs): the plane (the road
// under the player), or where the profiled road ahead has dropped by more than ROAD_CLIP_DROP, 0.5 m
// below that road at the point's distance along the view (smoothly from 0.25 to 0.625 m of drop). At
// the plane alone, the walls, gates and posts standing on a road going down ahead were cut away up
// to the plane's height and its receivers' rays went through them. The mirror stays at the plane,
// so the road around the car keeps the capture's own pixel.
const ROAD_CLIP_DROP: f32 = 0.25;
const ROAD_CLIP_BELOW: f32 = 0.5;
fn planar_clip_height(world: vec3<f32>) -> f32 {
    let h = frame.clip.x;
    let count = i32(frame.road[0].w);
    if count < 2 {
        return h;
    }
    let dir = vec2<f32>(cos(frame.road[0].z), sin(frame.road[0].z));
    let s = max(dot(world.xy - frame.road[0].xy, dir), 0.0);
    let last = count - 1;
    var i = 0;
    for (var k = 1; k < last; k = k + 1) {
        if s >= ROAD_AT[k] {
            i = k;
        }
    }
    let t = min((s - ROAD_AT[i]) / (ROAD_AT[i + 1] - ROAD_AT[i]), 1.0);
    let road = mix(road_at_height(i), road_at_height(i + 1), t);
    let drop = h - road;
    return h - max(min(drop + ROAD_CLIP_BELOW, 3.0 * max(drop - ROAD_CLIP_DROP, 0.0)), 0.0);
}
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
    // On a hill's road its smooth slope, not the triangle's own.
    let road = road_profile(world);
    if road.w > 0.0 {
        n = normalize(mix(n, road.xyz * select(-1.0, 1.0, n.z >= 0.0), road.w));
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
    // The ray has been on the capture: leaving it again, what lies that way is not in it.
    var inside = false;
    for (var i = 1; i <= PLANAR_STEPS; i = i + 1) {
        let f = f32(i) / f32(PLANAR_STEPS);
        let s = PLANAR_REACH * f * f;
        let c = c0 + c1 * s;
        if c.w <= 0.05 {
            break;
        }
        let uv = vec2<f32>(c.x, -c.y) / c.w * 0.5 + 0.5;
        if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) {
            if inside {
                return clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0));
            }
            // Not on it yet: a receiver well above the plane (a road up a hill from a plane lowered
            // to the road below) mirrors below the capture's edge; its ray comes onto the capture
            // further along, toward its direction at infinity. Nothing stands in front of it there.
            escaped = true;
            prev = s;
            continue;
        }
        inside = true;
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
