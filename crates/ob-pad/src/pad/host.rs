//! The host side of [`super`]: modern pads read through gilrs (hot-plug
//! included) or a synthetic script, each presented to the native model as
//! the DirectInput device Windows would show the game.
//!
//! **Inferred** (Windows' drivers, not SPEED2.EXE): what a pad looks like
//! to DirectInput 8. An Xbox pad (vendor 0x045E) through the XInput HID
//! driver: lX / lY the left stick, lZ the two triggers on one axis (left
//! +, right −), lRx / lRy the right stick, buttons A B X Y LB RB Back
//! Start LS RS, the d-pad as POV 0, no force feedback. A PlayStation pad
//! (vendor 0x054C) through the HID driver: lX / lY, lZ / lRz the right
//! stick, lRx / lRy L2 / R2, buttons Square Cross Circle Triangle L1 R1 L2
//! R2 Share Options L3 R3 PS, POV 0, no force feedback. Any other pad as a
//! generic four-axis twelve-button pad of the time (the Logitech Dual
//! Action's layout: lX / lY, lZ / lRz, buttons West South East North L1 R1
//! L2 R2 Select Start L3 R3). Sticks read downwards positive (DirectInput's
//! lY), ±1 → ±10000.

use ob_settings::pad::extras::{Family, PadInputs};
use ob_settings::pad::extras::{PadOptions, StickShift};
use ob_sim::pad::{Caps, DevType, DiState, FeRepeat, PadMap, Report, CHANNELS};

/// The standard buttons, in [`PadInputs::buttons`] order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    South,
    East,
    West,
    North,
    L1,
    R1,
    L2,
    R2,
    Select,
    Start,
    Mode,
    L3,
    R3,
    Up,
    Down,
    Left,
    Right,
}

impl Btn {
    pub const ALL: [Btn; 17] = [Btn::South, Btn::East, Btn::West, Btn::North, Btn::L1, Btn::R1, Btn::L2, Btn::R2, Btn::Select, Btn::Start, Btn::Mode, Btn::L3, Btn::R3, Btn::Up, Btn::Down, Btn::Left, Btn::Right];

    pub fn parse(s: &str) -> Option<Btn> {
        Some(match s.to_ascii_lowercase().as_str() {
            "south" | "a" | "cross" => Btn::South,
            "east" | "b" | "circle" => Btn::East,
            "west" | "x" | "square" => Btn::West,
            "north" | "y" | "triangle" => Btn::North,
            "l1" | "lb" => Btn::L1,
            "r1" | "rb" => Btn::R1,
            "l2" | "lt" => Btn::L2,
            "r2" | "rt" => Btn::R2,
            "select" | "back" | "share" => Btn::Select,
            "start" | "options" => Btn::Start,
            "mode" | "guide" | "ps" => Btn::Mode,
            "l3" | "ls" => Btn::L3,
            "r3" | "rs" => Btn::R3,
            "up" => Btn::Up,
            "down" => Btn::Down,
            "left" => Btn::Left,
            "right" => Btn::Right,
            _ => return None,
        })
    }
}

/// How a pad shows itself to DirectInput (**inferred**, see the module).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Xbox,
    Sony,
    Generic,
    /// Clone extra (Controller Layout Modern): any standard pad as
    /// buttons South East West North L1 R1 Select Start L3 R3 Mode, lX / lY
    /// the left stick, lRx / lRy the right, lZ the left trigger and lRz the
    /// right (−10000 released, 10000 full), POV 0 the d-pad.
    Modern,
    /// A racing wheel ([`is_wheel`]), presented as DirectInput gives a
    /// DI8DEVTYPE_DRIVING device: lX the wheel, lY lZ lRx lRy lRz raw
    /// (gilrs's left y, LeftZ, right x / y, RightZ), the generic buttons.
    Wheel,
}

impl Layout {
    /// The native layout of a product: a wheel, or by vendor.
    pub fn native(vid: u16, pid: u16) -> Layout {
        if is_wheel(vid, pid) { Layout::Wheel } else { Layout::for_vendor(vid) }
    }

    pub fn for_vendor(vid: u16) -> Layout {
        match vid {
            0x045E => Layout::Xbox,
            0x054C => Layout::Sony,
            _ => Layout::Generic,
        }
    }

    fn buttons(self) -> &'static [Btn] {
        use Btn::*;
        match self {
            Layout::Xbox => &[South, East, West, North, L1, R1, Select, Start, L3, R3],
            Layout::Sony => &[West, South, East, North, L1, R1, L2, R2, Select, Start, L3, R3, Mode],
            Layout::Generic | Layout::Wheel => &[West, South, East, North, L1, R1, L2, R2, Select, Start, L3, R3],
            Layout::Modern => &[South, East, West, North, L1, R1, Select, Start, L3, R3, Mode],
        }
    }

    pub fn caps(self, vid: u16, pid: u16) -> Caps {
        let (axes, buttons, objects) = match self {
            // X Y Z Rx Ry.
            Layout::Xbox => (5, 10, [true, true, true, true, true, false, false, false]),
            // X Y Z Rx Ry Rz (14 buttons: the touch pad's is never pressed here).
            Layout::Sony => (6, 14, [true, true, true, true, true, true, false, false]),
            // X Y Z Rz.
            Layout::Generic => (4, 12, [true, true, true, false, false, true, false, false]),
            // X Y Z Rx Ry Rz.
            Layout::Modern => (6, 11, [true, true, true, true, true, true, false, false]),
            // X Y Z Rx Ry Rz.
            Layout::Wheel => (6, 12, [true, true, true, true, true, true, false, false]),
        };
        let reported = if self == Layout::Wheel { DevType::Driving } else { DevType::Gamepad };
        Caps { dev_type: ob_sim::pad::dev_type(vid, pid, reported), axes, buttons, povs: 1, ff: false, vid, pid, objects }
    }

    /// The DIJOYSTATE2 the pad's inputs give.
    pub fn state(self, p: &PadInputs) -> DiState {
        let r = |v: f32| (v.clamp(-1.0, 1.0) * 10000.0).round() as i32;
        let [lx, ly, rx, ry] = p.sticks;
        let [lt, rt] = p.triggers;
        let mut s = DiState::default();
        s.axes[0] = r(lx);
        s.axes[1] = r(-ly);
        match self {
            Layout::Xbox => {
                s.axes[2] = r(lt - rt);
                s.axes[3] = r(rx);
                s.axes[4] = r(-ry);
            }
            Layout::Sony => {
                s.axes[2] = r(rx);
                s.axes[5] = r(-ry);
                s.axes[3] = r(lt * 2.0 - 1.0);
                s.axes[4] = r(rt * 2.0 - 1.0);
            }
            Layout::Generic => {
                s.axes[2] = r(rx);
                s.axes[5] = r(-ry);
            }
            Layout::Wheel => {
                s.axes[2] = r(p.z[0]);
                s.axes[3] = r(rx);
                s.axes[4] = r(-ry);
                s.axes[5] = r(p.z[1]);
            }
            Layout::Modern => {
                s.axes[2] = r(lt * 2.0 - 1.0);
                s.axes[3] = r(rx);
                s.axes[4] = r(-ry);
                s.axes[5] = r(rt * 2.0 - 1.0);
            }
        }
        let held = |b: Btn| p.buttons[b as usize];
        for (i, &b) in self.buttons().iter().enumerate() {
            s.buttons[i] = held(b);
        }
        // The d-pad as POV 0 (hundredths of a degree from north, clockwise).
        let (x, y) = (held(Btn::Right) as i32 - held(Btn::Left) as i32, held(Btn::Up) as i32 - held(Btn::Down) as i32);
        s.pov[0] = match (x, y) {
            (0, 1) => 0,
            (1, 1) => 4500,
            (1, 0) => 9000,
            (1, -1) => 13500,
            (0, -1) => 18000,
            (-1, -1) => 22500,
            (-1, 0) => 27000,
            (-1, 1) => 31500,
            _ => u32::MAX,
        };
        s
    }
}

/// The scripted source number the game-fed pad takes (no script uses it); see [`Host::set_virtual_pad`].
const VIRTUAL_PAD: u32 = 0x4F42_5652;

/// Where a device's inputs come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A pad of the reader thread ([`super::worker`]; gilrs's gamepad id).
    Gilrs(usize),
    Script(u32),
}

/// An attached controller: a DirectInput channel and its input record.
#[derive(Clone, Debug)]
pub struct Device {
    pub source: Source,
    /// The record's GUID in the profile block (the clone: gilrs's device
    /// uuid; the original stores the DirectInput guidInstance).
    pub guid: [u8; 16],
    pub name: String,
    pub layout: Layout,
    pub caps: Caps,
    pub map: PadMap,
    pub inputs: PadInputs,
    pub state: DiState,
    pub prev: DiState,
    pub report: Report,
    /// The report of the frame before (for edges).
    pub last: Report,
    /// The FE stick rows' repeat (0x571D60).
    pub repeat: FeRepeat,
    /// The mapping database knows it as a standard gamepad (Controller
    /// Layout Auto's test, [`standard_pad`]).
    pub standard: bool,
    /// The state 0x5CA730 last saw (a Controls capture's button edges).
    pub capture_prev: DiState,
    pub family: Family,
    /// The GUID a map of this pad may have been saved under before (its
    /// layout's form, as `guid`; [`super::worker::PadInfo::legacy_uuid`]):
    /// a profile block with it applies when none has `guid`.
    pub legacy_guid: Option<[u8; 16]>,
    /// Controller extra (Right Stick Shifting): the right stick's shift
    /// latch; at rest while the extra is off.
    pub stick_shift: StickShift,
}

/// A Controls cell's text under the Modern layout: the pad's own names
/// (its family's face buttons) instead of DirectInput's object names.
pub fn modern_binding_name(b: ob_sim::pad::Binding, family: Family) -> String {
    use ob_sim::pad::{Binding, axis};
    let [s, e, w, n, start] = family.names();
    match b {
        Binding::None => String::new(),
        Binding::Axis(o) => match o {
            axis::X => "Left Stick",
            axis::Y => "Left Stick Y",
            axis::Z => "Left Trigger",
            axis::RX => "Right Stick X",
            axis::RY => "Right Stick Y",
            axis::RZ => "Right Trigger",
            _ => "Slider",
        }
        .into(),
        Binding::Button(i) => {
            let shoulder = if family == Family::PlayStation { ["L1", "R1", "Share", start, "L3", "R3", "PS"] } else { ["LB", "RB", "Back", start, "LS", "RS", "Guide"] };
            match i {
                0 => s.into(),
                1 => e.into(),
                2 => w.into(),
                3 => n.into(),
                4..=10 => shoulder[usize::from(i) - 4].into(),
                _ => format!("Button {}", i + 1),
            }
        }
        Binding::Pov(_) => "D-Pad".into(),
    }
}

/// A legacy DirectInput-style device for Controller Layout Auto: one the
/// original has a preset for (0x7FE7F8) or a type override (0x800588: a
/// wheel, the Saitek pad), which stay Original.
/// The racing wheels SDL 2 lists (`initial_wheel_devices`,
/// THIRD-PARTY-NOTICES.md): the devices whose vendor drivers report
/// DI8DEVTYPE_DRIVING under DirectInput, which the original reads from the
/// device instance (0x5BFB70; **inferred**: the reported type stands in for
/// what each driver says).
pub const WHEELS: &[(u16, u16)] = &[
    (0x0079, 0x1864),
    (0x046D, 0xC294), (0x046D, 0xC295), (0x046D, 0xC298), (0x046D, 0xC299), (0x046D, 0xC29A), (0x046D, 0xC29B),
    (0x046D, 0xC24F), (0x046D, 0xC260), (0x046D, 0xC261), (0x046D, 0xC262), (0x046D, 0xC268), (0x046D, 0xC269),
    (0x046D, 0xC272), (0x046D, 0xC26D), (0x046D, 0xC26E), (0x046D, 0xC266), (0x046D, 0xC267), (0x046D, 0xCA03),
    (0x044F, 0xB65D), (0x044F, 0xB66D), (0x044F, 0xB677), (0x044F, 0xB696), (0x044F, 0xB66E), (0x044F, 0xB66F),
    (0x044F, 0xB65E), (0x044F, 0xB664), (0x044F, 0xB669), (0x044F, 0xB67F), (0x044F, 0xB691), (0x044F, 0xB692),
    (0x0483, 0x0522), (0x0483, 0xA355),
    (0x0EB7, 0x0001), (0x0EB7, 0x0004), (0x0EB7, 0x0005), (0x0EB7, 0x0006), (0x0EB7, 0x0007), (0x0EB7, 0x0011),
    (0x0EB7, 0x0020), (0x0EB7, 0x0197), (0x0EB7, 0x038E), (0x0EB7, 0x0E03),
    (0x11FF, 0x0511), (0x1209, 0xFFB0),
    (0x16D0, 0x0D5A), (0x16D0, 0x0D5F), (0x16D0, 0x0D60), (0x16D0, 0x0D61),
    (0x2433, 0xF300), (0x2433, 0xF301), (0x2433, 0xF303), (0x2433, 0xF306),
    (0x3416, 0x0301), (0x3416, 0x0302),
    (0x346E, 0x0000), (0x346E, 0x0002), (0x346E, 0x0004), (0x346E, 0x0005), (0x346E, 0x0006),
];

