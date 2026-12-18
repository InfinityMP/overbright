//! The Browser's Mod media dialog (docs/modding/pack-sounds.md): **Add a file**, a sound, a speech line or a movie that
//! replaces one of the game's. Made the way the Engine sounds dialog is, and checked and written through the same code as
//! `media add` ([`ob_studio::media_files`]): the file is read the way the game reads it and the place is looked up in the
//! game's own files while you type, and nothing is written until Add.
//!
//! Keys and pad: Tab / ↓ and Shift+Tab / ↑ (D-pad) move between the controls; ← → (D-pad) change what the file replaces on
//! the first control; Enter / A takes the focused one (in a field: Add); Esc / B cancels.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::{Align2, Color32, CornerRadius, Rect, RichText, Stroke, StrokeKind, UiBuilder, pos2, vec2};
use ob_look::lamp::Mark;
use ob_studio::media_files as mf;

use crate::editor::theme::{self, TITLE, font, rgb, tokens};

use super::draw;
use super::words;

/// What the file replaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Sound,
    Speech,
    Movie,
}

impl Kind {
    const ALL: [Kind; 3] = [Kind::Sound, Kind::Speech, Kind::Movie];

    fn name(self) -> &'static str {
        match self {
            Kind::Sound => words::t(words::MEDIA_SOUND),
            Kind::Speech => words::t(words::MEDIA_SPEECH),
            Kind::Movie => words::t(words::MEDIA_MOVIE),
        }
    }

    fn word(self) -> &'static str {
        match self {
            Kind::Sound => "sound",
            Kind::Speech => "speech",
            Kind::Movie => "movie",
        }
    }
}

/// What the dialog asks of the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Add the file at the place.
    Add { file: PathBuf, audio: Option<PathBuf>, place: mf::Place },
    Cancel,
}

/// One text field of the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    File,
    Bank,
    Slot,
    Entry,
    Record,
    Name,
    Audio,
}

impl Field {
    fn caption(self) -> &'static str {
        match self {
            Field::File => words::t(words::MEDIA_FILE),
            Field::Bank => words::t(words::MEDIA_BANK),
            Field::Slot => words::t(words::MEDIA_SLOT),
            Field::Entry => words::t(words::MEDIA_ENTRY),
            Field::Record => words::t(words::MEDIA_RECORD),
            Field::Name => words::t(words::MEDIA_MOVIE_NAME),
            Field::Audio => words::t(words::MEDIA_SOUNDTRACK),
        }
    }
}

/// The open dialog.
#[derive(Clone, Debug)]
pub struct Dialog {
    pub kind: Kind,
    pub file: String,
    pub bank: String,
    pub slot: String,
    pub entry: String,
    pub record: String,
    pub name: String,
    pub audio: String,
    /// 0 the kind, 1… the fields, then Add and Cancel.
    pub focus: usize,
    pub tried: bool,
    /// Why the last Add did not write.
    pub failed: Option<String>,
    /// The game folder the place is looked up in (None: the place is not checked).
    game: Option<PathBuf>,
    /// The check of the typed text: read once the text has rested for a moment (a movie is decoded to be read).
    read: Option<(String, Result<(Ask, String), String>)>,
    pending: Option<(String, Instant)>,
}

/// How long the text rests before the file is read (a keystroke does not decode a movie).
const REST: Duration = Duration::from_millis(350);

impl Dialog {
    pub fn new(game: Option<PathBuf>) -> Dialog {
        Dialog {
            kind: Kind::Sound,
            file: String::new(),
            bank: String::new(),
            slot: String::new(),
            entry: String::new(),
            record: String::new(),
            name: String::new(),
            audio: String::new(),
            focus: 0,
            tried: false,
            failed: None,
            game,
            read: None,
            pending: None,
        }
    }

