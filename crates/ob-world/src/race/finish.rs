//! The race's end on the world's side: the racers still running ended where they are and the finishing places
//! (0x60AAB0 → 0x608CB0, then the order the post-race screens and the career read). The screens, the standings and
//! the career's outcome are the front end's; they read the [`RaceOutcome`].
use crate::*;

/// How a race ended: the player's finish time, the finishing order and each racer's place.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RaceOutcome {
    /// The player's finish time (the race-over hold's `RaceTick::Finished`).
    pub time: f32,
    /// The racers in finishing order (0 the player, 1.. the rivals); a drift race's by its board's points.
    pub order: Vec<usize>,
    /// Each racer's place, 1-based (the player first): a drift race's from its board, else the finishing order.
    pub places: Vec<usize>,
    /// A drift race's board (its places by points), None in the other races.
    pub board: Option<Vec<ob_sim::drift::BoardEntry>>,
}

impl RaceOutcome {
    /// The player's place.
    pub fn place(&self) -> usize {
        self.places.first().copied().unwrap_or(1)
    }
}

/// The finishing order of `runs` (indices, the player first).
pub fn finish_order(runs: &[&Progress]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..runs.len()).collect();
    // A racer who dropped out takes the last place still
    // free when it happens (0x6076E0), so after the
    // finishers, the earliest drop-out last.
    // Racers the race's end stopped (0x608CB0) follow the
    // finishers in their race order then.
    let key = |p: &Progress| match (p.dropped, p.finished, p.ended) {
        (Some(_), Some(t), _) => (2, -t),
        (_, _, Some(place)) => (1, place as f32),
        (_, t, _) => (0, t.unwrap_or(f32::MAX)),
    };
    order.sort_by(|&a, &b| {
        let (ka, kb) = (key(runs[a]), key(runs[b]));
        ka.0.cmp(&kb.0).then(ka.1.total_cmp(&kb.1))
    });
    order
}

impl Race {
    /// Every racer's run, the player first.
    pub fn runs(&self) -> Vec<&Progress> {
        std::iter::once(&self.racers.me).chain(self.racers.rivals.iter().map(|r| &r.progress)).collect()
    }

    /// The race is over (every human racer finished and the race-over hold has run, `RaceTick::Finished`): the AI
    /// racers still running ended where they are ([`Race::end_unfinished`]) and the finishing places.
    pub fn finish(&mut self, time: f32) -> RaceOutcome {
        self.end_unfinished();
        self.outcome(time)
    }

    /// The finishing places as the race stands (its racers ended).
    pub fn outcome(&self, time: f32) -> RaceOutcome {
        let runs = self.runs();
        let mut order = finish_order(&runs);
        // A drift race places by points (0x56DDA0 on the list
        // 0x864630: the stats' place 0x5160F7, the event's win
        // 0x528918 — rank 1 — and the race-over message
        // 0x4AB4B0), whatever the finishing order.
        let board = (!self.scoring.board.is_empty()).then(|| self.scoring.board.clone());
        if let Some(b) = &board {
            order.sort_by_key(|&i| ob_sim::drift::board_place(b, i).unwrap_or(usize::MAX));
        }
        let places = (0..runs.len())
            .map(|i| match board.as_ref().and_then(|b| ob_sim::drift::board_place(b, i)) {
                Some(p) => p,
                None => order.iter().position(|&o| o == i).unwrap_or(0) + 1,
            })
            .collect();
        RaceOutcome { time, order, places, board }
    }
}
