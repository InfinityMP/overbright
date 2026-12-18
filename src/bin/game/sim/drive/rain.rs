use crate::*;
use ob_world::player::Drive;

/// `NFSU2_RAIN_CLOCK=<s>`: the world clock (0x7FB718) a track load starts
/// at (1.0 s in the game), to see the rain at a given time; a `--shot`
/// also steps the weather up to it. The sky cycle (0x60FAB0) starts as
/// it would be that long after a load.
pub(crate) fn rain_clock() -> Option<f32> {
    debug_env().rain_clock.clone().and_then(|v| v.parse::<f32>().ok()).or_else(crate::dev_hooks::rain_clock_override)
}

/// What the frame draws of the drive's rain: the particle pass's quads and the screen passes. The drive is the
/// world crate's (`ob_world::player::Drive`); the drawing side stays here.
pub(crate) trait DriveRain {
    fn rain_quads_at(
        &self,
        camera: &Camera,
        car: &CarState,
        rain: Option<&ob_sim::weather::RainSnapshot>,
    ) -> Vec<ob_assets::particles::Quad>;
    fn rain_frame(
        &self,
        rain_color: [f32; 3],
        rain: Option<&ob_sim::weather::RainSnapshot>,
        lens_drops: bool,
    ) -> ob_render::render::postfx::RainFrame;
}

impl DriveRain for Drive {
    /// The falling rain's quads for the particle pass (0x613A80; the batch
    /// 0x5BB440 takes the colour as it is, like the particles'), seen from
    /// the frame's camera with the car as drawn (the frame's own
    /// values; the drive's are not written for the draw). `rain`,
    /// the drops as the frame draws them between the ticks (None: the
    /// tick's).
    fn rain_quads_at(
        &self,
        camera: &Camera,
        car: &CarState,
        rain: Option<&ob_sim::weather::RainSnapshot>,
    ) -> Vec<ob_assets::particles::Quad> {
        let texture = ob_formats::formats::hash::bin_hash("RAINDROP");
        let frame = ob_sim::weather::Frame {
            camera: camera.position,
            camera_forward: camera.forward(),
            camera_velocity: car.velocity,
            car: car.position,
            forward: car.orientation * Vec3::X,
            clock: self.clock,
        };
        rain.map_or_else(|| self.weather.streaks(&frame), |r| r.streaks(&frame))
            .into_iter()
            .map(|q| ob_assets::particles::Quad {
                texture,
                corners: q.corners,
                uv: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                rgba: q.rgba,
            })
            .collect()
    }

    /// The rain's screen passes for this frame. `rain`, the lens
    /// drops as the frame draws them between the ticks (None: the tick's).
    /// `rain_color`, the fog's rain colour as the frame draws it.
    /// `lens_drops`: the Lens Drops row the drops are drawn with.
    fn rain_frame(
        &self,
        rain_color: [f32; 3],
        rain: Option<&ob_sim::weather::RainSnapshot>,
        lens_drops: bool,
    ) -> ob_render::render::postfx::RainFrame {
        if debug_env().fog_debug {
            eprintln!(
                "fog debug: clock {:.1} fog weight {:.3} rain {:.3} rain colour {:?}",
                self.clock,
                self.time_of_day.fog_weight(),
                self.weather.amount,
                rain_color
            );
        }
        // 0x5C7870 takes slot 0 (the NIS SCREEN_FLASH) over the rain's slot 2.
        let tint = self
            .screen_flash
            .multiplier()
            .or_else(|| ob_sim::weather::tint_multiplier(rain_color, self.weather.amount));
        ob_render::render::postfx::RainFrame {
            tint,
            drops: rain
                .map_or_else(|| self.weather.lens_drops().collect::<Vec<_>>(), |r| r.lens_drops().collect())
                .into_iter()
                // Lens Drops' extra drops as the last tick left them
                // (stepped on the tick, `WorldRenderer::enh_tick`).
                .chain(ob_render::render::weather_fx::lens_frame(lens_drops))
                .collect(),
        }
    }
}
