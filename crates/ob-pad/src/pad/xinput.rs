//! XInput beside Windows.Gaming.Input (clone; the original reads its pads
//! through DirectInput 8 only). XInput devices (Xbox pads and the virtual
//! pads of Steam Input, 28DE:11FF) are read through XInput slots 0–3, the
//! path such virtual pads are made for; Windows.Gaming.Input (gilrs) keeps
//! every other device (wheels, PlayStation and Switch pads, generic pads).
//! A device both list is attached once, through XInput: for each connected
//! XInput slot one Windows.Gaming.Input pad is left out ([`same_pads`]). The
//! ids alone cannot tell: they agree for Xbox 360 pads and Steam's virtual
//! pads, but Windows gives every Xbox One / Series pad the driver's own id
//! (045E:02FF) on its HID side while Windows.Gaming.Input names the real one
//! (SDL says so; **observed** on Windows 11: one wired pad of another maker
//! is 045E:02FF in its XInput slot, 20D6:2035 in Windows.Gaming.Input).
//!
//! An empty slot is asked again only every [`RECHECK`] (XInputGetState is
//! slow on an empty slot). A slot's ids come from XInputGetCapabilitiesEx
//! (xinput1_4 ordinal 108), else an Xbox 360 pad's (045E:028E) is assumed.
//! The profile GUID of an XInput pad is made from its ids and slot
//! ([`uuid`]); Windows.Gaming.Input gave every Xbox-class pad the nil GUID,
//! which [`super::worker::PadInfo::legacy_uuid`] names so that a map saved
//! under it carries over.

use ob_settings::pad::extras::PadInputs;
use super::host::Btn;
use super::worker::{Backend, FfKey, Note, PadInfo};
use std::time::{Duration, Instant};

/// XInput's slots.
pub const SLOTS: u8 = 4;
/// The reader's pad ids of the XInput slots start here (below: gilrs's).
pub const ID_BASE: usize = 1 << 16;
/// How often an empty slot is asked again.
pub const RECHECK: Duration = Duration::from_secs(1);
/// The ids assumed when XInputGetCapabilitiesEx gives none.
pub const FALLBACK_IDS: (u16, u16) = (0x045E, 0x028E);
/// Steam Input's virtual pad.
pub const STEAM_VIRTUAL: (u16, u16) = (0x28DE, 0x11FF);

/// One XINPUT_STATE.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct XPad {
    pub packet: u32,
    /// wButtons (XINPUT_GAMEPAD_*).
    pub buttons: u16,
    pub lt: u8,
    pub rt: u8,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
}

/// Where the slots are read (XInput's DLL, or a test's fake).
pub trait Slots {
    /// The slot's state, None when nothing is connected there.
    fn state(&mut self, slot: u8) -> Option<XPad>;
    /// The slot's vendor / product id, if XInput tells them.
    fn ids(&mut self, slot: u8) -> Option<(u16, u16)>;
    /// The slot's motors (left: strong, right: weak).
    fn rumble(&mut self, _slot: u8, _strong: u16, _weak: u16) {}
}

const BUTTONS: [(u16, Btn); 14] = [
    (0x0001, Btn::Up),
    (0x0002, Btn::Down),
    (0x0004, Btn::Left),
    (0x0008, Btn::Right),
    (0x0010, Btn::Start),
    (0x0020, Btn::Select),
    (0x0040, Btn::L3),
    (0x0080, Btn::R3),
    (0x0100, Btn::L1),
    (0x0200, Btn::R1),
    (0x1000, Btn::South),
    (0x2000, Btn::East),
    (0x4000, Btn::West),
    (0x8000, Btn::North),
];

/// A trigger counts as the L2 / R2 button from here (gilrs's threshold).
const TRIGGER_PRESS: f32 = 0.75;

/// A slot's state as the pad inputs gilrs gives (sticks ±1 with y up
/// positive, triggers 0..1).
pub fn inputs(x: &XPad) -> PadInputs {
    let s = |v: i16| (f32::from(v) / 32767.0).clamp(-1.0, 1.0);
    let mut i = PadInputs { sticks: [s(x.lx), s(x.ly), s(x.rx), s(x.ry)], ..Default::default() };
    i.triggers = [f32::from(x.lt) / 255.0, f32::from(x.rt) / 255.0];
    for (bit, b) in BUTTONS {
        i.buttons[b as usize] = x.buttons & bit != 0;
    }
    i.buttons[Btn::L2 as usize] = i.triggers[0] >= TRIGGER_PRESS;
    i.buttons[Btn::R2 as usize] = i.triggers[1] >= TRIGGER_PRESS;
    i
}

/// An XInput pad's profile GUID: its ids and slot (stable while it stays
/// in that slot; never the nil GUID).
pub fn uuid(vid: u16, pid: u16, slot: u8) -> [u8; 16] {
    let [v0, v1] = vid.to_le_bytes();
    let [p0, p1] = pid.to_le_bytes();
    [0x03, 0, 0, 0, v0, v1, 0, 0, p0, p1, 0, 0, b'X', b'I', slot, 0]
}

/// The pad an XInput slot shows.
pub fn pad_info(slot: u8, ids: Option<(u16, u16)>) -> PadInfo {
    let (vid, pid) = ids.unwrap_or(FALLBACK_IDS);
    let steam = (vid, pid) == STEAM_VIRTUAL;
    let name = if steam { "Steam Virtual Gamepad".to_string() } else { "Xbox Controller".to_string() };
    let how = if steam {
        "Steam virtual pad"
    } else if ids.is_none() {
        "ids assumed"
    } else {
        "Xbox-class pad"
    };
    PadInfo {
        id: ID_BASE + usize::from(slot),
        uuid: uuid(vid, pid, slot),
        legacy_uuid: Some([0; 16]),
        name,
        vid,
        pid,
        standard: !super::host::legacy_product(vid, pid),
        ff: FfKey::None,
        path: format!("XInput slot {slot} ({how})"),
        mapping: "XInput".into(),
    }
}

/// A connected slot.
pub struct Slot {
    pub info: PadInfo,
    /// The ids came from XInput (not [`FALLBACK_IDS`]).
    pub known_ids: bool,
    pub inputs: PadInputs,
    /// The inputs of the poll before (for presses and releases).
    pub prev: PadInputs,
}

/// What a poll of the slots changed.
#[derive(Clone, Debug, PartialEq)]
pub enum SlotChange {
    Connected(PadInfo),
    /// The pad id that went.
    Disconnected(usize),
}

/// The XInput slots, polled (an empty slot only every [`RECHECK`]): the
/// game's reader thread ([`Merged`]) and the launcher share it.
pub struct SlotReader {
    slots: Box<dyn Slots>,
    xi: [Option<Slot>; SLOTS as usize],
    next_check: [Option<Instant>; SLOTS as usize],
}

impl SlotReader {
    pub fn new(slots: Box<dyn Slots>) -> SlotReader {
        SlotReader { slots, xi: Default::default(), next_check: [None; SLOTS as usize] }
    }

    /// XInput's own slots, if its DLL loads (Windows).
    pub fn system() -> Option<SlotReader> {
        #[cfg(windows)]
        return dll::Dll::load().map(|d| SlotReader::new(Box::new(d)));
        #[cfg(not(windows))]
        None
    }

    /// Reads the slots at `now`: the pads that came and went.
    pub fn poll(&mut self, now: Instant) -> Vec<SlotChange> {
        let mut out = Vec::new();
        for s in 0..SLOTS {
            let i = usize::from(s);
            if self.xi[i].is_none() && self.next_check[i].is_some_and(|t| now < t) {
                continue;
            }
            match self.slots.state(s) {
                Some(x) => {
                    let slot = match &mut self.xi[i] {
                        Some(slot) => slot,
                        none => {
                            let ids = self.slots.ids(s);
                            let info = pad_info(s, ids);
                            out.push(SlotChange::Connected(info.clone()));
                            none.insert(Slot {
                                info,
                                known_ids: ids.is_some(),
                                inputs: PadInputs::default(),
                                prev: PadInputs::default(),
                            })
                        }
                    };
                    slot.prev = slot.inputs;
                    slot.inputs = inputs(&x);
                }
                None => {
                    if let Some(slot) = self.xi[i].take() {
                        out.push(SlotChange::Disconnected(slot.info.id));
                    }
                    self.next_check[i] = Some(now + RECHECK);
                }
            }
        }
        out
    }

