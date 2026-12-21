# Online career: what is the original's and what is chosen (#787 to #790)

An online race that counts for the player's own career reuses the offline career's functions; only the questions the
original never had (who is on the field, what a room means) are decided here. Player page:
[Your career online](../../playing/online.md#your-career-online).

## What the offline path gives (traced in SPEED2.EXE)

- The open-event list of a save (career +0x71C8, kept until the event is won) and the World Map's list of a stage
  (0x4B1360, the opening pair left out); "won" (0x500B80); a stage's final event (stage record +0x28); the last race
  (hash 0x04CCE3E1, closed by scenes, 0x513A50).
- A race entered from its marker (0x541170), its end (0x54CA70: purse or sponsor's, reputation from the winning margin
  0x513FE0, win counts, sponsor wins, unlocks, stage end) and its settle (0x54C950; offline it waits for the post-race
  exit, online it runs at once).
- The post-race save point after a win (0x4F3A09, game mode 1 with save prompts on).

The online result calls these functions with the player's place; the test `a_counted_online_race_changes_the_save_as_the_offline_event`
(`src/bin/game/tests/online_career_apply.rs`) compares the saved career after an online win, second place, last place
and a blown car with the same event raced offline, for a Sprint, Circuit, URL, Street X, Drag and Drift event.

## What is chosen for online play (inferred; offline is untouched)

- **Which events stay solo:** a stage's final event, the last race, tournaments (more than one race), scripted events and
  events that are a place to reach. Everything else of the modes that race online is listed.
- **A won event of a stage the World Map lists counts again**, as a World Map replay does offline; it then pays nothing
  (an event already won has no outcome).
- **The race counts as entered from its marker** (it pays; the World Map's list does not). "Races Entered" counts only a
  race whose result was applied: a quit leaves the save as it was.
- **The place is among the human finishers** the server did not flag; a flagged finish ahead does not push the player
  back and a player's own flagged result applies nothing. A finisher alone on the counted list is first. A car that
  blew its engine or was totaled is the offline loss.
- **The race's track records and race totals are not updated** by an online race.
- **A Drift event has no computer rivals online.** Offline its place comes from the rivals' banked drift scores (and a
  downhill track's fixed virtual scores, `DRIFT_VIRTUAL_SCORES`); online it comes from the people's scores, highest
  first, and the winning margin from the first two counted scores. The same score can therefore rank differently.
- **After a host leaves,** results of a taken-over race count unless this game is the successor that carried the room on
  alone after the host only went quiet (`Takeover::alone`): that looks the same as its own link failing, so the results
  may be of a room of its own and count for nothing.

## Challenges and Quick match

- The challenge popup is the original's `UI_OL_Challenge` (traced, [LAN and online flow](../front-end/lan-online-flow.md));
  the rows are cut to the four a challenge carries and the direction is added (the original reads it and shows no row).
- Quick match is not the original's. It chooses among the lobbies the game already holds by free slot, not locked, not
  racing, the mode of the last choice, then the fullest, then the oldest; connection time is not used because the list
  carries one answer time for the whole server.
