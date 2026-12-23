//! The controllers' reader thread (clone, as hot-plug is): gilrs, its
//! device enumeration, its hot-plug and the platform calls behind them
//! (udev and evdev on Linux, Windows.Gaming.Input on Windows) run on a
//! thread of their own. The game's frame ([`super::host::Host::poll`])
//! only takes what the thread found: the connect and disconnect notes
//! from a channel and the newest inputs of every pad from a shared slot,
//! neither of which it ever waits on. A platform call that blocks (a
//! virtual pad's driver, a device that hangs during enumeration) then
//! delays only that thread, never the game's frame.
//!
//! The force-feedback device lookup ([`lookup`]) runs on a short-lived
//! thread of its own too, with a deadline ([`super::host::Host`]).

use ob_settings::pad::extras::PadInputs;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::{Duration, Instant};

/// Where a pad's force-feedback device is found ([`lookup`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FfKey {
    /// No force-feedback path on this platform.
    None,
    /// The evdev node gilrs reads (Linux).
    Path(std::path::PathBuf),
    /// The DirectInput game controller with this vendor / product id
    /// (Windows).
    VidPid(u16, u16),
}

/// A connected pad as the reader saw it.
#[derive(Clone, Debug, PartialEq)]
pub struct PadInfo {
    /// The backend's id for the pad (gilrs's gamepad id).
    pub id: usize,
    pub uuid: [u8; 16],
    pub name: String,
    pub vid: u16,
    pub pid: u16,
    /// The mapping knows it as a standard gamepad (Controller Layout Auto).
    pub standard: bool,
    pub ff: FfKey,
    /// The GUID a map of this pad may have been saved under before (the
    /// nil GUID Windows.Gaming.Input gave Xbox-class pads, for a pad now
    /// read through XInput): such a map carries over.
    pub legacy_uuid: Option<[u8; 16]>,
    /// How the pad is read (the log's line for it).
    pub path: String,
    /// Where its button and axis names come from (the log's device line):
    /// the SDL mapping's name, the driver's, or none (gilrs's default).
    pub mapping: String,
}

/// What the reader reports besides the inputs.
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Connected(PadInfo),
    Disconnected(usize),
}

/// The platform side the reader thread drives (gilrs, or a test's fake).
pub trait Backend {
    /// Waits at most `wait` for changes and adds the connects and
    /// disconnects seen to `notes`.
    fn step(&mut self, wait: Duration, notes: &mut Vec<Note>);
    /// The current inputs of every connected pad.
    fn read(&mut self, out: &mut Vec<(usize, PadInputs)>);
    /// The rumble motors of pad `id` (strong, weak, 0..1).
    fn rumble(&mut self, _id: usize, _strong: f32, _weak: f32) {}
}

/// A boxed backend maker, run on the reader thread.
pub type Make = Box<dyn FnOnce() -> Option<Box<dyn Backend>> + Send>;

enum Msg {
    Started { ok: bool, took: Duration },
    Note(Note),
}

enum Cmd {
    Rumble(usize, f32, f32),
}

/// The game's end of the reader thread.
pub struct Reader {
    rx: Receiver<Msg>,
    cmds: Sender<Cmd>,
    inputs: Arc<Mutex<Vec<(usize, PadInputs)>>>,
    /// The backend came up (None: not yet).
    pub started: Option<(bool, Duration)>,
    /// When the thread was started, and whether a late start was logged.
    spawned: Instant,
    late_logged: bool,
}

/// A reader that has not come up after this long is logged as hanging
/// (Windows.Gaming.Input or XInput not answering): without that line a log
/// of such a session would say nothing about the controllers at all.
pub const LATE_START: Duration = Duration::from_secs(5);

impl std::fmt::Debug for Reader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reader").field("started", &self.started).finish()
    }
}

/// How long one step of the reader waits for events: the inputs reach
/// the shared slot at least this often.
const STEP: Duration = Duration::from_millis(2);

impl Reader {
    /// Starts the reader thread; `make` builds the backend there.
    pub fn spawn(make: Make) -> Reader {
        let (tx, rx) = mpsc::channel();
        let (cmds, cmd_rx) = mpsc::channel::<Cmd>();
        let inputs = Arc::new(Mutex::new(Vec::new()));
        let shared = inputs.clone();
        let spawned = std::thread::Builder::new().name("pads".into()).spawn(move || {
            let started = Instant::now();
            let backend = make();
            let ok = backend.is_some();
            if tx.send(Msg::Started { ok, took: started.elapsed() }).is_err() {
                return;
            }
            let Some(mut b) = backend else { return };
            let (mut notes, mut buf) = (Vec::new(), Vec::new());
            loop {
                loop {
                    match cmd_rx.try_recv() {
                        Ok(Cmd::Rumble(id, s, w)) => b.rumble(id, s, w),
                        Err(TryRecvError::Empty) => break,
                        // The host is gone.
                        Err(TryRecvError::Disconnected) => return,
                    }
                }
                b.step(STEP, &mut notes);
                for n in notes.drain(..) {
                    if tx.send(Msg::Note(n)).is_err() {
                        return;
                    }
                }
                buf.clear();
                b.read(&mut buf);
                if let Ok(mut s) = shared.lock() {
                    std::mem::swap(&mut *s, &mut buf);
                }
            }
        });
        if let Err(e) = spawned {
            log::warn!("pads: the controllers' reader thread did not start: {e}");
        }
        Reader { rx, cmds, inputs, started: None, spawned: Instant::now(), late_logged: false }
    }