    /// The connected slots.
    pub fn pads(&self) -> impl Iterator<Item = &Slot> {
        self.xi.iter().flatten()
    }

    /// Pad `id`'s motors (0..1), if it is an XInput pad.
    pub fn rumble(&mut self, id: usize, strong: f32, weak: f32) -> bool {
        let Some(slot) = id.checked_sub(ID_BASE).and_then(|s| u8::try_from(s).ok()).filter(|s| *s < SLOTS) else {
            return false;
        };
        let m = |v: f32| (v.clamp(0.0, 1.0) * 65535.0).round() as u16;
        self.slots.rumble(slot, m(strong), m(weak));
        true
    }

    /// The other backend's pads the connected slots stand for, each with
    /// its slot's pad id ([`same_pads`]).
    pub fn same_pads(&self, others: &[OtherPad]) -> Vec<(usize, usize)> {
        let slots: Vec<_> = self.pads().map(|s| (s.info.vid, s.info.pid, s.known_ids)).collect();
        let ids: Vec<_> = self.pads().map(|s| s.info.id).collect();
        same_pads(others, &slots).into_iter().map(|(id, slot)| (id, ids[slot])).collect()
    }

    /// The other backend's pads left out ([`SlotReader::same_pads`]).
    pub fn hidden(&self, others: &[OtherPad]) -> Vec<usize> {
        self.same_pads(others).into_iter().map(|p| p.0).collect()
    }
}

/// A pad of the other backend (Windows.Gaming.Input through gilrs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OtherPad {
    pub id: usize,
    pub vid: u16,
    pub pid: u16,
    /// Windows.Gaming.Input has it as a Gamepad, as it has every XInput
    /// device (gilrs gives exactly these the nil GUID).
    pub gamepad: bool,
}

impl OtherPad {
    pub fn new(id: usize, vid: u16, pid: u16, uuid: [u8; 16]) -> OtherPad {
        OtherPad { id, vid, pid, gamepad: uuid == [0; 16] }
    }
}

/// The Windows.Gaming.Input pads that are the same device as an XInput
/// slot (vendor, product, ids known), each with the slot's place in
/// `slots`: at most one per slot. The surest matches of all slots go
/// first, so that a looser one never takes another slot's pad:
/// 1. the same ids;
/// 2. a Gamepad of the same vendor (an Xbox One / Series pad under the
///    driver's id on one side and its own on the other);
/// 3. an Xbox-class pad (vendor 045E, or Steam's virtual pad for a slot
///    with assumed ids);
/// 4. any other Gamepad (another maker's Xbox pad under the driver's id),
///    but none of a vendor whose pads are no XInput devices themselves
///    (Sony, Nintendo): such a pad is another player's.
pub fn same_pads(wgi: &[OtherPad], slots: &[(u16, u16, bool)]) -> Vec<(usize, usize)> {
    type Rule = fn(&OtherPad, (u16, u16, bool)) -> bool;
    const RULES: [Rule; 4] = [
        |p, s| (p.vid, p.pid) == (s.0, s.1),
        |p, s| p.gamepad && p.vid == s.0,
        |p, s| (p.vid == 0x045E && (p.gamepad || !s.2)) || (!s.2 && (p.vid, p.pid) == STEAM_VIRTUAL),
        |p, _| p.gamepad && !matches!(p.vid, 0x054C | 0x057E),
    ];
    let mut out: Vec<(usize, usize)> = Vec::new();
    for rule in RULES {
        for (n, &slot) in slots.iter().enumerate() {
            if out.iter().any(|o| o.1 == n) {
                continue;
            }
            if let Some(p) = wgi.iter().find(|p| !out.iter().any(|o| o.0 == p.id) && rule(p, slot)) {
                out.push((p.id, n));
            }
        }
    }
    out
}

/// A pad's presses, releases and stick moves between two polls (the
/// launcher's events for an XInput pad).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InputEvent {
    Button(Btn, bool),
    /// Stick axis (left x, left y, right x, right y; y up positive).
    Stick(usize, f32),
}

pub fn input_events(prev: &PadInputs, now: &PadInputs, out: &mut Vec<InputEvent>) {
    for b in Btn::ALL {
        let (was, is) = (prev.buttons[b as usize], now.buttons[b as usize]);
        if was != is {
            out.push(InputEvent::Button(b, is));
        }
    }
    for (a, (&was, &is)) in prev.sticks.iter().zip(&now.sticks).enumerate() {
        if was != is {
            out.push(InputEvent::Stick(a, is));
        }
    }
}

/// gilrs (Windows.Gaming.Input) and the XInput slots as one backend.
pub struct Merged {
    wgi: Option<Box<dyn Backend>>,
    reader: SlotReader,
    /// The Windows.Gaming.Input pads connected (shown or left out).
    wgi_pads: Vec<PadInfo>,
    /// The pads reported connected.
    reported: Vec<usize>,
    /// The device list as last logged ([`Merged::list`]).
    listed: String,
    buf: Vec<Note>,
    read_buf: Vec<(usize, PadInputs)>,
    /// Opens the HID device of a PlayStation pad, which Windows.Gaming.Input
    /// gives no motors ([`super::hid_rumble`]); None: no such path.
    hid_open: Option<super::hid_rumble::Opener>,
    /// The pads rumbled through their HID output report.
    hid: Vec<(usize, super::hid_rumble::HidRumble)>,
    /// The pads whose HID device did not open (asked again only after they
    /// are plugged in anew).
    hid_failed: Vec<usize>,
    hid_sent: Instant,
    /// When the device list is logged even if nothing is listed (once,
    /// after the system's first hot-plug events have come; None: done).
    list_due: Option<Instant>,
    /// The Windows.Gaming.Input pads whose "left out" line was logged
    /// (once while they stay left out).
    left_logged: Vec<usize>,
    /// The look at the system's HID game controllers ([`Census`]).
    census: Option<CensusRun>,
    #[cfg(test)]
    said: Vec<String>,
}

/// The device list is logged this long after the reader starts, whatever
/// it holds: one `pads: devices:` line in every log, "none" included.
pub const SETTLE: Duration = Duration::from_secs(2);
/// The first look at the system's HID game controllers, and the next ones.
pub const CENSUS_FIRST: Duration = Duration::from_secs(3);
pub const CENSUS_EVERY: Duration = Duration::from_secs(15);

/// The periodic look at the system's HID game controllers, on a thread of
/// its own: a PlayStation pad that is there but that Windows.Gaming.Input
/// does not list (hidden by HidHide, held by another program) is logged
/// with the reason, so a log of a pad "not seen at all" tells why.
struct CensusRun {
    run: super::hid_rumble::CensusFn,
    rx: Option<std::sync::mpsc::Receiver<super::hid_rumble::Census>>,
    next: Instant,
    every: Duration,
    /// The pads found unlisted by the census before (an opened pad is
    /// logged when two censuses in a row find it unlisted).
    before: Vec<(u16, u16)>,
    /// The pads logged (once per pad and reason).
    logged: Vec<(u16, u16, bool)>,
    hider_logged: bool,
}

/// The HID game controllers of a census that neither Windows.Gaming.Input
/// nor an XInput slot lists, by vendor and product id: of `n` such devices
/// with `k` listed, the `n - k` that did not open (else the last) are.
/// Xbox-class HID devices (045E, Steam's 28DE) are left aside: Windows
/// gives them other ids on their HID side than in XInput.
pub fn unlisted<'a>(census: &'a [super::hid_rumble::HidPad], listed: &[(u16, u16)]) -> Vec<&'a super::hid_rumble::HidPad> {
    let mut out = Vec::new();
    let mut seen: Vec<(u16, u16)> = Vec::new();
    for c in census {
        let ids = (c.vid, c.pid);
        if seen.contains(&ids) || matches!(c.vid, 0x045E | 0x28DE) {
            continue;
        }
        seen.push(ids);
        let mut group: Vec<_> = census.iter().filter(|e| (e.vid, e.pid) == ids).collect();
        group.sort_by_key(|e| e.open_error.is_none());
        let k = listed.iter().filter(|l| **l == ids).count();
        out.extend(group.into_iter().take(census.iter().filter(|e| (e.vid, e.pid) == ids).count().saturating_sub(k)));
    }
    out
}