/// A product presented as a wheel: [`WHEELS`] or the original's own
/// override (0x800588: 044F:04B2).
pub fn is_wheel(vid: u16, pid: u16) -> bool {
    WHEELS.contains(&(vid, pid)) || ob_sim::pad::dev_type(vid, pid, DevType::Gamepad) == DevType::Driving
}

pub fn legacy_product(vid: u16, pid: u16) -> bool {
    ob_sim::pad::PRESETS.iter().any(|(p, ..)| *p == (vid, pid)) || ob_sim::pad::TYPE_OVERRIDES.iter().any(|(p, _)| *p == (vid, pid)) || is_wheel(vid, pid)
}

/// gilrs's view of a standard gamepad (**clone heuristic**): its mapping
/// (SDL_GameControllerDB or a kernel driver with the evdev gamepad codes)
/// gives the South and East face buttons and the left stick, and it is not
/// a legacy product.
pub(crate) fn standard_pad(p: &gilrs::Gamepad<'_>, vid: u16, pid: u16) -> bool {
    use gilrs::{Axis, Button};
    p.button_code(Button::South).is_some() && p.button_code(Button::East).is_some() && p.axis_code(Axis::LeftStickX).is_some() && !legacy_product(vid, pid)
}

/// The profile GUID of a pad under the Modern layout: the device's own
/// with its last byte flipped, so that its map and the native one are kept
/// apart (a block applies only to the layout that wrote it).
pub fn modern_guid(mut g: [u8; 16]) -> [u8; 16] {
    g[15] ^= 0x4D;
    g
}

impl Device {
    /// A pad as the native layouts present it (`modern` false), or under
    /// the Controller Layout Modern extra.
    pub fn new(source: Source, guid: [u8; 16], name: String, vid: u16, pid: u16, modern: bool) -> Device {
        let layout = if modern { Layout::Modern } else { Layout::native(vid, pid) };
        let caps = layout.caps(vid, pid);
        let map = if modern { PadMap::modern(&caps) } else { PadMap::attach(&caps) };
        let guid = if modern { modern_guid(guid) } else { guid };
        Device { source, guid, name, layout, caps, map, inputs: PadInputs::default(), state: DiState::default(), prev: DiState::default(), report: Report::default(), last: Report::default(), repeat: FeRepeat::default(), standard: false, capture_prev: DiState::default(), family: Family::for_vendor(vid), legacy_guid: None, stick_shift: StickShift::default() }
    }

    /// Restore Defaults (0x4ACD90 → 0x5C11B0; the Modern layout's own).
    pub fn restore_defaults(&mut self) {
        if self.layout == Layout::Modern {
            self.map = PadMap::modern(&self.caps);
        } else {
            let caps = self.caps.clone();
            self.map.defaults(&caps);
        }
    }
}

/// A synthetic pad script (`NFSU2_PAD_SCRIPT`): lines of
/// `<seconds> <command> …`, the time on the game's clock:
/// `connect <id> [vid] [pid]`, `disconnect <id>`, `axis <id> lx|ly|rx|ry|lt|rt <value>`
/// (y up positive), `button <id> <name> 0|1`.
#[derive(Clone, Debug, Default)]
pub struct Script {
    lines: Vec<(f32, Vec<String>)>,
    next: usize,
}

impl Script {
    pub fn parse(text: &str) -> Script {
        let mut lines: Vec<(f32, Vec<String>)> = text
            .lines()
            .map(|l| l.split('#').next().unwrap_or(""))
            .filter_map(|l| {
                let mut w = l.split_whitespace();
                let t = w.next()?.parse().ok()?;
                Some((t, w.map(String::from).collect()))
            })
            .collect();
        lines.sort_by(|a, b| a.0.total_cmp(&b.0));
        Script { lines, next: 0 }
    }
}

/// What changed on a poll.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub attached: bool,
    pub detached: bool,
    /// The device that drove the car (the first, [`Host::analog`]) went.
    pub driver_lost: bool,
}

/// The controllers' frame time watch: a frame over [`FrameWatch::SLOW`] is
/// counted, and a log line says so at most every [`FrameWatch::EVERY`]
/// (the support file then shows a controller frame that costs the game its
/// frame rate, as a per-frame device lookup once did).
#[derive(Debug, Default)]
pub struct FrameWatch {
    slow: u32,
    longest: std::time::Duration,
    last: Option<std::time::Instant>,
}

impl FrameWatch {
    pub const SLOW: std::time::Duration = std::time::Duration::from_millis(4);
    pub const EVERY: std::time::Duration = std::time::Duration::from_secs(10);

    pub fn note(
        &mut self,
        took: std::time::Duration,
        now: std::time::Instant,
        lookups: u32,
        lookup_time: std::time::Duration,
    ) -> Option<String> {
        if took < Self::SLOW {
            return None;
        }
        self.slow += 1;
        self.longest = self.longest.max(took);
        if self.last.is_some_and(|t| now.duration_since(t) < Self::EVERY) {
            return None;
        }
        let line = format!(
            "pads: the controllers' frame took {:.1} ms ({} slow frames over {} ms, longest {:.1} ms); force-feedback device lookups {lookups} in {:.0} ms",
            took.as_secs_f64() * 1e3,
            self.slow,
            Self::SLOW.as_millis(),
            self.longest.as_secs_f64() * 1e3,
            lookup_time.as_secs_f64() * 1e3
        );
        self.last = Some(now);
        self.slow = 0;
        self.longest = std::time::Duration::ZERO;
        Some(line)
    }
}

/// How long the game goes on waiting for a force-feedback device lookup
/// before it skips force feedback for that device (the pad's input is read
/// meanwhile all the same).
pub const FF_DEADLINE: std::time::Duration = std::time::Duration::from_secs(3);

/// The force-feedback device lookup of a reader pad ([`super::worker::lookup`];
/// a test's fake).
pub type Lookup = std::sync::Arc<dyn Fn(&super::worker::FfKey) -> Option<(super::ff_out::Output, u8)> + Send + Sync>;

/// A force-feedback lookup running on its own thread.
struct Pending {
    source: Source,
    class: DevType,
    started: std::time::Instant,
    rx: std::sync::mpsc::Receiver<(Option<(super::ff_out::Output, u8)>, std::time::Duration)>,
}

/// The game's controllers.
/// The driving channel's force feedback (0x870760's per-channel state and
/// the device behind it).
#[derive(Debug)]
pub struct Ff {
    pub source: Source,
    pub out: super::ff_out::Output,
    pub model: ob_sim::pad::ff::Original,
    /// The player's input object is up (driving): the gain was set at its
    /// start (0x41E28D).
    driving: bool,
}

pub struct Host {
    /// The controllers' reader thread (gilrs; [`super::worker`]).
    reader: Option<super::worker::Reader>,
    /// The reader's connected pads (attached or waiting for a channel).
    pads: Vec<super::worker::PadInfo>,
    script: Option<Script>,
    /// At most [`CHANNELS`] (0x86FFB4[2]), in attach order.
    pub devices: Vec<Device>,
    /// The Controller extras in force ([`Host::set_options`]).
    options: PadOptions,
    /// The 60 Hz tick of the last poll (0x865134).
    pub tick: i64,
    /// The poll advanced the tick (a 60 Hz frame of the original's input).
    pub ticked: bool,
    /// The scripted pads' (strong, weak) rumble as last set (tests).
    pub rumble_out: Vec<(f32, f32)>,
    /// The rumble last handed to each reader pad (strong, weak).
    rumble_sent: Vec<(usize, (f32, f32))>,
    rumble_last: (f32, f32),
    /// The force-feedback device on the driving channel and the original's
    /// effect model for it (None: no device with FF actuators).
    ff: Option<Ff>,
    /// The driving channel's device the force-feedback output was last
    /// looked up for, found or not ([`Host::ff_sync`]): the lookup runs
    /// once per device that takes the channel, never per frame.
    ff_looked: Option<Source>,
    /// The lookup still running for `ff_looked` ([`Host::ff_sync`]).
    ff_pending: Option<Pending>,
    /// The devices whose lookup found no force feedback or ran past the
    /// deadline: not looked up again until they are plugged in anew.
    ff_skipped: Vec<Source>,
    /// The lookup of a reader pad's force-feedback device (off the
    /// game's thread) and how long the game waits for it before going on
    /// without force feedback.
    ff_lookup: Lookup,
    ff_deadline: std::time::Duration,
    /// Force-feedback device lookups made and their time (the log's
    /// controller lines, [`FrameWatch`]).
    pub ff_lookups: u32,
    pub ff_lookup_time: std::time::Duration,
    /// The controllers' frame time watch ([`Host::frame_took`]).
    watch: FrameWatch,
    /// Scripted pads connected with `ff` (a recorder takes their effects).
    script_ff: Vec<u32>,
    /// The profile's controller blocks ([`Host::set_saved_blocks`]).
    saved: Vec<[u8; ob_sim::pad::BLOCK_LEN]>,
    /// [`Host::both_sticks`]: both sticks were seen released on the
    /// current screen.
    sticks_armed: bool,
    /// The pad the driving reads ([`Host::analog`]): the one the player is
    /// using ([`Host::pick_driver`]).
    driver: Option<Source>,
    /// Each pad's last real input (game clock) and its last z-axis reading.
    activity: Vec<(Source, f32, [f32; 2])>,
    /// Each pad's reading as last seen and since when it has not changed
    /// (game clock; [`STUCK`]).
    unchanged: Vec<(Source, f32, PadInputs)>,
    /// The actions pressed on the last poll ([`Host::pressed`]).
    pressed: u64,
    /// The copies of presses and of the FE stick rows' steps ([`Echo`]).
    echo: Echo,
    stick_echo: Echo,
    /// The pairs of devices a copied press was logged for.
    echo_logged: Vec<(Source, Source)>,
    /// The devices whose "left out" line was logged (once per connection).
    left_logged: Vec<Source>,
}

/// A stick or trigger counts as input beyond this (a resting virtual pad
/// or a worn stick stays under it).
const LIVE: f32 = 0.3;
/// The driving pad is replaced only after it was idle this long (seconds).
const IDLE: f32 = 1.5;
/// A device that is not a standard pad and whose reading has not changed at
/// all for this long (seconds) is stuck, not played: it no longer keeps the
/// driving from a standard pad that shows input (a keyboard's extra node
/// that reports a resting axis off centre).
const STUCK: f32 = 10.0;

/// Two reports of one press (clone; the original reads each controller
/// once). One controller can reach the game as two devices: a pad beside
/// the virtual pad a remapping tool or Steam makes of it, or one that two
/// of the system's interfaces list under different ids. Their presses
/// arrive a few ms apart, often on two ticks, and each counted. A press on
/// one device that follows the same press on another within
/// [`Echo::TICKS`] is that press's copy and is not counted; each press has
/// one copy at most. One device's own presses all count, and so do two
/// devices' otherwise (a button one holds down keeps none from the other).
#[derive(Debug, Default)]
struct Echo {
    /// The counted presses a copy may still follow: tick, device, bits.
    recent: Vec<(i64, Source, u64)>,
}

impl Echo {
    /// Ticks of the 60 Hz game clock (50 ms): a copy a tick or two late,
    /// and one more for a frame that found the reader writing.
    const TICKS: i64 = 3;

    /// `source`'s new presses on `tick` without the copies, and the device
    /// whose press was copied last.
    fn step(&mut self, tick: i64, source: Source, mut new: u64) -> (u64, Option<Source>) {
        // (A clock that went back starts anew.)
        self.recent.retain(|r| (0..=Self::TICKS).contains(&(tick - r.0)) && r.2 != 0);
        let mut of = None;
        for r in self.recent.iter_mut().filter(|r| r.1 != source) {
            let copy = new & r.2;
            if copy != 0 {
                new &= !copy;
                r.2 &= !copy;
                of = (tick != r.0).then_some(r.1).or(of);
            }
        }
        if new != 0 {
            self.recent.push((tick, source, new));
        }
        (new, of)
    }
}

fn live(i: &PadInputs, z: [f32; 2]) -> bool {
    i.buttons.iter().any(|b| *b)
        || i.sticks.iter().chain(i.triggers.iter()).any(|v| v.abs() > LIVE)
        || (0..2).any(|k| (i.z[k] - z[k]).abs() > LIVE)
}

impl Host {
    /// gilrs (unless `NFSU2_NO_PADS` is set or `real` is false) and the
    /// script of `NFSU2_PAD_SCRIPT`, if any.
    pub fn new(real: bool) -> Host {
        let reader = (real && std::env::var_os("NFSU2_NO_PADS").is_none()).then(|| {
            super::worker::Reader::spawn(Box::new(super::worker::platform))
        });
        let script = std::env::var_os("NFSU2_PAD_SCRIPT").and_then(|p| std::fs::read_to_string(&p).map_err(|e| eprintln!("{}: {e}", p.to_string_lossy())).ok()).map(|t| Script::parse(&t));
        Host { reader, script, ..Host::blank() }
    }

