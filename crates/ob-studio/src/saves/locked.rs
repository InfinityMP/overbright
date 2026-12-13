//! The fields of a profile the editor shows but does not write, each with the reason (docs/formats/saves-options.md,
//! "Known fields", §3 and §5 to §7). The window prints the reason under the field; `saves fields` lists them.

/// Why a field is read only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// What the game does with a written value was not traced (or no copy was loaded in the original with it).
    NotTraced,
    /// The game keeps it as a record of what happened; writing it would make the save say something untrue.
    GameRecord,
    /// Nothing reads or writes it but the block copies.
    Padding,
    /// The game keeps no value to write.
    NothingToWrite,
}

impl Why {
    /// The short label ("not traced yet").
    pub fn label(self) -> &'static str {
        match self {
            Why::NotTraced => "not traced yet",
            Why::GameRecord => "the game's own record",
            Why::Padding => "padding",
            Why::NothingToWrite => "nothing to write",
        }
    }
}

/// One read-only field.
#[derive(Clone, Copy, Debug)]
pub struct Locked {
    /// A stable name (the command line's `saves fields` lists it).
    pub key: &'static str,
    /// What it is, in plain words.
    pub what: &'static str,
    pub why: Why,
    /// The reason in a sentence.
    pub text: &'static str,
}

/// Every read-only field the window shows.
pub const ALL: &[Locked] = &[
    Locked {
        key: "slot.N.brands",
        what: "The brand list of a career car",
        why: Why::NotTraced,
        text: "The game fills it when a performance part is bought and reads it only to unlock a brand's decals. A brand written into it loads as written, but the decal screens were not reached in the original to see its effect.",
    },
    Locked {
        key: "visits.reached",
        what: "The visit table: spots the player was at",
        why: Why::GameRecord,
        text: "The game sets it the first time the player enters a milestone's spot and reads it only there, so a set mark keeps that spot from opening its dialog again. It is a record of a dialog shown, not an unlock.",
    },
    Locked {
        key: "visits.padding",
        what: "The visit table: the byte after it",
        why: Why::Padding,
        text: "Nothing reads or writes it except the block copies, and it is 0 in every save.",
    },
    Locked {
        key: "visits.state",
        what: "Event states (won, offered, declined, lost, entered)",
        why: Why::GameRecord,
        text: "The game writes an event's state when the race is won, started or declined, or a shop entered. Opening events by their state is not traced yet, so the editor leaves them as the game recorded them.",
    },
    Locked {
        key: "stage.covers",
        what: "A stage's magazine covers",
        why: Why::GameRecord,
        text: "The game keeps the list of covers a stage earned; it is written by the stage's own events.",
    },
    Locked {
        key: "stage.pointers",
        what: "The four more name hashes of a stage record",
        why: Why::NotTraced,
        text: "No code was found that writes them besides the reset, the copy and the loader, and they are 0 in every save.",
    },
    Locked {
        key: "stage.wins",
        what: "Events won in a stage",
        why: Why::GameRecord,
        text: "The counts come from the visit table's event states, which the game records itself.",
    },
    Locked {
        key: "garage.ranked",
        what: "The number of Ranked cars",
        why: Why::GameRecord,
        text: "The game sets it to 6 after it writes the six Ranked records and only reads it back.",
    },
    Locked {
        key: "paint.ownership",
        what: "Paint and vinyl ownership",
        why: Why::NothingToWrite,
        text: "The game keeps no owned bit for a paint: whether one is on sale follows the events and stages won. A vinyl is owned like any part.",
    },
    Locked {
        key: "legend",
        what: "World Map groups shown",
        why: Why::NotTraced,
        text: "Shown here as the game saved them; a changed value was not loaded in the original to see what it does.",
    },
    Locked {
        key: "cash.pickups",
        what: "Hidden cash pickups collected",
        why: Why::NotTraced,
        text: "Shown here as the game saved them; a changed value was not loaded in the original to see what it does.",
    },
    Locked {
        key: "inbox",
        what: "Messages",
        why: Why::NotTraced,
        text: "Shown here as the game saved them; a changed value was not loaded in the original to see what it does.",
    },
    Locked {
        key: "intro",
        what: "The introduction's marks",
        why: Why::GameRecord,
        text: "The game sets them as the opening scenes play, so they only say what happened.",
    },
    Locked {
        key: "car.performance",
        what: "A car's fitted performance parts and upgrade levels",
        why: Why::NotTraced,
        text: "The game writes them through its shops with prices and the brand list; setting them by hand was not traced. A car change starts the car without them. Only a car build writes them, as experimental fields: the game loads them as written.",
    },
];

/// The read-only field with `key`.
pub fn find(key: &str) -> Option<&'static Locked> {
    ALL.iter().find(|l| l.key == key)
}
