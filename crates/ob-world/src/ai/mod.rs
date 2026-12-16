pub mod autopilot;
pub mod drag_steer;
pub mod mover;
pub mod racer;
pub mod rival;

/// What an AI racer's last think planned, kept for the run file's `ai` channel (read only: nothing in the game
/// looks at it): the target speed and the farthest point of the path it drives.
#[derive(Clone, Copy, Default, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AiView {
    pub target_speed: f32,
    pub aim: Option<glam::Vec3>,
}

impl AiView {
    /// The view of a think's path and target speed (kept as it was when the think made no path).
    pub fn take(&mut self, plan: &(Vec<glam::Vec3>, f32)) {
        if let Some(last) = plan.0.last() {
            *self = AiView { target_speed: plan.1, aim: Some(*last) };
        }
    }
}