    /// A host with the given script and no real pads (tests).
    pub fn scripted(text: &str) -> Host {
        Host { script: Some(Script::parse(text)), ..Host::blank() }
    }

    /// A host reading `backend` on the reader thread, its force-feedback
    /// devices found by `lookup` within `deadline` (tests with a fake
    /// backend).
    pub fn with_backend(backend: super::worker::Make, lookup: Lookup, deadline: std::time::Duration) -> Host {
        Host { reader: Some(super::worker::Reader::spawn(backend)), ff_lookup: lookup, ff_deadline: deadline, ..Host::blank() }
    }

    fn blank() -> Host {
        Host {
            reader: None,
            pads: Vec::new(),
            script: None,
            devices: Vec::new(),
            options: PadOptions::default(),
            tick: i64::MIN,
            ticked: false,
            rumble_out: Vec::new(),
            rumble_sent: Vec::new(),
            rumble_last: (0.0, 0.0),
            ff: None,
            ff_looked: None,
            ff_pending: None,
            ff_skipped: Vec::new(),
            ff_lookup: std::sync::Arc::new(super::worker::lookup),
            ff_deadline: FF_DEADLINE,
            ff_lookups: 0,
            ff_lookup_time: std::time::Duration::ZERO,
            watch: FrameWatch::default(),
            script_ff: Vec::new(),
            saved: Vec::new(),
            sticks_armed: false,
            driver: None,
            activity: Vec::new(),
            unchanged: Vec::new(),
            pressed: 0,
            echo: Echo::default(),
            stick_echo: Echo::default(),
            echo_logged: Vec::new(),
            left_logged: Vec::new(),
        }
    }

    /// The Controller extras in force. A layout change re-presents every
    /// attached pad (its map from the profile block of that layout, which
    /// the caller applies on `attached`); true when it did.
    pub fn set_options(&mut self, o: PadOptions) -> bool {
        self.options = o;
        self.represent(|_, _| true)
    }

    /// The profile's controller blocks (as `apply_pad_maps` gives them to
    /// the pads). A block with custom Original bindings for a pad Auto made
    /// Modern turns it back to Original (one way, so restoring its defaults
    /// does not flip it mid-session); true when a pad changed.
    pub fn set_saved_blocks(&mut self, blocks: &[[u8; ob_sim::pad::BLOCK_LEN]]) -> bool {
        if self.saved.as_slice() == blocks {
            return false;
        }
        self.saved = blocks.to_vec();
        self.represent(|modern_now, modern| modern_now && !modern)
    }

    /// The pad's own GUID (its native profile block's).
    fn native_guid(d: &Device) -> [u8; 16] {
        if d.layout == Layout::Modern { modern_guid(d.guid) } else { d.guid }
    }

    /// The profile holds Original bindings for this pad that are not its
    /// defaults.
    fn native_custom(&self, guid: &[u8; 16], vid: u16, pid: u16) -> bool {
        self.saved.iter().any(|b| b[..16] == guid[..] && {
            let caps = Layout::native(vid, pid).caps(vid, pid);
            let mut a = PadMap::attach(&caps);
            let defaults = a.to_block(guid);
            a.apply_block(b);
            a.to_block(guid) != defaults
        })
    }

    /// Whether a pad is presented as Modern under the options in force.
    fn wants_modern(&self, standard: bool, guid: &[u8; 16], legacy: Option<&[u8; 16]>, vid: u16, pid: u16) -> bool {
        let custom = self.native_custom(guid, vid, pid) || legacy.is_some_and(|g| !self.has_block(guid) && self.native_custom(g, vid, pid));
        self.options.modern_for(standard, self.options.layout == ob_settings::pad::extras::LAYOUT_AUTO && custom)
    }

    /// The profile holds a block for this GUID.
    fn has_block(&self, guid: &[u8; 16]) -> bool {
        self.saved.iter().any(|b| b[..16] == guid[..])
    }

    /// The legacy GUID of a reader pad (its native form).
    fn legacy_of(&self, source: Source) -> Option<[u8; 16]> {
        let Source::Gilrs(id) = source else { return None };
        self.pads.iter().find(|p| p.id == id).and_then(|p| p.legacy_uuid)
    }

    /// A new device under the options in force.
    fn present(&self, source: Source, guid: [u8; 16], name: String, vid: u16, pid: u16, standard: bool) -> Device {
        let legacy = self.legacy_of(source);
        let modern = self.wants_modern(standard, &guid, legacy.as_ref(), vid, pid);
        let legacy_guid = legacy.map(|g| if modern { modern_guid(g) } else { g });
        Device { standard, legacy_guid, ..Device::new(source, guid, name, vid, pid, modern) }
    }

    /// Re-presents the pads whose layout the options now resolve
    /// differently, when `allow(is modern, would be modern)`.
    fn represent(&mut self, allow: impl Fn(bool, bool) -> bool) -> bool {
        let mut changed = false;
        for i in 0..self.devices.len() {
            let d = &self.devices[i];
            let guid = Self::native_guid(d);
            let legacy = self.legacy_of(d.source);
            let (now, want) = (d.layout == Layout::Modern, self.wants_modern(d.standard, &guid, legacy.as_ref(), d.caps.vid, d.caps.pid));
            if now != want && allow(now, want) {
                let n = self.present(d.source, guid, d.name.clone(), d.caps.vid, d.caps.pid, d.standard);
                let inputs = d.inputs;
                self.devices[i] = Device { inputs, ..n };
                changed = true;
            }
        }
        if changed {
            self.rumble_sent.clear();
        }
        self.publish();
        self.ff_sync();
        changed
    }

    /// The hub's and the deviations list's view of what the pads resolved to.
    fn publish(&self) {
        #[cfg(not(test))]
        ob_settings::pad::extras::set_resolved(self.devices.iter().any(|d| d.layout != Layout::Modern), self.devices.iter().any(|d| d.layout == Layout::Modern));
        // The tests run in parallel: each sees its own.
        #[cfg(test)]
        ob_settings::pad::extras::set_resolved_on_this_thread(self.devices.iter().any(|d| d.layout != Layout::Modern), self.devices.iter().any(|d| d.layout == Layout::Modern));
    }

    /// A pad is presented as Modern (the d-pad name entry, the footers).
    pub fn any_modern(&self) -> bool {
        self.devices.iter().any(|d| d.layout == Layout::Modern)
    }

    pub fn options(&self) -> PadOptions {
        self.options
    }

    /// gilrs's connected pads not yet attached take the free channels (the
    /// start-up enumeration, and after an unplug frees a channel: a third
    /// pad waiting is attached then; clone, as hot-plug is).
    fn rescan(&mut self) -> bool {
        let mut any = false;
        for p in self.pads.clone() {
            let d = self.present(Source::Gilrs(p.id), p.uuid, p.name, p.vid, p.pid, p.standard);
            any |= self.attach(d);
        }
        self.publish();
        self.ff_sync();
        any
    }

    /// A pad the game feeds itself (the headset's controllers in VR): with `Some` inputs it is attached (as a
    /// standard Xbox-class pad, so the Modern layout's bindings drive it) and takes them; `None` detaches it.
    /// True when it was attached or detached (the caller applies the profile's maps then). Nothing else calls
    /// it: without it the pads are as before.
    pub fn set_virtual_pad(&mut self, name: &str, inputs: Option<PadInputs>) -> bool {
        let source = Source::Script(VIRTUAL_PAD);
        match inputs {
            Some(i) => {
                if let Some(d) = self.devices.iter_mut().find(|d| d.source == source) {
                    d.inputs = i;
                    return false;
                }
                let mut guid = [0u8; 16];
                guid[..4].copy_from_slice(b"OBVR");
                guid[4..6].copy_from_slice(&0x045Eu16.to_le_bytes());
                guid[6..8].copy_from_slice(&0x028Eu16.to_le_bytes());
                let mut d = self.present(source, guid, name.to_string(), 0x045E, 0x028E, true);
                d.inputs = i;
                let attached = self.attach(d);
                if attached {
                    log::info!("pads: {name} attached");
                    self.publish();
                }
                attached
            }
            None => {
                let mut ch = Changes::default();
                let gone = self.detach(source, &mut ch);
                if gone {
                    log::info!("pads: {name} detached");
                    self.publish();
                }
                gone
            }
        }
    }

    /// 0x5CD200 / 0x5CA6A0: a new device takes the first free channel
    /// (none past two); 0x5CEF10's skip list first.
    fn attach(&mut self, d: Device) -> bool {
        if self.devices.iter().any(|e| e.source == d.source) {
            return false;
        }
        if ob_sim::pad::skipped(d.caps.vid, d.caps.pid, &d.name) {
            self.left_out(&d, "the original game skips this device (its own skip list)".into());
            return false;
        }
        if self.devices.len() >= CHANNELS {
            // Both channels taken: a standard pad takes the place of a device
            // that is no pad the original knew (not standard, not a wheel or
            // legacy product) and has never sent anything, such as a
            // keyboard's extra node that gilrs reads with a default mapping.
            let junk = |e: &Device| !e.standard && !legacy_product(e.caps.vid, e.caps.pid) && !self.activity.iter().any(|a| a.0 == e.source && a.1.is_finite());
            let Some(at) = self.devices.iter().position(junk).filter(|_| d.standard) else {
                let taken: Vec<String> = self.devices.iter().map(|e| format!("{:?} ({:04x}:{:04x})", e.name, e.caps.vid, e.caps.pid)).collect();
                self.left_out(&d, format!("both controller channels are taken, by {}; it is attached when one of them goes", taken.join(" and ")));
                return false;
            };
            let (name, vid, pid, source) = {
                let g = &self.devices[at];
                (g.name.clone(), g.caps.vid, g.caps.pid, g.source)
            };
            log::warn!("pads: {name:?} ({vid:04x}:{pid:04x}) is not a standard pad and sent nothing: {:?} ({:04x}:{:04x}) takes its place", d.name, d.caps.vid, d.caps.pid);
            self.detach(source, &mut Changes::default());
        }
        self.left_logged.retain(|s| *s != d.source);
        self.devices.push(d);
        true
    }

    /// Logs once per connection that `d` is not attached, and why.
    fn left_out(&mut self, d: &Device, why: String) {
        if !self.left_logged.contains(&d.source) {
            self.left_logged.push(d.source);
            log::warn!("{}", left_out_line(&d.name, d.caps.vid, d.caps.pid, &why));
        }
    }

    fn detach(&mut self, source: Source, ch: &mut Changes) -> bool {
        let n = self.devices.len();
        if self.devices.first().is_some_and(|d| d.source == source) {
            ch.driver_lost = true;
        }
        self.devices.retain(|d| d.source != source);
        if let Source::Gilrs(id) = source {
            self.rumble_sent.retain(|e| e.0 != id);
        }
        // Plugged in anew, it gets one new force-feedback lookup.
        self.ff_skipped.retain(|s| *s != source);
        n != self.devices.len()
    }