/// The log's reason for an unlisted HID game controller.
pub fn unlisted_reason(c: &super::hid_rumble::HidPad) -> String {
    let bus = if c.bluetooth { "Bluetooth" } else { "USB" };
    match c.open_error {
        Some(e) => format!(
            "Windows lists it as a HID game controller ({bus}), but it does not open for this game (Windows error {e}), so Windows.Gaming.Input does not list it: a program hides it from games, such as HidHide (installed with DS4Windows), or holds it for itself; see \"PlayStation pads on Windows\" in the controller guide"
        ),
        None => format!("it is a HID game controller ({bus}) that opens, but Windows.Gaming.Input does not list it"),
    }
}

impl Merged {
    pub fn new(wgi: Option<Box<dyn Backend>>, slots: Box<dyn Slots>) -> Merged {
        Merged {
            wgi,
            reader: SlotReader::new(slots),
            wgi_pads: Vec::new(),
            reported: Vec::new(),
            listed: String::new(),
            buf: Vec::new(),
            read_buf: Vec::new(),
            hid_open: None,
            hid: Vec::new(),
            hid_failed: Vec::new(),
            hid_sent: Instant::now(),
            list_due: Some(Instant::now() + SETTLE),
            left_logged: Vec::new(),
            census: None,
            #[cfg(test)]
            said: Vec::new(),
        }
    }

    /// Looks at the system's HID game controllers with `run`, first after
    /// `first`, then every `every` ([`CensusRun`]).
    pub fn with_census(mut self, run: Option<super::hid_rumble::CensusFn>, first: Duration, every: Duration) -> Merged {
        self.census = run.map(|run| CensusRun {
            run,
            rx: None,
            next: Instant::now() + first,
            every,
            before: Vec::new(),
            logged: Vec::new(),
            hider_logged: false,
        });
        self
    }

    fn say(&mut self, line: String) {
        log::warn!("{line}");
        #[cfg(test)]
        self.said.push(line);
    }

    /// Starts a census when one is due; takes its answer when it has come.
    fn census_step(&mut self, now: Instant) {
        let Some(c) = self.census.as_mut() else { return };
        let answer = match &c.rx {
            Some(rx) => match rx.try_recv() {
                Ok(a) => Some(a),
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => None,
            },
            None => {
                if now >= c.next {
                    let (tx, rx) = std::sync::mpsc::channel();
                    let run = c.run.clone();
                    if std::thread::Builder::new().name("pads-census".into()).spawn(move || drop(tx.send(run()))).is_ok() {
                        c.rx = Some(rx);
                    } else {
                        c.next = now + c.every;
                    }
                }
                return;
            }
        };
        c.rx = None;
        c.next = now + c.every;
        let Some(a) = answer else { return };
        let mut lines = Vec::new();
        if let Some(h) = a.hider.as_ref().filter(|_| !c.hider_logged) {
            c.hider_logged = true;
            lines.push(format!(
                "pads: HidHide is installed ({h}): the controllers on its list are hidden from every program not on its allow list, also while DS4Windows is closed"
            ));
        }
        let mut listed: Vec<(u16, u16)> = self.wgi_pads.iter().map(|p| (p.vid, p.pid)).collect();
        listed.extend(self.reader.pads().map(|s| (s.info.vid, s.info.pid)));
        let missing = unlisted(&a.pads, &listed);
        let ids: Vec<(u16, u16)> = missing.iter().map(|m| (m.vid, m.pid)).collect();
        for m in missing {
            let key = (m.vid, m.pid, m.open_error.is_some());
            // A pad that opens may only be on its way into the list: it is
            // logged when the census before missed it too.
            let sure = m.open_error.is_some() || c.before.contains(&(m.vid, m.pid));
            if sure && !c.logged.contains(&key) {
                c.logged.push(key);
                lines.push(super::host::left_out_line("HID game controller", m.vid, m.pid, &unlisted_reason(m)));
            }
        }
        // A pad listed again is logged anew if it goes missing later.
        c.logged.retain(|l| ids.contains(&(l.0, l.1)));
        c.before = ids;
        for l in lines {
            self.say(l);
        }
    }

    /// Rumbles PlayStation pads read through Windows.Gaming.Input through
    /// their HID output report (`open` finds the device).
    pub fn with_hid(mut self, open: Option<super::hid_rumble::Opener>) -> Merged {
        self.hid_open = open;
        self
    }

    /// Rumbles Windows.Gaming.Input pad `id` through its HID output report;
    /// false when it is not a PlayStation pad or its device did not open.
    fn hid_rumble(&mut self, id: usize, strong: f32, weak: f32) -> bool {
        use super::hid_rumble::{HidRumble, family};
        if let Some((_, h)) = self.hid.iter_mut().find(|e| e.0 == id) {
            h.set(strong, weak);
            return true;
        }
        let Some(pad) = self.wgi_pads.iter().find(|p| p.id == id) else { return false };
        let Some(fam) = family(pad.vid, pad.pid) else { return false };
        // Nothing is opened for a pad that is not asked to shake.
        if (strong <= 0.0 && weak <= 0.0) || self.hid_failed.contains(&id) {
            return false;
        }
        let Some(open) = self.hid_open.as_mut() else { return false };
        let Some(n) = same_model_index(&self.wgi_pads, id) else { return false };
        let (name, vid, pid) = (pad.name.clone(), pad.vid, pad.pid);
        match open(vid, pid, n).and_then(|s| HidRumble::new(s, fam)) {
            Some(mut h) => {
                log::warn!(
                    "pads: rumble for {name:?} ({vid:04x}:{pid:04x}) goes through its HID output report ({}, {} bytes): Windows.Gaming.Input has no motors for it",
                    if h.bluetooth() { "Bluetooth" } else { "USB" },
                    h.len()
                );
                h.set(strong, weak);
                self.hid.push((id, h));
                true
            }
            None => {
                log::warn!("pads: no rumble for {name:?} ({vid:04x}:{pid:04x}): its HID device did not open or reports an output report of an unknown size");
                self.hid_failed.push(id);
                false
            }
        }
    }

    /// A pad that is gone: its HID writer is closed (the motors stopped).
    fn hid_forget(&mut self, id: usize) {
        self.hid.retain(|e| e.0 != id);
        self.hid_failed.retain(|e| *e != id);
    }

    fn same(&self) -> Vec<(usize, usize)> {
        let others: Vec<_> = self.wgi_pads.iter().map(|p| OtherPad::new(p.id, p.vid, p.pid, p.uuid)).collect();
        self.reader.same_pads(&others)
    }

    /// Every device the two list and which are left out as a copy of
    /// which (the log's line, also in the support file).
    fn list(&self) -> String {
        let same = self.same();
        let mut out: Vec<String> = Vec::new();
        for s in self.reader.pads() {
            out.push(format!("{} {:04x}:{:04x}", s.info.path, s.info.vid, s.info.pid));
        }
        for p in &self.wgi_pads {
            let class = if p.uuid == [0; 16] { "Gamepad" } else { "other class" };
            let copy = same.iter().find(|s| s.0 == p.id).map_or(String::new(), |s| {
                format!(", left out: the same controller as XInput slot {}", s.1 - ID_BASE)
            });
            out.push(format!("{} {:?} {:04x}:{:04x} ({class}{copy})", p.path, p.name, p.vid, p.pid));
        }
        if out.is_empty() { "none".into() } else { out.join("; ") }
    }

    fn visible(&self) -> Vec<PadInfo> {
        let hidden: Vec<usize> = self.same().into_iter().map(|s| s.0).collect();
        let mut v: Vec<PadInfo> = self.reader.pads().map(|s| s.info.clone()).collect();
        v.extend(self.wgi_pads.iter().filter(|p| !hidden.contains(&p.id)).cloned());
        v
    }
}

