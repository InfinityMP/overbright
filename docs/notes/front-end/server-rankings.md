# The server's Rankings screen (#780)

The Online Main Menu's **Rankings** opens a server's time board in the original's rankings screen,
UI_OLRankings_Overall (the package ships in FrontB.lzc; the original's online service is gone, so the screen was never
observed running).

**Traced** (the package's objects, read from the game's own files): the ten rows' strings `RANK_TEXT_n`,
`RANK_NAME_n`, `RANK_POINTS_n` and each row's three count strings; the headings Rank, NAME, Points, Games, Wins, Loss
(left to right in that order on screen: Rank, NAME, Points, then Games, Wins, Loss); the mode's name `TRACKMODE_TYPE`
(authored "Street X") between two arrows; the title string "Rankings"; the "Points To Next Class:" line with its bar;
the vertical scroll bar (`ScrollBar_*`) and a horizontal scroller. A row's count strings are unnamed in the file; by drawing each with a letter: Wins = `04B2F6D3 + n`, Loss = `792F67D4 + n`, Games = `903685D2 + n` for rows 1-9 (row 10 has
its own three). The screen's mouse handler is 0x4F1E60 (arrows, two bars,
`High_Light_Bar_10`, docs/symbols.tsv).

**Inferred**: what the original's code does with the highlight bar, and how it fills the rows (win counts and points).

**Changed** (the clone's boards are time boards): Rank is the place, NAME the player's name, Points is drawn as
**Time**, Games as **Checked** (verified / witnessed). Wins and Loss, the mode arrows, the horizontal scroller, the
points bar and the "Elite" text are not drawn. The mode line is the trial's own name (with the rows up when the board
has more than ten), the line where "Points To Next Class:" stands reads "This server only, not verified worldwide",
the scroll bar's handle follows the window (hidden with ten rows or fewer) and the selected row's text takes the
menus' highlight colour. Accept on a row does nothing here (the Challenges' board, in the post-race results look,
fetches the row's ghost).

Code: `crates/ob-menus/src/frontend/screens/ranking_board.rs` (the look), `trial_board.rs` (the data and keys, shared with
the Time Trials board), `src/bin/game/trials/flow.rs` (the entries). Shots: `rankings_list`, `rankings_board`,
`rankings_board_long`, `rankings_board_empty`, `challenges_list`, `online_main` (the strip).