    /// One frame (0x5CFA20 then 0x5C1850): hot-plug, the states, the
    /// reports. `now` is the game clock (the script's time).
    pub fn poll(&mut self, now: f32) -> Changes {
        let mut ch = Changes::default();
        let tick = ob_sim::pad::tick_at(f64::from(now));
        self.ticked = tick != self.tick;
        self.tick = tick;
        // The reader's notes and inputs: taken, never waited on.
        let notes = self.reader.as_mut().map(|r| r.notes()).unwrap_or_default();
        for n in notes {
            match n {
                super::worker::Note::Connected(p) => {
                    self.pads.retain(|e| e.id != p.id);
                    self.pads.push(p.clone());
                    let d = self.present(Source::Gilrs(p.id), p.uuid, p.name.clone(), p.vid, p.pid, p.standard);
                    log::warn!("{}", read_line(&p, &d));
                    ch.attached |= self.attach(d);
                }
                super::worker::Note::Disconnected(id) => {
                    self.pads.retain(|e| e.id != id);
                    self.left_logged.retain(|s| *s != Source::Gilrs(id));
                    if self.detach(Source::Gilrs(id), &mut ch) {
                        ch.detached = true;
                        ch.attached |= self.rescan();
                    }
                }
            }
        }
        if let Some(r) = &self.reader {
            let devices = &mut self.devices;
            r.inputs(|v| {
                for d in devices.iter_mut() {
                    if let Source::Gilrs(id) = d.source
                        && let Some((_, i)) = v.iter().find(|(n, _)| *n == id)
                    {
                        d.inputs = *i;
                    }
                }
            });
        }
        if let Some(mut s) = self.script.take() {
            while let Some((t, w)) = s.lines.get(s.next).filter(|(t, _)| *t <= now).cloned() {
                let _ = t;
                s.next += 1;
                self.script_line(&w, &mut ch);
            }
            self.script = Some(s);
        }
        let (o, ticked) = (self.options, self.ticked);
        for d in &mut self.devices {
            d.prev = d.state;
            let shaped = o.shape(&d.inputs);
            // With Right Stick Shifting on, the stick's vertical axis only
            // shifts: it no longer reaches the pedals (some pads bind it to
            // brake / throttle). Off: the layout sees the stick as ever.
            let mut driven = shaped;
            if o.stick_shift {
                driven.sticks[3] = 0.0;
            }
            d.state = d.layout.state(&driven);
            d.last = d.report;
            d.report = d.map.poll(&d.caps, &d.state);
            // Controller extra (Right Stick Shifting, off = native: nothing
            // read or kept): the right stick's latch, stepped on the game
            // clock's 60 Hz ticks, holds Shift Up / Shift Down as a bound
            // button would. The raw stick, so the same under either layout.
            if o.stick_shift {
                if ticked {
                    d.stick_shift.step(shaped.sticks[3]);
                }
                match d.stick_shift.held {
                    1 => d.report.mask &= !(1u64 << ob_sim::pad::act::SHIFT_UP),
                    -1 => d.report.mask &= !(1u64 << ob_sim::pad::act::SHIFT_DOWN),
                    _ => {}
                }
            } else {
                d.stick_shift = StickShift::default();
            }
        }
        self.pressed = 0;
        for i in 0..self.devices.len() {
            let d = &self.devices[i];
            let (source, new) = (d.source, !d.report.mask & d.last.mask);
            let (new, of) = self.echo.step(tick, source, new);
            self.pressed |= new;
            if let Some(of) = of {
                self.log_echo(source, of);
            }
        }
        self.pick_driver(now);
        if ch.attached || ch.detached {
            self.publish();
        }
        // Every frame: a force-feedback lookup's answer is taken when it
        // has come (never waited for).
        self.ff_sync();
        ch
    }

    /// Keeps the force-feedback output on the driving channel (the first
    /// device): opened for a device with FF actuators, with autocenter off
    /// on a wheel (0x5CD3E7); dropped when that device goes.
    ///
    /// The device lookup (on Windows DirectInput8Create and an EnumDevices
    /// of the attached game controllers, which can take a tenth of a second
    /// or, with some virtual pads' drivers, far longer) runs on a thread of
    /// its own, once for each device that takes the channel and once more
    /// only after that device is plugged in anew. The pad's input is read
    /// as usual meanwhile and without force feedback: force feedback comes
    /// when the lookup answers within [`FF_DEADLINE`], else it is skipped
    /// for that device (a log line says so and why). Called every frame,
    /// it never waits.
    fn ff_sync(&mut self) {
        let first = self.devices.first().map(|d| (d.source, d.caps.dev_type));
        if self.ff_looked == first.map(|f| f.0) {
            self.ff_collect();
            if self.ff.is_some()
                && let Some(d) = self.devices.first_mut()
            {
                d.caps.ff = true;
            }
            return;
        }
        self.ff_looked = first.map(|f| f.0);
        self.ff = None;
        self.ff_pending = None;
        let Some((source, class)) = first else { return };
        if self.ff_skipped.contains(&source) {
            return;
        }
        self.ff_lookups += 1;
        match source {
            // A scripted pad's recorder needs no device: at once.
            Source::Script(n) => {
                let out = self.script_ff.contains(&n).then(|| (super::ff_out::Output::recorder(), 1));
                self.ff_found(source, class, out, std::time::Duration::ZERO);
            }
            Source::Gilrs(id) => {
                let key = self.pads.iter().find(|p| p.id == id).map_or(super::worker::FfKey::None, |p| p.ff.clone());
                let (tx, rx) = std::sync::mpsc::channel();
                let lookup = self.ff_lookup.clone();
                let started = std::time::Instant::now();
                let spawned = std::thread::Builder::new().name("pads-ff".into()).spawn(move || {
                    let out = lookup(&key);
                    // A late answer (the game went on without it) is
                    // dropped here, on this thread.
                    let _ = tx.send((out, started.elapsed()));
                });
                match spawned {
                    Ok(_) => self.ff_pending = Some(Pending { source, class, started, rx }),
                    Err(e) => self.ff_skip(source, &format!("the lookup thread did not start ({e})")),
                }
            }
        }
    }

    /// The pending lookup's answer, if it has come, or its end at the
    /// deadline.
    fn ff_collect(&mut self) {
        let Some(p) = &self.ff_pending else { return };
        match p.rx.try_recv() {
            Ok((out, took)) => {
                let (source, class) = (p.source, p.class);
                self.ff_pending = None;
                self.ff_found(source, class, out, took);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                if p.started.elapsed() >= self.ff_deadline {
                    let source = p.source;
                    self.ff_pending = None;
                    self.ff_lookup_time += self.ff_deadline;
                    let why = format!("its device lookup did not answer within {} ms", self.ff_deadline.as_millis());
                    self.ff_skip(source, &why);
                }
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                let source = p.source;
                self.ff_pending = None;
                self.ff_skip(source, "its device lookup failed");
            }
        }
    }

    /// Force feedback is skipped for `source` until it is plugged in anew.
    fn ff_skip(&mut self, source: Source, why: &str) {
        if !self.ff_skipped.contains(&source) {
            self.ff_skipped.push(source);
        }
        if let Some(d) = self.devices.iter().find(|d| d.source == source) {
            let path = match source {
                Source::Gilrs(id) => self.pads.iter().find(|p| p.id == id).map(|p| p.path.as_str()),
                Source::Script(_) => None,
            };
            let (level, line) = ff_skip_line(&d.name, d.caps.vid, d.caps.pid, why, path);
            log::log!(level, "{line}");
        }
    }

    /// A lookup's answer for the driving channel's device.
    fn ff_found(&mut self, source: Source, class: DevType, out: Option<(super::ff_out::Output, u8)>, took: std::time::Duration) {
        self.ff_lookup_time += took;
        let ms = took.as_secs_f64() * 1e3;
        let Some((mut out, actuators)) = out else {
            self.ff_skip(source, &format!("the device has no force-feedback actuators (looked up in {ms:.1} ms)"));
            return;
        };
        let Some(model) = ob_sim::pad::ff::Original::new(ob_sim::pad::ff::Device { class, actuators }) else {
            self.ff_skip(source, &format!("no force-feedback model for its {actuators} actuators"));
            return;
        };
        if let Some(d) = self.devices.first() {
            log::info!("pads: force feedback on {:?} ({:04x}:{:04x}): found (looked up in {ms:.1} ms)", d.name, d.caps.vid, d.caps.pid);
        }
        if class == DevType::Driving {
            out.call(self.tick, super::ff_out::Call::Autocenter(false), actuators);
        }
        if let Some(d) = self.devices.first_mut() {
            d.caps.ff = true;
        }
        self.ff = Some(Ff { source, out, model, driving: false });
    }

    /// The controllers' frame took `took` (the game's `pad_frame`): a line
    /// for the log when frames are slow ([`FrameWatch`]).
    pub fn frame_took(&mut self, took: std::time::Duration, now: std::time::Instant) -> Option<String> {
        self.watch.note(took, now, self.ff_lookups, self.ff_lookup_time)
    }

    /// A device with force-feedback actuators drives (0x5B8250's question:
    /// the Feedback option is enabled).
    pub fn force_feedback(&self) -> bool {
        self.ff.is_some()
    }

    /// The driving channel is a wheel (0x5C1010): 0x41DFC0 steers through
    /// 0x4061C0.
    pub fn wheel_drives(&self) -> bool {
        self.devices.first().is_some_and(|d| d.caps.dev_type == DevType::Driving)
    }

    /// The force feedback's state (tests, the recorder's calls).
    pub fn ff(&self) -> Option<&Ff> {
        self.ff.as_ref()
    }

    /// One world tick of the original's force feedback: `driving` the feed
    /// and options of 0x406460 while the player drives (game state 4), the
    /// front-end path (0x5CFE40) otherwise; `strength` Overall Force
    /// Strength, set as the gain when driving starts (the input object's
    /// start, 0x41E28D → 0x5C9130). Nothing without an FF device.
    pub fn ff_tick(&mut self, driving: Option<(ob_sim::pad::ff::Feed, ob_sim::pad::ff::Options)>, strength: f32, clock: ob_sim::pad::ff::Clock) {
        let Some(f) = self.ff.as_mut() else { return };
        let tick = self.tick;
        let actuators = f.model.device().actuators;
        let cmds = match driving {
            Some((feed, options)) => {
                if !f.driving {
                    f.driving = true;
                    f.out.call(tick, super::ff_out::Call::Gain(ob_sim::pad::ff::gain(strength)), actuators);
                }
                f.model.driving(&feed, &options, clock)
            }
            None => {
                f.driving = false;
                f.model.front_end()
            }
        };
        for c in cmds {
            f.out.call(tick, super::ff_out::Call::Command(c), actuators);
        }
    }

    fn script_line(&mut self, w: &[String], ch: &mut Changes) {
        let id = |i: usize| w.get(i).and_then(|s| s.parse::<u32>().ok());
        let num = |i: usize| w.get(i).and_then(|s| s.parse::<f32>().ok());
        let hex = |i: usize, d: u16| w.get(i).and_then(|s| u16::from_str_radix(s.trim_start_matches("0x"), 16).ok()).unwrap_or(d);
        match w.first().map(String::as_str) {
            Some("connect") => {
                let Some(n) = id(1) else { return };
                let (vid, pid) = (hex(2, 0x045E), hex(3, 0x028E));
                let mut guid = [0u8; 16];
                guid[..4].copy_from_slice(&n.to_le_bytes());
                guid[4..6].copy_from_slice(&vid.to_le_bytes());
                guid[6..8].copy_from_slice(&pid.to_le_bytes());
                // `legacy` after the ids: a DirectInput-style device (Auto
                // leaves it Original); else standard unless a legacy product.
                let standard = !w.iter().any(|t| t == "legacy") && !legacy_product(vid, pid);
                // `ff`: the device reports force-feedback actuators; a
                // recorder plays its effects.
                if w.iter().any(|t| t == "ff") && !self.script_ff.contains(&n) {
                    self.script_ff.push(n);
                }
                let d = self.present(Source::Script(n), guid, format!("Script pad {n}"), vid, pid, standard);
                ch.attached |= self.attach(d);
            }
            Some("disconnect") => {
                if let Some(n) = id(1) {
                    let gone = self.detach(Source::Script(n), ch);
                    ch.detached |= gone;
                }
            }
            Some("axis") => {
                let (Some(n), Some(v)) = (id(1), num(3)) else { return };
                let Some(d) = self.devices.iter_mut().find(|d| d.source == Source::Script(n)) else { return };
                match w.get(2).map(String::as_str) {
                    Some("lx") => d.inputs.sticks[0] = v,
                    Some("ly") => d.inputs.sticks[1] = v,
                    Some("rx") => d.inputs.sticks[2] = v,
                    Some("ry") => d.inputs.sticks[3] = v,
                    Some("lt") => d.inputs.triggers[0] = v,
                    Some("rt") => d.inputs.triggers[1] = v,
                    Some("lz") => d.inputs.z[0] = v,
                    Some("rz") => d.inputs.z[1] = v,
                    _ => {}
                }
            }
            Some("button") => {
                let (Some(n), Some(b), Some(v)) = (id(1), w.get(2).and_then(|s| Btn::parse(s)), num(3)) else { return };
                if let Some(d) = self.devices.iter_mut().find(|d| d.source == Source::Script(n)) {
                    d.inputs.buttons[b as usize] = v != 0.0;
                }
            }
            _ => {}
        }
    }