impl Backend for Merged {
    fn step(&mut self, wait: Duration, notes: &mut Vec<Note>) {
        if let Some(w) = self.wgi.as_mut() {
            w.step(wait, &mut self.buf);
        } else {
            std::thread::sleep(wait);
        }
        let mut changed = !self.buf.is_empty();
        for n in std::mem::take(&mut self.buf) {
            match n {
                Note::Connected(p) => {
                    self.wgi_pads.retain(|e| e.id != p.id);
                    self.wgi_pads.push(p);
                }
                Note::Disconnected(id) => {
                    self.wgi_pads.retain(|e| e.id != id);
                    self.hid_forget(id);
                }
            }
        }
        if self.hid_sent.elapsed() >= super::hid_rumble::KEEPALIVE {
            self.hid_sent = Instant::now();
            for (_, h) in self.hid.iter_mut().filter(|e| e.1.running()) {
                h.resend();
            }
        }
        let t = Instant::now();
        changed |= !self.reader.poll(t).is_empty();
        // The list is logged on every change, and once the first hot-plug
        // events have come if nothing was logged by then ("none" included).
        let due = self.list_due.is_some_and(|d| t >= d);
        if changed || due {
            let list = self.list();
            if due || list != self.listed {
                self.say(format!("pads: devices: {list}"));
                self.listed = list;
                self.list_due = None;
            }
        }
        let same = self.same();
        for &(id, slot) in &same {
            if !self.left_logged.contains(&id)
                && let Some(p) = self.wgi_pads.iter().find(|p| p.id == id)
            {
                let s = self.reader.pads().find(|s| s.info.id == slot).map_or((0, 0), |s| (s.info.vid, s.info.pid));
                let why = format!("the same controller as XInput slot {} ({:04x}:{:04x}), read there", slot - ID_BASE, s.0, s.1);
                let line = super::host::left_out_line(&p.name, p.vid, p.pid, &why);
                self.left_logged.push(id);
                self.say(line);
            }
        }
        self.left_logged.retain(|id| same.iter().any(|s| s.0 == *id));
        self.census_step(t);
        let now = self.visible();
        for id in self.reported.clone() {
            if !now.iter().any(|p| p.id == id) {
                // A pad that stops being reported (unplugged, or left out
                // as the copy of an XInput slot) is no longer asked for
                // rumble: its motors must not keep the last value.
                if let Some(w) = self.wgi.as_mut() {
                    w.rumble(id, 0.0, 0.0);
                }
                self.hid_forget(id);
                notes.push(Note::Disconnected(id));
                self.reported.retain(|e| *e != id);
            }
        }
        for p in now {
            if !self.reported.contains(&p.id) {
                self.reported.push(p.id);
                notes.push(Note::Connected(p));
            }
        }
    }

    fn read(&mut self, out: &mut Vec<(usize, PadInputs)>) {
        if let Some(w) = self.wgi.as_mut() {
            self.read_buf.clear();
            w.read(&mut self.read_buf);
            out.extend(self.read_buf.iter().filter(|(id, _)| self.reported.contains(id)).copied());
        }
        for s in self.reader.pads() {
            out.push((s.info.id, s.inputs));
        }
    }

    fn rumble(&mut self, id: usize, strong: f32, weak: f32) {
        if !self.reader.rumble(id, strong, weak)
            && !self.hid_rumble(id, strong, weak)
            && let Some(w) = self.wgi.as_mut()
        {
            w.rumble(id, strong, weak);
        }
    }
}

/// XInput's DLL (xinput1_4, else xinput9_1_0), loaded at run time.
#[cfg(windows)]
pub mod dll {
    use super::*;
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::Win32::UI::Input::XboxController::{XINPUT_CAPABILITIES, XINPUT_STATE, XINPUT_VIBRATION};
    use windows::core::{PCSTR, w};

    /// XINPUT_CAPABILITIES_EX (xinput1_4's, as SDL declares it).
    #[repr(C)]
    #[derive(Default)]
    struct CapsEx {
        caps: XINPUT_CAPABILITIES,
        vendor: u16,
        product: u16,
        version: u16,
        unknown1: u16,
        unknown2: u32,
    }

    type GetState = unsafe extern "system" fn(u32, *mut XINPUT_STATE) -> u32;
    type SetState = unsafe extern "system" fn(u32, *mut XINPUT_VIBRATION) -> u32;
    type GetCapsEx = unsafe extern "system" fn(u32, u32, u32, *mut CapsEx) -> u32;

    pub struct Dll {
        get_state: GetState,
        set_state: Option<SetState>,
        caps_ex: Option<GetCapsEx>,
    }

    impl Dll {
        pub fn load() -> Option<Dll> {
            // SAFETY: plain Win32 loader calls; the procedures' signatures
            // are XInput's (xinput.h; ordinal 108 as SDL calls it).
            unsafe {
                let lib: HMODULE =
                    LoadLibraryW(w!("xinput1_4.dll")).or_else(|_| LoadLibraryW(w!("xinput9_1_0.dll"))).ok()?;
                let get_state = GetProcAddress(lib, PCSTR(c"XInputGetState".as_ptr().cast()))?;
                let set_state = GetProcAddress(lib, PCSTR(c"XInputSetState".as_ptr().cast()));
                let caps_ex = GetProcAddress(lib, PCSTR(108usize as *const u8));
                Some(Dll {
                    get_state: std::mem::transmute::<unsafe extern "system" fn() -> isize, GetState>(get_state),
                    set_state: set_state
                        .map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, SetState>(f)),
                    caps_ex: caps_ex.map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, GetCapsEx>(f)),
                })
            }
        }
    }

    impl Slots for Dll {
        fn state(&mut self, slot: u8) -> Option<XPad> {
            let mut s = XINPUT_STATE::default();
            // SAFETY: XInputGetState with our out structure.
            if unsafe { (self.get_state)(u32::from(slot), &mut s) } != 0 {
                return None;
            }
            let g = s.Gamepad;
            Some(XPad {
                packet: s.dwPacketNumber,
                buttons: g.wButtons.0,
                lt: g.bLeftTrigger,
                rt: g.bRightTrigger,
                lx: g.sThumbLX,
                ly: g.sThumbLY,
                rx: g.sThumbRX,
                ry: g.sThumbRY,
            })
        }

        fn ids(&mut self, slot: u8) -> Option<(u16, u16)> {
            let f = self.caps_ex?;
            let mut c = CapsEx::default();
            // SAFETY: XInputGetCapabilitiesEx(1, slot, 0, out), as SDL calls it.
            (unsafe { f(1, u32::from(slot), 0, &mut c) } == 0 && c.vendor != 0).then_some((c.vendor, c.product))
        }

        fn rumble(&mut self, slot: u8, strong: u16, weak: u16) {
            if let Some(f) = self.set_state {
                let mut v = XINPUT_VIBRATION { wLeftMotorSpeed: strong, wRightMotorSpeed: weak };
                // SAFETY: XInputSetState with our structure.
                unsafe { f(u32::from(slot), &mut v) };
            }
        }
    }
}

