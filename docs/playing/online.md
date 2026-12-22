# Online play (experimental)

Two or more players drive in the same free roam and race each other, on a local network or over
the internet. One player hosts the game; the others join it with a short room code, a join code or through a meeting server your group runs.

Online play is **experimental** and **off by default**. With it off, Overbright opens no network connection,
writes no online files and the game plays exactly as without this feature. It is not part of the original game
(see [Differences from the original game](native-deviations.md)).

## What you get

- The other players' cars in your free roam, with their name above the car, their lights, engine and tyre sound, their tyre smoke, and
  a dot on the minimap. They pass through your car: there are no collisions between players.
- What the others are doing, in a small tag under their name: **Career race** or **Paused** over their car; **In a
  shop** or **In a scene** where they went in, with no car there (a player in a shop, the garage, a car lot or a scene
  is not drawn, and has no lights, sound or minimap dot). When a player jumps (the World Map, Jump to Garage, a
  restart), their car appears at the new place at once instead of sliding across the map. When the connection stands
  still for a moment, their car drives the missed road a little faster instead of jumping.
- Your own career races look and sound as offline: while you race one, the other players, their names and their
  minimap dots are not shown. They are back as soon as you are in free roam again.
- Your own career, in the shared free roam: your save, money, cars and progress stay on your computer and the
  game plays them as offline. An online race can count for your career if you switch that on
  ([Your career online](#your-career-online)).
- Your tuned car as you built it, seen by the others ([What others can see](#what-others-can-see)).
- A **challenge** to one other player, from the pause menu in free roam ([Challenge a player](#challenge-a-player-from-the-pause-menu)).
- A **race** between you: a Sprint, a Circuit, a URL (Underground Racing League) race, a Street X race, a Drag race or a
  Drift race ([by score](#drift-online)). The host
  picks the mode, the track and, where the race has them, the laps; every game loads it, and the race starts at
  the same moment for everybody after the usual start scene and countdown. Each game drives its own race (no AI
  rivals, no traffic); the others show as cars on the track, and the cars line up on the track's own grid slots,
  one each, in the order the server lists the players (the host first).
- A **live order** while you race: your place and, in the lapped modes, your lap, with the racers listed in order
  at the top left of the screen. It is worked out in your game from the positions the others send, so it can lag
  by a fraction of a second, and two cars that cross the line within that time may show the other way round. The
  **results list** after the race is final: it comes from the server's clock and lists everybody's time.
  Your own time and the place the live order gave you at the line show while the others finish.
- The start and the finish are the same at any frame rate: a player at 30 fps and one at 200 fps get the green
  at the same moment, to within one 1/60 s step of the game.

## Before you start

- Every player needs their own copy of the game and an Overbright with the same online version. 0.15, 0.16 and 0.17 share
  one and play together; the newest release for everybody is still the best choice.
- Pick one player as the **host**. The host's computer runs the game's server inside the game. If the host leaves,
  the session can go on with another player ([When the host leaves](#when-the-host-leaves)), but only when the
  others could reach that player.
- The players must be able to reach the host's computer. Pick the first of these that fits:
  - **Same local network** (home, LAN party): nothing to set up on the router. If the host's computer has a
    firewall, allow incoming UDP on port 27020 for Overbright (on Windows, answer **Allow** when Windows asks
    the first time the game hosts).
  - **Over the internet, with a meeting server**: somebody in your group runs a meeting server
    ([Running a rendezvous for your group](../developing/ob-server.md#running-a-rendezvous-for-your-group)) and
    gives you its address. Host and players type it into the launcher; nobody forwards a port. The games first try
    each other directly, then punch through their routers at the same moment, and as a last resort the meeting
    server relays the (still encrypted) game.
  - **Over the internet, the host's router opens the port**: the game asks the router for it (UPnP or NAT-PMP,
    see below).
  - **Over the internet, forwarding by hand** (last resort): forward UDP port 27020 on the host's router to the
    host's computer, allow it in the host's firewall and type your public address in the launcher.

The connection is encrypted, and a game only plays with the host whose code it was given. How that works, in plain
words, is under [How the code keeps the wrong host out](#how-the-code-keeps-the-wrong-host-out).

## What others can see

Your player name, your car and your IP address are visible to the host and to anyone in the same lobby. A server or rendezvous host also sees your address. The Overbright project runs no server.

**Your tuned car.** In a room (a game you host, a game on the LAN tab or on a server's lobby) the others see your car as you built it: the body kit, paint, vinyls, decals, rims and the other fitted looks are sent as numbers of the game's own part list (never a file or a picture), and each player's game builds your car from its own files. A part another game does not have (one from a mod pack, say) shows as the stock part there, and your own add-on parts are not sent at all. A look is sent when your car changes, at most about once a second; the server keeps it in memory only, for as long as you are in the room. In a server's **shared world** no look is passed on: the others see your car as the stock car of its model.

What you say in a room's chat (or in a server's shared world or its Server Lobby) is visible to everyone there and to the server's operator, and is not kept beyond the session unless you turn on **Keep chat log** (see [Chat](#chat)), or the server's operator takes reports: then the server keeps each player's own last few lines for ten minutes, so that a Report can send them (see [What Report sends](#what-report-sends)).

The game shows this once for each profile, before the first time you host or join from the LAN tab, and the launcher's Online page carries a short hint next to the switch. With **Online play** off (the default) the notice is never shown and nothing about it is stored; the game opens no connection.

## Your career online

Online play never takes your career away from your computer. You play your own career, with your own save, money,
cars and progress, in the shared free roam, and the game plays it as it does offline.

**What stays as offline**

- A career event, a shop, the garage or a scene you start while online runs on your computer alone. The others see only
  a tag under your name (**Career race**, **In a shop**, **In a scene**, **Paused**), your car is not drawn in a shop or a
  scene, and during your own career race they are not drawn for you. A career race is the same race with or without a
  room attached.
- A player who is busy with any of these is never pulled into somebody's online race: that game sits it out and joins
  the next one from free roam.
- Online never writes, locks or waits for your save. The save is written on your computer the way the game writes it
  offline, whatever the connection does.
- With **Online play** off (the default) none of this exists: the game opens no connection and plays and saves as it does without the online feature.

**When an online race counts for your career**

An online race counts for your career only when **all** of these hold:

- you switched **Online races count for my career** on (the launcher's Online page; **off by default**);
- you have a career loaded, and
- the host picked the race with the **Career** entry of the Online Race strip, and that event is open in *your* own
  save (or you won it and its stage is one your World Map lists, which replays it).

The loading line says which it is: **Counts for your career** or **Plain online race**. A plain race changes nothing in
your save. A race the host picked from the ordinary modes, a lobby game from the lobby, and a challenge are always plain
races. More under [A career event in an online race](#a-career-event-in-an-online-race).

**Which events**

The host's Career entry lists the host's open career events of the modes that race online: Sprint, Circuit, URL,
Street X, Drag and Drift. A stage's final event (its story rivals and scenes), the last race, tournaments and scripted
events stay solo and are never listed. Outrun has no online race, so no Outrun event is listed either.

**What a counted race does to your career**

- It pays out as the same event raced offline: the game runs its own post-race path with **your place among the human
  finishers**. A win pays the event's purse (or your sponsor's), gives the reputation of the winning margin, counts the
  event as won and goes on to whatever a win opens (stage progress, sponsor goals, messages). Second or last counts as the
  offline loss, and so does a car that blew its engine or was totaled. An event you already won pays nothing again, as
  offline.
- **A check on the results.** The server's checks ([Fair play](#fair-play)) come first: a finisher it flagged does not
  count, so a flagged finish ahead of you does not push you back to second; if *your* own result is flagged, nothing is
  applied.
- **Only humans rank.** The place is among the people in the room. If you finish and nobody else has a counted finish
  (they quit, ran out of time or were flagged), you are first. How a Drift event differs is under
  [Drift](#a-drift-event-online-has-no-computer-rivals).
- After a win, once you are back in free roam, the game's own save point runs (your autosave, or the save question).
  A line under the results says what was counted, for example "Counted for your career: won - $1200 and 300
  reputation". The race's track records and race totals stay those of an online race, and the career's after-race scenes
  do not play.
- **Nothing is applied** when the race gives no result for you: the host cancelled it, you quit it, or it ran out of time
  before you finished. Your save is then exactly as it was.
- **If the host leaves** in the middle of a counted race and another player's game takes the room over, the race goes on
  and its results count as they would have. With nobody to take over, nobody's career is changed.
  ([When the host leaves](#when-the-host-leaves).)
- The save stays the game's own save. The check for it compares the saved fields after a counted race with those after
  the same event raced offline (purse, reputation, stage, completed events, sponsor wins, races entered): they are
  equal for a win, a second place, a last place and a car that blew its engine. Only the race's records and totals
  differ: an online race does not add its time to them.

**Not part of this**

A server-side career or shared money does not exist: your money, cars and upgrades are never sent anywhere. The server
and the other players know your name, your car and its look, and what you are doing.

## Host a game

1. Start the launcher and open the **Online** tab at the top of the launcher.
2. Switch **Online play** on.
3. Type **Your name** (up to 24 characters).
4. Set **Mode** to **Host a game**.
5. Optional, for the internet: switch **Open the port on my router automatically (UPnP or NAT-PMP)** on. When
   you press **Play**, the game asks your router to forward UDP port 27020 (the two ways home routers allow
   this), renews the request while you host and removes it when the game ends. The page then says "port opened
   automatically" or why not, and **Address others use** takes the public address the router reports when you
   leave it empty. If the router reports an address your provider shares among many customers
   (100.64.0.0/10, "carrier-grade NAT"), the page says that forwarding cannot work. It is off by default and
   only a host asks; with Online play off nothing is sent. Some routers switch UPnP off; then forward the port by
   hand as below.
6. Optional, for the internet without a forwarded port: type the **Meeting server** your group runs
   (`IP`, for example `203.0.113.5`, or `IP:PORT` when it uses another port than 27020, for example
   `203.0.113.5:27030`). The field is empty by default and Overbright knows no server of its
   own. With it set you do not need an address: skip the next step. **Relay as a last resort** (on by default) lets
   the meeting server's relay carry the game when neither a direct nor a punched connection works; switch it off if
   you do not want your game to go through a server, and players behind routers that cannot be punched then fail to
   join with a message that says so.
7. **Address others use** (without a meeting server): leave it empty on a local network (the launcher uses this
   computer's local address). For the internet, type your public IP address.
8. The page shows the **Join code** (for example `K7Q2-9XMB-RT47-AB`: 14 characters for an IPv4 address on the
   usual port) and, under it, the **Room code** (for example `R7KQ-2XMB-T4A`: 11 characters). The room code is
   enough on the same network, and with a meeting server it is the only code you give out (the page then shows no
   join code). Press **Copy** and send the code to the other players. A new code is made for every game you host,
   so copy the code again before you press Play, and again next time. With a meeting server the room part of the
   code can change when the game registers; the page then shows the final code under **Room code**, and **Copy**
   copies that one.
9. Press **Play**. The game starts and hosts. If somebody tries five wrong codes, the game makes a new code and
   shows it ("Code renewed (5 failed tries). New code: ..."); the players already in stay. Send the new code to
   whoever still wants to join.
10. Start free roam. When the others are in, open the pause menu in free roam and pick **Online Race**. Pick the
   mode (Sprint, Circuit, Street X, URL, Drag or Drift), then the track; for a lapped mode (Drift too, on its laps
   tracks) or a track that runs both ways a last screen sets the laps and the direction. Back goes one step back, to the pause menu at the end.
   Known problem in 0.17: the others race and you, the host, stay in free roam. A race from a server's Server Lobby
   starts with everybody.
    With a career loaded, the strip has one more entry, **Career**: the events that are open in your own career
   (the stage's World Map list), of the modes that race online. Sprint, Circuit, URL, Street X, Drag and Drift events are listed; a stage's final
   event, the last race, tournaments and scripted events stay solo and never appear. The
   event gives the track, the laps and the direction. See [A career event in an online race](#a-career-event-in-an-online-race).
11. A player the server removed for flagged results (see [Fair play](#fair-play)) can be let back in: the host's
   pause menu has **Let Player Back In** while somebody is removed.

### A career event in an online race

When the host picks a **Career** event, every game loads that race as an ordinary online race, and each player works out
what it is for their own career. The loading line under the status says which:

- **Counts for your career**: your **Online races count for my career** setting is on, you have a career loaded, and the
  event is open in your own save (or you won it and its stage is one your World Map lists, which replays it).
- **Plain online race**: anything else (the setting is off, no career, the event is locked for you, or your own career
  has a different record of that event, for example a modded career with other laps or another track).

**Online races count for my career** is on the launcher's Online page, **off by default**. Without a career, or with
the setting off, nothing about your career changes whatever the host picks.

What a counted race does to your career, and when nothing is applied, is under [Your career online](#your-career-online).
The host's pick is the host's word: it only decides which race everybody loads and what the line says.

## Challenge a player from the pause menu

You can challenge one other player of your room, game or shared world to a two-player race, from free roam, without a
host picking anything for everybody.

1. In free roam, open the pause menu: **Challenge** is its **last** item, after Quit, so the original's items keep their
   places. It is there only when **Online play** is on, the host's game or the server offers challenges, somebody else is
   in your room or world, and you are not in a race or already waiting on a challenge. With Online play off the pause menu
   is the original's.
2. Pick the player. They are listed nearest first.
3. Pick the race on the **Online Race** screens: the mode (Sprint, Circuit, URL, Street X, Drag or Drift), the track, and
   where the race has them the laps and the direction. The track must be one the server can run for that mode.
4. The other player's game shows the original's **challenge popup** over their free roam (or its pause menu): who
   challenged them and the race, as four rows: **Race Mode**, **Track Name**, **Number of Laps** (N/A for Sprint and Drag)
   and **Track Direction**, with **Accept** and **Decline** (Back declines). Nothing the challenger typed reaches the other
   screen: the rows are picked from lists. A game that cannot race it (busy, in a menu of the lobby, or without that track
   or mode) declines at once and says why.
5. On **Accept** both games load the race, the start scene and countdown run, and the two of you race alone on the track
   (no computer rivals, no traffic, no other players). Afterwards both are back in free roam with the results.

What else to know:

- **A challenge waits 20 seconds** for its answer (the server's time, not a setting you can change); then it ends for both,
  with a note. It is taken back at once if you go somewhere you cannot race from (a career race, a shop, a scene or a
  menu). One challenge at a time: you cannot be challenged while you have one open or are racing one, and a player who is
  busy gets a note ("X is busy"). The server limits how fast you can ask ("Too many challenges: wait a moment").
- **Who wins is the server's word, and only when it saw both cars race.** After the results a line says "You won the
  challenge", "Name won the challenge" or **why it was not counted**: "the server did not see both cars race", "nobody
  finished" or "a result was doubted" (the checks of [Fair play](#fair-play)). The server counts a race as seen when it
  took enough positions from each car while the race ran: at least 30, spread over at least 5 seconds (or half of that
  car's own race when it was shorter, as a Drag run can be), covering at least 100 m.
- **A challenge is a plain race.** It pays nothing, awards nothing and never changes your career or your save.
- A server's operator can turn challenges off (`--no-challenges`, or `no-challenges` in the server's config file; [running a lobby server](../running-a-lobby-server.md#player-challenges-and-tuned-cars)); the
  pause menu then has no **Challenge** item. Challenges need online version 6, so a game on an older release cannot join
  such a room at all ([Good to know](#good-to-know)).
- It starts, counts down and ends the same at 30, 60, 120 and 200 fps: the start and the results are released on the
  game's 1/60 s steps.

## Join a game

1. Start the launcher and open the **Online** tab at the top of the launcher.
2. Switch **Online play** on and type **Your name**. Names must differ from the other players' names.
3. Set **Mode** to **Join a game**.
4. Paste the host's code into **Join code** (Ctrl+V, Shift+Insert or the **Paste** button; spaces and line
   breaks around the code, or inside it, do not matter, and upper or lower case does not either). On the same
   network as the host, the 11-character room code is enough: the game finds the host by itself. The page says
   when the code has a typo.
5. If your group runs a meeting server, type its address into **Meeting server** (the same one the host used) and
   paste the host's **room code**. Press **Play**, then start free roam. You see the host and the other players there.
   When the host picks a race, your game loads it and the race starts on its own. If you are busy (in a career race,
   a shop or a scene) when it is picked, you sit that one out and join the next from free roam. A note says why ("you
   are in a career race, so you sit this one out"); your career race goes on exactly as it would offline. The host and
   the others see a note too ("Mia is in a career race"), and their race starts without waiting for you.

To play offline again, switch **Online play** off on the same page.

## Host or join from the game's LAN tab

With **Online play** switched on in the launcher, the game's own **LAN** tab can host and join too, with the same
choices: your name, the meeting server and the router setting come from the Online page. With it off (the default)
the LAN tab is the original's, and the game opens no connection.

1. Start the game from the launcher with Online play on (whatever Mode is set to; the game then also starts that room,
   as before).
2. Open **LAN** on the main menu. The tab is the original's own **LAN Lobby**: the games on your network, with their
   name, type, racers, course and how fast their host answered (Connection). A lock marks a game that needs its join
   code; a game whose race is on reads **Racing** under Racers. Only games on a track your game has are listed, and the
   list never shows who is in a game, only how many. Opening the tab asks your network once; **Refresh** asks again.
3. The buttons along the top: **Create Game** sets up a game and hosts it, then shows the code to give out. Its screens
   are the original game's own: the **Game name** box (it starts with the name you go by online; type another if you
   like), **Race Mode Select** (Circuit, Sprint, Drag, Drift, Street X or URL, in the original's order), **Track Select** (only the tracks your game has that
   run that mode, as in Quick Race) and **Race Mode Options**: **Access** (**Open, with Code** or **Join Code**; players need your code either way, Join Code
   also shows a lock in the list and keeps Quick match away), Track Direction and Laps where the race has them, and **Maximum Players** (2 to 8, 4 at
   first). **Continue** hosts the game; something your game cannot run (a track it lacks, a track that does not run the
   mode) is refused with a message saying why, and nothing starts. **Back** goes one screen back each time, from the
   name box to the lobby. A Drag game has no laps, and a Drift game is ranked by score (results are marked "score not
   checked", as in a Drift race from free roam). The track, laps and direction you pick are kept as your Quick Race choices for that mode.
   **Join Game** (or **Select** on a game in the list) asks for that game's join code: type or paste it (with Settings →
   Enhancements → Controller → **On-Screen Keys and Paste** on: Ctrl+V, Shift+Insert, Tab or a pad's Select for the
   on-screen keys; off, typing only, as in the profile name box), then press Enter (or **Join**). A code that does not work stays in the
   box under the reason, to be put right. **Join code** asks for a code without
   a game picked: a room code finds its host on your network, a code with an address goes straight to it.
4. The first time a profile hosts or joins, a note says what others can see first; **Continue** goes on, **Back**
   returns to the lobby (or the code) with nothing started.
5. Hosting or joining opens the **Game Room** (below); its host sees the **Join code** there to give to the others. Back in the lobby, a game you are still in shows in a dialog
   with **Leave Game**.

The arrow keys, the d-pad and the mouse move between the buttons and the list (Down goes into the list, Up from its top
back to the buttons); **Select** / Enter or a click presses a button or picks a game; the wheel scrolls the list.

Good to know in the lobby:

- **Codes**: a wrong code is refused with a message; after three wrong codes from your address the host tells you how
  long to wait ([When something does not work](#when-something-does-not-work)). A game with another online version is
  refused with a message that says which side is older. A full room says "the room is full (8 players at most)", and a
  host that has gone away shows as a stale row, then drops off the list.
- **Busy players**: if you are in a career race, a shop or a scene when the host starts a race, you sit that one out: a
  note says why, your career carries on as offline, and the host and the others see who is busy and why
  ([Join a game](#join-a-game)). Event Results lists those players below the racers with what they were doing.
- **Online off**: with Online play off the LAN tab is the original's own server search: no lobby, no Create Game, nothing
  stored and no network connection.

There is **one session at a time**, whichever entry started it. If the launcher's Play already started your game as host
or joiner, the LAN tab shows that and Create Game and Join Game are refused, naming who holds the session; if you started one in the LAN tab, the
launcher's Online page shows it ("A game started from the game menu is hosting a game") and its Play starts the game
without hosting or joining. Leave the game first to start another. The session is released when the game ends; a game that
crashed is let go of after ten seconds.

## Internet games in the LAN tab (a lobby server)

Players on different networks can use the same lobby screens through a **lobby server** that somebody runs
(`ob-server --game-rooms`, see [the server's page](../developing/ob-server.md)). The project runs none and the game
ships no address: you put in the join code its operator gives you, in the launcher's **Online** page, under **Internet
games (optional)**. Empty (the default), the LAN tab is this network only, exactly as above, and nothing is looked up.

With a server set up:

- Opening the LAN tab (or **Refresh**) also asks the server for its open games, on a connection of its own. They are
  listed below the games on your network, with the same columns; the Connection column is how fast the server
  answered. If the server cannot be reached or does not answer, the list says so ("The server's games could not be
  listed: ...") and the games on your network stay; nothing else is tried in its place.
- **Create Game** gets one more row in Race Mode Options, **Play On**: **This Network** (as before) or **Server**.
  **Access** works as on the network: **Open** is listed on the server, **Join Code** is not listed (it shows a lock) and
  the server makes the game's join code. **Continue** creates the game on the server and shows **Connecting to the
  server ...** (**Cancel** gives up); the **Game Room** opens as for any game, and its host sees **Join code:
  XXXXX-XXXXX** to read out. If the server cannot be reached or refuses, a message says why, says that no game was made
  on this network instead, and the lobby is back.
- **Join Game** on a server game joins it from the list; a locked one, and **Join code**, take the ten-character code
  (dash and case do not matter; an O is read as 0, an I or L as 1). A typo is caught before anything is sent. A code the
  server does not know, a full game, a game that needs its code, too many wrong codes from your address (it is locked out
  for ten minutes) and a server that runs another online version (which side is older is said) each have their own
  message.
- A server game is the same game as one on your network: the Game Room, the car, Ready, Start, the countdown on the
  game's own 1/60 s clock (the same at any frame rate), the race and the results, chat. The server keeps the room, and
  hands it to the next player when the host leaves; the game ends with its last player and its code stops working.
- What the server and its other players see is what the note above says: your name, your car and your address.
- On a server you picked on the Online tab, every place you go there (the Server Lobby, its lobbies, the shared world) shows the profile you chose for that server; the online name from the Online page is used only by the LAN tab's own searches and a lobby server set up in the launcher, which have no profile to go by.

## The Online tab: a walk-through

This is the whole way from the main menu to the shared world and back, with Online play on (the launcher's Online tab,
or the game's LAN tab; with it off none of this exists and the game's Online tab is the original's). Each
step has its own section below.

1. **Online** in the main menu shows "Initializing network ..." (the original's screen), then **Servers**, your own list.
   The game ships no server: **Add server**, type the address (`IP`, or `IP:PORT` for a port other than 27020) and press Accept; **Refresh** asks each listed
   server once (name, players, whether it speaks this version); **Connect** goes on ([The Servers screen](#the-servers-screen)).
2. The game asks the server for its key. The first time it is pinned; another key than the pinned one stops at a question
   with **Back** focused ([Connecting to a server](#connecting-to-a-server-from-the-online-tab-its-key-and-your-profile)).
3. **Choose profile** (skipped with one profile, or when the profile you brought last time is there) brings your name, car and
   colour. Your money and cars stay on your computer.
4. The **Online Main Menu** names the server (by the name it gives itself, else its address) and its player count ([The Online tab and its main menu](#the-online-tab-and-its-main-menu)).
   **Server Lobby** shows who is there and the lobby games (create one, join one, race it: [The Server Lobby](#the-server-lobby)).
   **Free Run** (and **Career**, when your career is under way), or the lobby's **Free roam**, enters the server's **shared world**: "Entering the
   shared world on ..." shows while the server answers, then you are in free roam with the other players' cars and their
   names ([The shared world](#the-shared-world)). A refusal shows the server's own words over the Online Main Menu and loads nothing.
   **Free Run** with other players already in the world puts your car on a free spot beside the usual start, so nobody stands
   inside another car; **Career** goes on where you left it, and moves aside only when a car stands there.
5. **Quit to Main Menu** in the pause menu comes back to the Online Main Menu of the same server (the server lets you go at
   once). **Back** there, or **Logoff** in the help bar, asks "Are you sure you wish to disconnect and stop playing
   Online?" (No selected); Yes is the main menu and nothing of the session stays.
6. If the server stops answering while you are in the world, the status line says so after two seconds. If it does not
   come back you keep driving where you are, offline: a note says so, **Offline** stays at the top left until you leave
   free roam (Quit to Main Menu, then Online, goes back on), and nothing
   of the server's stays in your save.

Text boxes (the server address, names and chat lines) take the keyboard, a paste with Ctrl+V, and the on-screen keys for a
pad; the same characters are accepted at every window size and the boxes keep their place on 4:3, 16:9, ultrawide and
portrait windows (**choice**; held by the resolution matrix, [resolutions](../notes/graphics/resolutions.md)).

**How it is checked.** The Online tab has one test-network case, `server-world`: a server and four games in containers on a
test network walk the steps above (connect, profile, the Online Main Menu, the Server Lobby with a lobby created, joined,
chatted in and raced by two games while the other two watch, the world with the other three players in view,
Quit to Main Menu, Logoff), and a fourth game stays until the server is stopped and keeps driving offline with its note. Its
screens are in the resolution matrix at every size, and with Online play off a traced run of the Online tab opens no socket
([developing the checks](../developing/online-test-network.md#the-server-world-case-775)).

## The Online tab and its main menu

With **Online play** off (the default) the game's Online tab is the original's: "Initializing network ...", the EA login screens and the message that the connection to the EA server was lost. Nothing else happens and no connection is made.

With Online play on, the tab opens your list of servers, then (after the server's key check and Choose profile) to the **Online Main Menu**, the original's own frame (the title, the icon strip, the help bar with Back, Continue and Logoff). It holds only items that work: the **Server Lobby**, the shared world's **Free Run** (and **Career**), and **Options**, which opens the game's Options and comes back here. The status line under the title names the server and, once the server tells, how many players it holds. **Back**, or a click on **Logoff** in the help bar, asks "Are you sure you wish to disconnect and stop playing Online?" (No is selected); Yes returns to the main menu (**traced** for the EA login's Back, whose Yes goes to the main menu; **inferred** that the Online Main Menu's Back and Logoff do the same). If the connection to the server is lost, the game leaves this screen for your list of servers with a message that names the server.

### The Server Lobby

**Server Lobby** (the strip's first item) puts you in the server's lobby: who is on the server and what each is doing, and the
lobby games others have made. It needs a server that runs the lobby (`hub`, [running a lobby server](../running-a-lobby-server.md));
the page says so in the server's words when it does not.

- **Lobbies** lists the open lobby games: name, mode, racers out of the most, your connection time, the course, and a lock for a
  game that asks a code. **Players** lists the people on the server with where each is: in the lobby, in a game (with its
  name), racing, or in the shared world (with its instance). The last button switches between the two lists.
- **Create lobby** goes through Create Game's screens (the name, the mode, the track, the options) and ends in the Game Room on
  the server; **Join**, or Accept on a row, joins the selected lobby (a locked one asks its code first); the Game Room is the
  one of the LAN tab ([The Game Room](#the-game-room)): cars, Ready, chat, the host's Start Race, the race and its results.
  Back from any of these, and the end of a race, lead back here. Players on the server see you as "in a game" and "racing"
  meanwhile.
- **Quick match** joins a lobby for you, or makes one. It looks at the lobbies the server listed: one with a free slot,
  not locked, not already racing, and (once you have made or joined a lobby) of the same mode as your last choice. Of those
  it takes the fullest one, then the oldest. With none it creates a lobby with your usual settings: the mode and rows of
  your last lobby, your own Quick Race choices for the track and laps, and the name you go by online. The status line
  says which it did ("Quick match: joining ..." or "making ..."); Cancel there leaves. If the server refuses (it is full,
  you ask too fast, the lobby filled meanwhile) a message says so over the lobby. It chooses from the list your game
  already holds, not by connection time: the list carries one answer time for the whole server, so ping cannot tell two
  lobbies apart.
- **Free roam** enters the shared world ([below](#the-shared-world)); you are then listed as in the world.
- **Back** returns to the Online Main Menu. The connection lives only while the lobby's screens are up (**choice**).

### The shared world

The Online Main Menu also takes you into the server's **shared world**: a free roam with no host that the server
keeps running, with the other players' cars and, when the server shares it, the same traffic.
Traffic cars do not turn off before a road that a career's barriers close. What happens at the barrier depends on the
game that runs the car: one in its career lets it drive on through, one in Free Run stops it there, as the original's
career and Quick Race's Free Run do (**observed** under Wine).

- **Free Run** (Quick Race's own item) drives the free roam without a career, in the car you last picked for Quick
  Race (else your profile's car).
  Its traffic has the level of the career's free roam, not Quick Race's Traffic setting: everybody in the world shares it.
- **Career** (the main menu's own item) is there when your profile's career is under way (from its first free roam
  on, right after the opening movie: the car lot to find in Rachel's car): your career's free roam, your car, your
  place, your events, the shops, the car lot, the garage and the World Map, as Resume Career has it. Your save stays
  yours: the save points work as offline, and nothing the server sends (other players, the traffic, the world) is
  ever written into it.

"Entering the shared world on ..." shows while the server answers (Cancel goes back). If the server says no (it runs
no shared world, it is full, your name or car is not allowed there, or your key is banned) its reason is shown over
the Online Main Menu and nothing is loaded. **Quit to Main Menu** from the pause menu takes you back to the Online
Main Menu of the same server.

**Chat in the shared world.** When the server offers chat, a note says "Press G to chat with the players here." (it
stands under the lines too, until you have opened the typing line once). The lines also say who joined and who left the
world, unless more than 16 players are in it. The
players' lines show under the online text at the top left and fade 15 seconds after the last one. **G** opens the
typing line ("Say:"): every key is then a letter and your car's keys are let go (the car rolls on with no input),
**Enter** sends, **Esc** closes the line (the text stays), **Backspace** erases, **Page Up / Page Down** scroll. A pad
keeps driving all along; typing in the world needs the keyboard for now. If you bound G to a control in the game's
Controls, G stays that control and the world has no chat key. The server limits each player to four lines in eight
seconds and the whole world instance to a few lines a second; there is no host to mute anybody, but the operator's
chat bans hold. The same cleaning and your own word filter apply as in a room's chat.

If the connection to the server is lost while you drive, you keep driving from where you are, offline, and a note
says the connection was lost. The other players' cars and the traffic cars another game was running go; your own
traffic stays. Quit to Main Menu then goes to the main menu, as offline.

## The Game Room

The original game's own room screen, **Created Game Room**, for the game you host or joined:

- **Left**: the top button, then one row per player in their place on the grid: the name, the car and a light: green
  when the player is ready, red when not. The host's row is marked by an arrow and its light is always green. Rows up to
  the game's size read **OPEN SLOT**; with seven or eight players the rows scroll.
- **Right**: the game's **Game Mode**, **Track**, **Track Direction** and **Laps** (N/A for a race without laps), then the
  **Car** and **Connection** of the player whose row is selected.
- **Your car**: **Select** on your own row opens the Quick Race car select with the stock cars (no customized cars, no
  car from a career). The car you pick shows on your row in every player's room; **Back** keeps the one you had.
- **Ready**: a guest's top button is **Ready**; pressed, it reads **Cancel Ready** and the light turns green. The host's
  button is **Start Race**: it stays grey until every other player is ready.
- **Start**: the host's Start Race starts the room's countdown ("Race Countdown: 5", 4, ...); when it runs out the race
  loads for every ready player. A guest who presses Cancel Ready stops it; the next Start Race starts it again from the
  beginning. The countdown and the race's start run on the game's 1/60 s steps, so they come at the same moment at any
  frame rate.
- **Player options**: **Select** on another player's row opens the original's options panel. The host's has **Kick
  Player**: that player is taken out of the room and sees "The host has removed you from the game."; they cannot come
  back under that name while the room lasts.
  Everybody has **Mute Chat** (**Unmute Chat** once muted), the same mute as the chat's **Mute** button: the host's
  mutes the player for the whole room, a guest's hides that player's lines on the guest's own game only.
- **Changing the game** (host): Select on your own row opens **Select Car** and **Online Race Mode Options**. The second
  runs Create Game's screens again (name, mode, track, options) with the game as it is; Continue on the options changes
  the game for everybody, Back on the name box leaves it as it was. A changed race takes every Ready mark back, so
  everybody confirms the new one. Not while the countdown runs.
- **Leaving**: **Back** asks first ("Leaving this room now will end this game session" for the host, "Are you sure you
  want to exit this game session?" for a guest; **Cancel** is selected). A guest who is ready presses Cancel Ready
  first. Leaving, or a host that goes away, brings you back to the lobby.
- **After the race**: a finished race (or one you did not finish) shows Event Results, and **Continue** takes you to
  the LAN Lobby. A race that is cancelled or does not load ends your game session too: you are back on the LAN Lobby
  with the reason on its list.

### Chat

Under the player list a chat box shows what the players of the room say, with a line when somebody joins or leaves. It is
there only when the server offers chat (a server run with `--no-chat` offers none: the room then has no chat box at
all). The words and everything about who says them are other players' text, so the box only draws what the game's own
font can draw: no control characters, no `^`, 120 characters to a line, 24 to a name, the last 200 lines kept.

- **Keyboard**: **Tab** (or a click on the box) puts the typing in the box; every key is then a letter, **Enter** sends,
  **Esc** leaves the box (the typed text stays), **Page Up / Page Down** or the wheel over the box scroll the history.
- **Pad**: **Button 1** (the pad's customise button, **C** on the keyboard) opens the on-screen keys (no setting needed
  for these in chat): the d-pad moves, **Select** types a key, the top button erases, **Done** sends, **Back** closes the
  keys and keeps the text. The shoulder buttons scroll the history. **Mouse**: a click on the box shows the focus, a
  second one the keys.
- **Mute**: on another player's row, **Button 3** (the pad's fourth button, **.** on the keyboard). As the host it
  mutes the player for the whole room (the server then drops their lines, and the player is told); as a guest it hides
  that player's lines for you alone. The row reads "(muted)"; the same button undoes it. The player options' **Mute
  Chat** does the same.
- **Too fast**: the server limits each player to four lines in eight seconds; a refused line shows a note in the box.
- **Privacy**: what you say is visible to everyone in the room and to the server's operator. Nothing keeps it beyond
  the session unless you switch on **Keep chat log** in the launcher's Online page (off by default): the game then
  writes each line, join and leave of the session into one text file on your computer
  (`chat-logs/chat-<time>.txt` beside your online identity file). With it off the game writes no file and makes no
  folder. The server relays a line and forgets it, unless its operator takes reports (below).
- **Filter chat words** (the launcher's Online page, off by default): the words of a list you edit are drawn as `***`
  in every chat line you see, the chat log included. **Edit word list** opens the list (`chat-words.txt` beside your
  online identity file): one word per line, `#` for notes; `word*` also hides longer words that start with it, and
  `*word*` hides it anywhere inside a word. Case, accents, signs or spaces between the letters (`b.a.d`, `b a d`),
  repeated letters and stand-ins like `4` for `a` or `$` for `s` are seen through. The list stays on your computer;
  nothing is sent and nobody else sees it. It is read when a session's first line comes, so a change counts from the
  next session.

#### What Report sends

Some servers let players report another player's chat to the server's operator. When you press **Report** on a
player, the server (not your game) sends the operator:

- that player's **key** (the anonymous key its game proved for the connection, and its short fingerprint), and
- that player's **last few lines** (five unless the operator chose another number, at most 20), as the server relayed
  them, with how many seconds before the report each was said, and the time of the report.

Nothing else: not your name, your key or your address, not the player's name or address, not where you were, not
anybody else's lines. The words come from the server's own copy, so a report cannot put words in anybody's mouth. A
report goes only to the place the operator set for it (a file on the server, or a program on the operator's own
machine or network) and only when somebody presses Report. A server whose operator set no such place keeps no chat
line at all and sends nothing. Reports are limited (each player may report a key once, and only a few keys in ten
minutes; the whole server writes at most 20 a minute), and the game's "Report sent" line only says it was handed to the server, not that a report was written.

Where Report is, only on a server whose operator takes reports (elsewhere none of it shows):

- **Game Room**: select another player's row; the player options end with **Report Player**.
- **Server Lobby**: on the Players page, select another player's row (Accept, a click, or the pad's select button).
- **Shared world**: the pause menu's last item, **Report Player**, lists the players here, nearest first.

Each opens one question that says exactly this: the player's key and their last few chat lines go to the server's
operator, nothing else. **Report** sends it (the chat says "Report sent to the server's operator."); **Cancel**
(focused first) or Back sends nothing. You cannot report yourself.

The arrow keys, the d-pad and the mouse move between the button and the rows; **Select**, Enter or a click presses the
button or opens a row's options (Back closes them); the wheel scrolls the rows. The original's Player Status, Challenge, Ranking Class and
retail-only panels are not shown: they showed EA's online ranks. A race run from the room uses the car shown on your
row as a stock car; it never writes your career save.

## The connection status

The page's **Connection** line and the game's status line (top left in free roam and races; shown for a few seconds when something changes, and as long as the
connection is not working) say how this game is connected,
in the same words:

- **Starting the game server**: the game that hosts is starting, or asking the meeting server to take its room.
- **Waiting for players**: you host and nobody has joined yet. It adds **port mapped** when your router opened the
  port by itself and **on the meeting server** when the meeting server holds your room.
- **Hosting, N players**: players are in your room.
- **Connected, local network**: you joined a host on the same network.
- **Connected, direct**: straight to the host's address (a forwarded port or a public address).
- **Connected, punched through the routers**: straight to the host after both games punched through their routers.
- **Connected, relayed**: through the meeting server's relay. This works for every router but adds the relay's
  distance to your ping.
- **ping N ms**: the round trip to the host.
- **Failed: reason**: it did not connect, or the connection was lost; the reason is in plain words, for example
  "The meeting server did not answer" or "The meeting server knows no such room (is the host still there?)".

The launcher is hidden while the game runs; the line shows how the last game's connection stood when you return,
and while the page is open it follows the game's file once a second.

## Copy and paste

Every text field in the launcher takes **Ctrl+V** (or **Shift+Insert**) to paste, **Ctrl+C** (or **Ctrl+Insert**)
to copy the whole text, **Ctrl+X** to cut it and **Ctrl+A** to select it all, so that what you type or paste
replaces it. Overbright talks to the system clipboard itself, on Windows, macOS, X11 and Wayland (compositors that
offer the data-control protocol, such as KDE and wlroots-based ones; on GNOME it goes through XWayland), so no
helper such as `wl-clipboard` or `xclip` is needed; if they are installed they serve as a fallback. When the
clipboard cannot be reached, the page says so and the code can still be typed.

## How the code keeps the wrong host out

This section explains, in plain words, why a code lets in the players who were given it and nobody else, and what
an attacker can still try.

**What a code holds.** A room code has two parts: a **room part** of 4 characters (20 bits, about a million values)
and a **secret** of 6 characters (30 bits, about a billion values), then one check character that catches typos
(31 in 32 of them). The room part only says which host to look for. It is all that a helper on the way, such as
the local network's "who hosts here" question or, later, a meeting server or a relay, ever sees. The secret never
leaves the two games: it is not sent, not in the clear and not encrypted. The code with the address (for the
internet) holds the host's address and port and the same secret, and no room part.

**How the two games prove the secret.** The connection is encrypted first (QUIC with TLS 1.3). The joiner accepts
the host's certificate at that point only provisionally: it does not know the host's key yet, and a stranger could
show any certificate. Then both games run a password-authenticated key exchange (SPAKE2 in its two-role form, a
*balanced* exchange: both sides hold the same secret, neither keeps something the other lacks). Each side sends one
message built from the secret and fresh random numbers; from the two messages, both compute a key. Only when both
used the same secret do they get the same key. Each side then sends a confirmation: a hash over that key, the
encrypted connection's own exported key material, the hash of the host's certificate, the protocol version and both
messages. The host sends its confirmation first; the joiner checks it and only then sends its own; the host checks
that. Only when both confirmations match is the joiner in.

**Why a man in the middle fails.** Somebody between the two games (a relay that takes the encryption apart, a fake
host, a hijacked router) has two separate encrypted connections, one to each game, with different key material and,
for the joiner, its own certificate. The confirmations cover the connection's key material and the certificate, so
a confirmation made on one connection does not match on the other: passing the messages along unchanged fails at
both ends. Making its own messages needs the secret. The connection's key material already depends on the
certificate, so covering the certificate as well is a second, independent tie of the proof to this host.

**Why guessing is the only attack, and why it is limited.** The exchange's messages say nothing about the secret to
somebody who records them, and a recording cannot be used to test guesses later (offline): each message carries
fresh randomness, and checking a guess needs a live run with the real host. A stranger who knows where the host is
can therefore test one guess per connection, no more. The host counts every try, a try that is dropped half way
(say, by a guesser who saw that the host's confirmation did not match and hung up) included:

- After **5** wrong tries on one code, counted from every address together (a relay would hide where they come
  from), the host makes a new code: a new secret and a new room part. The host sees "Code renewed (n failed tries)"
  with the new code. So a guess succeeds with at most 5 in 2^30, about 1 in 200 million, per code.
- At most 5 tries ever run against one code at the same time; more wait until one has ended.
- One address gets **3** wrong tries; then the host takes no more tries from it for 10 minutes.
- Before any of this, the host limits how many new connections one address may open (8 at once, then 12 a minute).
  A connection over the limit is refused before the exchange starts and costs the host almost nothing.

A renewed code does not touch the players already in the room: their connections were proven with the old code and
stay. The players who still want to join need the new code.

**Before both confirmations pass, the host gives nothing away.** It does not read the joiner's control messages, so
it handles no join; it sends no room state, so no player names; and it relays no positions. The joiner, for its
part, sends no confirmation and no game data (no name, no position) before it has checked the host's
confirmation.

**After the join.** The joiner keeps the fingerprint of the host's certificate, which the exchange has now proven.
If its connection drops, it comes back with that fingerprint pinned and its resume token, so it reaches the same
host even after the code was renewed, and a different host is refused. A game that hosts takes such a pinned
connection only to give a dropped player its slot back: knowing the fingerprint is not enough to join, because the
fingerprint is no secret (every game that connects sees the certificate).

**Other versions.** The exchange starts with the protocol version. A game of another version is refused with words
that say which side is older (this game, or the host), and that costs no try.

**On the same network.** A joiner who has only the room code asks the local network who hosts that room (a UDP
broadcast on port 27021 with the room part). Only the host of that room answers, with its port and nothing else; the
answer is never larger than the question. The joiner then proves the secret to it as above, so an answer from a
wrong machine only costs the joiner a refused connection.

**Games on this network.** A game opening the lobby list asks the local network once which lobby games are there (a
UDP broadcast on port 27021, the same port). A host answers only while it hosts a lobby game, and only with the
game's name, its mode, its track, how many racers are in it and how many it takes, whether it waits, counts down or
races, and whether it needs the join code: no player's name, no code, no secret. Every answer is checked before the
list shows it (the name follows the same rule as player names, an unknown mode or a number out of range drops the
answer). The answer is never larger than the question, it goes only to addresses of a local network (never to an
address on the internet, even when the port is reachable from there), and a host answers each address a few times
and then about once a second, so a flood of questions cannot turn a host into a flood of answers. Overbright's
questions are its own: the original game's LAN search uses UDP port 9999 with packets of its own, and the two never
answer each other.

**The Windows firewall.** The first time the game hosts or looks for games on the network, Windows may show
"Windows Defender Firewall has blocked some features of this app" for the game, with the boxes **Private networks**
and **Public networks** and the buttons **Allow access** and **Cancel**. Tick **Private networks** (your home or LAN
party network), leave **Public networks** unticked, and press **Allow access**. With **Cancel** other games on the
network cannot find or reach this one; you can still join others by their code with the address. Windows shows it
once; to change the answer later, open **Windows Security > Firewall & network protection > Allow an app through
firewall**. (The wording is Windows' own and can differ between Windows versions; checking it on real Windows is
tracked in #691.)

**Long codes of 0.10.0.** Codes of 39 characters (IPv4) hold the host's key fingerprint and no secret. They prove the
host, not the joiner: whoever can reach a host that takes long codes may join, as in 0.10.0. A game that hosts does
not offer long codes and takes no new player with one. The dedicated server still takes them unless started with
`--no-long-codes`; a server that should be protected by the room code's secret must use that option.

## When the host leaves

The host's game runs the room, so the room has to survive the host's game. While everybody is connected, the room
prepares for it, and when the host quits, or its game does not answer for about two seconds (a crash, a pulled
cable), another player's game can take over by itself. This does not always work: see **Limits** below.

**Who becomes the host.** The first player, in the order the players joined, that the others could reach. A player who
joined through a meeting server counts as reachable. On a local network a player is reached at its address there. A
player who joined over the internet without a meeting server cannot be reached by the others, so such a player is
passed over, and the host's own game is never the successor. The successor's game makes a new server key in advance and
every player's game keeps the key's fingerprint, so the others reconnect only to a game that holds exactly that key:
a player who only knows the room code cannot take the room over. The room code stays the same.

**What you see.** Your status line says "The host left. Carrying on without them..." and then, after a few seconds,
"The host left. *name* is hosting now." (the successor sees "The host left. You are hosting now. Code: ..." with the
room's code, which is the one to give to anybody who still wants to join). The same room, the same names and the same
other players' cars come back; the takeover is tried for up to 12 seconds. The new host's pause menu has **Online Race**
and **Let Player Back In** as the old host's had.

**In free roam** the session simply goes on.

**In the middle of a race** the others keep driving; the race does not restart. Each game keeps driving its own car,
so nobody's run is lost, and all finishers get one results list from the new host in the same order as before. What
changes:

- The old host's car is not driven any more. It shows as **left** in the results list, unless it had already finished.
- A finish that the old host had accepted before it left is shown, but marked **(flagged)**, because nobody who is
  still there can vouch for it. If its owner is still in the race, its own report settles the entry (it is
  confirmed, or replaced by the owner's value and flagged when the two disagree).
- A racer that does not come back to the new host within 30 seconds is out of the race (**left**); the race waits
  for it until then.
- The new host judges times on a clock that goes on from the old host's, so a time is the same at any frame rate.
- Players removed by the old host stay out at the new one.
- A race that counts for your career still counts: the new host's results go through your career as any other
  results do. One exception: if your game is the one that took over and nobody else came back to it (the old host
  only went quiet, which looks the same as your own connection failing), the results are of a room of your own and
  count for nothing; a line says so. If the old host said it was leaving, or somebody is back with you, they count.
- With nobody to take over, the race is over for everybody still in it: each game is back in free roam where the race
  was picked, and nothing is counted for anybody's career.

**Your career save is never at risk.** Whatever happens to the connection (the host leaves, the server stops, your
network drops or stalls) while you are in free roam, a career race, a shop or an autosave, your game stays where you
are and saves exactly as it would offline: the save is written at once on your own machine and never waits for the
network. If the room cannot carry on, the status line says why and you play on offline.

**Limits.**

- If the host closes the game (the window, or **Quit Game**) while hosting on their own PC, the game can end for
  everyone, even though another player could take it over. The others then see that the connection was lost, that the
  server stopped or, after up to about 12 seconds, that nobody took the game over in time. If you host, finish the race
  first, then leave the online game before you close the game: **Back** in the Game Room, or on the main menu **LAN**,
  **Create Game**, **Leave Game**. **Quit to Main Menu** alone does not leave it. Leaving first makes it more likely that the
  others can play on, but it is not certain. If it has happened, make a new game to play on. Games on a lobby server are
  not affected.
- The room must be ready: the host's game gives the others a moment (under a second) to confirm the successor when it
  quits. A player who joined only a moment before the host left may not have the successor's key yet; if the
  room has no successor, the session ends for everybody as before and the status line says **Failed: ...** with the
  reason.
- If the successor cannot be found or does not answer, the others see **Failed: nobody took the game over in time**
  after 12 seconds (or **the host left and no other player could take the game over**).
- Over the internet this needs a **meeting server**: a player without one is on the local network's address only, which
  players elsewhere cannot reach, so the session cannot move to that player. The game does not open a port for it.
- The new host prepares a successor of its own in the same way. Leaving a second time before that preparation has
  finished ends the session; this was not tested with a second handover.
- Racers who do not come back to the new host within 30 seconds are out of a race.
- A player who is only slow to answer, not gone, can cause a split: the successor may start a room that nobody else
  joins while the others stay on the old host.

## Drag online

A Drag race online runs as the offline drag does: each player is on a lane of the track's own grid and the start is
the usual start scene and countdown (the original has no staging or false-start rule of its own, so none is added).
Each game drives its own car on its own lane, with no rival and no traffic; the others show as cars on their lanes.

- **Results.** Times, lowest first, in the one results list every game shows. A player whose engine blows or whose
  car is totaled is out of the race: that game tells the room, the player's screen says **Did not finish - waiting
  for the others**, and the list shows **did not finish**, with no time, after the finishers. A player who left the
  room or never loaded the race is listed as **left**, also after the finishers.
- **Checked as every race is**: a time shorter than the track can be driven, or longer than the clock has run, is
  refused and flagged ([Fair play](#fair-play)).
- The live order at the top left shows your place (without a lap, a drag has none), as in the other timed races.

## The Servers screen

With Online play on, **Online** in the main menu opens **Servers**, your own list of servers, in the list look of the
game's lobby. The game ships no server and no list. The list is the one the launcher keeps ([Verified play](#verified-play-servers-and-your-key)).

- **Add server** opens a box for the address (`IP` or `IP:PORT`; typing, paste with Ctrl+V and the on-screen keys). Leave
  the port out and the game's default, 27020, is meant: `203.0.113.5` is `203.0.113.5:27020`. An IPv6 address may be
  written `[2001:db8::1]`, `[2001:db8::1]:27040` or, without brackets, `2001:db8::1` (a bare IPv6 address is always read
  as an address with the default port, never as address and port). A usable address is kept in one form (`IP:PORT`
  in the file, so a server saved as `203.0.113.5:27020` and one typed as `203.0.113.5` are the same entry) and shown
  without `:27020` in the list and in messages; another port is shown. A name, a zero port, an address already
  listed and a seventh server are refused with the reason. Adding never connects, and a list from a server or a file is never taken in silently.
- **Remove** asks first, then forgets the address and its pin.
- **Refresh** asks every listed server once: whether it is there, its name, how many players it has, how long it took and
  whether it speaks this game's online version (**OK** or **Other version**). While a server is asked its row says **Asking ...**; one that does not answer says
  **No answer**, and **-** is a server you have not asked yet. Nothing else asks a listed server anything.
- **Connect** (or Accept on a row) goes on to the server's key check and Choose profile. A server that Refresh found on another
  version says which side needs the update instead; one you did not ask is asked its version by Connect itself. The server you connected to last is preselected when the list opens, and
  Back from the connect steps returns to the list.
- With Online play off the Online tab is the original's connect and account-login screens.

## Verified play: servers and your key

The launcher's Online tab › **Servers & keys: Time Trials** (the **Verified play** switch) is for a server that keeps your time-trial runs and
checks them. It is off by default. With it off (or Online play off) the launcher makes no key, reads no key file and
opens no connection, and the game is told no server.

- **Add a server** by its address (`IP` for the default port 27020, or `IP:PORT`, for example `203.0.113.5:27040`; the
  same forms as the game's Add server). The game holds no server address of its
  own: only the ones you list are used (up to six). Adding opens no connection. An address is an IP address with an
  optional port; names are not taken (a name would need a lookup). The same server written two ways (for example an IPv4
  address carried in IPv6) is kept once, port 0, "all addresses", broadcast and multicast addresses are refused, and
  the list is kept as plain `server` lines in `online.txt`. A list entry that cannot be used is skipped when the file is
  read; the rest stays.
- **Refresh** is the only thing that asks a listed server anything on its own: once per row, one small question that
  says whether the server is there and which online version it speaks. It sends no name, key or join. Nothing else
  (opening the page, adding, removing, starting the game) contacts a listed server, so your address reaches a server
  only when you press Test or Refresh yourself. Test is your own action: it connects and signs in.
- **Test** connects, makes your key for that server if this is the first use, signs in and says plainly how it went
  (signed in and new there, signed in and known, no answer, the server refused and why).
- **The server's fingerprint** (the first 16 bytes of its certificate's SHA-256, in groups of four) is pinned the first
  time you test it. Compare it with the fingerprint the operator's `ob-server` prints. If a later test finds another
  certificate, the page warns and signs nothing in; **Trust the new one** pins it (your key for it is then new, since
  keys belong to a server's certificate), **Keep the old one** leaves the pin as it was.
- **Your key**: one Ed25519 key per server, made on this computer and kept in the `online-keys` folder inside
  Overbright's own folder (readable by you only). The page shows its short fingerprint, for example `3f2a-9c01-77de-4b10`,
  which you can read out to an operator so they know who you are. The key itself never leaves your computer.
- **Export key** writes a copy to your home folder after you confirm; anyone who gets that file can sign in as you on that
  server, so keep it private. **Delete key** removes it after you confirm and cannot be undone: the server would know
  you as a new player. **Remove server** forgets the address and its pin and leaves any key in place.

## Connecting to a server from the Online tab: its key and your profile

With Online play on, **Connect** on a server of your list in the game's Online tab goes through two short steps before
the Server Lobby. With Online play off the Online tab is the original's and none of this happens.

- **The server's key.** The game asks the server once for its key and compares it with the one pinned for that server
  (the fingerprint the launcher's page shows). The first time, the key is pinned. If the server shows **another key**,
  the game stops at a question that names both fingerprints: **Connect anyway** pins the new key and goes on, **Back**
  (focused, and what the Back key does) returns to the server list and changes nothing. Its operator may have renewed
  the key; then your key there is new and your old runs stay under the old one. Or something else answers at that
  address: connect only if the operator told you. A key you pin this way is the one the launcher's page shows next
  time; a key you trust on the page later wins.
- **Choose profile.** Pick the career profile you bring, from the same list Load shows. A profile brings your name, car
  and colour; money, owned cars and upgrades stay on your computer. The step is skipped when you have one profile, or
  when the profile you brought to this server last time is still there. Picking a profile other than the loaded one
  asks the original's load question first ("loss of any unsaved changes"); No returns to the list.
- **Your key there.** Once both are settled, the game reads or makes your key for this server and shows its short
  fingerprint (for example `3f2a-9c01-77de-4b10`), which you can read out to the operator.

The game remembers the server you connected to last and the profile you brought to each server in
`online-choices.txt` beside `online.txt` (readable by you only; addresses, key hashes and profile names, no secret).

## In the Server Lobby: chat, friends and invitations

The Server Lobby (a server that has one) shows the open lobbies and the players on the server. Under the list is a chat
box for the players in the Server Lobby: press **Tab** (or the pad's top button, or click the box) and type, **Enter**
sends, **Esc** leaves the box; **Page Up / Page Down** and the mouse wheel scroll it. The box is the Game Room's. Nothing
you type is kept by the server, and the lines of other players are cleaned before they are drawn. The lobby has no host to
silence a player: on the players page, **Button3** (or **.**) on a row hides that player's lines for you only; press it again to
show them.

On the **Players** page the buttons are **Join friend**, which joins the lobby the selected player is in, and **Invite**,
which asks the selected player into a lobby you make next (the game asks, then Create lobby's screens follow; the invitation
goes out as soon as your lobby is open). An invitation arrives as a question over the screen ("NAME invites you to GAME")
with **Accept** and **Decline** (it opens on Decline, and Back declines); while it is open the sender's row says **Invited
you**. A lobby with a join code takes you when you accept an invitation to it. A lobby that closed, is full or is locked
says so in a short message ("NAME's lobby is full", "NAME's lobby is locked. Ask NAME to invite you."), and an invitation
that ran out says so; you stay in the Server Lobby. With Online play off none of this exists.

## What a verified-play server gets and keeps

The first time you open **Time Trials** the game shows two dialogs before it connects to anything: what it sends (your
display name, the key it made on your PC for that server, the runs you submit and, while you drive a trial, its
controls as you drive; no e-mail, no account, no game files) and what a server keeps (your key, name and runs; the operator can also see your address while you connect).
From the Online Main Menu the game first asks the server you are on whether it has challenges at all (nothing of yours is
sent for that) and shows the two dialogs only when it has.
**Continue** shows the second dialog and **I agree** goes on to the list; **Not now** on either goes back and asks again next time. Your answer is kept in a small file
(`online-notice-2`; a notice whose meaning changed asks again) in Overbright's own folder; delete it to see the notice again. With Online or verified play off,
none of this appears and nothing is read or sent.

The operator is responsible for the data on their server. To get a copy of it or have it deleted, send the operator the
fingerprint of your key (the Online page shows it); deleting your key on your PC does not delete what the server holds.
Operators: [what a server holds](../server-privacy.md).

## Time trials on a verified-play server

With Online and **Verified play** on and a server listed, Quick Race's mode strip gets one more entry after Free Run:
**Time Trials**. With either off the strip is the original's seven, nothing opens a connection and no key is read.

1. **Time Trials** asks the first server of your list for its trials and shows them as a strip, the daily run first.
   Each entry is a route, its direction and a car class ("Bayview Speedway Track 1, class 3"); any car of that class may
   drive it. The pad, keyboard and mouse move through it as through every Quick Race strip; Back goes one screen back.
2. A trial offers **Race this trial** and **Board and ghosts**.
3. **Race this trial** lists the cars of its class. Picking one asks the server for an attempt (a one-use token), then
   loads the trial: one lap on the track's route, your car stock, no opponents, no traffic, no start scene, the game's
   own weather and time of day, and the same driving options for everybody: Normal difficulty, Automatic gearbox and
   Stability Control off. Your own options are not changed, and a loaded career is left alone and handed back afterwards.
4. The race is recorded as a run file (every tick's controls, positions and state hash, with the attempt's token in its
   header). While you drive, the game also sends your controls to the server as they happen (in the background: a slow
   or broken connection never holds up the race). At the finish the run is sent to the server, which drives the same
   inputs again on its own copy of the game. A plain-words dialog says the result: **"Your time 0:48.866 is on the
   board, witnessed and verified"**, **"... verified"** with the reason it is not witnessed (for example the game was
   paused, or the connection dropped for longer than about 3 seconds), or why the server did not
   accept it (for example a run that differs from the re-drive, or one that is not finished). Restart in the pause menu
   asks for a new attempt on the same trial and car.
5. **Board and ghosts** lists the trial's board: place, name, time and the mark (**verified**: re-driven after you
   recorded it; **witnessed**: also, its controls reached the server while you drove, in step with the server's
   clock, which rules out a run driven with the game slowed down; see [what the marks do not prove](#what-verified-and-witnessed-do-not-prove)), your own row
   marked "(you)" and selected. Picking a row downloads that run's ghost (your best, the row above you, a friend's); you
   then pick a car and race with the ghost alongside as a see-through car. It only shows where that run was at each
   moment of the race clock, so it is the same at any frame rate and takes no part in the race (no contact).

Trials are driven under a verified session's rules: the world runs on the game's own fixed ticks whatever your frame rate
is (30, 60, 120 or 200 fps record the same kind of run and verify alike), and a frame so slow that time would be
dropped marks the run as not verifiable. **Keyboard Steering** and the hydraulics option change what the controls do, so
a trial will not start with either on (the game says so). The server's view of a run is its own re-drive, so the time on
the board is the server's, never the one the game showed.

### Challenges and Rankings in the Online tab

With Online play on, a server you entered from the Online tab that keeps verified runs ([running a server](../running-a-server.md))
also shows two items on the **Online Main Menu** strip, before Options: **Challenges** and **Rankings**. They are the
same trials, runs and boards as above, reached from the server you are on, with the key and the profile name the Online
tab already made for it (the first use shows the same privacy notice).

- **Challenges** lists that server's trials, the daily run first: the Time Trials screens above (Race this trial, Board
  and ghosts). Back returns here, and so does Quit from a trial.
- **Rankings** lists the same trials as a strip; picking one opens its board in the original's Rankings screen: the rank,
  the name, the time and how the server checked the run (**verified** or **witnessed**), ten rows at a time with the
  scroll bar for more, your own row in the menus' highlight colour. The line under the table says **"This server only,
  not verified worldwide"**: a board is that server's own, and another server has its own. Back returns to the strip.
- Quick Race's own Time Trials entry stays the launcher's verified-play list; the Online tab's server does not add one.

With Online play off the Online tab is the original's and neither item exists.

### What verified and witnessed do not prove

- **Verified** means: the server drove your recorded controls again on its own copy of the game and got the same run
  and the same time. It proves the time is what those controls produce in that car on that route, under the game's own
  physics, at any frame rate. It does not prove who or what made the controls. A run edited by hand, or a time typed
  in, does not re-drive to the same result and is refused; a run made by a program (a bot, a tool-assisted run) does.
- **Witnessed** means: on top of that, the controls reached the server while they were driven, in step with the
  server's clock, and are the ones submitted. It rules out the cheap way to make a hard time, driving the game in slow
  motion (or pausing it) and submitting the result afterwards: such a run is still **verified** but never
  **witnessed**.
- **The limit.** A run driven in advance, in slow motion, and then played back live, input by input, at normal speed
  while the game talks to the server looks like an honest run to the server and can be marked **witnessed**. The mark
  shows the controls came in real time, not that a person made them just then. So treat a time on a board as "this
  driving produces this time", not as proof of a human at a pad. An operator can ban a key that does this
  ([Running a verified-play server](../running-a-server.md#players-data-export-delete-ban)).
- A short break in the connection (up to about three seconds, in all) does not cost the mark; a long one, a paused game
  or a game that fell far behind does, and the dialog says why.

## Fair play

Online races are checked by the room's server, never by banning anybody. It looks at the positions and finish times
the games send: a jump across the map, a speed no car reaches, too many resets or a time shorter than the track can
be driven. A result that fails is marked **(flagged)** in the results list, and after repeated flagged results in one
session (three by default) the server removes that player from the room. The host can let the player back in from the pause menu
(**Let Player Back In**). A player who is busy when a race is picked (in a
career race, a shop, the garage or a scene) is never pulled into it: that game sits the race out and joins the
next one from free roam. Each game tells the room what its player is doing, so the room's race does not wait for a
busy player, the others are told who sat out and why, and the results list only the players who raced.

On a server that runs a shared world, the server checks every position before the others see it: a car that jumps
across the map, drives faster than its model can or sends controls no game sends is not shown, and after repeated
flags (three by default) the player is taken out of the world for 10 minutes. The world asks your game for your
player key when you enter; the server's operator can ban a key or take it off the server for a while, and you are told
which ("this server's operator banned your key", "removed by the server; you can come back in 10 min"). The server
only knows your name, your car's model and its colour: your money, cars and upgrades stay on your machine, and a car
the server's copy of the game does not let a player own is refused ("that server does not let players drive this
car"). Operators can also refuse names with words they list. Everything is checked on the server, nothing on your
game; how it works is in [Running ob-server, Trust model](../developing/ob-server.md#trust-model-and-moderation-760).

## Good to know

- A join gets the time a poor connection needs: a slow or lossy link that keeps making progress is given up to 30
  seconds to get in, and a host that does not answer at all is given up on after a few seconds with "could not reach the
  host: no answer".
- One room per host, up to eight players (the host counts as one): a race grid has eight slots. A ninth player is told
  "the room is full (8 players at most)". One address also gets at most 8 connections and 8 new handshakes at once,
  which only matters when many players share one public address.
- A game that has not been joined by anybody else has nobody to take over: when the host leaves a room of one,
  the session simply ends.
- All players need a release with the same online protocol (0.15, 0.16 and 0.17 speak version 6, 0.14 spoke 5, 0.13 spoke 4); a game
  with another one is refused with a message that says which side is older and needs the update.
- Behind routers that change the port for each destination (symmetric routers) or a provider that shares one
  public address among many customers (carrier-grade NAT), hole punching cannot work. Those players are carried by
  the meeting server's relay, still encrypted end to end; with **Relay as a last resort** off they cannot join.
  Your group's meeting server needs the relay switched on for that.
- If you can run neither a meeting server nor open a port, forward UDP port 27020 by hand as above.

## Drift online

A Drift race is scored as in the single-player game: each game works out its own drift points with the game's own
scoring (the same rules, so a drift is worth the same online as offline), the race ends for you when you finish your
laps (a Drift track that has laps lets the host set them), and the results list orders everybody by score, highest
first. The scoring runs on the game's fixed 1/60 s step, so the score does not depend on your frame rate.

- **While you race**, the top left says **Drift** and your lap. There is no live order: the others' scores are
  shown only in the results, and your own score shows as **Your score N - waiting for the others** when you finish.
- **The results list** is headed **Race results - score not checked** and shows each player's **points**.
- **What is checked.** The score cannot be checked from outside your game: the server does not see your inputs,
  only your car's position. It holds every reported score to a ceiling: no score above what the original's scoring
  can earn in the time since the green is accepted, and a score above it is refused and flagged like an impossible
  time. A score under the ceiling is taken as reported, which is what **score not checked** says. Play Drift with
  people you would trust with a time too.

### A Drift event online has no computer rivals

A **Drift** career event online counts like any other counted race, but it is ranked differently from the same event
offline, and you should know before you count on it:

- Offline, a Drift event is placed against the computer's rivals' drift scores (and on a downhill track against fixed
  score targets). Online there are **only the people in the room**: no computer rival is loaded and nobody is "beaten"
  that was not there.
- The place is by score, highest first, among the human finishers that the server did not flag. The winning margin that
  sets the reputation comes from the first two of those scores, as the offline event takes it from its first two.
- So a score that wins offline can come second online, and a score that would lose offline can win online, because the
  field is different. With two players, whoever scores more takes the event. Alone at the line you are first.
- The game's own drift scoring is the same in both and runs on the game's 1/60 s step. As for every Drift race, the server
  cannot check a score beyond a ceiling ([What is checked](#drift-online)): play counted Drift events with people you
  would trust with a time too.

A **Drag** career event is one run ranked by time, like the other timed events.

## What is not there yet (#616)

- Outrun races online are not planned yet: #616.
- On the LAN tab's list (the games on your own network) every game asks for its join code, open or not. Quick match
  and a chat panel on that list: #777.
- Nothing counts for your career in a server's shared world or in a challenge: only a race the host of a room picked
  with the **Career** entry can count ([Your career online](#your-career-online)).
- More than eight players in a race: a race grid has eight slots. The shared world holds many more players than that
  (64 unless its operator sets another number, measured with 256: #793).
- Time trials with several servers at once: the game asks the first server of your list; choosing among the listed
  ones comes later (#616). The trials, the daily run, boards and ghosts of the server you entered are in the Online tab
  ([Challenges and Rankings](#challenges-and-rankings-in-the-online-tab)). Free-roam runs are not verified.
- No collisions between players, no spectating, no voice chat, no shared traffic outside a server's shared world
  and no PCP or IPv6 port opening: #616.

## When something does not work

- **The others cannot connect**: check that the host's game is running and in free roam, that UDP port 27020 is
  open in the host's firewall, and, over the internet, that the router forwards it and the code was made with
  the public address.
- **Failed: the meeting server did not answer**: the address in **Meeting server** is wrong, the server is down or a
  firewall blocks UDP to it. Ask whoever runs it, and check the address (a missing port means 27020; use `IP:PORT` when the server listens elsewhere).
- **Failed: the meeting server knows no such room**: the host has not started its game yet, has left, or used another
  meeting server. The host gives a new room code every game.
- **Failed: the host could not be reached directly or by punching, and no relay is set**: your routers could not be
  punched and the relay switch is off, or the meeting server has no relay. Switch **Relay as a last resort** on, or
  ask the host to forward a port.
- **The meeting server is an IP address**: the field takes `IP` (port 27020) or `IP:PORT`; host names are not accepted.
- **"the join code has a typo"**: copy the code again; it is checked for typing errors.
- **"the code is wrong"**: the secret was wrong (a typo the check did not catch), the host started a new game since,
  or somebody tried too many wrong codes and the host's game made a new one. Ask the host for the current code.
- **"the host is not taking tries from here right now"**: three wrong codes came from your address; the message says
  how long to wait (ten minutes after the last wrong try). Then use the host's current code.
- **"This game is older than the host"** or **"The host is older than this game"** (from 0.13 on; older releases
  say "the host runs another Overbright version"): the two releases speak different online versions; the older side updates.
- **"no game with this room code is hosting on this network"**: the host is not on the same network, or its game is
  not running yet. Use the code with the address.
- **Paste does nothing**: the page says why. Type the code, or install `wl-clipboard` (Wayland) or `xclip` (X11).
- **Failed: nobody took the game over in time** or **the host left and no other player could take the game over**:
  the host left and the room could not move to another game (see [Limits](#when-the-host-leaves) above). Join a
  new game with the new host's code.
- **"The connection has been lost"** or, in free roam, **"the server stopped"**: the host may have closed the game while
  hosting, which can end it for everyone. Make a new game to play on. How the host leaves without this is under
  [Limits](#when-the-host-leaves) above.
- **The status line says "The host left. Carrying on without them..." and stays there**: the takeover is tried
  for 12 seconds; then the line says who hosts now or that it failed.
- **A result is marked "(flagged)"**: the server doubts it. After a handover that is the old host's finish, which
  nobody present can vouch for; otherwise see [Fair play](#fair-play).
- **"could not reach the host: no answer"**: nothing answered within a few seconds. Check the code, that the host's game
  is running and that its UDP port is reachable.
- **Name taken**: pick another name; each name in a room is used once.
- A log of the session is in the game's log file ([where Overbright keeps its files](platform-dirs.md)).
  Attach it to a bug report ([troubleshooting](../troubleshooting.md)).

## For developers

- The host handover is `crates/ob-server/src/{handover,failover,race_carry}.rs` and the game's `Net::begin_failover`
  (`online_net.rs`); see [Running ob-server](../developing/ob-server.md#host-handover-prepared-718).
- Crates: `crates/ob-net-proto` (the messages and their checks), `crates/ob-net` (the transport: QUIC with a
  self-signed certificate, room and join codes (`code.rs`) with the secret exchange and the try counting of
  `pake.rs`, LAN discovery by room part, clock sync), `crates/ob-server` (rooms, the pose relay and the
  sprint race flow; a library the hosting game runs in-process, and the `ob-server` program, see
  [Running ob-server](../developing/ob-server.md)), `crates/ob-presence` (the remote cars' interpolation).
- In the game: `crates/ob-game/src/online_net.rs` (the adapter between the transport and the game),
  `online_presence.rs` (the other players' cars, render-only), `online_tyres.rs` (what their tyres do, worked out from
  their poses: nothing of it is sent), `online_spawn.rs` (the free spots beside the shared world's start), `online_race.rs` (the race flow: pick, load, grid slot, held start, live order, finish).
- What others see (#785): each pose carries its sender's activity (`Pose::activity`, handed to `ob_presence` as
  `PoseSample::activity` with the pose, so a drawn pose always has the activity of its own epoch). `online_presence`'s
  `seen_as` turns it into the tag and the hidden car; `RemoteCars::step_at` shows nobody during the local player's own
  career race (`online_doing() == CareerRace`). The sender bumps the epoch on an activity change and on any place its
  speed could not have reached since the last pose (2 m of slack; in the room's own race the old 20 m rule, since the
  server counts every epoch change as a reset). Tests: `ob-presence`
  `a_jump_snaps_and_never_glides_at_any_frame_rate`, the game's
  `each_activity_is_tagged_hidden_in_shops_and_scenes_and_nobody_shows_in_the_own_race`,
  `a_jump_reaches_the_other_player_as_a_snap_never_a_glide` (loopback) and the #784 equivalence test, which also
  counts remote draws in the career race (zero) and in free roam. Shot: `online_tags` (in the resolution matrix).
- Tuned cars (#791): `online_look.rs` turns the car the game builds for the player (`player_car`: the parts by slot and
  the fitted performance parts) into a `CarLook` (`encode`; add-on parts and slots past the table are left out) and a
  received look into a `Fit` (`fit_of`: parts the part table has for that car and slot, the stock part for the rest). `Net::set_look` sends
  it (checked every 15 ticks, sent at most every 60) and `feed_look` hands the others' to `ob_presence`
  (`Feed::Look`). `online_presence` builds each remote car with `Car::load_tuned` from the fit (`resolve_looks`,
  `load_model`), keeps models by the car's name and a hash of the fit, and draws the previous model until the new one
  has loaded (`settle`). Protocol: [the room protocol](../developing/room-protocol.md#tuned-cars-version-6-the-car_look-feature-bit-791).
  Tests: `crates/ob-server/tests/look.rs`, `looks_are_capped_validated_and_fit_a_frame` (ob-net-proto fuzz),
  the game's `a_look_reaches_the_other_players_feed_for_its_car_only` (loopback),
  `an_unknown_or_add_on_part_falls_back_to_the_stock_part` and `the_car_built_from_a_look_is_the_car_built_locally`.
  Shot and image check: `online_look` and `scripts/checks/online_look_shot.sh` (the same tuned car drawn from the wire,
  from a local build and as a stock car; the first two must be the same picture).
- Meeting server and status: the launcher passes `OVERBRIGHT_ONLINE_RENDEZVOUS=IP:PORT` (only when the field is filled; the launcher writes the full form, the game also takes `IP`),
  `OVERBRIGHT_ONLINE_RELAY=off` (only with a meeting server and the relay switch off; unset means allowed) and
  `OVERBRIGHT_ONLINE_CONNECTION=FILE`. The game keeps `ob_net::ConnStatus` (`crates/ob-net/src/status.rs`: phase, route,
  port mapped, registered, reason, ping, players, room code) in that file; the launcher, the game's status line and the
  test network's reports (`status=`, `route=`) all read it, so there is one state for every entry that starts or shows
  a session. Reading or writing it opens no socket.
- Port mapping (`crates/ob-net/src/portmap.rs`, no extra dependency: NAT-PMP is one UDP datagram and UPnP an SSDP search plus
  three SOAP calls): only a host with `OVERBRIGHT_ONLINE_PORTMAP` set (`on`, `upnp`, `natpmp`; the launcher sets `on`) asks the
  router. The result goes to the log, to stdout (`online: port mapping: ...`) and to the file named by
  `OVERBRIGHT_ONLINE_STATUS`, which the launcher's page reads. Every socket it opens is counted by `ob_net::network_attempts()`.
- Off by default: the game makes a connection only when the launcher passes `OVERBRIGHT_ONLINE_HOST` or
  `OVERBRIGHT_ONLINE_JOIN`, which it does only with **Online play** on. The tests
  `online_off_makes_no_network_attempt` and `a_game_without_online_ticks_without_a_network_attempt` count
  socket attempts; the launcher's `off_by_default_and_the_game_is_told_nothing` checks the environment.
- The held start is released by simulation ticks, counted from the moment the tick that learned the go time
  stands for (the clock less the time the tick clock has not given the world yet, so a slow frame does not start
  the race early). The green falls on the same tick at every display rate
  (`the_online_sprint_starts_the_same_at_30_60_120_and_200_fps` and its circuit, URL, Street X and drag twins, which
  also stall the game as the go time arrives). The server refuses a finish time longer than its own clock has run since the go time, plus a drift
  allowance.
- `scripts/checks/online_two_hosts.sh` races games on a test network of containers and simulated routers over real UDP (docs/developing/online-test-network.md).