    /// Chooses the driving pad from the pads' real input (a press, or a
    /// stick, trigger or axis moved past [`LIVE`]). With one pad, or none
    /// having sent anything, it is the first device. A pad that has sent
    /// something is preferred to one that never did; another pad takes
    /// over only when it shows input while the driving one has been idle
    /// for [`IDLE`], so two pads held together do not trade places.
    fn pick_driver(&mut self, now: f32) {
        let srcs: Vec<Source> = self.devices.iter().map(|d| d.source).collect();
        self.activity.retain(|a| srcs.contains(&a.0));
        self.unchanged.retain(|a| srcs.contains(&a.0));
        let mut live_now = Vec::new();
        for d in &self.devices {
            let i = self.activity.iter().position(|a| a.0 == d.source).unwrap_or_else(|| {
                self.activity.push((d.source, f32::NEG_INFINITY, d.inputs.z));
                self.activity.len() - 1
            });
            if live(&d.inputs, self.activity[i].2) {
                if self.activity[i].1 == f32::NEG_INFINITY {
                    log::warn!("pads: first input from {:?} ({:04x}:{:04x}, {})", d.name, d.caps.vid, d.caps.pid, if d.standard { "standard pad" } else { "not a standard pad" });
                }
                self.activity[i].1 = now;
                live_now.push(d.source);
            }
            self.activity[i].2 = d.inputs.z;
            match self.unchanged.iter_mut().find(|u| u.0 == d.source) {
                Some(u) if u.2 == d.inputs => {}
                Some(u) => (u.1, u.2) = (now, d.inputs),
                None => self.unchanged.push((d.source, now, d.inputs)),
            }
        }
        let last = |s: Source| self.activity.iter().find(|a| a.0 == s).map_or(f32::NEG_INFINITY, |a| a.1);
        let standard = |s: Source| self.devices.iter().any(|d| d.source == s && d.standard);
        let stuck = |s: Source| !standard(s) && self.unchanged.iter().any(|u| u.0 == s && now - u.1 > STUCK);
        let cur = self.driver.filter(|s| srcs.contains(s));
        let best = || srcs.iter().copied().filter(|s| last(*s).is_finite()).max_by(|a, b| last(*a).total_cmp(&last(*b)).then(std::cmp::Ordering::Greater));
        let pick = match cur {
            // Another pad takes over when it shows input while the driving
            // one has been idle, or (a standard pad over one that is not)
            // when the driving one is a device that never changes.
            Some(c) if last(c).is_finite() => live_now
                .iter()
                .copied()
                .find(|s| *s != c && ((!live_now.contains(&c) && now - last(c) > IDLE) || (standard(*s) && stuck(c))))
                .or(Some(c)),
            _ => best().or_else(|| srcs.first().copied()),
        };
        if pick != cur {
            if let Some(d) = pick.and_then(|p| self.devices.iter().find(|d| d.source == p)) {
                log::warn!("pads: driving with {:?} ({:04x}:{:04x})", d.name, d.caps.vid, d.caps.pid);
            }
        }
        self.driver = pick;
    }

    /// The analog report the driving reads: the driving pad's
    /// ([`Host::pick_driver`]; the first device with one pad).
    // prov: inferred pad.host.analog
    /// (**inferred**: the original's per-player device assignment,
    /// 0x571FC0, is not traced).
    pub fn analog(&self) -> Option<&Report> {
        let d = self.driver.and_then(|s| self.devices.iter().find(|d| d.source == s));
        d.or(self.devices.first()).map(|d| &d.report)
    }

    /// Controller extra (Quit with Both Sticks): true once when both stick
    /// buttons (L3 and R3) of one pad are held together while `here` (the
    /// screen it works on) holds. It works only after every pad's stick
    /// buttons were seen released on that screen, so a stick already held
    /// when the screen appeared does nothing, and it fires again only after
    /// both are let go. Raw buttons, so the same with any layout and map.
    pub fn both_sticks(&mut self, here: bool) -> bool {
        if !here {
            self.sticks_armed = false;
            return false;
        }
        let b = |d: &Device| (d.inputs.buttons[Btn::L3 as usize], d.inputs.buttons[Btn::R3 as usize]);
        if !self.devices.iter().any(|d| matches!(b(d), (true, _) | (_, true))) {
            self.sticks_armed = true;
            return false;
        }
        if self.sticks_armed && self.devices.iter().any(|d| b(d) == (true, true)) {
            self.sticks_armed = false;
            return true;
        }
        false
    }

    /// The actions held on any controller (bit a set).
    pub fn held(&self) -> u64 {
        self.devices.iter().fold(0, |m, d| m | !d.report.mask)
    }

    /// The actions pressed this frame (held now, not last frame), each
    /// press once when two devices report it ([`Echo`]).
    pub fn pressed(&self) -> u64 {
        self.pressed
    }

    /// A press on `copy` repeated one on `of`: a log line, once per pair.
    fn log_echo(&mut self, copy: Source, of: Source) {
        if self.echo_logged.contains(&(copy, of)) || self.echo_logged.contains(&(of, copy)) {
            return;
        }
        self.echo_logged.push((copy, of));
        let name = |s: Source| {
            self.devices.iter().find(|d| d.source == s).map_or("a pad that went".to_string(), |d| {
                format!("{:?} ({:04x}:{:04x}, {s:?})", d.name, d.caps.vid, d.caps.pid)
            })
        };
        log::warn!("pads: a press on {} repeated one on {}: counted once (one controller seen as two devices?)", name(copy), name(of));
    }

    /// The actions let go this frame (held last frame, not now).
    pub fn released(&self) -> u64 {
        self.devices.iter().fold(0, |m, d| m | (d.report.mask & !d.last.mask))
    }

    /// The FE stick rows' presses this poll (up, down, left, right): the
    /// crossing ([`FeRepeat`] at the original's tick 0: no repeat); with the
    /// Modern layout also the repeat while held, on 60 Hz ticks of the game
    /// clock. A step two devices report is one step ([`Echo`]).
    pub fn stick_pressed(&mut self) -> [bool; 4] {
        let mut out = [false; 4];
        let o = self.options;
        for d in &mut self.devices {
            let tick = if d.layout == Layout::Modern { self.tick } else { 0 };
            let wheel = d.caps.dev_type == DevType::Driving;
            let mut now = ob_sim::pad::fe_stick(&d.report, wheel);
            // Controller extra (Right Stick in Menus, off = native: never read): the right stick's directions
            // join the same repeat state, and only while the left stick holds none, so a step is never doubled.
            if o.menu_right_stick && !now.iter().any(|&b| b) && d.caps.dev_type != DevType::Driving {
                now = ob_settings::pad::extras::right_stick_dirs(&o.shape(&d.inputs).sticks);
            }
            let p = d.repeat.step(now, tick);
            let new = (0..4).fold(0, |m, i| m | u64::from(p[i]) << i);
            let (new, _) = self.stick_echo.step(self.tick, d.source, new);
            for i in 0..4 {
                out[i] |= new & (1 << i) != 0;
            }
        }
        out
    }

    /// The motors of every attached pad (strong, weak, 0..1, already scaled
    /// by the Rumble option); 0, 0 stops them. gilrs pads without force
    /// feedback are skipped; the scripted pads record the value.
    pub fn set_rumble(&mut self, strong: f32, weak: f32) {
        let k = f32::from(self.options.rumble) / 100.0;
        let (strong, weak) = ((strong * k).clamp(0.0, 1.0), (weak * k).clamp(0.0, 1.0));
        let sent = |d: &Device| match d.source {
            Source::Gilrs(id) => self.rumble_sent.iter().any(|e| e.0 == id && e.1 == (strong, weak)),
            Source::Script(_) => true,
        };
        if self.rumble_last == (strong, weak) && self.devices.iter().all(sent) {
            return;
        }
        self.rumble_last = (strong, weak);
        self.rumble_out = self.devices.iter().filter(|d| matches!(d.source, Source::Script(_))).map(|_| (strong, weak)).collect();
        let Some(r) = &self.reader else { return };
        for d in &self.devices {
            let Source::Gilrs(id) = d.source else { continue };
            match self.rumble_sent.iter_mut().find(|e| e.0 == id) {
                Some(e) if e.1 == (strong, weak) => {}
                Some(e) => {
                    e.1 = (strong, weak);
                    r.rumble(id, strong, weak);
                }
                None => {
                    self.rumble_sent.push((id, (strong, weak)));
                    r.rumble(id, strong, weak);
                }
            }
        }
    }
}

/// The log's line for a device that is not used: `pads: left out "name"
/// (vid:pid): reason` (also the reader's, [`super::xinput`]).
pub fn left_out_line(name: &str, vid: u16, pid: u16, why: &str) -> String {
    format!("pads: left out {name:?} ({vid:04x}:{pid:04x}): {why}")
}

/// The log's line for a pad the reader reports: how it is read, its
/// mapping, and the layout and button names it is attached with.
fn read_line(p: &super::worker::PadInfo, d: &Device) -> String {
    let mapping = if p.mapping.is_empty() { String::new() } else { format!("; {}", p.mapping) };
    let kind = if p.standard { "standard pad" } else { "not a standard pad" };
    format!("pads: {:?} ({:04x}:{:04x}) read through {}{mapping}; {kind}, {:?} layout, {:?} button names", p.name, p.vid, p.pid, p.path, d.layout, d.family)
}

/// The log line for a pad whose force-feedback lookup found nothing, with
/// its level. That lookup is for the original's DirectInput force-feedback
/// model; the rumble motors of an XInput pad are driven by XInput on their
/// own, so for such a pad (its `path` as the reader reports it) the line
/// says that, at Info: nothing is missing. Other pads keep the warning.
fn ff_skip_line(name: &str, vid: u16, pid: u16, why: &str, path: Option<&str>) -> (log::Level, String) {
    if path.is_some_and(|p| p.starts_with("XInput")) {
        (
            log::Level::Info,
            format!("pads: {name:?} ({vid:04x}:{pid:04x}): no DirectInput force-feedback device ({why}); its rumble goes through XInput; its input is read as usual"),
        )
    } else {
        (log::Level::Warn, format!("pads: no force feedback for {name:?} ({vid:04x}:{pid:04x}): {why}; its input is read as usual"))
    }
}

/// The standard buttons as gilrs names them.
pub const GILRS_BUTTONS: [(Btn, gilrs::Button); 17] = [
    (Btn::South, gilrs::Button::South),
    (Btn::East, gilrs::Button::East),
    (Btn::West, gilrs::Button::West),
    (Btn::North, gilrs::Button::North),
    (Btn::L1, gilrs::Button::LeftTrigger),
    (Btn::R1, gilrs::Button::RightTrigger),
    (Btn::L2, gilrs::Button::LeftTrigger2),
    (Btn::R2, gilrs::Button::RightTrigger2),
    (Btn::Select, gilrs::Button::Select),
    (Btn::Start, gilrs::Button::Start),
    (Btn::Mode, gilrs::Button::Mode),
    (Btn::L3, gilrs::Button::LeftThumb),
    (Btn::R3, gilrs::Button::RightThumb),
    (Btn::Up, gilrs::Button::DPadUp),
    (Btn::Down, gilrs::Button::DPadDown),
    (Btn::Left, gilrs::Button::DPadLeft),
    (Btn::Right, gilrs::Button::DPadRight),
];

/// gilrs's name of a standard button (the launcher's events for a pad read
/// through XInput).
pub fn gilrs_button(b: Btn) -> gilrs::Button {
    GILRS_BUTTONS.iter().find(|(x, _)| *x == b).map_or(gilrs::Button::Unknown, |e| e.1)
}

pub(crate) fn gilrs_inputs(p: &gilrs::Gamepad<'_>) -> PadInputs {
    use gilrs::{Axis, Button};
    let mut i = PadInputs { sticks: [p.value(Axis::LeftStickX), p.value(Axis::LeftStickY), p.value(Axis::RightStickX), p.value(Axis::RightStickY)], ..Default::default() };
    let trigger = |b: Button| p.button_data(b).map_or(0.0, |d| d.value());
    i.triggers = [trigger(Button::LeftTrigger2), trigger(Button::RightTrigger2)];
    i.z = [p.value(Axis::LeftZ), p.value(Axis::RightZ)];
    for (b, g) in GILRS_BUTTONS {
        i.buttons[b as usize] = p.is_pressed(g);
    }
    // A d-pad that the mapping gives as a hat axis (DPadX / DPadY, y up
    // positive) rather than as buttons.
    let (hx, hy) = (p.value(Axis::DPadX), p.value(Axis::DPadY));
    i.buttons[Btn::Left as usize] |= hx < -0.5;
    i.buttons[Btn::Right as usize] |= hx > 0.5;
    i.buttons[Btn::Up as usize] |= hy > 0.5;
    i.buttons[Btn::Down as usize] |= hy < -0.5;
    i
}

#[cfg(test)]
mod tests {
    use super::*;
    use ob_sim::pad::{act, axis, driving};

    /// A wheel the original's type override or the SDL list names is
    /// presented as DI8DEVTYPE_DRIVING with the wheel's raw axes (0x5C11B0
    /// then leaves pedals with lZ / lRz unbound); `ff` gives it the
    /// recorder: autocenter off at once, the front-end spring 7000 per
    /// tick, the gain from Overall Force Strength when driving starts.
    #[test]
    fn wheel_and_force_feedback() {
        use ob_sim::pad::ff::{Clock, Command, Effect, Feed, Options, Slot};
        use crate::pad::ff_out::Call;
        assert!(is_wheel(0x046D, 0xC24F) && is_wheel(0x044F, 0x04B2) && !is_wheel(0x045E, 0x028E));
        let mut h = Host::scripted("0 connect 1 046d c24f ff\n0 axis 1 lx -0.5\n0 axis 1 rz 0.25\n");
        h.poll(0.0);
        assert!(h.wheel_drives() && h.force_feedback());
        let d = &h.devices[0];
        assert_eq!((d.layout, d.caps.dev_type, d.caps.ff), (Layout::Wheel, DevType::Driving, true));
        assert_eq!((d.state.axes[0], d.state.axes[5]), (-5000, 2500));
        // Separate pedal axes: no combined default (0x5C12EF).
        assert!(!d.map.on[3]);
        h.ff_tick(None, 1.0, Clock::default());
        let feed = Feed { speed: 20.0, front_down: [true, true], front_surface: [1, 1], ..Feed::default() };
        h.ff_tick(Some((feed, Options::default())), 0.3, Clock::default());
        let calls: Vec<Call> = h.ff().unwrap().out.calls().iter().map(|c| c.1).collect();
        assert_eq!(calls[0], Call::Autocenter(false));
        assert_eq!(calls[1], Call::Command(Command::Set(Effect::Spring { coef: 7_000 })));
        assert_eq!(calls[2], Call::Command(Command::Start(Slot::Spring)));
        assert_eq!(calls[3], Call::Gain(7_600));
        assert!(calls[4..].contains(&Call::Command(Command::Stop(Slot::Spring))));
        // A plain pad: no force feedback, no wheel.
        let mut p = Host::scripted("0 connect 1 045e 028e\n");
        p.poll(0.0);
        assert!(!p.wheel_drives() && !p.force_feedback());
        p.ff_tick(None, 1.0, Clock::default());
        assert!(p.ff().is_none());
    }