    fn fields(&self) -> &'static [Field] {
        match self.kind {
            Kind::Sound => &[Field::File, Field::Bank, Field::Slot],
            Kind::Speech => &[Field::File, Field::Bank, Field::Entry, Field::Record],
            Kind::Movie => &[Field::File, Field::Name, Field::Audio],
        }
    }

    fn text_mut(&mut self, f: Field) -> &mut String {
        match f {
            Field::File => &mut self.file,
            Field::Bank => &mut self.bank,
            Field::Slot => &mut self.slot,
            Field::Entry => &mut self.entry,
            Field::Record => &mut self.record,
            Field::Name => &mut self.name,
            Field::Audio => &mut self.audio,
        }
    }

    fn controls(&self) -> usize {
        1 + self.fields().len() + 2
    }

    /// The part focus is on.
    pub fn part(&self) -> Part {
        let n = self.fields().len();
        match self.focus.min(self.controls() - 1) {
            0 => Part::Kind,
            i if i <= n => Part::Field(self.fields()[i - 1]),
            i if i == n + 1 => Part::Go,
            _ => Part::Cancel,
        }
    }

    /// Tab / arrows / D-pad: the next or previous control (wraps).
    pub fn step(&mut self, d: i32) {
        self.focus = (self.focus as i32 + d).rem_euclid(self.controls() as i32) as usize;
    }

    /// ← → on the first control: what the file replaces; false elsewhere.
    pub fn pick(&mut self, d: i32) -> bool {
        if self.part() != Part::Kind {
            return false;
        }
        let at = Kind::ALL.iter().position(|k| *k == self.kind).unwrap_or(0) as i32;
        self.kind = Kind::ALL[(at + d).rem_euclid(Kind::ALL.len() as i32) as usize];
        self.read = None;
        self.pending = None;
        true
    }

    fn key(&self) -> String {
        format!("{:?}|{}|{}|{}|{}|{}|{}|{}", self.kind, self.file, self.bank, self.slot, self.entry, self.record, self.name, self.audio)
    }

    /// What would be written, or why not: the file is read now.
    pub fn check_now(&mut self) -> Result<(Ask, String), String> {
        let key = self.key();
        if let Some((k, r)) = &self.read
            && *k == key
        {
            return r.clone();
        }
        let r = self.compute();
        self.read = Some((key, r.clone()));
        r
    }

    fn compute(&self) -> Result<(Ask, String), String> {
        let file = self.file.trim();
        if file.is_empty() {
            return Err(words::t(words::MEDIA_TYPE_A_FILE).into());
        }
        let named = mf::Named {
            kind: self.kind.word(),
            bank: self.bank.trim(),
            slot: Some(self.slot.trim()).filter(|s| !s.is_empty()),
            entry: Some(self.entry.trim()).filter(|s| !s.is_empty()),
            record: Some(self.record.trim()).filter(|s| !s.is_empty()),
            name: self.name.trim(),
        };
        let place = mf::place_of(&named).map_err(|e| e.why)?;
        let audio = Some(self.audio.trim()).filter(|a| !a.is_empty() && self.kind == Kind::Movie).map(PathBuf::from);
        let short = |s: String| {
            let name = |p: &str| Path::new(p).file_name().and_then(|n| n.to_str()).unwrap_or(p).to_string();
            let s = s.replace(file, &name(file));
            match audio.as_deref().and_then(Path::to_str) {
                Some(a) => s.replace(a, &name(a)),
                None => s,
            }
        };
        let (what, checked) = mf::check_add(self.game.as_deref(), Path::new(file), audio.as_deref(), &place).map_err(|e| short(e.why))?;
        let note = if checked { "" } else { " (no game folder: the place was not looked up)" };
        let line = format!("{} ← {what}{note}", place.describe());
        Ok((Ask::Add { file: PathBuf::from(file), audio, place }, line))
    }

    /// The check as the dialog shows it while typing: the file is read once the text has rested; until then `None`.
    fn check_resting(&mut self) -> Option<Result<(Ask, String), String>> {
        let key = self.key();
        if self.read.as_ref().is_some_and(|(k, _)| *k == key) || self.file.trim().is_empty() {
            return Some(self.check_now());
        }
        match &self.pending {
            Some((k, at)) if *k == key && at.elapsed() >= REST => {
                self.pending = None;
                Some(self.check_now())
            }
            Some((k, _)) if *k == key => None,
            _ => {
                self.pending = Some((key, Instant::now()));
                None
            }
        }
    }

    /// Enter / A: what the focused control does.
    pub fn activate(&mut self) -> Option<Ask> {
        match self.part() {
            Part::Cancel => Some(Ask::Cancel),
            Part::Kind => {
                self.pick(1);
                None
            }
            _ => self.try_go(),
        }
    }

    pub fn try_go(&mut self) -> Option<Ask> {
        self.tried = true;
        self.failed = None;
        self.check_now().ok().map(|c| c.0)
    }

    /// A `--shot` aid: the kind and its place typed (`bank,slot`, `bank,entry,record` or `name,soundtrack`).
    pub fn set_place(&mut self, kind: &str, parts: &str) {
        self.kind = match kind {
            "speech" => Kind::Speech,
            "movie" => Kind::Movie,
            _ => Kind::Sound,
        };
        let p: Vec<&str> = parts.split(',').collect();
        let get = |i: usize| p.get(i).copied().unwrap_or_default().to_string();
        match self.kind {
            Kind::Sound => (self.bank, self.slot) = (get(0), get(1)),
            Kind::Speech => (self.bank, self.entry, self.record) = (get(0), get(1), get(2)),
            Kind::Movie => (self.name, self.audio) = (get(0), get(1)),
        }
        self.read = None;
        // A picture is taken in one frame: the file is read now, not after the rest.
        let _ = self.check_now();
    }

    /// Forget what was read (the mod changed on disk).
    pub fn forget(&mut self) {
        self.read = None;
    }

    /// Draw it over `screen` (a card in the middle, the window dimmed). `focused`: a key or a pad is used, so the focused
    /// control is ringed.
    pub fn draw(&mut self, ui: &mut egui::Ui, screen: Rect, focused: bool) -> Option<Ask> {
        let t = tokens();
        let mut ask = None;
        let resting = self.check_resting();
        if resting.is_none() {
            ui.ctx().request_repaint_after(REST);
        }
        let area = egui::Area::new(egui::Id::unique("studio.media-form"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .fade_in(false)
            .interactable(true);
        area.show(ui.ctx(), |ui| {
            let p = ui.painter().clone();
            p.rect_filled(screen, 0.0, Color32::from_black_alpha(150));
            let _ = draw::named(
                ui.interact(screen, egui::Id::unique("studio.media-form.scrim"), egui::Sense::click()),
                words::t(words::MEDIA_ADD_TITLE),
            );
            let w = (screen.width() - 48.0).min(640.0);
            let field_w = w - 48.0;
            let rows = self.fields().len() as f32 - if self.kind == Kind::Speech { 1.0 } else { 0.0 };
            // Title and line, the kind row, the fields, the check, the buttons.
            let h = (60.0_f32 + 26.0 + 62.0 + rows * 62.0 + 46.0 + 56.0).min(screen.height() - 16.0);
            let card = Rect::from_center_size(screen.center(), vec2(w, h));
            let under = t.dialog;
            p.rect_filled(card, 8.0, rgb(under));
            p.rect_filled(
                Rect::from_min_size(card.min, vec2(4.0, card.height())),
                CornerRadius { nw: 8, sw: 8, ne: 0, se: 0 },
                rgb(t.lime),
            );
            p.text(card.left_top() + vec2(24.0, 32.0), Align2::LEFT_CENTER, words::t(words::MEDIA_ADD_TITLE), font(TITLE, 22.0), rgb(t.ink));
            let mut clip = p.clone();
            clip.set_clip_rect(Rect::from_min_max(card.left_top() + vec2(24.0, 48.0), pos2(card.right() - 16.0, card.top() + 76.0)));
            clip.text(card.left_top() + vec2(24.0, 62.0), Align2::LEFT_CENTER, words::t(words::MEDIA_ADD_LINE), font("body", 13.0), rgb(t.dim));
            let mut y = card.top() + 84.0;
            let mut focus = self.focus;
            // The kind: three chips; a click or ← → on the first control picks.
            p.text(pos2(card.left() + 24.0, y + 6.0), Align2::LEFT_CENTER, words::t(words::MEDIA_KIND), font("body", 13.0), rgb(t.dim));
            let mut x = card.left() + 24.0;
            let mut chosen = None;
            for k in Kind::ALL {
                let g = p.layout_no_wrap(k.name().into(), draw::label_font(14.0), rgb(t.ink));
                let c = Rect::from_min_size(pos2(x, y + 16.0), vec2(g.size().x + 28.0, 30.0));
                let on = k == self.kind;
                p.rect_filled(c, 4.0, if on { theme::over(t.pressed, under) } else { theme::over(t.field, under) });
                p.text(c.center(), Align2::CENTER_CENTER, k.name(), draw::label_font(14.0), if on { rgb(t.lime) } else { rgb(t.ink) });
                let resp = draw::named(ui.interact(c, egui::Id::unique(("studio.media-form.kind", k.word())), egui::Sense::click()), k.name());
                if resp.clicked() {
                    chosen = Some(k);
                    focus = 0;
                }
                if on && focus == 0 && focused {
                    p.rect_stroke(c.expand(2.0), 6.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Outside);
                }
                x += c.width() + 8.0;
            }
            p.text(pos2(card.right() - 24.0, y + 31.0), Align2::RIGHT_CENTER, words::t(words::MEDIA_STEP_KEYS), font("body", 12.0), rgb(t.dim));
            y += 62.0;
            // One field: its caption above, the box, the ring when it has the keys.
            let mut field = |ui: &mut egui::Ui, x: f32, w: f32, y: f32, i: usize, caption: &str, text: &mut String, hint: &str, focus: &mut usize| {
                p.text(pos2(x, y + 8.0), Align2::LEFT_CENTER, caption, font("body", 13.0), rgb(t.dim));
                let r = Rect::from_min_size(pos2(x, y + 20.0), vec2(w, 34.0));
                p.rect_filled(r, 4.0, theme::over(t.field, under));
                p.rect_stroke(r, 4.0, Stroke::new(1.0, theme::over(t.field_edge, under)), StrokeKind::Inside);
                let te = egui::TextEdit::singleline(text)
                    .frame(egui::Frame::NONE)
                    .font(font("body", 14.0))
                    .hint_text(RichText::new(hint).color(rgb(t.placeholder)));
                let resp = ui.put(r.shrink2(vec2(10.0, 6.0)), te);
                if resp.gained_focus() || resp.clicked() {
                    *focus = i;
                }
                if *focus == i && !resp.has_focus() {
                    resp.request_focus();
                }
                if *focus == i && focused {
                    p.rect_stroke(r.expand(2.0), 6.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Outside);
                }
            };
            let kind = self.kind;
            let list = self.fields();
            let mut i = 0;
            while i < list.len() {
                let f = list[i];
                let hint = match (f, kind) {
                    (Field::File, _) => words::t(words::MEDIA_FILE_HINT),
                    (Field::Bank, Kind::Sound) => words::t(words::MEDIA_BANK_SOUND_HINT),
                    (Field::Bank, _) => words::t(words::MEDIA_BANK_SPEECH_HINT),
                    (Field::Slot, _) => words::t(words::MEDIA_SLOT_HINT),
                    (Field::Entry, _) => words::t(words::MEDIA_ENTRY_HINT),
                    (Field::Record, _) => words::t(words::MEDIA_RECORD_HINT),
                    (Field::Name, _) => words::t(words::MEDIA_MOVIE_HINT),
                    (Field::Audio, _) => words::t(words::MEDIA_SOUNDTRACK_HINT),
                };
                // A speech line's entry and line share a row.
                if f == Field::Entry {
                    let half = (field_w - 12.0) / 2.0;
                    let mut a = std::mem::take(self.text_mut(Field::Entry));
                    field(ui, card.left() + 24.0, half, y, i + 1, Field::Entry.caption(), &mut a, hint, &mut focus);
                    *self.text_mut(Field::Entry) = a;
                    let mut b = std::mem::take(self.text_mut(Field::Record));
                    field(ui, card.left() + 36.0 + half, half, y, i + 2, Field::Record.caption(), &mut b, words::t(words::MEDIA_RECORD_HINT), &mut focus);
                    *self.text_mut(Field::Record) = b;
                    i += 2;
                } else {
                    let mut a = std::mem::take(self.text_mut(f));
                    field(ui, card.left() + 24.0, field_w, y, i + 1, f.caption(), &mut a, hint, &mut focus);
                    *self.text_mut(f) = a;
                    i += 1;
                }
                y += 62.0;
            }
            if let Some(k) = chosen {
                self.kind = k;
                self.read = None;
                self.pending = None;
            }
            self.focus = focus.min(self.controls() - 1);
            // The check: what is written, or why not (nothing typed yet is only said after Add).
            let (mark, line) = match (&resting, &self.failed) {
                (_, Some(f)) => (Mark::Error, f.clone()),
                (None, None) => (Mark::Info, words::t(words::MEDIA_CHECKING).to_string()),
                (Some(Ok((_, line))), None) => (Mark::Ok, line.clone()),
                (Some(Err(e)), None) if !self.tried && self.file.trim().is_empty() => (Mark::Info, e.clone()),
                (Some(Err(e)), None) => (Mark::Error, e.clone()),
            };
            draw::lamp(&p, pos2(card.left() + 34.0, y + 12.0), 11.0, mark, 0.0);
            let mut clip = p.clone();
            clip.set_clip_rect(Rect::from_min_max(pos2(card.left() + 48.0, y), pos2(card.right() - 16.0, y + 26.0)));
            clip.text(pos2(card.left() + 48.0, y + 12.0), Align2::LEFT_CENTER, line, font("body", 13.0), rgb(t.ink));
            y += 46.0;
            let buttons = Rect::from_min_size(pos2(card.left() + 24.0, y), vec2(field_w, 40.0));
            let go_ok = matches!(resting, Some(Ok(_)));
            ui.scope_builder(UiBuilder::new().max_rect(buttons), |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().button_padding = vec2(18.0, 8.0);
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let c = ui.add_enabled(go_ok, theme::main_action(words::t(words::ADD)).min_size(vec2(0.0, 36.0)));
                    let x = ui.add(draw::pill(ob_look::words::t(ob_look::words::CANCEL)));
                    for (part, resp) in [(Part::Go, &c), (Part::Cancel, &x)] {
                        if self.part() == part && focused {
                            p.rect_stroke(resp.rect.expand(3.0), 8.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Outside);
                        }
                    }
                    if c.clicked() {
                        self.focus = self.controls() - 2;
                        ask = self.try_go();
                    }
                    if x.clicked() {
                        ask = Some(Ask::Cancel);
                    }
                });
            });
        });
        ask
    }
}

