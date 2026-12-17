//! The data of the camera tracks (the types the replay director, the scene cameras and the open-file loader share;
//! the parser of the original's chunks is [`super::camera_tracks`]).

pub const ROUTE_CAMERAS: u32 = 0x8003_B200;
pub const GENERIC_CAMERAS: u32 = 0x8003_B201;
pub const TYPED_CAMERAS: u32 = 0x8003_B202;
pub const GROUP: u32 = 0x0003_B210;
pub const TRACK_HEADER: usize = 0x20;
pub const ENTRY: usize = 0x88;

/// Which manager list a chunk fills (0x44A6C0's kind).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraKind {
    /// 0x8003B201, kind 0: manager +0x10, keyed by an id.
    Generic,
    /// 0x8003B200, kind 1: manager +0x18, keyed by road section and direction.
    Route,
    /// 0x8003B202, kind 2: manager +0x14, keyed by camera type.
    Typed,
}

impl CameraKind {
    pub fn of_chunk(id: u32) -> Option<Self> {
        match id {
            ROUTE_CAMERAS => Some(Self::Route),
            GENERIC_CAMERAS => Some(Self::Generic),
            TYPED_CAMERAS => Some(Self::Typed),
            _ => None,
        }
    }
}

/// One 0x88-byte camera entry: the shot from its start fraction to the next
/// entry's (the last one's to 1).
#[derive(Clone, Debug)]
pub struct CameraEntry {
    /// +0: the camera type (0, 0x12 or 0x13 in the files: L4RA's route
    /// entries 31 × 0, 40 × 0x12, 12 × 0x13); the director (0x5FB060) makes
    /// the track camera mover 0x12 only when it is above 1, else it keeps a
    /// chase view.
    pub mover: u8,
    /// +1: blend from the previous shot (0x451B70).
    pub blend: bool,
    /// +2: Hermite eye / look paths (0x446180 / 0x446210); else straight
    /// lerps between the two points.
    pub spline: bool,
    /// +4 / +5: the space of the eye / look points (0x453F50): 0 the car's
    /// frame (matrix car +0x90, position +0x60), 1 world, 2 world axes about
    /// the car's position, 3 the scripted-scene frame (+0xE0 of 0x4324D0(1)).
    /// With space 3 the point also gets the ground height (0x4427C0).
    pub eye_space: u8,
    pub look_space: u8,
    /// +6 / +7: the collision pushes 0x44B040 / 0x444530.
    pub avoid: [bool; 2],
    /// +8: hold the car frame taken when the shot began (mover +0x90).
    pub frozen_frame: bool,
    /// +9: shake (0x446F10 on car +0x80).
    pub shake: bool,
    /// +0x0C: start fraction along the track.
    pub start: f32,
    /// +0x10 / +0x14: the tangent scales at the two ends (0x450040).
    pub tangent: [f32; 2],
    /// +0x18 / +0x24: eye at the start and end; +0x30 / +0x3C: look-at.
    pub eye: [[f32; 3]; 2],
    pub look: [[f32; 3]; 2],
    /// +0x48 / +0x4C: the lens's focal length (mm), start and end
    /// (`track_camera::lens_angle`; measured, not degrees).
    pub fov: [f32; 2],
    /// +0x50..+0x6C: four more start / end scalar pairs (the view's
    /// depth-of-field and shake fields, 0x453F50).
    pub params: [[f32; 2]; 4],
    /// +0x70..+0x88: the effect fields, not yet named (see docs).
    pub tail: [u8; 0x18],
}

#[derive(Clone, Debug)]
pub struct CameraTrack {
    pub name: String,
    /// +0x0C: seconds a typed track runs (0x442B70: elapsed / duration).
    pub duration: f32,
    pub entries: Vec<CameraEntry>,
}

#[derive(Clone, Debug)]
pub struct CameraGroup {
    pub kind: CameraKind,
    pub key: u32,
    pub tracks: Vec<CameraTrack>,
}

impl CameraGroup {
    /// Route groups: (road section, direction bit) — the pair 0x4429C0 matches.
    pub fn route_key(&self) -> (u16, u16) {
        (self.key as u16, (self.key >> 16) as u16)
    }
}

