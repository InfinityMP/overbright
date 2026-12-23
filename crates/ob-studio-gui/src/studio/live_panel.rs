//! The Live page's **action panel** (docs/modding/studio.md, "Live"): Kick, Mute, Unmute and Ban of one player, opened
//! inline under the player's row (or under an open case) and built like Saves' Draft row: category chips, a reason
//! filled with the category's sentence, a duration, a scope, Apply and Cancel. This file is the panel's own logic with
//! no drawing and no network: what it offers a role, what it asks of the server, and why Apply is not yet allowed.
//! The rows it makes are [`super::live_tabs`]'s.

use ob_net_proto::admin::{AdminUp, Category, Reason, Role, Scope, Target, limits};

use super::words;

/// What the panel does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Kick,
    Mute,
    Unmute,
    Ban,
}

impl Kind {
    pub fn name(self) -> &'static str {
        words::t(match self {
            Kind::Kick => words::LIVE_KICK,
            Kind::Mute => words::LIVE_MUTE,
            Kind::Unmute => words::LIVE_UNMUTE,
            Kind::Ban => words::LIVE_BAN,
        })
    }

    /// The audit log's word for the action it makes.
    pub fn act_word(self) -> &'static str {
        match self {
            Kind::Kick => "kick",
            Kind::Mute => "mute",
            Kind::Unmute => "unmute",
            Kind::Ban => "ban",
        }
    }
}

/// Who the panel is about, as it was when the panel opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Who {
    pub target: Target,
    pub name: String,
    /// The fingerprint, or empty for a player without a key.
    pub fp: String,
}

impl Who {
    /// "Racer (0123-4567-89ab-cdef)", "Racer2000", or the fingerprint alone.
    pub fn words(&self) -> String {
        match (self.name.is_empty(), self.fp.is_empty()) {
            (false, false) => format!("{} ({})", self.name, self.fp),
            (false, true) => self.name.clone(),
            (true, false) => self.fp.clone(),
            (true, true) => String::new(),
        }
    }
}

/// The category's chip words.
pub fn category_name(c: Category) -> &'static str {
    words::t(match c {
        Category::Cheating => words::LIVE_CAT_CHEATING,
        Category::Abuse => words::LIVE_CAT_ABUSE,
        Category::Griefing => words::LIVE_CAT_GRIEFING,
        Category::Spam => words::LIVE_CAT_SPAM,
        Category::Name => words::NAME,
        Category::Other => words::LIVE_CAT_OTHER,
    })
}

pub fn scope_name(s: Scope) -> &'static str {
    words::t(match s {
        Scope::Server => words::LIVE_SCOPE_SERVER,
        Scope::Chat => words::LIVE_SCOPE_CHAT,
        Scope::Rankings => words::LIVE_SCOPE_RANKINGS,
    })
}

/// An open panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panel {
    pub kind: Kind,
    pub who: Who,
    /// Index into [`Category::ALL`]; None until the operator picks one: a ready category and sentence would be sent, and
    /// kept in the player's case, without anybody having said so.
    pub category: Option<usize>,
    pub reason: String,
    /// The reason was typed by the operator: another category then leaves it alone.
    pub typed: bool,
    /// Index into [`Panel::durations`].
    pub dur: usize,
    /// Index into [`Panel::scopes`].
    pub scope: usize,
    /// The case the panel was opened from (the action joins it).
    pub case: Option<u32>,
}

impl Panel {
    pub fn new(kind: Kind, who: Who, case: Option<u32>) -> Panel {
        Panel {
            kind,
            who,
            category: None,
            reason: String::new(),
            typed: false,
            // The middle choice of a ban (7 days) and the shortest of a mute: the lighter one first.
            dur: if kind == Kind::Ban { 1 } else { 0 },
            scope: 0,
            case,
        }
    }

    pub fn category(&self) -> Option<Category> {
        self.category.map(|i| Category::ALL[i.min(Category::ALL.len() - 1)])
    }

    /// Takes category `i`; the reason follows it while the operator has not typed their own.
    pub fn set_category(&mut self, i: usize) {
        self.category = Some(i.min(Category::ALL.len() - 1));
        if !self.typed {
            self.reason = self.category().map(|c| c.default_reason().to_string()).unwrap_or_default();
        }
    }