/// The dialog's controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Kind,
    Field(Field),
    Go,
    Cancel,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(path: &Path) {
        let n = 2205u32;
        let mut v = b"RIFF".to_vec();
        v.extend((36 + n * 2).to_le_bytes());
        v.extend(b"WAVEfmt ");
        v.extend(16u32.to_le_bytes());
        v.extend([1, 0, 1, 0]);
        v.extend(22050u32.to_le_bytes());
        v.extend(44100u32.to_le_bytes());
        v.extend([2, 0, 16, 0]);
        v.extend(b"data");
        v.extend((n * 2).to_le_bytes());
        v.extend((0..n).flat_map(|i| (((i as f32 * 0.1).sin() * 8000.0) as i16).to_le_bytes()));
        std::fs::write(path, v).unwrap();
    }

    #[test]
    fn the_dialog_reads_the_file_and_names_the_place_before_it_writes() {
        let d = std::env::temp_dir().join(format!("ob-media-form-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        wav(&d.join("rain.wav"));
        std::fs::write(d.join("bad.wav"), b"RIFF....WAVEjunk").unwrap();
        let mut f = Dialog::new(None);
        assert!(f.check_now().is_err() && f.try_go().is_none(), "nothing typed");
        f.file = d.join("rain.wav").display().to_string();
        let e = f.check_now().unwrap_err();
        assert!(e.contains("--bank"), "the bank is asked for: {e}");
        f.bank = "IG_GLOBAL/FX_Rain_MB".into();
        f.slot = "x".into();
        assert!(f.check_now().unwrap_err().contains("not a number"));
        f.slot = "7".into();
        let (ask, line) = f.check_now().unwrap();
        assert!(line.contains("22050 Hz") && line.contains("no game folder"), "{line}");
        assert!(matches!(ask, Ask::Add { place: mf::Place::Sound(_), .. }));
        f.file = d.join("bad.wav").display().to_string();
        assert!(f.check_now().unwrap_err().contains("cannot be played"));
        // The kinds change the fields and what is asked for.
        f.file = d.join("rain.wav").display().to_string();
        f.focus = 0;
        assert!(f.pick(1));
        assert_eq!(f.kind, Kind::Speech);
        assert!(f.check_now().is_err());
        f.bank = "nisaudio".into();
        f.entry = "0x4024".into();
        f.record = "1".into();
        assert!(f.check_now().is_ok());
        assert!(f.pick(1) && f.kind == Kind::Movie);
        f.name = "ealogo".into();
        assert!(f.check_now().unwrap_err().contains("not a movie format"));
        // The controls: kind, fields, Add, Cancel; Tab wraps.
        assert_eq!(f.controls(), 1 + 3 + 2);
        f.step(-1);
        assert_eq!(f.part(), Part::Cancel);
        assert_eq!(f.activate(), Some(Ask::Cancel));
        f.step(1);
        assert_eq!(f.part(), Part::Kind);
        assert!(!{
            f.step(1);
            f.pick(1)
        });
    }
}