    /// The notes since the last call (never waits).
    pub fn notes(&mut self) -> Vec<Note> {
        let mut out = Vec::new();
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Started { ok, took } => {
                    self.started = Some((ok, took));
                    if self.late_logged || took > Duration::from_millis(500) {
                        log::warn!(
                            "pads: the controllers' reader took {:.0} ms to start (the game did not wait for it)",
                            took.as_secs_f64() * 1e3
                        );
                    }
                }
                Msg::Note(n) => out.push(n),
            }
        }
        if self.started.is_none() && !self.late_logged && self.spawned.elapsed() >= LATE_START {
            self.late_logged = true;
            log::warn!(
                "pads: the controllers' reader has not started after {} s (the system's controller interfaces do not answer); no controller is read until it does",
                LATE_START.as_secs()
            );
        }
        out
    }

    /// The newest inputs per pad, if the slot is free (never waits: a
    /// frame that finds the reader writing keeps the inputs it had).
    pub fn inputs(&self, f: impl FnOnce(&[(usize, PadInputs)])) {
        match self.inputs.try_lock() {
            Ok(v) => f(&v),
            Err(TryLockError::Poisoned(p)) => f(&p.into_inner()),
            Err(TryLockError::WouldBlock) => {}
        }
    }

    /// Pad `id`'s rumble motors (never waits).
    pub fn rumble(&self, id: usize, strong: f32, weak: f32) {
        let _ = self.cmds.send(Cmd::Rumble(id, strong, weak));
    }
}

/// The force-feedback output of a pad's device with its actuator count, or
/// None (no such device, no FF actuators). May block for long (Windows'
/// DirectInput8Create and EnumDevices with some drivers): run it off the
/// game's thread.
pub fn lookup(key: &FfKey) -> Option<(super::ff_out::Output, u8)> {
    match key {
        FfKey::None => None,
        #[cfg(target_os = "linux")]
        FfKey::Path(p) => super::ff_out::Output::open(p),
        #[cfg(windows)]
        FfKey::VidPid(v, p) => super::ff_out::Output::open_dinput(*v, *p),
        #[allow(unreachable_patterns)]
        _ => None,
    }
}

/// gilrs as the reader's backend.
pub struct Gilrs {
    g: gilrs::Gilrs,
    /// The pads seen connected, reported at the first step.
    initial: Vec<Note>,
    /// gilrs rumble effects per pad (strong, weak).
    effects: Vec<(gilrs::GamepadId, gilrs::ff::Effect, gilrs::ff::Effect)>,
    /// Direct evdev rumble for pads gilrs does not call force-feedback
    /// capable but whose node takes FF_RUMBLE.
    #[cfg(target_os = "linux")]
    direct: Vec<(gilrs::GamepadId, super::ff_out::evdev::Rumble)>,
}

