# LAN and online menu flow of the original

Every screen of the original's LAN flow, from the main menu's **LAN** icon through the lobby, the game room
and a race back to the lobby: what each screen is, how it is left, and how sure each fact is. The lobby
screens of the LAN tab (#6) follow this flow where it can be known.

Words used here (as in [evidence.md](../../developing/evidence.md)):

- **observed**: seen in the running original, two copies under Wine on one machine, each in its own
  network namespace joined by a virtual cable (a two-machine LAN). Frames are in
  [evidence/lan-menus/](../../evidence/lan-menus/), 512 × 384 crops of 1280 × 960 shots.
- **traced**: read in `SPEED2.EXE` at the named address.
- **inferred**: reasoned from neighbouring code or the packages; may be wrong.
- **open**: not known.

## The flow at a glance

```
UI_Main  --LAN-->  UI_PC_LAN_ServerSelect  --Back-->  UI_Main
                    |  row: join              | Host LAN Server
                    v                         v
                  UI_PC_LAN (Enter name:)   UI_PC_LAN (Enter name:)
                    |  client                 | host: "Starting LAN Server ..." 5 s
                    v                         v
                         UI_OLMAIN "LAN Main": Lobby | Select Car | Options
                                  |  Lobby
                                  v
                    PC_OL_Lobby "LAN Lobby": Create Game | Join Game | Refresh | Filter
                       | Create Game: Race Mode Select -> Track Select -> Race Mode Options
                       | Join Game
                       v
                    Game room "Created Game Room" (host: Start Race / client: Ready)
                       |  host Start Race (every client Ready)
                       v
                    loading screen -> race intro -> "Waiting" (UI_OLPreRaceStart) -> race
                       |  finish, or "Waiting for final race results..."
                       v
                    Event Results (host: Restart, Continue / client: Continue)
                       |  Continue
                       v
                    "Connecting to lobby..." -> LAN Lobby   (not the game room)
```

## Screens

### 1. LAN Server Select (`UI_PC_LAN_ServerSelect.fng`)

- **Entry** (traced, [career-2.md](../../formats/career-2.md) "LAN"): UI_Main's LAN option (0x4AEDE0) sets
  game mode 0x850078 = 0x200 and pushes the package at 0x4AEE14. UI_PC_LAN's Back pushes it again (0x4A2EE0).
- **Look** (observed, [01](../../evidence/lan-menus/01-server-select-search.jpg),
  [02](../../evidence/lan-menus/02-server-select-list.jpg)): title "LAN", header "LAN Server Select",
  columns NAME and Racers, fifteen rows, help bar **Host LAN Server**, **Back**, **Continue**, **Quit Game**.
  "Looking for LAN servers ..." with **Cancel** covers the list while it searches. A found server reads
  `<host name>` and its racer count (`NAME 0`).
- **Search** (traced 0x4FB680, 0x4F3040; observed on the wire): the client broadcasts a 384-byte query
  (`67 45 41 00`, ...) from an ephemeral UDP port to 255.255.255.255:9999; a hosting game broadcasts a
  384-byte announcement (`67 45 41 03`, "NFSU2", server name) from port 9999 to 255.255.255.255:9999 about
  every 3 s. The list re-reads every 3 s (`0x787ADC` = 3.0); the dialog closes on a list change or 5 s of
  game time (`+0x900`). Cancel (0x7345710F) clears the dialog timer.
- **Keys** (traced 0x4FB680): Up / Down move the row (0x54EB70 / 0x54EB90, only with rows); Accept
  (0x0C407210) or a row click (0x406415E3) on a filled row **joins**: 0x8500C7 = 0 (client), the row's
  server address string to 0x7FBDDC, its port to 0x7FBE04, push UI_PC_LAN.fng (0x4FB72B). PAD_BUTTON1
  (0xC519BFC0, the **Host LAN Server** button) **hosts**: sound 4, 0x8500C7 = 1, push UI_PC_LAN.fng
  (0x4FB7FF). PAD_BACK: online state reset (0x5031B0(0)), push UI_Main.fng, sound 5.
- **Inferred**: a host's server does not answer a client in the same network stack (two copies on one
  address saw no reply); the client cannot bind port 9999 there and listens on an ephemeral port. On two
  machines this does not arise.

### 2. Enter name (`UI_PC_LAN.fng`)

- **Look** (observed, [03](../../evidence/lan-menus/03-enter-name.jpg)): "Enter name:" box with the profile
  name; help bar Back, Continue, Quit Game. Accept starts editing (cursor), typing replaces the text,
  Accept again confirms. The same screen serves host and client.