/// The place of pad `id` among the connected pads of its own vendor and product id (in connection order): the
/// index of its HID device in the system's list of devices with those ids. Pads of the same model that are not
/// rumbled still hold their place, so the second of two identical pads is device 1 whichever one shakes first.
fn same_model_index(pads: &[PadInfo], id: usize) -> Option<usize> {
    let me = pads.iter().find(|p| p.id == id)?;
    Some(pads.iter().take_while(|p| p.id != id).filter(|p| (p.vid, p.pid) == (me.vid, me.pid)).count())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn info(id: usize, vid: u16, pid: u16) -> PadInfo {
        PadInfo {
            id,
            uuid: [0; 16],
            name: String::new(),
            vid,
            pid,
            standard: true,
            ff: FfKey::None,
            legacy_uuid: None,
            path: String::new(),
            mapping: String::new(),
        }
    }

    #[test]
    fn the_hid_device_is_the_pads_place_among_pads_of_its_model() {
        // Two identical PlayStation pads and a pad of another model between them.
        let pads = [info(5, 0x054c, 0x0ce6), info(6, 0x045e, 0x0b12), info(9, 0x054c, 0x0ce6)];
        assert_eq!(same_model_index(&pads, 5), Some(0));
        assert_eq!(same_model_index(&pads, 9), Some(1), "the second pad is device 1 even when it shakes first");
        assert_eq!(same_model_index(&pads, 6), Some(0));
        assert_eq!(same_model_index(&pads, 77), None);
    }

    /// Fake slots: what each slot holds, and the rumble asked.
    #[derive(Default)]
    struct Fake {
        pads: Arc<Mutex<[Option<(XPad, Option<(u16, u16)>)>; 4]>>,
        asked: Arc<Mutex<Vec<u8>>>,
        rumble: Arc<Mutex<Vec<(u8, u16, u16)>>>,
    }

    impl Slots for Fake {
        fn state(&mut self, slot: u8) -> Option<XPad> {
            self.asked.lock().unwrap().push(slot);
            self.pads.lock().unwrap()[usize::from(slot)].map(|p| p.0)
        }
        fn ids(&mut self, slot: u8) -> Option<(u16, u16)> {
            self.pads.lock().unwrap()[usize::from(slot)].and_then(|p| p.1)
        }
        fn rumble(&mut self, slot: u8, strong: u16, weak: u16) {
            self.rumble.lock().unwrap().push((slot, strong, weak));
        }
    }

    /// A fake Windows.Gaming.Input: its pads (silent) and inputs.
    struct Wgi {
        pads: Arc<Mutex<Vec<PadInfo>>>,
        shown: Vec<usize>,
    }

    impl Backend for Wgi {
        fn step(&mut self, _: Duration, notes: &mut Vec<Note>) {
            let pads = self.pads.lock().unwrap().clone();
            for id in self.shown.clone() {
                if !pads.iter().any(|p| p.id == id) {
                    notes.push(Note::Disconnected(id));
                    self.shown.retain(|e| *e != id);
                }
            }
            for p in pads {
                if !self.shown.contains(&p.id) {
                    self.shown.push(p.id);
                    notes.push(Note::Connected(p));
                }
            }
        }
        fn read(&mut self, out: &mut Vec<(usize, PadInputs)>) {
            out.extend(self.shown.iter().map(|&id| (id, PadInputs::default())));
        }
    }

    fn wgi_pad(id: usize, vid: u16, pid: u16) -> PadInfo {
        PadInfo {
            id,
            uuid: [0; 16],
            legacy_uuid: None,
            name: format!("WGI {id}"),
            vid,
            pid,
            standard: true,
            ff: FfKey::VidPid(vid, pid),
            path: "Windows.Gaming.Input".into(),
            mapping: String::new(),
        }
    }

    /// A fake Windows.Gaming.Input that also records the rumble it is asked.
    struct RecWgi {
        inner: Wgi,
        rumble: Arc<Mutex<Vec<(usize, f32, f32)>>>,
    }

    impl Backend for RecWgi {
        fn step(&mut self, w: Duration, notes: &mut Vec<Note>) {
            self.inner.step(w, notes);
        }
        fn read(&mut self, out: &mut Vec<(usize, PadInputs)>) {
            self.inner.read(out);
        }
        fn rumble(&mut self, id: usize, strong: f32, weak: f32) {
            self.rumble.lock().unwrap().push((id, strong, weak));
        }
    }

    /// Rumble through the whole host on Windows' two backends: a controller
    /// both list is rumbled through its XInput slot only (never the hidden
    /// Windows.Gaming.Input copy), a Windows.Gaming.Input pad of its own
    /// (a PlayStation pad) through that, and a copy that gets hidden after
    /// it was rumbled is stopped.
    #[test]
    fn rumble_reaches_the_shown_pad_not_the_hidden_copy() {
        use crate::pad::host::Host;
        let slots = Fake::default();
        let (pads, xrumble) = (slots.pads.clone(), slots.rumble.clone());
        let wrumble = Arc::new(Mutex::new(Vec::new()));
        let list = Arc::new(Mutex::new(vec![wgi_pad(0, 0x045E, 0x02FF), wgi_pad(1, 0x054C, 0x09CC)]));
        let (l2, w2) = (list.clone(), wrumble.clone());
        let make: crate::pad::worker::Make = Box::new(move || {
            Some(Box::new(Merged::new(
                Some(Box::new(RecWgi { inner: Wgi { pads: l2, shown: Vec::new() }, rumble: w2 })),
                Box::new(slots),
            )) as Box<dyn Backend>)
        });
        let mut h = Host::with_backend(make, Arc::new(|_| None), Duration::from_secs(3));
        h.set_options(ob_settings::pad::extras::PadOptions { rumble: 100, ..Default::default() });
        let wait = |h: &mut Host, n: usize| {
            let t = Instant::now();
            while h.devices.len() != n && t.elapsed() < Duration::from_secs(5) {
                h.poll(0.0);
                std::thread::sleep(Duration::from_millis(2));
            }
            assert_eq!(h.devices.len(), n);
        };
        // The Xbox pad is only in Windows.Gaming.Input so far: it is shown
        // and rumbled there.
        wait(&mut h, 2);
        h.set_rumble(1.0, 0.5);
        let t = Instant::now();
        while wrumble.lock().unwrap().len() < 2 && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(2));
        }
        let mut got = wrumble.lock().unwrap().clone();
        got.sort_by_key(|g| g.0);
        assert_eq!(got, [(0, 1.0, 0.5), (1, 1.0, 0.5)]);
        // Its XInput slot appears: the copy is left out, and stopped.
        wrumble.lock().unwrap().clear();
        pads.lock().unwrap()[0] = Some((XPad::default(), Some((0x045E, 0x02FF))));
        let t = Instant::now();
        while !wrumble.lock().unwrap().contains(&(0, 0.0, 0.0)) && t.elapsed() < Duration::from_secs(5) {
            h.poll(0.0);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(wrumble.lock().unwrap().contains(&(0, 0.0, 0.0)), "the left-out copy is stopped");
        // From now on the slot gets the motors and the copy nothing.
        let t = Instant::now();
        while !h.devices.iter().any(|d| matches!(d.source, crate::pad::host::Source::Gilrs(id) if id == ID_BASE))
            && t.elapsed() < Duration::from_secs(5)
        {
            h.poll(0.0);
            std::thread::sleep(Duration::from_millis(2));
        }
        wrumble.lock().unwrap().clear();
        h.set_rumble(0.25, 1.0);
        let t = Instant::now();
        while xrumble.lock().unwrap().is_empty() && t.elapsed() < Duration::from_secs(5) {
            h.poll(0.0);
            std::thread::sleep(Duration::from_millis(2));
        }
        std::thread::sleep(Duration::from_millis(50));
        assert!(xrumble.lock().unwrap().contains(&(0, 16384, 65535)), "{:?}", xrumble.lock().unwrap());
        let w = wrumble.lock().unwrap().clone();
        assert!(w.iter().all(|g| g.0 == 1), "only the PlayStation pad besides the slot: {w:?}");
        assert!(w.contains(&(1, 0.25, 1.0)));
    }

    struct HidRec(usize, Arc<Mutex<Vec<Vec<u8>>>>);

    impl super::super::hid_rumble::Sink for HidRec {
        fn output_len(&self) -> usize {
            self.0
        }
        fn write(&mut self, r: &[u8]) -> bool {
            self.1.lock().unwrap().push(r.to_vec());
            true
        }
    }

    /// A PlayStation pad read through Windows.Gaming.Input is rumbled
    /// through its HID output report (the motors only, the lightbar
    /// untouched), an Xbox-class one is not, nothing is written before a
    /// motor is asked for, and the motors are stopped when the pad goes.
    #[test]
    fn playstation_pads_rumble_through_their_output_report() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let list = Arc::new(Mutex::new(vec![wgi_pad(1, 0x054C, 0x09CC), wgi_pad(2, 0x20D6, 0x2035)]));
        let wrumble = Arc::new(Mutex::new(Vec::new()));
        let opened = Arc::new(Mutex::new(Vec::new()));
        let (l2, o2, w2) = (log.clone(), opened.clone(), wrumble.clone());
        let wgi = RecWgi { inner: Wgi { pads: list.clone(), shown: Vec::new() }, rumble: w2 };
        let open: super::super::hid_rumble::Opener = Box::new(move |v, p, n| {
            o2.lock().unwrap().push((v, p, n));
            Some(Box::new(HidRec(32, l2.clone())))
        });
        let mut m = Merged::new(Some(Box::new(wgi)), Box::new(Fake::default())).with_hid(Some(open));
        let mut notes = Vec::new();
        m.step(Duration::ZERO, &mut notes);
        assert_eq!(connected(&notes), [1, 2]);
        // Zero motors: nothing opened, nothing written.
        m.rumble(1, 0.0, 0.0);
        assert!(opened.lock().unwrap().is_empty() && log.lock().unwrap().is_empty());
        wrumble.lock().unwrap().clear();
        m.rumble(2, 1.0, 1.0);
        assert!(opened.lock().unwrap().is_empty(), "an Xbox-class pad has no HID path");
        assert_eq!(*wrumble.lock().unwrap(), [(2, 1.0, 1.0)]);
        m.rumble(1, 1.0, 0.5);
        assert_eq!(*opened.lock().unwrap(), [(0x054C, 0x09CC, 0)]);
        assert_eq!(wrumble.lock().unwrap().len(), 1, "the PlayStation pad is not also asked through Windows.Gaming.Input");
        {
            let l = log.lock().unwrap();
            assert_eq!(l.len(), 1);
            assert_eq!(&l[0][..6], &[0x05, 0x01, 0, 0, 128, 255]);
        }
        m.rumble(1, 0.0, 0.0);
        assert_eq!(&log.lock().unwrap()[1][4..6], &[0, 0]);
        // Unplugged while shaking: the motors are stopped.
        m.rumble(1, 1.0, 1.0);
        list.lock().unwrap().retain(|p| p.id != 1);
        m.step(Duration::ZERO, &mut notes);
        let l = log.lock().unwrap();
        assert_eq!(l.last().unwrap()[4..6], [0, 0]);
    }

    /// A device that does not open is not asked again for every frame.
    #[test]
    fn a_hid_device_that_does_not_open_is_asked_once() {
        let list = Arc::new(Mutex::new(vec![wgi_pad(1, 0x054C, 0x0CE6)]));
        let wrumble = Arc::new(Mutex::new(Vec::new()));
        let asked = Arc::new(Mutex::new(0));
        let a2 = asked.clone();
        let open: super::super::hid_rumble::Opener = Box::new(move |_, _, _| {
            *a2.lock().unwrap() += 1;
            None
        });
        let wgi = RecWgi { inner: Wgi { pads: list, shown: Vec::new() }, rumble: wrumble.clone() };
        let mut m = Merged::new(Some(Box::new(wgi)), Box::new(Fake::default())).with_hid(Some(open));
        m.step(Duration::ZERO, &mut Vec::new());
        for _ in 0..3 {
            m.rumble(1, 1.0, 1.0);
        }
        assert_eq!(*asked.lock().unwrap(), 1);
        assert_eq!(wrumble.lock().unwrap().len(), 3, "it falls back to Windows.Gaming.Input");
    }

    fn connected(notes: &[Note]) -> Vec<usize> {
        notes.iter().filter_map(|n| if let Note::Connected(p) = n { Some(p.id) } else { None }).collect()
    }

    #[test]
    fn xinput_state_as_pad_inputs() {
        let i = inputs(&XPad {
            buttons: 0x1000 | 0x0001 | 0x0100,
            lt: 255,
            rt: 100,
            lx: -32768,
            ly: 32767,
            ..Default::default()
        });
        assert!(i.buttons[Btn::South as usize] && i.buttons[Btn::Up as usize] && i.buttons[Btn::L1 as usize]);
        assert!(!i.buttons[Btn::East as usize] && i.buttons[Btn::L2 as usize] && !i.buttons[Btn::R2 as usize]);
        assert_eq!(i.sticks[0], -1.0);
        assert_eq!(i.sticks[1], 1.0, "y up positive, as gilrs");
        assert_eq!(i.triggers[0], 1.0);
        assert_ne!(uuid(0x28DE, 0x11FF, 0), [0; 16]);
        assert_ne!(uuid(0x28DE, 0x11FF, 0), uuid(0x28DE, 0x11FF, 1));
    }

    /// The slot reader reports a pad's arrival and departure once, and the
    /// presses, releases and stick moves between two polls.
    #[test]
    fn slot_reader_changes_and_events() {
        let slots = Fake::default();
        let pads = slots.pads.clone();
        let mut r = SlotReader::new(Box::new(slots));
        let t = Instant::now();
        assert!(r.poll(t).is_empty());
        pads.lock().unwrap()[3] = Some((XPad { buttons: 0x1000, ..Default::default() }, Some(STEAM_VIRTUAL)));
        assert!(r.poll(t).is_empty(), "an empty slot waits for its recheck");
        let c = r.poll(t + RECHECK);
        assert!(matches!(&c[..], [SlotChange::Connected(p)] if p.id == ID_BASE + 3));
        pads.lock().unwrap()[3] =
            Some((XPad { buttons: 0x0001, ly: -32767, ..Default::default() }, Some(STEAM_VIRTUAL)));
        assert!(r.poll(t + RECHECK).is_empty());
        let s = r.pads().next().unwrap();
        let mut e = Vec::new();
        input_events(&s.prev, &s.inputs, &mut e);
        assert_eq!(
            e,
            [InputEvent::Button(Btn::South, false), InputEvent::Button(Btn::Up, true), InputEvent::Stick(1, -1.0)]
        );
        pads.lock().unwrap()[3] = None;
        assert_eq!(r.poll(t + RECHECK), [SlotChange::Disconnected(ID_BASE + 3)]);
        assert_eq!(r.pads().count(), 0);
    }

    /// Steam's virtual pad is listed by Windows.Gaming.Input and by XInput:
    /// it is attached once, through XInput, with XInput's input; a wheel
    /// and a PlayStation pad stay on Windows.Gaming.Input; rumble reaches
    /// the slot; an unplug and an empty slot's recheck behave.
    #[test]
    fn steam_pad_through_xinput_others_through_wgi() {
        let slots = Fake::default();
        let (pads, asked, rumble) = (slots.pads.clone(), slots.asked.clone(), slots.rumble.clone());
        let steam = XPad { packet: 1, buttons: 0x1000, lx: 16384, ..Default::default() };
        pads.lock().unwrap()[1] = Some((steam, Some(STEAM_VIRTUAL)));
        let wgi_list = Arc::new(Mutex::new(vec![
            wgi_pad(0, 0x28DE, 0x11FF),
            wgi_pad(1, 0x046D, 0xC24F),
            wgi_pad(2, 0x054C, 0x09CC),
        ]));
        let mut m = Merged::new(Some(Box::new(Wgi { pads: wgi_list.clone(), shown: Vec::new() })), Box::new(slots));
        let mut notes = Vec::new();
        m.step(Duration::ZERO, &mut notes);
        let mut ids = connected(&notes);
        ids.sort();
        assert_eq!(ids, [1, 2, ID_BASE + 1], "the wheel, the PlayStation pad and the Steam pad once");
        let Some(Note::Connected(p)) = notes.iter().find(|n| matches!(n, Note::Connected(p) if p.id == ID_BASE + 1))
        else {
            panic!()
        };
        assert_eq!((p.vid, p.pid, p.ff.clone(), p.legacy_uuid), (0x28DE, 0x11FF, FfKey::None, Some([0; 16])));
        assert!(p.path.contains("XInput slot 1") && p.path.contains("Steam virtual pad"), "{}", p.path);
        let mut out = Vec::new();
        m.read(&mut out);
        let (_, i) = out.iter().find(|(id, _)| *id == ID_BASE + 1).expect("the Steam pad's input");
        assert!(i.buttons[Btn::South as usize] && (i.sticks[0] - 0.5).abs() < 1e-3);
        assert!(!out.iter().any(|(id, _)| *id == 0), "the silent Windows.Gaming.Input copy is not read");
        m.rumble(ID_BASE + 1, 1.0, 0.5);
        assert_eq!(*rumble.lock().unwrap(), [(1, 65535, 32768)]);
        // Empty slots are asked again only after RECHECK.
        asked.lock().unwrap().clear();
        notes.clear();
        m.step(Duration::ZERO, &mut notes);
        assert!(notes.is_empty());
        assert_eq!(*asked.lock().unwrap(), [1], "only the connected slot");
        // The Steam pad goes: its XInput pad is gone and the WGI copy
        // stays out once it goes too.
        pads.lock().unwrap()[1] = None;
        wgi_list.lock().unwrap().retain(|p| p.id != 0);
        m.step(Duration::ZERO, &mut notes);
        assert_eq!(notes, [Note::Disconnected(ID_BASE + 1)]);
    }

    /// A slot whose ids XInput does not tell takes an Xbox-class
    /// Windows.Gaming.Input pad's place; a WGI pad of another make stays.
    #[test]
    fn assumed_ids_take_an_xbox_class_pad() {
        let slots = Fake::default();
        slots.pads.lock().unwrap()[0] = Some((XPad::default(), None));
        let wgi_list = Arc::new(Mutex::new(vec![wgi_pad(0, 0x28DE, 0x11FF), wgi_pad(1, 0x054C, 0x09CC)]));
        let mut m = Merged::new(Some(Box::new(Wgi { pads: wgi_list, shown: Vec::new() })), Box::new(slots));
        let mut notes = Vec::new();
        m.step(Duration::ZERO, &mut notes);
        let mut ids = connected(&notes);
        ids.sort();
        assert_eq!(ids, [1, ID_BASE]);
        let Some(Note::Connected(p)) = notes.iter().find(|n| matches!(n, Note::Connected(p) if p.id == ID_BASE)) else {
            panic!()
        };
        assert_eq!((p.vid, p.pid), FALLBACK_IDS);
    }

    /// A pad whose ids differ between XInput and Windows.Gaming.Input (an
    /// Xbox One / Series pad under the driver's 045E:02FF, a pad of another
    /// maker) is attached once; the log's list names the copy.
    #[test]
    fn a_pad_with_two_ids_is_attached_once() {
        for (slot, wgi) in [
            ((0x045E, 0x02FF), (0x045E, 0x0B12)),
            ((0x045E, 0x0B12), (0x045E, 0x02FF)),
            ((0x045E, 0x0000), (0x045E, 0x02A1)),
            // The pad of #536, as its log names it.
            ((0x045E, 0x02FF), (0x20D6, 0x2035)),
            ((0x2DC8, 0x310B), (0x045E, 0x028E)),
        ] {
            let slots = Fake::default();
            slots.pads.lock().unwrap()[0] = Some((XPad::default(), Some(slot)));
            let list = Arc::new(Mutex::new(vec![wgi_pad(0, wgi.0, wgi.1)]));
            let mut m = Merged::new(Some(Box::new(Wgi { pads: list, shown: Vec::new() })), Box::new(slots));
            let mut notes = Vec::new();
            m.step(Duration::ZERO, &mut notes);
            assert_eq!(connected(&notes), [ID_BASE], "slot {slot:04x?}, WGI {wgi:04x?}");
            assert!(m.listed.contains("XInput slot 0 (Xbox-class pad)"), "{}", m.listed);
            assert!(m.listed.contains("(Gamepad, left out: the same controller as XInput slot 0)"), "{}", m.listed);
        }
    }

    /// One pad is left out per slot, the surest matches first; another
    /// player's pads stay.
    #[test]
    fn other_players_pads_stay() {
        let pad = |id, vid, pid| OtherPad::new(id, vid, pid, [0; 16]);
        let other = |id, vid, pid| OtherPad::new(id, vid, pid, [1; 16]);
        // Two Xbox pads are two slots and two copies, whatever their ids
        // and order: the first slot's loose match leaves the second its own.
        let wgi = [pad(0, 0x045E, 0x0B12), pad(1, 0x045E, 0x028E)];
        assert_eq!(same_pads(&wgi, &[(0x045E, 0x02FF, true), (0x045E, 0x0B12, true)]), [(0, 1), (1, 0)]);
        assert_eq!(same_pads(&wgi, &[(0x045E, 0x028E, false), (0x045E, 0x0B12, true)]), [(1, 0), (0, 1)]);
        // One slot hides one pad only.
        assert_eq!(same_pads(&wgi, &[(0x045E, 0x02FF, true)]).len(), 1);
        // Pads that are no XInput devices: Sony's and Nintendo's, even as a
        // Gamepad, and whatever is not one (a wheel, a generic pad).
        let wgi = [
            pad(0, 0x054C, 0x0CE6),
            pad(1, 0x057E, 0x2009),
            other(2, 0x046D, 0xC24F),
            other(3, 0x0079, 0x0006),
            other(4, 0x2DC8, 0x3106),
        ];
        assert!(same_pads(&wgi, &[(0x28DE, 0x11FF, true), (0x045E, 0x02FF, true), (0x2DC8, 0x310B, true)]).is_empty());
        // No slot: nothing is left out.
        assert!(same_pads(&[pad(0, 0x045E, 0x0B12)], &[]).is_empty());
    }

    /// A WGI pad first, its XInput slot a step later: the WGI copy is
    /// taken back and the XInput pad attached (start-up order).
    #[test]
    fn a_late_slot_replaces_its_wgi_copy() {
        let slots = Fake::default();
        let pads = slots.pads.clone();
        let wgi_list = Arc::new(Mutex::new(vec![wgi_pad(0, 0x045E, 0x028E)]));
        let mut m = Merged::new(Some(Box::new(Wgi { pads: wgi_list, shown: Vec::new() })), Box::new(slots));
        let mut notes = Vec::new();
        m.step(Duration::ZERO, &mut notes);
        assert_eq!(connected(&notes), [0]);
        pads.lock().unwrap()[2] = Some((XPad::default(), Some((0x045E, 0x028E))));
        // The empty slot is asked again after RECHECK.
        m.reader.next_check = [None; 4];
        notes.clear();
        m.step(Duration::ZERO, &mut notes);
        assert_eq!(notes.first(), Some(&Note::Disconnected(0)));
        assert_eq!(connected(&notes), [ID_BASE + 2]);
    }

    /// No Windows.Gaming.Input at all (Windows Server): an XInput pad is
    /// attached and drives, with a silent first pad out of the way.
    #[test]
    fn an_xinput_only_pad_drives() {
        use crate::pad::host::Host;
        use ob_sim::pad::driving;
        let slots = Fake::default();
        let pads = slots.pads.clone();
        pads.lock().unwrap()[0] = Some((XPad { lx: 20000, ..Default::default() }, None));
        let make: crate::pad::worker::Make = Box::new(move || Some(Box::new(Merged::new(None, Box::new(slots))) as Box<dyn Backend>));
        let lookup: crate::pad::host::Lookup = Arc::new(|_| None);
        let mut h = Host::with_backend(make, lookup, Duration::from_millis(10));
        let t0 = Instant::now();
        let mut steer = 0.0;
        while t0.elapsed() < Duration::from_secs(5) {
            h.poll(t0.elapsed().as_secs_f32());
            steer = driving(h.held(), h.analog(), false).steer;
            if steer != 0.0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(h.devices.len(), 1);
        assert!(steer != 0.0, "the XInput pad's stick reaches the driving");
    }

    /// A DualSense as gilrs's Windows.Gaming.Input backend gives it: a
    /// RawGameController (no Gamepad class), so its GUID is made of its ids
    /// (bus 03, vendor, product), never the nil GUID of the Xbox class.
    fn dualsense_info(id: usize) -> PadInfo {
        let mut uuid = [0u8; 16];
        uuid[0] = 0x03;
        uuid[4..6].copy_from_slice(&0x054Cu16.to_le_bytes());
        uuid[8..10].copy_from_slice(&0x0CE6u16.to_le_bytes());
        PadInfo {
            id,
            uuid,
            legacy_uuid: None,
            name: "DualSense Wireless Controller".into(),
            vid: 0x054C,
            pid: 0x0CE6,
            standard: true,
            ff: FfKey::VidPid(0x054C, 0x0CE6),
            path: "Windows.Gaming.Input".into(),
            mapping: "SDL mapping \"PS5 Controller\"".into(),
        }
    }

    /// A DualSense read through Windows.Gaming.Input (DS4Windows closed,
    /// nothing in the XInput slots) attaches with the PlayStation layout and
    /// button names, taken from its ids; on Bluetooth its rumble finds its
    /// HID device by the same ids and writes the Bluetooth report.
    #[test]
    fn a_dualsense_through_wgi_attaches_with_the_playstation_layout() {
        use crate::pad::host::{Host, Layout};
        use ob_settings::pad::extras::Family;
        let list = Arc::new(Mutex::new(vec![dualsense_info(0)]));
        let opened = Arc::new(Mutex::new(Vec::new()));
        let written = Arc::new(Mutex::new(Vec::new()));
        let (o2, w2) = (opened.clone(), written.clone());
        let make: crate::pad::worker::Make = Box::new(move || {
            let open: super::super::hid_rumble::Opener = Box::new(move |v, p, n| {
                o2.lock().unwrap().push((v, p, n));
                Some(Box::new(HidRec(78, w2.clone())))
            });
            let m = Merged::new(Some(Box::new(Wgi { pads: list, shown: Vec::new() })), Box::new(Fake::default())).with_hid(Some(open));
            Some(Box::new(m) as Box<dyn Backend>)
        });
        let lookup: crate::pad::host::Lookup = Arc::new(|_| None);
        let mut h = Host::with_backend(make, lookup, Duration::from_millis(10));
        let t0 = Instant::now();
        while h.devices.is_empty() && t0.elapsed() < Duration::from_secs(5) {
            h.poll(t0.elapsed().as_secs_f32());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(h.devices.len(), 1, "the DualSense is attached");
        let d = &h.devices[0];
        assert_eq!((d.caps.vid, d.caps.pid, d.family, d.standard), (0x054C, 0x0CE6, Family::PlayStation, true));
        assert_eq!(d.layout, Layout::Modern, "Controller Layout Auto: a standard pad gets the Modern layout");
        assert_ne!(d.guid, crate::pad::host::modern_guid([0; 16]), "its profile GUID is its own, not the Xbox class's nil GUID");
        // Controller Layout Original: DirectInput's Sony layout, by vendor id.
        let mut o = h.options();
        o.layout = ob_settings::pad::extras::LAYOUT_ORIGINAL;
        h.set_options(o);
        assert_eq!(h.devices[0].layout, Layout::Sony);
        // Rumble (the Rumble extra on): its HID device (054c:0ce6, the
        // first of that model).
        let mut o = h.options();
        o.rumble = 100;
        h.set_options(o);
        h.set_rumble(1.0, 1.0);
        let t0 = Instant::now();
        while written.lock().unwrap().is_empty() && t0.elapsed() < Duration::from_secs(5) {
            h.poll(t0.elapsed().as_secs_f32());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(*opened.lock().unwrap(), [(0x054C, 0x0CE6, 0)]);
        let w = written.lock().unwrap();
        assert_eq!((w[0].len(), w[0][0]), (78, 0x31), "the DualSense's Bluetooth output report");
    }

    /// A Windows.Gaming.Input device left out (here the copy of an XInput
    /// pad) is logged with the reason once, not on every step; the device
    /// list is logged once the reader has settled, "none" included.
    #[test]
    fn a_left_out_device_is_logged_once() {
        let slots = Fake::default();
        slots.pads.lock().unwrap()[0] = Some((XPad::default(), Some((0x045E, 0x028E))));
        let mut copy = wgi_pad(4, 0x045E, 0x028E);
        copy.name = "Xbox 360 Controller for Windows".into();
        let list = Arc::new(Mutex::new(vec![copy]));
        let mut m = Merged::new(Some(Box::new(Wgi { pads: list.clone(), shown: Vec::new() })), Box::new(slots));
        let mut notes = Vec::new();
        for _ in 0..5 {
            m.step(Duration::ZERO, &mut notes);
        }
        let left: Vec<_> = m.said.iter().filter(|l| l.starts_with("pads: left out")).collect();
        assert_eq!(
            left,
            ["pads: left out \"Xbox 360 Controller for Windows\" (045e:028e): the same controller as XInput slot 0 (045e:028e), read there"]
        );
        // Unplugged and plugged in again: logged again, once.
        list.lock().unwrap().clear();
        m.step(Duration::ZERO, &mut notes);
        list.lock().unwrap().push(wgi_pad(4, 0x045E, 0x028E));
        for _ in 0..3 {
            m.step(Duration::ZERO, &mut notes);
        }
        assert_eq!(m.said.iter().filter(|l| l.starts_with("pads: left out")).count(), 2);

        // The settled list: logged once even when nothing is listed.
        assert_eq!(m.list_due, None, "a list was logged: none more is due");
        let mut empty = Merged::new(Some(Box::new(Wgi { pads: Arc::new(Mutex::new(Vec::new())), shown: Vec::new() })), Box::new(Fake::default()));
        empty.step(Duration::ZERO, &mut notes);
        assert!(empty.said.is_empty(), "nothing listed, nothing logged before the reader settles");
        empty.list_due = Some(Instant::now());
        for _ in 0..3 {
            empty.step(Duration::ZERO, &mut notes);
        }
        assert_eq!(empty.said, ["pads: devices: none"]);
    }

    /// The HID census: a DualSense that Windows lists but that does not open
    /// for the game (HidHide) is logged at once with the reason, HidHide's
    /// driver once; a pad that opens but is not listed only when two
    /// censuses in a row miss it; a listed pad never.
    #[test]
    fn a_pad_hidden_from_windows_gaming_input_is_logged_with_the_reason() {
        use super::super::hid_rumble::{Census, HidPad};
        let census = Census {
            pads: vec![
                HidPad { vid: 0x054C, pid: 0x0CE6, bluetooth: false, open_error: Some(5) },
                HidPad { vid: 0x054C, pid: 0x09CC, bluetooth: true, open_error: None },
                HidPad { vid: 0x0F0D, pid: 0x00C1, bluetooth: false, open_error: None },
                HidPad { vid: 0x045E, pid: 0x02FF, bluetooth: false, open_error: None },
            ],
            hider: Some(r"C:\Windows\System32\drivers\HidHide.sys".into()),
        };
        let run: super::super::hid_rumble::CensusFn = Arc::new(move || census.clone());
        // The Hori pad (0f0d:00c1) is listed; the DualShock 4 is not.
        let list = Arc::new(Mutex::new(vec![wgi_pad(0, 0x0F0D, 0x00C1)]));
        let mut m = Merged::new(Some(Box::new(Wgi { pads: list, shown: Vec::new() })), Box::new(Fake::default()))
            .with_census(Some(run), Duration::ZERO, Duration::ZERO);
        let mut notes = Vec::new();
        let censuses = |m: &mut Merged, n: usize| {
            for _ in 0..n {
                // Started, then answered (its own thread).
                let t0 = Instant::now();
                m.step(Duration::ZERO, &mut Vec::new());
                while m.census.as_ref().unwrap().rx.is_some() && t0.elapsed() < Duration::from_secs(5) {
                    std::thread::sleep(Duration::from_millis(2));
                    m.step(Duration::ZERO, &mut Vec::new());
                }
            }
        };
        m.step(Duration::ZERO, &mut notes);
        censuses(&mut m, 1);
        let left = |m: &Merged| m.said.iter().filter(|l| l.contains("left out")).cloned().collect::<Vec<_>>();
        assert_eq!(left(&m).len(), 1, "{:?}", m.said);
        assert!(left(&m)[0].starts_with("pads: left out \"HID game controller\" (054c:0ce6): Windows lists it as a HID game controller (USB), but it does not open for this game (Windows error 5)"));
        assert!(left(&m)[0].contains("HidHide"));
        assert_eq!(m.said.iter().filter(|l| l.starts_with("pads: HidHide is installed")).count(), 1);
        censuses(&mut m, 3);
        let l = left(&m);
        assert_eq!(l.len(), 2, "{l:?}");
        assert_eq!(l[1], "pads: left out \"HID game controller\" (054c:09cc): it is a HID game controller (Bluetooth) that opens, but Windows.Gaming.Input does not list it");
        assert_eq!(m.said.iter().filter(|l| l.starts_with("pads: HidHide is installed")).count(), 1);
    }

    #[test]
    fn unlisted_counts_identical_pads() {
        use super::super::hid_rumble::HidPad;
        let a = HidPad { vid: 0x054C, pid: 0x0CE6, bluetooth: false, open_error: None };
        let b = HidPad { open_error: Some(5), ..a.clone() };
        let both = [a.clone(), b.clone()];
        assert_eq!(unlisted(&both, &[(0x054C, 0x0CE6)]), [&b], "of two identical pads, one listed: the one that does not open is missing");
        assert!(unlisted(&both, &[(0x054C, 0x0CE6), (0x054C, 0x0CE6)]).is_empty());
        assert_eq!(unlisted(&both, &[]).len(), 2);
    }
}
