//! Plain values for the GPU adapter, so the settings and asset crates can take them without the graphics
//! library (the renderer converts its adapter info into these at start-up).

/// What kind of adapter the GPU is (the graphics library's device type as a plain value).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    Other,
    Integrated,
    Discrete,
    Virtual,
    Cpu,
}

/// The adapter facts a crash report names (the graphics library's adapter info as plain values; `backend`
/// is its debug name).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdapterFacts {
    pub name: String,
    pub vendor: u32,
    pub device: u32,
    pub backend: String,
    pub driver: String,
    pub driver_info: String,
}