- **Handler** 0x4A2E20 (traced; a label, no Ghidra function): PAD_BACK or 0xC9D30688 → sound 5, push
  UI_PC_LAN_ServerSelect.fng. On 0xDA5B8712 (the name entry confirmed, inferred from the observed order):
  sound 4, the name goes into three fields of the options block 0x850080 (0x503230 / 0x503260 / 0x503290).
  - **Client** (0x8500C7 = 0): push UI_OLMAIN.fng at once (0x4A2FCF; observed: LAN Main with no dialog).
  - **Host** (0x8500C7 = 1): start the server (0x5FA310 on 0x89CF48 with the name). On failure: dialog
    OL_MSG_LAN_UNKNOWN_ERROR_STARTING_SERVER (0xA8CD6FD3) with OK. On success: dialog
    "Starting LAN Server ..." (0xB13D6A9B, no button, [04](../../evidence/lan-menus/04-starting-server.jpg))
    and a timer now + 5.0 s (`+0x54`); the tick (0xC98356BA) after it closes the dialog, sets the server
    address 0x7FBDDC to the local address (0x866770 through 0x743140) and the port 0x7FBE04 to 9900, and
    pushes UI_OLMAIN.fng (0x4A2EBB). Observed: the dialog stays about 5 s.
- **Observed** server sockets: TCP 9900 on the local address the route chooses, UDP 9999 on all addresses.
  `server.cfg` in the game folder sets the ping times and `LAN_THROTTLE=30`.

### 3. LAN Main (`UI_OLMAIN.fng` in LAN mode)

- **Look** (observed, [05](../../evidence/lan-menus/05-lan-main.jpg)): the icon menu of the main menu's kind,
  title **LAN Main** (LAN_MAIN_TITLE 0x03F6F2BF, set when 0x850078 = 0x200, traced 0x4BC95B), three
  options in this order: **Lobby**, **Select Car**, **Options**; the garage behind with the LAN car (an RX-8
  in a fresh profile, both copies). Help bar Back, Continue, Quit Game.
- **Options** (traced, handlers 0x4BC6B0…0x4BC79E on accept 0x0C407210): Lobby → push PC_OL_Lobby.fng;
  Select Car → push UI_OLCarSelect.fng (game mode stays 0x200 in LAN, online sets 8); Options →
  UI_OptionsMain.fng with UI_OLMAIN.fng as the return (0x83635C). The online-only items of the same
  package (Rankings → UI_OLRankings.fng, the news / web offer) are not in the LAN menu (observed).
- **Open**: LAN Main's Back. The "exit LAN mode" questions OL_MSG_LAN_CONFIRM_EXIT and, for a host,
  OL_MSG_LAN_CONFIRM_EXIT_SERVER_MODE are pushed at 0x4F1ACA / 0x4F1A9F, in the lobby class's code range;
  which Back asks them was not traced or observed.

### 4. LAN Lobby (`PC_OL_Lobby.fng`, class UI_OLLobbyRoom)

- **Entry** (traced): factory 0x4FA990 → constructor 0x4F1150; title LAN_LOBBY "LAN Lobby" when
  0x850078 = 0x200 (0x4F12C6). Before the screen works the connect helper (0x4EFE40 / 0x4E37D0) walks the
  online state 0x8500D0 up to 0x11 through 0x4CFEE0; in LAN mode state 10 skips the persona step (goes to
  0xC). "Connecting to lobby..." (0x0023E142) with Cancel shows while it connects (observed after a race).
- **Look** (observed, [06](../../evidence/lan-menus/06-lobby.jpg)): buttons **Create Game**, **Join Game**,
  **Refresh**, **Filter** in a row; "Players Online: n" and "Games Created: n" at the top right; list
  columns NAME, Type, Racers, Course, Connection (sortable arrows on NAME, Racers, Course, Connection; the
  mouse handler 0x4FAA60 takes the sort headers). A game row reads `NAME  Circuit  1/4  Resort Loop  1ms`.
  Help bar Back, Quit Game.
- **Behaviour** (observed): the list did not show a new game until **Refresh**; the counters did update.
  **Filter** opens Game Filters (`UI_OLFilters.fng`, [07](../../evidence/lan-menus/07-lobby-filter.jpg)):
  Game Mode (default Circuit), Car Performance Restrictions (None), Race Breaker (Yes), Collision Detection
  (Yes); the list shows only games of the filter's mode (a Drag game appeared only with the filter on
  Drag). Join Game with a row selected goes to the room. Lobby exit (message 0xD15C04EC, traced 0x4FD282)
  pushes UI_OLMain.fng.
- **Open**: whether the list refreshes on a timer at all (a second Drag game stayed unlisted after two
  Refresh presses, filter on Drag); the Back path from the lobby (not observed).