    /// gilrs finds a virtual force-feedback wheel (uinput, 046D:C24F, the
    /// node in `NFSU2_FF_NODE`): it is presented as a wheel and its node
    /// opened for the effects.
    #[test]
    #[cfg(target_os = "linux")]
    #[ignore = "needs NFSU2_FF_NODE, a virtual force-feedback wheel"]
    fn gilrs_finds_a_virtual_ff_wheel() {
        let _ = std::env::var("NFSU2_FF_NODE").expect("NFSU2_FF_NODE");
        let mut h = Host::new(true);
        // The reader thread and the force-feedback lookup answer within frames.
        let start = std::time::Instant::now();
        while !h.force_feedback() && start.elapsed() < std::time::Duration::from_secs(5) {
            h.poll(start.elapsed().as_secs_f32());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let d = h.devices.iter().find(|d| (d.caps.vid, d.caps.pid) == (0x046D, 0xC24F)).expect("the wheel");
        assert_eq!(d.layout, Layout::Wheel);
        assert!(h.wheel_drives() && h.force_feedback(), "{:?}", h.devices.iter().map(|d| &d.name).collect::<Vec<_>>());
        h.ff_tick(None, 1.0, ob_sim::pad::ff::Clock::default());
    }

    #[test]
    fn layouts() {
        let mut p = PadInputs::default();
        p.sticks = [-1.0, 1.0, 0.5, -1.0];
        p.triggers = [1.0, 0.0];
        p.buttons[Btn::South as usize] = true;
        p.buttons[Btn::Right as usize] = true;
        p.buttons[Btn::Up as usize] = true;
        let x = Layout::Xbox.state(&p);
        assert_eq!(x.axes, [-10000, -10000, 10000, 5000, 10000, 0, 0, 0]);
        assert!(x.buttons[0] && x.pov[0] == 4500);
        let s = Layout::Sony.state(&p);
        assert_eq!(s.axes, [-10000, -10000, 5000, 10000, -10000, 10000, 0, 0]);
        assert!(s.buttons[1] && !s.buttons[0]);
        let c = Layout::Sony.caps(0x054C, 0x09CC);
        let m = PadMap::attach(&c);
        // The right stick down (lRz +10000) is the brake.
        assert_eq!(m.axis[3], axis::RZ);
        let r = m.poll(&c, &s);
        assert!(r.held(act::THROTTLE));
        assert!((driving(0, Some(&r), false).brake - 248.0 / 255.0).abs() < 1e-6);
    }

    #[test]
    fn both_sticks_together_once_released_first() {
        // Pad 1: L3 then R3 (both held at 1.5 s), released at 2 s, both
        // again at 3 s. Pad 2: only R3, held from the start to 2.5 s.
        let script = "0 connect 1\n0 connect 2\n0 button 2 r3 1\n1.0 button 1 l3 1\n1.5 button 1 r3 1\n2.0 button 1 l3 0\n2.0 button 1 r3 0\n2.5 button 2 r3 0\n3.0 button 1 ls 1\n3.0 button 1 rs 1\n";
        for layout in [0, 1] {
            let mut h = Host::scripted(script);
            h.set_options(PadOptions { layout, ..Default::default() });
            let mut fired = Vec::new();
            for k in 0..240 {
                let t = k as f32 / 60.0;
                h.poll(t);
                if h.both_sticks(true) {
                    fired.push(k);
                }
            }
            // Pad 2's R3 held since the screen appeared: nothing until every
            // stick button was released (2.5 s), so 1.5 s does nothing; one
            // stick alone never fires; then once at 3 s.
            assert_eq!(fired, [180], "layout {layout}");
        }
        // Off the screen: never, and coming back with both held: not until released.
        let mut h = Host::scripted("0 connect 1\n0 button 1 l3 1\n0 button 1 r3 1\n1 button 1 l3 0\n1 button 1 r3 0\n1.5 button 1 l3 1\n1.5 button 1 r3 1\n");
        let mut fired = Vec::new();
        for k in 0..120 {
            h.poll(k as f32 / 60.0);
            if h.both_sticks(k >= 30) {
                fired.push(k);
            }
        }
        assert_eq!(fired, [90]);
    }

    /// Right Stick Shifting: off, the right stick never reports a shift
    /// (and keeps no latch); on, a push up is one Shift Up press and a pull
    /// down one Shift Down, on the same game tick at 30, 60, 144 and 200
    /// polls a second, with either layout.
    #[test]
    fn right_stick_shifting_is_opt_in_and_rate_independent() {
        use ob_sim::pad::act::{SHIFT_DOWN, SHIFT_UP};
        use ob_settings::pad::extras::{LAYOUT_MODERN, LAYOUT_ORIGINAL};
        // Up at 0.5 s, half back (inside the hysteresis: no new press) at
        // 0.7 s, centred at 0.9 s, down at 1.2 s, a small wobble past the
        // release line at 1.4 s, centred at 1.6 s.
        let script = "0 connect 1\n0.5 axis 1 ry 0.8\n0.7 axis 1 ry 0.4\n0.9 axis 1 ry 0\n1.2 axis 1 ry -0.9\n1.4 axis 1 ry -0.35\n1.6 axis 1 ry 0.1\n";
        let run = |hz: f64, layout: u8, on: bool| {
            let mut h = Host::scripted(script);
            h.set_options(PadOptions { layout, stick_shift: on, ..Default::default() });
            let mut presses = Vec::new();
            let mut k = 0u32;
            loop {
                let t = f64::from(k) / hz;
                if t > 2.0 {
                    break;
                }
                h.poll(t as f32);
                let p = h.pressed();
                for (bit, name) in [(SHIFT_UP, "up"), (SHIFT_DOWN, "down")] {
                    if p & (1u64 << bit) != 0 {
                        presses.push((ob_sim::pad::tick_at(f64::from(t as f32)), name));
                    }
                }
                assert!(on || h.devices[0].stick_shift == StickShift::default());
                k += 1;
            }
            presses
        };
        // The stick's vertical axis reaches the layout's state only when
        // shifting is off.
        {
            let mut h = Host::scripted("0 connect 1\n0.1 axis 1 ry -0.9\n");
            for on in [false, true] {
                h.set_options(PadOptions { stick_shift: on, ..Default::default() });
                h.poll(0.2);
                let a = h.devices[0].state.axes;
                assert_eq!(a.iter().any(|&v| v == 9000), !on, "axes {a:?}");
            }
        }
        for layout in [LAYOUT_ORIGINAL, LAYOUT_MODERN] {
            assert!(run(60.0, layout, false).is_empty(), "off: the right stick does not shift");
            let at60 = run(60.0, layout, true);
            assert_eq!(at60, [(30, "up"), (72, "down")], "layout {layout}");
            for hz in [30.0, 144.0, 200.0] {
                assert_eq!(run(hz, layout, true), at60, "{hz} polls a second, layout {layout}");
            }
        }
    }

    /// Runs `script` for two seconds at `hz`: how often each was pressed
    /// (Shift Up, Menu Select, a stick step right).
    fn counted(script: &str, hz: f64, layout: u8) -> [u32; 3] {
        use ob_sim::pad::act::{MENU_SELECT, SHIFT_UP};
        let mut h = Host::scripted(script);
        h.set_options(PadOptions { layout, ..Default::default() });
        let mut n = [0; 3];
        for k in 0..(2.0 * hz) as u32 {
            h.poll((f64::from(k) / hz) as f32);
            let p = h.pressed();
            n[0] += u32::from(p & (1 << SHIFT_UP) != 0);
            n[1] += u32::from(p & (1 << MENU_SELECT) != 0);
            n[2] += u32::from(h.stick_pressed()[3]);
        }
        n
    }

    /// #536: one controller seen as two devices, whose reports come up to
    /// 20 ms apart (either first, releases too): each press and stick step
    /// counts once, at 30, 60, 144 and 200 polls a second. The presses fall
    /// at different places between two ticks.
    #[test]
    fn one_controller_seen_as_two_devices_presses_once() {
        use std::fmt::Write as _;
        for hz in [30.0, 60.0, 144.0, 200.0] {
            for lag in [0.0, 0.004, 0.008, 0.016, 0.02] {
                for (first, second) in [(1, 2), (2, 1)] {
                    let mut s = String::from("0 connect 1 045e 02ff\n0 connect 2 045e 0b12\n");
                    for k in 0..4 {
                        let at = 0.3 + 0.403 * f64::from(k);
                        for (pad, t) in [(first, at), (second, at + lag)] {
                            for (dt, v) in [(0.0, 1), (0.08, 0)] {
                                let t = t + dt;
                                let _ = write!(s, "{t} button {pad} r1 {v}\n{t} button {pad} a {v}\n{t} axis {pad} lx {v}\n");
                            }
                        }
                    }
                    assert_eq!(counted(&s, hz, 1), [4, 4, 4], "{hz} Hz, {lag} s apart, pad {first} first");
                }
            }
        }
    }

    /// Two devices' presses that are not copies all count: apart in time,
    /// and while the other one holds the same button; and so does every
    /// press of one pad, however fast.
    #[test]
    fn separate_presses_all_count() {
        let pads = "0 connect 1\n0 connect 2 054c 0ce6\n";
        for hz in [30.0, 60.0, 144.0, 200.0] {
            let apart = "0.5 button 1 r1 1\n0.6 button 1 r1 0\n0.62 button 2 r1 1\n0.7 button 2 r1 0\n";
            assert_eq!(counted(&format!("{pads}{apart}"), hz, 1)[0], 2, "{hz} Hz: apart");
            let held = "0.1 button 1 r1 1\n0.5 button 2 r1 1\n0.6 button 2 r1 0\n0.8 button 2 r1 1\n";
            assert_eq!(counted(&format!("{pads}{held}"), hz, 1)[0], 3, "{hz} Hz: one held");
        }
        // A press every second poll (two ticks): one pad is never filtered.
        let mut fast = String::from("0 connect 1\n");
        for k in 0..10 {
            let t = 0.505 + f64::from(k) / 30.0;
            fast += &format!("{t} button 1 r1 1\n{} button 1 r1 0\n", t + 1.0 / 60.0);
        }
        assert_eq!(counted(&fast, 60.0, 1)[0], 10);
    }

    #[test]
    fn stick_repeat_through_the_host_is_rate_independent() {
        // The left stick held right 1 s in a menu at 60, 120, 200 and 1000
        // polls a second: the same presses (the press, then 25 ticks, then
        // every 6).
        let mut seen = Vec::new();
        for hz in [60.0f64, 120.0, 200.0, 1000.0] {
            let mut h = Host::scripted("0 connect 1\n1.0 axis 1 lx 1\n2.0 axis 1 lx 0\n");
            h.set_options(PadOptions { layout: 1, ..Default::default() });
            let (mut n, mut t) = (0, 0.0f64);
            while t < 2.5 {
                h.poll(t as f32);
                n += h.stick_pressed()[3] as u32;
                t += 1.0 / hz;
            }
            seen.push(n);
        }
        // Press at tick 60, repeats at 86, 93, …, 114 (> deadline): 1 + 1 + 4.
        assert!(seen.iter().all(|&n| n == seen[0]) && (6..=7).contains(&seen[0]), "{seen:?}");
        // Native (tick 0): the press only.
        let mut h = Host::scripted("0 connect 1\n1.0 axis 1 lx 1\n");
        h.set_options(PadOptions { layout: 0, ..Default::default() });
        let mut n = 0;
        for k in 0..200 {
            h.poll(k as f32 / 60.0);
            n += h.stick_pressed()[3] as u32;
        }
        assert_eq!(n, 1);
    }

    /// Right Stick in Menus: off, the right stick makes no menu step; on, it steps the four directions like the
    /// left stick (the same repeat, the same at every poll rate); the left stick off centre wins, so a step is
    /// never made twice.
    #[test]
    fn right_stick_in_menus_is_opt_in_and_rate_independent() {
        // (up, down, left, right) presses over 2.5 s of `script`.
        let run = |script: &str, hz: f64, layout: u8, on: bool| -> [u32; 4] {
            let mut h = Host::scripted(script);
            h.set_options(PadOptions { layout, menu_right_stick: on, ..Default::default() });
            let (mut n, mut t) = ([0; 4], 0.0f64);
            while t < 2.5 {
                h.poll(t as f32);
                let p = h.stick_pressed();
                (0..4).for_each(|i| n[i] += u32::from(p[i]));
                t += 1.0 / hz;
            }
            n
        };
        let right = "0 connect 1\n0.5 axis 1 ry 1\n1.5 axis 1 ry 0\n1.6 axis 1 ry -1\n1.7 axis 1 ry 0\n1.8 axis 1 rx -1\n1.9 axis 1 rx 0\n2.0 axis 1 rx 1\n2.1 axis 1 rx 0\n";
        for layout in [0u8, 1] {
            assert_eq!(run(right, 60.0, layout, false), [0; 4], "off: native");
            let at60 = run(right, 60.0, layout, true);
            // Native layout: the press only; Modern: the press and the repeats.
            assert!(at60[1] == 1 && at60[2] == 1 && at60[3] == 1 && at60[0] >= 1, "{at60:?} layout {layout}");
            assert_eq!(at60[0] == 1, layout == 0, "{at60:?}: repeats only in Modern");
            for hz in [30.0, 120.0, 200.0, 1000.0] {
                assert_eq!(run(right, hz, layout, true), at60, "{hz} polls a second, layout {layout}");
            }
        }
        // The left stick pushed the same way and the right one: one stream, the press once.
        let both = "0 connect 1\n0.5 axis 1 lx 1\n0.6 axis 1 rx 1\n0.75 axis 1 rx 0\n0.8 axis 1 lx 0\n";
        let alone = "0 connect 1\n0.5 axis 1 lx 1\n0.8 axis 1 lx 0\n";
        for hz in [30.0, 60.0, 200.0] {
            let n = run(both, hz, 1, true);
            assert_eq!(n, [0, 0, 0, 1], "{hz}: the right stick joins the left one's step, not doubles it");
            assert_eq!(run(alone, hz, 1, true), n);
        }
        // The left stick off centre silences the right one even in another direction.
        assert_eq!(run("0 connect 1\n0.5 axis 1 lx 1\n0.6 axis 1 ry 1\n1.4 axis 1 ry 0\n1.5 axis 1 lx 0\n", 60.0, 0, true), [0, 0, 0, 1]);
    }

    #[test]
    fn auto_layout_resolves_per_pad() {
        use ob_settings::pad::extras::{resolved, LAYOUT_AUTO};
        // Auto (the default): a standard pad Modern; a `legacy` device, a
        // product the original has a preset for (Logitech Dual Action) and
        // a wheel (0x800588's override) Original.
        let mut h = Host::scripted("0 connect 1 045e 0b12\n0 connect 2 046d c216\n1 disconnect 1\n1 disconnect 2\n1 connect 3 1234 5678 legacy\n1 connect 4 044f 04b2\n");
        assert_eq!(h.options().layout, LAYOUT_AUTO);
        h.poll(0.0);
        assert_eq!(h.devices.iter().map(|d| d.layout).collect::<Vec<_>>(), [Layout::Modern, Layout::Generic]);
        assert_eq!(resolved(), (true, true));
        h.poll(1.0);
        assert!(h.devices.iter().all(|d| d.layout != Layout::Modern));
        assert_eq!(h.devices[1].caps.dev_type, DevType::Driving);
        assert_eq!(resolved(), (true, false));
        // No pad: nothing resolved.
        let mut h = Host::scripted("0 connect 1\n0.5 disconnect 1\n");
        h.poll(0.0);
        h.poll(1.0);
        assert_eq!(resolved(), (false, false));
    }

    #[test]
    fn auto_keeps_custom_original_bindings() {
        // The profile holds an Xbox pad's Original map: as its defaults it
        // changes nothing (Auto stays Modern); with a custom binding Auto
        // presents it as Original, and the saved map applies.
        let mut guid = [0u8; 16];
        guid[..4].copy_from_slice(&1u32.to_le_bytes());
        guid[4..6].copy_from_slice(&0x045Eu16.to_le_bytes());
        guid[6..8].copy_from_slice(&0x028Eu16.to_le_bytes());
        let caps = Layout::Xbox.caps(0x045E, 0x028E);
        let defaults = PadMap::attach(&caps).to_block(&guid);
        let mut custom = PadMap::attach(&caps);
        custom.begin_capture(ob_sim::pad::act::PAUSE, 0);
        custom.bind_button(7);
        let custom = custom.to_block(&guid);
        let mut h = Host::scripted("0 connect 1\n");
        assert!(!h.set_saved_blocks(&[defaults]));
        h.poll(0.0);
        assert_eq!(h.devices[0].layout, Layout::Modern);
        // A profile with custom bindings loads: back to Original (one way).
        assert!(h.set_saved_blocks(&[custom]));
        assert_eq!((h.devices[0].layout, h.devices[0].guid), (Layout::Xbox, guid));
        assert!(!h.set_saved_blocks(&[defaults]), "restoring the defaults does not flip it back mid-session");
        // Attached with the custom block already saved: Original at once.
        let mut h = Host::scripted("0 connect 1\n");
        h.set_saved_blocks(&[custom]);
        h.poll(0.0);
        assert_eq!(h.devices[0].layout, Layout::Xbox);
    }

    #[test]
    fn modern_relayout_and_driver_lost() {
        let mut h = Host::scripted("0 connect 1 054c 09cc\n0 connect 2\n1 disconnect 1\n");
        h.set_options(PadOptions { layout: 0, ..Default::default() });
        h.poll(0.0);
        assert_eq!(h.devices.len(), 2);
        let native_guid = h.devices[0].guid;
        assert!(h.set_options(PadOptions { layout: 1, ..Default::default() }));
        assert!(h.devices.iter().all(|d| d.layout == Layout::Modern && d.map.exact));
        assert_eq!(h.devices[0].guid, modern_guid(native_guid));
        assert_eq!(h.devices[0].family, Family::PlayStation);
        assert!(h.set_options(PadOptions { layout: 0, ..Default::default() }));
        assert_eq!((h.devices[0].guid, h.devices[0].layout), (native_guid, Layout::Sony));
        let ch = h.poll(1.0);
        assert!(ch.detached && ch.driver_lost && h.devices.len() == 1);
    }

    /// The force-feedback device is looked up once per device that takes
    /// the driving channel, found or not, not every frame (#310: on Windows
    /// a pad without force feedback made every frame run DirectInput's
    /// device enumeration, 6 fps): many frames of the per-frame calls
    /// (`set_options` then `poll`) make one lookup; a re-plug makes one more.
    #[test]
    fn force_feedback_lookup_is_bounded() {
        for ff in ["", " ff"] {
            let mut h = Host::scripted(&format!("0 connect 1 045e 028e{ff}\n5 disconnect 1\n6 connect 1 045e 028e{ff}\n"));
            for frame in 0..600 {
                let t = frame as f32 / 120.0;
                h.set_options(PadOptions { layout: (frame / 200) as u8 % 2, ..Default::default() });
                h.poll(t);
            }
            assert_eq!(h.ff_lookups, 1, "one lookup for the attached pad{ff}");
            assert_eq!(h.force_feedback(), !ff.is_empty());
            assert_eq!(h.devices[0].caps.ff, !ff.is_empty(), "the flag survives a re-presentation");
            h.poll(5.0);
            assert!(h.devices.is_empty() && !h.force_feedback());
            for frame in 0..100 {
                h.set_options(PadOptions::default());
                h.poll(6.0 + frame as f32 / 120.0);
            }
            assert_eq!(h.ff_lookups, 2, "one more for the re-plugged pad{ff}");
            assert_eq!(h.force_feedback(), !ff.is_empty());
        }
    }

    /// A slow controller frame reaches the log at most every ten seconds.
    #[test]
    fn slow_controller_frames_are_reported_rate_limited() {
        use std::time::{Duration, Instant};
        let mut w = FrameWatch::default();
        let t0 = Instant::now();
        assert!(w.note(Duration::from_millis(1), t0, 0, Duration::ZERO).is_none());
        let first = w.note(Duration::from_millis(160), t0, 3, Duration::from_millis(480)).expect("the first slow frame");
        assert!(first.contains("160.0 ms") && first.contains("lookups 3 in 480 ms"), "{first}");
        let lines = (1..60).filter_map(|i| w.note(Duration::from_millis(160), t0 + Duration::from_millis(i * 160), 3, Duration::ZERO)).count();
        assert_eq!(lines, 0, "within ten seconds");
        let again = w.note(Duration::from_millis(170), t0 + Duration::from_secs(11), 3, Duration::ZERO).expect("after ten seconds");
        assert!(again.contains("60 slow frames") && again.contains("longest 170.0 ms"), "{again}");
    }

    #[test]
    fn script_hot_plug() {
        let mut h = Host::scripted("0 connect 1 054c 09cc\n0.5 axis 1 lx -1\n1.0 button 1 cross 1\n2 disconnect 1\n2.5 connect 1\n");
        h.set_options(PadOptions { layout: 0, ..Default::default() });
        assert!(h.poll(0.0).attached);
        assert_eq!(h.devices.len(), 1);
        assert_eq!(h.devices[0].layout, Layout::Sony);
        h.poll(0.5);
        assert_eq!(driving(h.held(), h.analog(), false).steer, 0.9765625);
        h.poll(1.0);
        assert!(h.pressed() & (1 << act::THROTTLE) != 0);
        h.poll(1.1);
        assert!(h.pressed() == 0 && h.held() & (1 << act::THROTTLE) != 0);
        assert!(h.poll(2.0).detached && h.devices.is_empty());
        assert!(h.poll(3.0).attached);
        assert_eq!(h.devices[0].layout, Layout::Xbox);
    }

    fn live_pads(h: &mut Host, t: f32, lx: [f32; 2]) {
        for (n, v) in [(1, lx[0]), (2, lx[1])] {
            h.script_line(&["axis".into(), n.to_string(), "lx".into(), v.to_string()], &mut Changes::default());
        }
        h.poll(t);
    }

    fn driver_n(h: &Host) -> u32 {
        match h.driver { Some(Source::Script(n)) => n, _ => 0 }
    }

    #[test]
    fn a_silent_first_pad_does_not_drive() {
        let mut h = Host::scripted("0 connect 1 1234 bead legacy\n0 connect 2 054c 09cc\n");
        h.set_options(PadOptions { layout: 0, ..Default::default() });
        h.poll(0.0);
        assert_eq!(driver_n(&h), 1, "nothing sent yet: the first");
        live_pads(&mut h, 1.0, [0.0, -1.0]);
        assert_eq!(driver_n(&h), 2);
        assert_eq!(driving(h.held(), h.analog(), false).steer, 0.9765625);
    }

    /// A keyboard's extra node (373b:105c) that gilrs reads with its default
    /// mapping and whose axis rests off centre, beside a Steam Input virtual
    /// pad (28de:11ff, standard): the virtual pad drives as soon as it shows
    /// input and the node has not changed for [`STUCK`] seconds.
    #[test]
    fn a_stuck_default_mapped_node_does_not_hold_the_driving_from_a_standard_pad() {
        let mut h = Host::scripted("0 connect 1 373b 105c legacy\n0 connect 2 28de 11ff\n");
        h.set_options(PadOptions { layout: 0, ..Default::default() });
        h.poll(0.0);
        assert!(!h.devices[0].standard && h.devices[1].standard);
        // The node reads off centre from the start; the pad rests.
        live_pads(&mut h, 1.0, [1.0, 0.0]);
        assert_eq!(driver_n(&h), 1);
        for k in 0..90 {
            live_pads(&mut h, 2.0 + k as f32 * 0.1, [1.0, 0.0]);
        }
        assert_eq!(driver_n(&h), 1, "the pad has sent nothing");
        // The pad is used: the node held still for over ten seconds.
        live_pads(&mut h, 11.5, [1.0, 1.0]);
        assert_eq!(driver_n(&h), 2);
        live_pads(&mut h, 11.6, [1.0, 1.0]);
        assert_eq!(driver_n(&h), 2);
    }

    /// The same node that does change (a played non-standard pad) keeps the
    /// driving against a standard pad held at once, as before.
    #[test]
    fn a_played_non_standard_pad_is_not_replaced_by_a_standard_one() {
        let mut h = Host::scripted("0 connect 1 1234 bead legacy\n0 connect 2 28de 11ff\n");
        h.set_options(PadOptions { layout: 0, ..Default::default() });
        for k in 0..150 {
            let t = 1.0 + k as f32 * 0.1;
            live_pads(&mut h, t, [if k % 2 == 0 { 1.0 } else { 0.9 }, 0.0]);
        }
        live_pads(&mut h, 16.0, [0.9, 1.0]);
        assert_eq!(driver_n(&h), 1);
    }

    /// Two channels, a keyboard's node on one: a Steam virtual pad that shows
    /// up later takes the node's place when the node has sent nothing; a pad
    /// that is played, a wheel, or a second standard pad is never displaced.
    #[test]
    fn a_standard_pad_takes_the_place_of_a_silent_non_pad_node() {
        let sources = |h: &Host| h.devices.iter().map(|d| d.source).collect::<Vec<_>>();
        let mut h = Host::scripted("0 connect 1 373b 105c legacy\n0 connect 2 054c 09cc\n1 connect 3 28de 11ff\n");
        h.set_options(PadOptions { layout: 0, ..Default::default() });
        h.poll(0.0);
        assert_eq!(sources(&h), [Source::Script(1), Source::Script(2)]);
        let ch = h.poll(1.0);
        assert!(ch.attached && !ch.driver_lost, "no pause for a node that never drove");
        assert_eq!(sources(&h), [Source::Script(2), Source::Script(3)]);
        // The node has been played: it stays.
        let mut h = Host::scripted("0 connect 1 373b 105c legacy\n0 connect 2 054c 09cc\n1 connect 3 28de 11ff\n");
        h.set_options(PadOptions { layout: 0, ..Default::default() });
        h.poll(0.0);
        live_pads(&mut h, 0.5, [1.0, 0.0]);
        h.poll(1.0);
        assert_eq!(sources(&h), [Source::Script(1), Source::Script(2)]);
        // A wheel is no junk; two standard pads keep their channels; a
        // non-standard newcomer displaces nothing.
        for first in ["connect 1 046d c24f", "connect 1 054c 09cc"] {
            let mut h = Host::scripted(&format!("0 {first}\n0 connect 2 045e 028e\n1 connect 3 28de 11ff\n"));
            h.set_options(PadOptions { layout: 0, ..Default::default() });
            h.poll(0.0);
            h.poll(1.0);
            assert_eq!(sources(&h), [Source::Script(1), Source::Script(2)], "{first}");
        }
        let mut h = Host::scripted("0 connect 1 373b 105c legacy\n0 connect 2 054c 09cc\n1 connect 3 1234 bead legacy\n");
        h.set_options(PadOptions { layout: 0, ..Default::default() });
        h.poll(0.0);
        h.poll(1.0);
        assert_eq!(sources(&h), [Source::Script(1), Source::Script(2)]);
    }

    #[test]
    fn two_active_pads_do_not_flap() {
        let mut h = Host::scripted("0 connect 1 054c 09cc\n0 connect 2 045e 028e\n");
        h.set_options(PadOptions { layout: 0, ..Default::default() });
        live_pads(&mut h, 1.0, [1.0, 0.0]);
        assert_eq!(driver_n(&h), 1);
        for k in 0..40 {
            live_pads(&mut h, 1.1 + k as f32 * 0.1, [1.0, 1.0]);
            assert_eq!(driver_n(&h), 1);
        }
        // The first lets go and idles; the second stays in use.
        live_pads(&mut h, 6.0, [0.0, 1.0]);
        live_pads(&mut h, 6.1, [0.0, 1.0]);
        assert_eq!(driver_n(&h), 1, "idle only just began");
        live_pads(&mut h, 8.0, [0.0, 1.0]);
        assert_eq!(driver_n(&h), 2);
        live_pads(&mut h, 8.1, [1.0, 1.0]);
        assert_eq!(driver_n(&h), 2);
    }

    #[test]
    fn each_pad_keeps_its_own_map() {
        let mut h = Host::scripted("0 connect 1 054c 09cc\n0 connect 2 045e 028e\n");
        h.set_options(PadOptions { layout: 0, ..Default::default() });
        h.poll(0.0);
        let before = (h.devices[0].map.clone(), h.devices[1].map.clone());
        live_pads(&mut h, 1.0, [0.0, 1.0]);
        live_pads(&mut h, 5.0, [1.0, 1.0]);
        assert_eq!(driver_n(&h), 2);
        assert!(h.devices[0].map == before.0 && h.devices[1].map == before.1);
        assert_ne!(h.devices[0].layout, h.devices[1].layout);
    }

    /// A fake reader backend: one pad (a Steam Input virtual Xbox 360
    /// pad's ids) whose left stick moves on every read; `plug` makes it
    /// unplug and plug in again.
    struct Fake {
        t0: std::time::Instant,
        sent: bool,
        plug: std::sync::Arc<std::sync::atomic::AtomicBool>,
    }

    fn fake_pad() -> crate::pad::worker::PadInfo {
        crate::pad::worker::PadInfo {
            id: 0,
            uuid: [7; 16],
            name: "Xbox 360 Controller for Windows".into(),
            vid: 0x28DE,
            pid: 0x11FF,
            standard: true,
            ff: crate::pad::worker::FfKey::VidPid(0x28DE, 0x11FF),
            legacy_uuid: None,
            path: "a fake".into(),
            mapping: String::new(),
        }
    }

    impl crate::pad::worker::Backend for Fake {
        fn step(&mut self, wait: std::time::Duration, notes: &mut Vec<crate::pad::worker::Note>) {
            use crate::pad::worker::Note;
            if !self.sent {
                self.sent = true;
                notes.push(Note::Connected(fake_pad()));
            }
            if self.plug.swap(false, std::sync::atomic::Ordering::SeqCst) {
                notes.push(Note::Disconnected(0));
                notes.push(Note::Connected(fake_pad()));
            }
            std::thread::sleep(wait.min(std::time::Duration::from_millis(1)));
        }

        fn read(&mut self, out: &mut Vec<(usize, PadInputs)>) {
            let mut i = PadInputs::default();
            i.sticks[0] = (self.t0.elapsed().as_micros() % 1_000_000) as f32 / 1e6;
            out.push((0, i));
        }
    }

    fn fake_host(lookup: Lookup, deadline: std::time::Duration) -> (Host, std::sync::Arc<std::sync::atomic::AtomicBool>) {
        let plug = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let p = plug.clone();
        let make: crate::pad::worker::Make = Box::new(move || {
            Some(Box::new(Fake { t0: std::time::Instant::now(), sent: false, plug: p }) as Box<dyn crate::pad::worker::Backend>)
        });
        (Host::with_backend(make, lookup, deadline), plug)
    }

    /// Frames of the game for `secs`: (frames with the pad attached, those
    /// whose input changed since the frame before, every frame's time).
    fn run_frames(h: &mut Host, secs: f32) -> (u32, u32, Vec<std::time::Duration>) {
        let start = std::time::Instant::now();
        let (mut frames, mut fresh, mut times, mut last) = (0, 0, Vec::new(), None);
        while start.elapsed().as_secs_f32() < secs {
            let t = std::time::Instant::now();
            h.set_options(PadOptions::default());
            h.poll(start.elapsed().as_secs_f32());
            times.push(t.elapsed());
            if let Some(d) = h.devices.first() {
                frames += 1;
                fresh += u32::from(last != Some(d.inputs.sticks[0]));
                last = Some(d.inputs.sticks[0]);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        (frames, fresh, times)
    }

    /// The force-feedback lookup of a pad blocks for seconds (a virtual
    /// pad's driver under DirectInput): the pad is attached and its input
    /// reaches every frame all the same, no frame waits (a frame stays
    /// under 4 ms), force feedback is skipped at the deadline, and the
    /// lookup is not repeated.
    #[test]
    fn input_never_waits_for_a_blocking_force_feedback_lookup() {
        use std::sync::atomic::{AtomicU32, Ordering};
        let calls = std::sync::Arc::new(AtomicU32::new(0));
        let c = calls.clone();
        let lookup: Lookup = std::sync::Arc::new(move |k| {
            c.fetch_add(1, Ordering::SeqCst);
            assert_eq!(*k, crate::pad::worker::FfKey::VidPid(0x28DE, 0x11FF));
            std::thread::sleep(std::time::Duration::from_secs(3));
            Some((crate::pad::ff_out::Output::recorder(), 1))
        });
        let (mut h, _) = fake_host(lookup, std::time::Duration::from_millis(400));
        let (frames, fresh, mut times) = run_frames(&mut h, 1.5);
        assert!(frames > 100, "the pad was attached for {frames} frames");
        assert!(fresh * 10 >= frames * 8, "the input changed on {fresh} of {frames} frames");
        times.sort();
        let (p95, max) = (times[times.len() * 95 / 100], times[times.len() - 1]);
        assert!(p95 < std::time::Duration::from_millis(4), "95% of the frames under {p95:?}");
        // Far below the lookup's 3 s (a busy test machine may preempt a frame).
        assert!(max < std::time::Duration::from_millis(100), "the longest frame {max:?}");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(h.ff_lookups, 1);
        assert!(!h.force_feedback() && !h.devices[0].caps.ff, "skipped at the deadline");
        assert!(h.ff_skipped.contains(&Source::Gilrs(0)));
    }

    /// A pad rumbling through XInput is not reported as lacking rumble when
    /// the DirectInput force-feedback lookup finds nothing (#419).
    #[test]
    fn the_no_force_feedback_line_names_the_xinput_rumble_path() {
        let why = "the device has no force-feedback actuators (looked up in 0.1 ms)";
        let (lvl, line) = ff_skip_line("Xbox Controller", 0x045e, 0x0b12, why, Some("XInput slot 0 (Xbox-class pad)"));
        assert_eq!(lvl, log::Level::Info);
        assert!(line.contains("rumble goes through XInput") && !line.contains("no force feedback for"), "{line}");
        let (lvl, line) = ff_skip_line("Pad", 0x28de, 0x11ff, why, Some("evdev"));
        assert_eq!(lvl, log::Level::Warn);
        assert!(line.starts_with("pads: no force feedback for"), "{line}");
        assert_eq!(ff_skip_line("Pad", 1, 2, why, None).0, log::Level::Warn);
    }

    /// A lookup that answers in time gives force feedback; a pad without
    /// it is not looked up again on later frames, only once more after it
    /// is plugged in anew.
    #[test]
    fn force_feedback_lookup_once_per_hot_plug() {
        use std::sync::atomic::{AtomicU32, Ordering};
        let calls = std::sync::Arc::new(AtomicU32::new(0));
        let c = calls.clone();
        // The first lookup finds nothing, the one after the re-plug finds the device.
        let lookup: Lookup = std::sync::Arc::new(move |_| (c.fetch_add(1, Ordering::SeqCst) > 0).then(|| (crate::pad::ff_out::Output::recorder(), 1)));
        let (mut h, plug) = fake_host(lookup, crate::pad::host::FF_DEADLINE);
        let (frames, ..) = run_frames(&mut h, 0.5);
        assert!(frames > 0);
        assert_eq!(calls.load(Ordering::SeqCst), 1, "one lookup while attached");
        assert!(!h.force_feedback());
        plug.store(true, Ordering::SeqCst);
        run_frames(&mut h, 0.5);
        assert_eq!(calls.load(Ordering::SeqCst), 2, "one more after the re-plug");
        assert!(h.force_feedback() && h.devices[0].caps.ff);
        run_frames(&mut h, 0.2);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    /// A reader backend with one pad.
    struct OnePad(Option<crate::pad::worker::PadInfo>);

    impl crate::pad::worker::Backend for OnePad {
        fn step(&mut self, _: std::time::Duration, notes: &mut Vec<crate::pad::worker::Note>) {
            notes.extend(self.0.take().map(crate::pad::worker::Note::Connected));
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        fn read(&mut self, _: &mut Vec<(usize, PadInputs)>) {}
    }

    /// An Xbox pad now read through XInput (its own GUID) whose custom map
    /// was saved under the nil GUID Windows.Gaming.Input gave it: the map
    /// still counts (Auto keeps it Original) and the device names the old
    /// GUID for the profile's carry-over.
    #[test]
    fn a_map_saved_under_the_wgi_guid_carries_over_to_xinput() {
        let info = crate::pad::xinput::pad_info(0, Some((0x045E, 0x028E)));
        let new_guid = info.uuid;
        let caps = Layout::Xbox.caps(0x045E, 0x028E);
        let mut custom = PadMap::attach(&caps);
        custom.begin_capture(ob_sim::pad::act::PAUSE, 0);
        custom.bind_button(7);
        let old = custom.to_block(&[0; 16]);
        for (blocks, layout) in [(vec![old], Layout::Xbox), (vec![], Layout::Modern)] {
            let make: crate::pad::worker::Make = {
                let info = info.clone();
                Box::new(move || Some(Box::new(OnePad(Some(info))) as Box<dyn crate::pad::worker::Backend>))
            };
            let mut h = Host::with_backend(make, std::sync::Arc::new(|_| None), FF_DEADLINE);
            h.set_saved_blocks(&blocks);
            let start = std::time::Instant::now();
            while h.devices.is_empty() && start.elapsed() < std::time::Duration::from_secs(5) {
                h.poll(0.0);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            let d = &h.devices[0];
            assert_eq!(d.layout, layout, "with {} saved blocks", blocks.len());
            let native = if layout == Layout::Modern { modern_guid(new_guid) } else { new_guid };
            assert_eq!(d.guid, native);
            assert_eq!(d.legacy_guid, Some(if layout == Layout::Modern { modern_guid([0; 16]) } else { [0; 16] }));
        }
    }
}