    pub fn set_reason(&mut self, text: &str) {
        self.reason = text.trim().to_string();
        self.typed = !self.reason.is_empty();
    }

    /// The durations the kind offers a role, in seconds (None: permanent, the owner's).
    pub fn durations(kind: Kind, role: Role) -> Vec<Option<u32>> {
        match kind {
            Kind::Kick | Kind::Unmute => vec![],
            Kind::Mute => vec![Some(600), Some(3600), Some(86_400)],
            Kind::Ban => {
                let mut v = vec![Some(86_400), Some(7 * 86_400), Some(30 * 86_400)];
                if role == Role::Owner {
                    v.push(None);
                }
                v
            }
        }
    }

    /// The scopes a ban offers: the rankings only when the server keeps a store.
    pub fn scopes(kind: Kind, store: bool) -> Vec<Scope> {
        if kind != Kind::Ban {
            return vec![];
        }
        let mut v = vec![Scope::Server, Scope::Chat];
        if store {
            v.push(Scope::Rankings);
        }
        v
    }

    pub fn duration_chip(d: Option<u32>) -> String {
        match d {
            Some(s) => words::live_dur_chip(s),
            None => words::t(words::LIVE_PERMANENT).to_string(),
        }
    }

    /// The reason as the server takes it, or why not yet (the words for the line under the panel).
    pub fn reason_checked(&self) -> Result<Reason, &'static str> {
        let Some(category) = self.category() else { return Err(words::t(words::LIVE_PICK_WHY)) };
        if self.reason.trim().chars().count() > limits::REASON_CHARS {
            return Err(words::t(words::LIVE_REASON_TOO_LONG));
        }
        Reason::new(category, &self.reason).map_err(|e| {
            if self.reason.trim().chars().count() > limits::REASON_CHARS {
                words::t(words::LIVE_REASON_TOO_LONG)
            } else if self.reason.trim().chars().count() < limits::REASON_MIN_CHARS {
                words::t(words::LIVE_REASON_NEEDED)
            } else {
                let _ = e;
                words::t(words::LIVE_REASON_BAD_TEXT)
            }
        })
    }

    /// What Apply sends. The session sets the request's id.
    pub fn request(&self, role: Role, store: bool) -> Result<AdminUp, &'static str> {
        let reason = self.reason_checked()?;
        let target = self.who.target;
        let durations = Panel::durations(self.kind, role);
        let for_secs = durations.get(self.dur.min(durations.len().saturating_sub(1))).copied().flatten();
        Ok(match self.kind {
            Kind::Kick => AdminUp::Kick { id: 0, target, reason },
            Kind::Unmute => AdminUp::Unmute { id: 0, target, reason },
            Kind::Mute => AdminUp::Mute { id: 0, target, for_secs: for_secs.unwrap_or(600), reason },
            Kind::Ban => {
                let scopes = Panel::scopes(Kind::Ban, store);
                let scope =
                    scopes.get(self.scope.min(scopes.len().saturating_sub(1))).copied().unwrap_or(Scope::Server);
                AdminUp::Ban { id: 0, target, scope, for_secs, reason }
            }
        })
    }

    /// The seconds the panel's duration chip stands for (for the result's words).
    pub fn for_secs(&self, role: Role) -> Option<u32> {
        let d = Panel::durations(self.kind, role);
        d.get(self.dur.min(d.len().saturating_sub(1))).copied().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who() -> Who {
        Who { target: Target::Key([7; 32]), name: "Racer".into(), fp: "0123-4567-89ab-cdef".into() }
    }

    #[test]
    fn a_default_reason_does_not_repeat_the_category_word() {
        // The category is stored and shown beside the text ("griefing: spoiling ..."), so the sentence must not start
        // with it again.
        for c in Category::ALL {
            let r = c.default_reason().to_ascii_lowercase();
            assert!(!r.starts_with(c.word()), "{c:?}: {r}");
            assert!(!r.contains(':'), "{c:?}: {r}");
        }
        let line = format!("{}: {}", Category::Griefing.word(), Category::Griefing.default_reason());
        assert_eq!(line, "griefing: spoiling other players' races on purpose");
    }

    #[test]
    fn the_reason_follows_the_category_until_the_operator_types_one() {
        let mut p = Panel::new(Kind::Ban, who(), None);
        assert_eq!((p.category(), p.reason.as_str()), (None, ""), "nothing is said for the operator");
        p.set_category(2);
        assert_eq!(p.reason, Category::Griefing.default_reason());
        p.set_reason("  three reports, one impossible lap ");
        p.set_category(1);
        assert_eq!(p.reason, "three reports, one impossible lap", "a typed reason stays");
        assert_eq!(p.category(), Some(Category::Abuse));
    }

    #[test]
    fn a_short_reason_says_why_apply_waits() {
        let mut p = Panel::new(Kind::Kick, who(), None);
        assert_eq!(p.request(Role::Moderate, false).unwrap_err(), words::LIVE_PICK_WHY);
        p.set_reason("three reports");
        assert_eq!(p.request(Role::Moderate, false).unwrap_err(), words::LIVE_PICK_WHY, "a typed reason has no category");
        p.set_reason("");
        p.set_category(0);
        assert!(p.request(Role::Moderate, false).is_ok(), "the category's sentence is enough: no typing");
        p.set_reason("ab");
        assert_eq!(p.request(Role::Moderate, false).unwrap_err(), words::LIVE_REASON_NEEDED);
        p.set_reason(&"x".repeat(201));
        assert_eq!(p.request(Role::Moderate, false).unwrap_err(), words::LIVE_REASON_TOO_LONG);
    }

    #[test]
    fn only_the_owner_is_offered_a_permanent_ban_and_rankings_need_a_store() {
        assert_eq!(Panel::durations(Kind::Ban, Role::Moderate), vec![Some(86_400), Some(604_800), Some(2_592_000)]);
        assert_eq!(Panel::durations(Kind::Ban, Role::Owner).last(), Some(&None));
        assert_eq!(Panel::durations(Kind::Mute, Role::Moderate), vec![Some(600), Some(3600), Some(86_400)]);
        assert!(Panel::durations(Kind::Kick, Role::Owner).is_empty());
        assert_eq!(Panel::scopes(Kind::Ban, false), vec![Scope::Server, Scope::Chat]);
        assert_eq!(Panel::scopes(Kind::Ban, true).len(), 3);
        assert!(Panel::scopes(Kind::Mute, true).is_empty());
    }

    #[test]
    fn apply_asks_the_server_for_what_the_chips_say() {
        let new = |kind| {
            let mut p = Panel::new(kind, who(), None);
            p.set_category(0);
            p
        };
        let mut p = new(Kind::Ban);
        p.dur = 2;
        p.scope = 1;
        match p.request(Role::Moderate, false).unwrap() {
            AdminUp::Ban { target, scope, for_secs, reason, .. } => {
                assert_eq!(target, Target::Key([7; 32]));
                assert_eq!((scope, for_secs), (Scope::Chat, Some(30 * 86_400)));
                assert_eq!(reason.category, Category::Cheating);
            }
            other => panic!("{other:?}"),
        }
        // The default ban is 7 days on the whole server.
        let d = new(Kind::Ban);
        assert!(matches!(
            d.request(Role::Moderate, true).unwrap(),
            AdminUp::Ban { scope: Scope::Server, for_secs: Some(604_800), .. }
        ));
        let mut m = new(Kind::Mute);
        m.dur = 1;
        assert!(matches!(m.request(Role::Watch, false).unwrap(), AdminUp::Mute { for_secs: 3600, .. }));
        assert!(matches!(
            new(Kind::Unmute).request(Role::Moderate, false).unwrap(),
            AdminUp::Unmute { .. }
        ));
    }

    #[test]
    fn the_title_names_the_player() {
        assert_eq!(who().words(), "Racer (0123-4567-89ab-cdef)");
        assert_eq!(
            Who { target: Target::Conn { conn: 5, since_ms: 1 }, name: "Racer2000".into(), fp: String::new() }.words(),
            "Racer2000"
        );
    }
}