- **Traced** (#747): the constructor 0x4F1150 sets the title 0x42ADB44C (authored "Online Lobby", label "Game
  Session Lobby") to LAN_LOBBY (0xE50258B1) in LAN mode, empties the counters 0x04059A9C (Players Online) and
  0x154D771C (Games Created), and focuses Create Game (0x52CEB0 with 0x626EB826). 0x4E3ED0 binds fifteen row slots
  (`scroll_text_%d`, `scroll_type_%d`, `scroll_racers_%d`, `scroll_ping_%d`, `scroll_course_%d`, band
  `High_Light_%d` with "Highlight" / "UnHighlight"). 0x4D1380 fills a game's row: name; type by its mode's label
  (Circuit 0x93FDEE74, Sprint 0xDCB9F861, Drag 0x35102EDF, Drift 0xD7162CFA, Street X 0x30DA61E1, URL 0x75F903F4,
  0x613D3106 for the last flag); racers `%d/%d`; ping `%dms`; the course by the track's name; rows past the games are
  blank with `Lock_Icon_n` and `U2_mini_icon_n` hidden. 0x4BAFD0 runs "locked" / "unlocked" on each `Lock_Icon_n`
  (a password game) and places the scroll bar. The screen record 0x7F8DF8 has help mask 0x4401 (Back, Quit Game, EA
  Messenger); in LAN mode only Back and Quit Game show (observed, frame 06; what drops the messenger is not traced).
- **Overbright** (#747, `crates/ob-menus/src/frontend/screens/lan_lobby.rs`, `src/bin/game/menus/lan_lobby.rs`): with
  online play on, UI_Main's LAN opens this screen directly (the server select and the name box are skipped: the name
  is the one online play goes by). The list is fed by one lobby query (#744) when the tab opens and on Refresh. Changed
  from the original, by the issue's spec: the fourth button (Filter) is **Join code**; a game whose race runs reads
  "Racing" in the Racers column; an empty list says what to do in its first two rows; the lock marks a game that needs
  its join code; games on a track the player's game lacks are not listed; the counters count the listed games and
  their racers. Inferred: the focused button runs "Init_Pulse" (the hover pulse seen on Refresh in frame 06) and its
  label "Highlight"; keyboard and pad reach the buttons with Left / Right and the list with Down (the original's
  buttons are clicked; its keys move the rows). Overbright's words live in `crates/ob-menus/src/frontend/online_text.txt`.

### 5. Create Game

- **Observed** ([08](../../evidence/lan-menus/08-create-mode.jpg),
  [09](../../evidence/lan-menus/09-create-track.jpg), [10](../../evidence/lan-menus/10-create-options.jpg)):
  three screens with Back / Continue: **Race Mode Select** (icon menu: Circuit, Sprint, Drag, Drift,
  Street X, Underground Racing League, Outrun; the strip stops at the ends and remembers the last mode),
  **Track Select** (icon menu of tracks with a map and Race Type, Distance, Best Lap / Best Time), and
  **Race Mode Options**, a list: Password protected? (No / Yes), Enter password and Confirm password
  (greyed "REQUIRED" while No), Track Direction (Forward), Laps (3 for Circuit; 4 in a second game whose mode was not
  checked; no row for Drag), Maximum Players (4), Collision Detection (Yes), Car
  Performance Restrictions (None), Race Breaker (Yes). Continue creates the room.
- **Inferred**: these are the Quick Race packages run in online mode (`UI_OLCreateGame.fng` is in FrontB
  and not traced). Race Breaker is 0x850099 (traced, [formats](../../formats/career-2.md), NetRace_Setup).
- **Open**: the error path OL_MSG_GAMEROOM_ERROR_CREATING_GAME (0xAB13CAE4, pushed at 0x4E47C6).
- **Overbright** (#748, `src/bin/game/menus/lan_create.rs`): the lobby's Create Game runs the first-use notice (#746, once
  per profile), then UI_PC_LAN as the name box with its title "Game name" (the original's string 0xFD820BF3; the field
  0x5B9D88B9 starts with the online name, its cursor image 0x557FE993 hidden for a "_" caret), then the Quick Race mode
  strip, track list and options with the LAN titles the frames show: "Race Mode Select" (0x47B276EF), "Track Select"
  (0x766A0EDF), "Race Mode Options" (0x245448DB). Changed, by the issue's spec: the strip offers Circuit, Sprint, Drag, Drift,
  Street X and URL, in the original's order (#753; the original's strip also lists Outrun, which no online race here runs;
  **inferred**: a Drag or Drift lobby game uses the same Track Select and options as Quick Race's Drag and Drift, with no
  Laps row for Drag, as the original shows); the options are
  **Access** (Open / Join Code, one row for the original's three password rows: the code's secret is made by the game),
  Track Direction and Laps as Quick Race has them, and **Maximum Players** (2 to 8, 4 first, as frame 10); Collision
  Detection, Car Performance Restrictions and Race Breaker are left out (an online race has none of them). Continue
  checks the game as the server does (the track in this game and running the mode and direction, laps for the mode, 2 to
  8 players, the name) and refuses what fails with a one-button dialog over the options. **Inferred**: the original's
  name box shows its cursor only while editing.

### 6. Game room, host and client (`PC_OL_GameRoom.fng` with `UI_OLGameRoom_host.fng` / `_client.fng`)

- **Look** (observed, [11](../../evidence/lan-menus/11-room-host.jpg),
  [12](../../evidence/lan-menus/12-room-client.jpg)): title **Created Game Room** on both sides. Left: the
  top button (**Start Race** for the host, **Ready** for a client), "Player", one row per slot up to
  Maximum Players (the player's name, then "OPEN SLOT"), a dot per player (green ready, red not ready; the
  host is always green). Right: Track, Track Direction, Laps (N/A for Drag), Player Status (car icon grid),
  Car, Challenge, Connection (three dots), Ranking Class (N/A). Bottom: "Chat Here", help bar Back.
- **Ready** (observed, [13](../../evidence/lan-menus/13-room-client-ready.jpg)): the client's button reads
  **Cancel Ready** once pressed and its dot turns green. The host's **Start Race** is greyed while a client
  is not ready, and also with nobody else in the room.
- **Rows** (observed, [14](../../evidence/lan-menus/14-room-client-options.jpg)): Accept on a player row
  opens "Client Options": View Track Map, View Car, Send Private Message (the client's view of the host).
- **Leave** (observed, [15](../../evidence/lan-menus/15-room-leave-question.jpg)): the host's Back asks
  "Leaving this room now will end this game session. Are you sure you want to leave?" (OK / Cancel;
  OL_EXITING_GAMEROOM_CONFIRM); OK goes back to the lobby.
- **Traced**: the host and client sub-packages are loaded by 0x4D48AF / 0x4D48CF and picked per role at
  0x4E5425 / 0x4E543C (flags +0x11BC host, +0x11BD client); handlers 0x49FAA0 (host) and 0x49FD20
  (client). The room shows "Race Countdown: %d" (0x9B8C9D7A) in text object 0xA6F52EE0 with "Flash"
  (0x4E59D0), seconds from 0x4BB6E0; "Could not start the game start countdown" (0x313F8CC5) is its error.
- **Observed**: with two players the loading screen followed the host's Start within 1 s; no countdown was
  seen at 1 s sampling. **Open**: the countdown's length and when it shows; chat (Chat Here) was not
  exercised; the private room package `UI_OLGameRoom_private.fng`.
- **Traced** (#749): the constructor 0x4E4320 writes the mode label to 0x23EAE8B9, which PC_OL_GameRoom does not have
  (the PC room never shows the mode); the track's name to 0x566BF78A, "Forward" 0x9E4C4648 / "Reverse" 0x22F254AF to
  0x8039C059, the laps "%d" or "N/A" (0x7F2F7AD6, for Sprint, Drag and the other unlapped modes) to 0x566BF78B; it runs
  "HIDE" on every `STATUS_n` and focuses the top item 0xBA9BA7E3: "Start Race" (0x9A9F1336) for the host (0x850084 = 0),
  "Ready" (0xFC00D963) for a client. 0x4D1CE0 makes the list: the top button (label 0xBA9BA7E3, group 0xB1000CC7) and six
  rows (`Player_Name_n`, band `High_Light_n`). 0x4D1EA0 fills it: per player its name and `Ready_Indicator_n` "Ready" /
  "Not Ready" by the player's ready flag (0x8000000); rows up to the game's size past the players "OPEN SLOT"
  (0x0F636A00) with light and arrow hidden; rows past the size blank and disabled; `Ready_Indicator_1` (the host) always
  "Ready"; a ready client's button "Cancel Ready" (0xBBF1F488); the host's button disabled while fewer players are ready
  (host counted) than in the room. A row's band takes "Highlight" / "UnHighlight" from a ping table (0x7F44BC: up to 25,
  75, 150, 300 ms, then the D1..D4 variants). 0x4BBA20 (focus moved): on a player's row the car's name (0xB26C37AE) and,
  in LAN mode, three "GoodConnection" dots (`Ping_Circle_1..3`, 0x49F400); on the button or an open slot the car is
  emptied. The room's Back (0x4E5557): nothing while this client is ready; the host gets 0xC304FA53 ("Leaving this room
  now will end this game session..."), a client 0xA632EEAD ("Are you sure you want to exit this game session?"), OK /
  Cancel.
- **Overbright** (#749, `crates/ob-menus/src/frontend/screens/game_room.rs`, `src/bin/game/menus/lan_room.rs`): the room
  opens as soon as Create Game hosts or a join starts, and shows the room state the server keeps: the players on their
  slots' rows, the host marked, each player's Ready light, the host's Start Race (greyed until every other player is
  ready; it calls the lobby's one start entry, #751) and a client's Ready / Cancel Ready. Changed, by the issue's spec:
  a **Game Mode** row ("Game Mode" 0xFD81B9F7) above Track, the rows below moved down one (Laps drawn with Track's band);
  Player Status (online ranks), Challenge, Ranking Class and the retail-only panel are not shown (Connection moves up to
  Challenge's line); each row shows its player's car after the name for everybody; the host's row shows its
  `STATUS_n` arrow; eight players at most, the six rows scroll; Accept on the own row opens Quick Race's car select with
  the stock cars only (the original opens Client Options there), its pick or Back returning to the room. Connection
  shows the LAN mode's three good dots (as traced). The chat box under the list is #757 (`room_chat.rs`, below). **Inferred**: the
  leave question's Cancel is focused (observed for the host, frame 15; the client's question was not observed).
  A race from the room writes no profile file and brings up no save point (test `a_lobby_race_never_writes_a_career_save`);
  the profile's race totals and records in memory still move as for any race loaded (0x541A60 / 0x515990), so the
  next career save holds them. **Open**: whether the original's LAN race moves them (not observed under Wine).
  After a race the room is left as #752 observed (Event Results, Continue to the LAN Lobby); a race cancelled before
  its results goes to the LAN Lobby too (#750, below).
- **Traced** (#750): the host's options panel 0x4D2BA0 (UI_OLGameRoom_host, sub-package loaded at 0x4D48AF): "Host
  Options" (0x04D88D82) written to an object "Title" the package does not have (its own `Host_Options` reads the same);
  rows `Host_Option_1..7` (0x786E70 "%s" into 0xBD133F65 + n): View Track Map (0x7A255162,
  not when 0x850088 = 8), View Car (0xE2D5AD1E), Send Private Message (0x69B36B15), Kick Player (0x35AAA91C), and
  only outside LAN mode (0x850078 != 0x200) Feedback (0x6353F07E); the rows left get " ". The guest's 0x4D3060 fills
  UI_OLGameRoom_client the same way with "Client Options" (0x36422263) and `Client_Option_n` / `Client_High_Light_n`. Kick Player's outcome 0x4E4EF0: "Kicking %s
  from the game." (0x7D1D448D) while it runs, "Failed to kick %s from the game." (0x35EC190E, OK) on a failure; the
  kicked game shows "The host has removed you from the game." (0x7D162708, OK, 0x4D2984) and leaves the room
  (0x54E5A0). The voice-chat mute rows ("Mute Voice Chat" 0x90F8AC46 / "UnMute Voice Chat" 0x97CBC6D8) are not in
  0x4D2BA0's LAN list.
- **Overbright** (#750, `screens::RoomOptions`, `menus/lan_room.rs`): Accept on another player's row opens the panel
  over the room's right panel (group 0x84CCBB46 hidden), with only what Overbright has: the host's **Kick Player**
  (`ClientMsg::Kick`, the room bars the name for its life) and **Mute Chat** / **Unmute Chat** (local only, this
  game's words: the original has no text-chat mute); on the host's own row **Select Car** (0xC0BEDF15) and **Online
  Race Mode Options** (0x5D2B0B43), which runs Create Game's screens again and stages the edit. A guest's own row
  still opens the car select at once. The kicked game shows 0x7D162708 with OK over the LAN Lobby. **Changed**: the
  "Kicking %s" wait is not shown (the room's rows show the kick when the server has made it). **Inferred**: the
  panel's row bands take "Highlight" / "UnHighlight" as the room's rows do (the sub-package's scripts were not read).
- **Overbright** (#750, `Game::online_lobby_home`): a lobby race that was cancelled or did not load leaves the
  session and opens the LAN Lobby with the reason on its list (screen 8: the original's quit and a lost connection end
  at the LAN Lobby; that a cancel ends there too is **inferred**: a cancelled lobby race was not observed).

- **Overbright** (#754, `menus/lan_failure.rs`): a lobby session that ends by itself leaves for the LAN Lobby under a
  one-button OK dialog of its own: a **version mismatch** on the join (the words say which side is older), the
  **connection lost** ("The connection has been lost", the words of screen 8, **observed**; the string id was not found),
  the connection lost **while the race loads or is held** and a **load timeout** (the server started the race without this
  game; **inferred**: the original's behaviour was not observed). A host that leaves while a successor carries the race on
  is no failure: the race goes on and the results list the host as "Disconnected". A refusal on the way in stays a note on
  the list.

- **Overbright, chat** (#757, `crates/ob-menus/src/frontend/screens/room_chat.rs`, `src/bin/game/menus/room_chat.rs`):
  the package's chat area is the image 0xA949C6E9 (542 × 95, left 38, top 322 on the 640 × 480 canvas; the room's INIT →
  HIDE chain hides it) with the string 0x759898CB "Chat Here" (label 0xA94D67F4, scale 0.6) as the typing prompt
  (**traced** in the dumped package: object list, positions and scripts). The original's chat behaviour was not traced
  or observed (open point 4), so the box is **inferred** and Overbright's own: a dark panel over the area with the
  history (four rows, speaker in the lime of the room's labels, newest at the bottom) and the typing line in the place
  of "Chat Here"; with chat off the "Chat Here" string is hidden (no chat UI). Text is the protocol's (#756): native-font
  characters only, no `^`.

### 6b. Challenge popup (`UI_OL_Challenge.fng`, #779)

- **Traced**: the package (name 0x7902DC) is screen record 0x7F8F64, factory 0x4D6940 → class 0x4BE2C0 (vtable
  0x794F9C). The constructor labels 0xDA473D2F "Accept" (0x4F876B6F), 0xDA473D30 "Block" (0x308DB484), 0xDA473D31
  "Decline" (0x2C119933) and calls 0x4A2680, which reads the challenge's game record (GAMEMODE, RANKED, MAXPLYS, COLLON,
  CCLASS, RBRKR, TRKHASH, TRKDIR, NUMLAPS, PASSWORD, OTRPTS, OTRTIME), writes the challenger's name to `CHALLENGE_NAME`
  (0xCC8D0942) under "Challenged by:" (0x1637406A, string 0xA329D7BA), the labels 0x7248670A..0E (Race Mode, Game
  Type, Maximum Players, Collision Detection, Car Performance Restrictions) and the values 0x0CA49D8B..92 (the mode by
  GAMEMODE: 0 Circuit, 1 Sprint, 2 Drag, 3 Drift, 4 URL Race, 8 Outrun, 10 Street X; Ranked / Unranked; "%d"; On / Off;
  Evenly Matched / None; On / Off; the track's name; the laps "%d"). Rows 7 and 8 keep the package's "Track Name:" /
  "Number of Laps:" except for an Outrun (points and time). TRKDIR is read but not shown. The message 0x57AD6797 is the
  game-room warning (0xD157C200 unranked, 0xA53035DD ranked). Layout from the package: eight label / value rows with a
  band each, the three buttons at the bottom (Accept left, Block middle, Decline right), each button with a backing
  group (0x9E072202..04) and HIGHLIGHT / UNHIGHLIGHT scripts. Not observed under Wine (the original needs EA's online
  service to receive a challenge).
- **Overbright** (#779, `screens::PlayerChallenge`): shown over free roam or its pause when another player of the room
  challenges this one (`ChallengeEvent::Offered`, #778). Only enumerated rows: Race Mode, Track Name, Number of Laps
  ("N/A" for Sprint and Drag, as the Game Room) and Track Direction ("Track Direction" + ":" , Forward / Reverse) on rows
  1 to 4; rows 5 to 8 with their bands, Block with its backing, and the game-room message are hidden (no block list, no
  game room is entered). Accept / Decline answer; Back declines. **Inferred**: the four rows moved to the top (the
  original shows the track and laps on rows 7 and 8), Accept focused first, and the HIGHLIGHT / UNHIGHLIGHT scripts run
  on the focused / other button (the handler's focus code is not traced). The challenger's side: the pause menu's
  "Challenge" (the string 0x6945BB41, PC_OL_Lobby's button; last, after Quit, so the native items keep their places
  and a career with a room attached steps the same as offline), a strip of the room's players nearest first in UI_QRModeSelect
  (as the removed players' strip), then the Online Race screens.

### 7. Race start (`UI_OLPreRaceStart.fng`)

- **Observed** ([16](../../evidence/lan-menus/16-prerace-waiting.jpg),
  [16b](../../evidence/lan-menus/16b-prerace-waiting-client.jpg)): Start → the loading screen (about 2 s)
  → the race intro scene (skippable) → a **Waiting** panel over the grid with columns NAME, Car, Status
  (`NAME RX-8 Ready`, `JOIN RX-8 Ready`) → the race. The race HUD shows the place out of the human count
  (`1st /2`), laps, the live order with gaps and the other player's name tag over the car
  ([17](../../evidence/lan-menus/17-race-online-hud.jpg)).
- **Traced**: a front-end tick pushes UI_OLPreRaceStart.fng when the network game state 0x89CF48 is 5
  (0x4BC539); the package is also pushed from 0x5CFC29, 0x5F9500, 0x606812 and 0x606986 (in-race code,
  not followed). **Open**: which bundle holds the package (it is in neither FrontB nor InGameCommon by
  name) and how the Waiting panel is released.

### 8. In the race: pause and leaving

- **Observed** ([18](../../evidence/lan-menus/18-pause-online.jpg),
  [19](../../evidence/lan-menus/19-quit-question.jpg)): Escape opens a **Pause** panel with one option,
  **Quit to LAN Main Menu**; the race does not pause for the others. It asks "Are you sure you want to quit
  to the LAN main menu?" (OK / Cancel, Cancel focused). OK goes to "Connecting to lobby..." and then the
  **LAN Lobby**, not LAN Main.
- **Observed** on the other side ([20](../../evidence/lan-menus/20-host-connection-lost.jpg),
  [21](../../evidence/lan-menus/21-connecting-to-lobby.jpg)): "JOIN disconnected" top left and "The
  connection has been lost" in the middle for about 2 s, then "Connecting to lobby..." and the LAN Lobby.
  With two players the race ends there.

### 9. Race end and the return path

- **Observed** (a Drag race, both engines blown by holding the throttle,
  [22](../../evidence/lan-menus/22-waiting-for-results.jpg), [23](../../evidence/lan-menus/23-results-host.jpg),
  [24](../../evidence/lan-menus/24-results-client.jpg)): a player who is out sees the reason ("Blown
  engine!") and "Waiting for final race results..."; then **Event Results** (UI_OLPostRaceResults in
  InGameCommon, class UIOnlinePostRaceResults): columns Name, Car, Finish Time (`1 NAME RX-8 Blown
  Engine`), the own row highlighted. The host has **Restart** and **Continue**, a client only
  **Continue**. Continue (host or client, each on its own) → "Connecting to lobby..." → **LAN Lobby**. The
  client stayed on its results while the host had already left.
- **Traced** (#752): the screen is not a package of its own. The LAN and online game modes (0x850078 = 0x200 / 8)
  use the offline races' **UI_PostRaceResults** (setup 0x4E9640, refresh 0x4E97E0) in an online form: the rows as
  offline (0x4D7240: RANKING_DATA_n the place, PLAYER_DATA_n the name, CAR_DATA_n the CAR_NAME_<car> label);
  TIME_DATA_n by 0x4A4020's online branch (0x5F0100): "Blown Engine" / "Totaled" (0x01E66364 / 0xB7B75185) for a
  drag racer (race type 0x850088 = 2) with end status 8 / 9, "Disconnected" (0xA7DB717F) for status 0xC, else the
  finish time (0x577250 flag 0); no "Time Behind" alternation (0x4E9B8B runs only offline); the host (0x5FE510) gets
  help-bar bit 0x1000000 (Restart, 0x80833FC2; 0x52D180 sends it as BUTTON1), RESTART reads "Restart" and
  GROUP_BUTTON1 shows, a client's GROUP_BUTTON1 is hidden; NEXT (0x0019DE3E) reads "Quit Race" (0xFE4B4CFA; "Next"
  for Outrun only). Continue is the screen's help-bar bit 4. The package name `UI_OLPostRaceResults` above does not
  occur in SPEED2.EXE; the class tag "UIOnlinePostRaceResults" (0x796114) sits in the unwind code of the
  UI_OLPreRaceStart factory (0x4D3430, table 0x7F8D54; constructor 0x4BC300: Player_Data_n, Car_Data_n,
  Time_Data_n with "Ready", "Waiting", "Disconnected", "Loading", 0x4A0360), i.e. it names the pre-race Waiting
  screen's class (**inferred** from the unwind table only). That Waiting screen, on its tick with the network state
  0x89CF48 = 5, pushes UI_OLPreRaceStart again (the Restart path, 0x4BC539) and, once the results are in and the
  connection is gone (0x5FE380), shows "The race can not be started because ..." (0x1EB7BF0E host, 0x4E7212D8
  client) with an OK (0x4A0200).
- **Traced**: "Waiting %d seconds for results" (0x90599828) at 0x4E9333 and "Aborted" (0xEA6EA8DA) at
  0x4D292E belong to the result wait. **Open**: Restart (not pressed: a second game could not be listed
  in time); the results timer's length; what a normal finish shows before the results (only the blown
  engine path was seen).

## How it was observed

Two copies of the game ran on one machine, each on its own private display, in two network namespaces
joined by a veth pair (10.99.1.1 host, 10.99.1.2 client, nothing reaching the real network). Two things
were needed and are worth knowing for any repeat:

- The lobby opens a raw ICMP socket for its ping (0x7568F0: `socket(AF_INET, SOCK_RAW, IPPROTO_ICMP)` in
  0x74AE50, called by 0x588D50 from the connect step 0x591040). Without it (a namespace whose
  `net.ipv4.ping_group_range` excludes the account) the connect state stops at 4 and the lobby shows "You have
  lost your connection to the EA Server ... Would you like to reconnect?" with Retry greyed
  ([25](../../evidence/lan-menus/25-lobby-no-ping-socket.jpg)); Cancel returns to the main menu. Wine maps
  the raw socket to an unprivileged ping socket, so the range must include the account's group.
- Both copies in one network stack cannot find each other (see screen 1).

Copy B was renamed **JOIN** in the name box so the rows can be told apart. Keys and clicks went through
xdotool, shots through the session's window; nothing was audible.

## Open points

1. LAN Main's Back and the exit-LAN questions (screen 3).
2. The lobby's own refresh timer and why a second game stayed unlisted (screen 4).
3. The room countdown: length, when it shows, and its abort path (screen 6).
4. The original's chat in the room and Send Private Message (screen 6); Overbright's chat box is its own (#757).
5. The pre-race Waiting panel: its package source and release rule (screen 7).
6. Restart on the host's results and the results timer (screen 9); a normal finish's screens.
7. Three or four players; a client leaving the room; the host leaving the room with clients in it.
8. The wire formats beyond the discovery packets' first bytes (not needed: Overbright's lobby uses its own
   protocol, #743).

## Facts for the lobby slices (#747–#752)

- Packages: `UI_PC_LAN_ServerSelect.fng`, `UI_PC_LAN.fng`, `UI_OLMAIN.fng`, `PC_OL_Lobby.fng`,
  `UI_OLFilters.fng`, `PC_OL_GameRoom.fng` + `UI_OLGameRoom_host.fng` / `UI_OLGameRoom_client.fng`,
  `UI_OLPreRaceStart.fng`, and for the results `UI_PostRaceResults.fng` in its online form (screen 9; the
  `UI_OLPostRaceResults.fng` in InGameCommon is not named by the game's code). All but the pre-race package are in
  FrontB or InGameCommon.
- Titles (string labels): LAN Server Select, LAN_ENTER_NAME "Enter name:", OL_MSG_LAN_STARTING_SERVER,
  LAN_MAIN_TITLE "LAN Main", LAN_LOBBY "LAN Lobby", "Created Game Room", "Waiting", "Event Results".
- Button order: LAN Main = Lobby, Select Car, Options. Lobby = Create Game, Join Game, Refresh, Filter.
  Lobby columns = NAME, Type, Racers, Course, Connection. Create Game = Race Mode Select → Track Select →
  Race Mode Options. Room top button = Start Race (host) / Ready ↔ Cancel Ready (client).
- Race Mode Options rows: Password protected?, Enter password, Confirm password, Track Direction, Laps
  (lapped modes), Maximum Players (4), Collision Detection, Car Performance Restrictions, Race Breaker.
- States: 0x850078 = 0x200 (LAN), 0x8500C7 host flag, 0x8500D0 online state (connected = 0x11),
  0x89CF48 network game state (5 = pre-race). Ready dots green / red; Start Race greyed until all ready.
- Timers: search dialog 5 s, list re-read 3 s, "Starting LAN Server ..." 5 s, the host's announcement
  about every 3 s, the server ping 20 s / 30 s (`server.cfg`).
- Return path: after results, after quitting a race and after a lost connection, every player lands in the
  **LAN Lobby** through "Connecting to lobby...", never in the game room.

## Server Lobby (#773): the shared list-and-panel component

The Server Lobby hub screen (`crates/ob-menus/src/frontend/screens/server_lobby.rs`) is drawn in the lobby's package
(`PC_OL_Lobby`) by one shared component, `screens/list_panel.rs`: the focus, selection, window, keys and mouse hooks of
"four buttons above a list" (`ListPanel`) and one function that draws the rows, the band, the lock, the scroll bar, the
counters and the headers (`panel_quads` with a `PanelView`). Nothing in it is specific to the server.

- **Everything about the hub screen is inferred**: the original has no server lobby. Its look is the LAN lobby's (frame 06).
  The buttons read Create lobby, Join, Free roam and a page switch (Players / Lobbies); the panels share the list, the two
  counters (Players Online, Games Created) stay in view. An empty lobbies list says "No open lobbies." / "Create lobby.".
  The players page shows name, status (In the lobby, In a lobby, Racing, Free roam) and where (the lobby's name, or the
  world instance). Back is Logoff (the main menu).
- **#777 (the LAN tab on the component)**: `LanLobby` and `Servers` keep their own copies of the focus and list logic from
  before the component. Moving them over replaces their `focus` / `selected` / `top` / `key` / `hover_*` / `step` with a
  `ListPanel` field and their `quads` body with a `PanelView` (rows are `PanelRow`s: five cells and a lock); the package,
  the rows and the look do not change, and the existing tests keep their assertions.
- **The connection** (`src/bin/game/menus/server_lobby.rs`) lives only while the screen is up (`GameAsk::Hub`: the greeting,
  then `EnterHub`), and is dropped for Create lobby, Join and the room, which use the lobby server's existing game flow
  (`lan_create_open`, `lan_server_go`) over a `LanLobby` that carries the hub screen (`LanLobby::hub`) so Back and the
  room's end return to it. Free roam (#771) is not on the screen yet.

- **#777, Quick match on the LAN tab** (inferred): Join Game with no game chosen is **Quick match**
  (`LobbyAction::QuickMatch`; the label reads "Quick match" until the focus has been in the list, as in the Server Lobby).
  `lan_quick_choice` maps the found games onto the Server Lobby's `quick_choice` (#776): free slot, not locked, not
  started, the last choice's mode; fullest first, then the one found first (a found game has no age). A game of the lobby
  server is joined by its number; a game on this network opens its join code box (the announcement carries no secret, so
  the code cannot be skipped); with none that fits a game is made with Create Game's defaults (the player's name, the last
  choice's mode and rows, else a Circuit; four players) and hosted on this network. While the search runs it says so.
  The Game Room keeps the original's PC_OL_GameRoom (issue #6: its native look) with its own chat box (#757, word filter
  #761); the LAN lobby has no chat, since a network announcement has no channel to other players.

## Server Lobby (#774): chat, invitations and friends

All **inferred** (the original has no server lobby); the look is the lobby's (`PC_OL_Lobby`), the dialogs are the
original's generic ones (one button, or Accept / Decline), the chat box is the Game Room's (`RoomChat`, #757).

- **Chat.** The Game Room's box and rules, on the lobby's own channel (`room-protocol.md`, "Chat in the lobby"). It sits in
  the empty strip under the list (`HUB_CHAT_AREA`, one history row and the typing line, "Chat here" while idle). Tab, the
  pad's Button1 or a click give it the focus, Enter sends, Esc leaves, Page Up / Page Down and the wheel scroll; the pad's
  triggers keep paging the list. **Button3** (or `.`) on a row of the players page hides that player's lines for this
  player only ("(hidden)" in the row): the lobby has no host, so there is no server mute. The box starts empty at every
  visit and is emptied when a game's room opens. Every line is cleaned again before it is drawn (`chat_safe`).
- **Players page.** The buttons are **Create lobby, Join friend, Invite, Lobbies**. **Join friend** takes the selected
  player's lobby (the server lists it by number: `JoinGame { Listed }`); the server decides, and a refusal is a dialog
  in the friend's name: gone ("left that lobby, or it closed"), full, locked ("Ask NAME to invite you": a code lobby's
  invitation is its admission). A player that is not in a lobby, or has left the list, says so; nothing is sent.
- **Invite.** Invitations are sent from inside a lobby game (server rule), so **Invite** asks "Invite NAME? The invitation
  goes out as soon as your lobby is made." with Create lobby / Cancel; Create lobby runs Create Game's screens, and the
  invitation goes out with the room's `Joined` (`Net::invite_after_join`). The room's notes say "NAME was invited" and
  "NAME declined your invitation", and the server's refusals (too many, a pause after a decline). **Not built:** inviting
  from inside a room the player is in already: the server pushes no presence list to a member in a game, so such a list
  would be stale (a protocol question for a later slice).
- **Invited.** An invitation shows as a dialog over the screen at once ("NAME invites you to GAME." Accept / Decline; Back
  declines) and, while open, the row of the inviter says **Invited you**. Accept joins the game on the lobby's own
  connection (`AnswerInvite`, the server joins it, a code lobby too); one that ran out says so ("not open any more").
  An invitation that arrives while the player is in Create lobby's screens or a room is kept until it expires and is
  not shown.