impl Gilrs {
    pub fn new() -> Option<Gilrs> {
        // No filters: the game sees the raw values (DirectInput had no
        // dead zone set, 0x5C8670 sets DIPROP_RANGE only).
        let g = gilrs::GilrsBuilder::new()
            .with_default_filters(false)
            .build()
            .map_err(|e| eprintln!("gamepads: {e}"))
            .ok()?;
        let initial = g.gamepads().map(|(id, p)| Note::Connected(info(id, &p))).collect();
        Some(Gilrs { g, initial, effects: Vec::new(), #[cfg(target_os = "linux")] direct: Vec::new() })
    }

    fn handle(&mut self, ev: gilrs::Event, notes: &mut Vec<Note>) {
        match ev.event {
            gilrs::EventType::Connected => notes.push(Note::Connected(info(ev.id, &self.g.gamepad(ev.id)))),
            gilrs::EventType::Disconnected => {
                self.effects.retain(|e| e.0 != ev.id);
                #[cfg(target_os = "linux")]
                self.direct.retain(|e| e.0 != ev.id);
                notes.push(Note::Disconnected(usize::from(ev.id)));
            }
            _ => {}
        }
    }
}

fn info(id: gilrs::GamepadId, p: &gilrs::Gamepad<'_>) -> PadInfo {
    let (vid, pid) = (p.vendor_id().unwrap_or(0), p.product_id().unwrap_or(0));
    #[cfg(target_os = "linux")]
    let ff = {
        use gilrs::LinuxGamepadExt;
        FfKey::Path(p.devpath().to_path_buf())
    };
    #[cfg(windows)]
    let ff = FfKey::VidPid(vid, pid);
    #[cfg(not(any(target_os = "linux", windows)))]
    let ff = FfKey::None;
    PadInfo {
        id: usize::from(id),
        uuid: p.uuid(),
        name: p.name().to_string(),
        vid,
        pid,
        standard: super::host::standard_pad(p, vid, pid),
        ff,
        legacy_uuid: None,
        path: if cfg!(windows) { "Windows.Gaming.Input" } else { "evdev" }.to_string(),
        mapping: match p.mapping_source() {
            gilrs::MappingSource::SdlMappings => format!("SDL mapping {:?}", p.map_name().unwrap_or("")),
            // gilrs says Driver for every pad without an SDL mapping (its
            // default names: evdev's codes on Linux, gilrs's on Windows).
            gilrs::MappingSource::Driver | gilrs::MappingSource::None => "no SDL mapping (default names)".into(),
        },
    }
}

/// The platform's backend: gilrs, and on Windows XInput's slots beside it
/// ([`super::xinput`]).
pub fn platform() -> Option<Box<dyn Backend>> {
    let g = Gilrs::new().map(|g| Box::new(g) as Box<dyn Backend>);
    if g.is_none() {
        // Windows Server has no Windows.Gaming.Input: the XInput slots
        // below still run.
        log::warn!("pads: Windows.Gaming.Input is not available");
    }
    #[cfg(windows)]
    {
        match super::xinput::dll::Dll::load() {
            Some(d) => {
                let m = super::xinput::Merged::new(g, Box::new(d))
                    .with_hid(super::hid_rumble::system_opener())
                    .with_census(super::hid_rumble::system_census(), super::xinput::CENSUS_FIRST, super::xinput::CENSUS_EVERY);
                return Some(Box::new(m));
            }
            None => log::warn!("pads: XInput is not available; every pad is read through Windows.Gaming.Input"),
        }
    }
    g
}

impl Backend for Gilrs {
    fn step(&mut self, wait: Duration, notes: &mut Vec<Note>) {
        notes.append(&mut self.initial);
        if let Some(ev) = self.g.next_event_blocking(Some(wait)) {
            self.handle(ev, notes);
        }
        while let Some(ev) = self.g.next_event() {
            self.handle(ev, notes);
        }
    }

    fn read(&mut self, out: &mut Vec<(usize, PadInputs)>) {
        out.extend(self.g.gamepads().map(|(id, p)| (usize::from(id), super::host::gilrs_inputs(&p))));
    }

    /// gilrs pads without force feedback are skipped.
    fn rumble(&mut self, id: usize, strong: f32, weak: f32) {
        let Some((gid, p)) = self.g.gamepads().find(|(g, _)| usize::from(*g) == id) else { return };
        #[cfg(target_os = "linux")]
        if !p.is_ff_supported() {
            use gilrs::LinuxGamepadExt;
            if let Some(d) = self.direct.iter_mut().find(|d| d.0 == gid) {
                d.1.set(strong, weak);
            } else if strong > 0.0 || weak > 0.0 {
                let mut r = super::ff_out::evdev::Rumble::open(p.devpath());
                if let Some(r) = r.as_mut() {
                    r.set(strong, weak);
                }
                if let Some(r) = r {
                    self.direct.push((gid, r));
                }
            }
            return;
        }
        if !self.effects.iter().any(|e| e.0 == gid) {
            if (strong == 0.0 && weak == 0.0) || !p.is_ff_supported() {
                return;
            }
            use gilrs::ff::{BaseEffect, BaseEffectType, EffectBuilder, Repeat, Replay, Ticks};
            let make = |g: &mut gilrs::Gilrs, kind: BaseEffectType| {
                EffectBuilder::new()
                    .add_effect(BaseEffect {
                        kind,
                        scheduling: Replay { play_for: Ticks::from_ms(1000), ..Default::default() },
                        ..Default::default()
                    })
                    .repeat(Repeat::Infinitely)
                    .gamepads(&[gid])
                    .finish(g)
            };
            let (Ok(s), Ok(w)) = (
                make(&mut self.g, BaseEffectType::Strong { magnitude: u16::MAX }),
                make(&mut self.g, BaseEffectType::Weak { magnitude: u16::MAX }),
            ) else {
                return;
            };
            for e in [&s, &w] {
                let _ = e.set_gain(0.0);
                let _ = e.play();
            }
            self.effects.push((gid, s, w));
        }
        if let Some(e) = self.effects.iter().find(|e| e.0 == gid) {
            let _ = e.1.set_gain(strong);
            let _ = e.2.set_gain(weak);
        }
    }
}
