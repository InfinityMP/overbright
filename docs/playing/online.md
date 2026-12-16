# Online play (experimental)

Two or more players drive in the same free roam and race each other in a sprint, on a local network or over
the internet. One player hosts the game; the others join it with a join code.

Online play is **experimental** and **off by default**. With it off, Overbright opens no network connection,
writes no online files and the game plays exactly as without this feature. It is not part of the original game
(see [Differences from the original game](native-deviations.md)).

## What you get

- The other players' cars in your free roam, with their name above the car, their lights and engine sound, and
  a dot on the minimap. They pass through your car: there are no collisions between players.
- A **sprint race** between you. The host picks a sprint, every game loads it, and the race starts at the same
  moment for everybody after the usual start scene and countdown. Each game drives its own race (no AI rivals,
  no traffic); the others show as cars on the track. After the finish you go back to free roam and the results
  list shows everybody's time.
- The start and the finish are the same at any frame rate: a player at 30 fps and one at 200 fps get the green
  at the same moment, to within one 1/60 s step of the game.

## Before you start

- Every player needs Overbright of the same release and their own copy of the game.
- Pick one player as the **host**. The host's computer runs the game's server inside the game, so it must stay
  in the game while others play.
- The host's computer must be reachable on **UDP port 27020**:
  - **Same local network** (home, LAN party): nothing to set up on the router. If the host's computer has a
    firewall, allow incoming UDP on port 27020 for Overbright (on Windows, answer **Allow** when Windows asks
    the first time the game hosts).
  - **Over the internet**: forward UDP port 27020 on the host's router to the host's computer, and allow it in
    the host's firewall. The host types their public address in the launcher (see below).

The connection is encrypted. The join code carries the fingerprint of the host's key, so a game only connects
to the host whose code it was given.

## Host a game

1. Start the launcher and open **Settings → Advanced → Online (experimental)**.
2. Switch **Online play** on.
3. Type **Your name** (up to 24 characters).
4. Set **Mode** to **Host a game**.
5. **Address others use**: leave it empty on a local network (the launcher uses this computer's local
   address). For the internet, type your public IP address.
6. The page shows the **Join code**. Press **Copy** and send the code to the other players. The code stays the
   same next time, as long as the address does not change.
7. Press **Play**. The game starts and hosts.
8. Start free roam. When the others are in, open the pause menu in free roam and pick **Online Sprint**, then
   the sprint track.

## Join a game

1. Start the launcher and open **Settings → Advanced → Online (experimental)**.
2. Switch **Online play** on and type **Your name**. Names must differ from the other players' names.
3. Set **Mode** to **Join a game**.
4. Paste the host's code into **Join code** (the **Paste** button takes it from the clipboard). The page says
   when the code has a typo.
5. Press **Play**, then start free roam. You see the host and the other players there. When the host picks a
   sprint, your game loads it and the race starts on its own.

To play offline again, switch **Online play** off on the same page.

## What is not there yet (#616)

- One room per host, up to eight players. No server list and no matchmaking: players share the join code.
- No connection through routers without a forwarded port (no NAT traversal or relay).
- Only sprint races online. Circuit, drift, drag, street X, URL and outrun races and the career are offline.
- No collisions between players, and no text or voice chat in the game.
- All players need a release with the same online protocol; a game with another one is refused with a
  message.
- If the host leaves, the session ends for everybody.

## When something does not work

- **The others cannot connect**: check that the host's game is running and in free roam, that UDP port 27020 is
  open in the host's firewall, and, over the internet, that the router forwards it and the code was made with
  the public address.
- **"the join code has a typo"**: copy the code again; it is checked for typing errors.
- **Name taken**: pick another name; each name in a room is used once.
- A log of the session is in the game's log file ([where Overbright keeps its files](platform-dirs.md)).
  Attach it to a bug report ([troubleshooting](../troubleshooting.md)).

## For developers

- Crates: `crates/ob-net-proto` (the messages and their checks), `crates/ob-net` (the transport: QUIC with a
  pinned self-signed certificate, join codes, clock sync), `crates/ob-server` (rooms, the pose relay and the
  sprint race flow; a library the hosting game runs in-process, and the `ob-server` program, see
  [Running ob-server](../developing/ob-server.md)), `crates/ob-presence` (the remote cars' interpolation).
- In the game: `src/bin/game/online_net.rs` (the adapter between the transport and the game),
  `online_presence.rs` (the other players' cars, render-only), `online_sprint.rs` (the sprint flow).
- Off by default: the game makes a connection only when the launcher passes `OVERBRIGHT_ONLINE_HOST` or
  `OVERBRIGHT_ONLINE_JOIN`, which it does only with **Online play** on. The tests
  `online_off_makes_no_network_attempt` and `a_game_without_online_ticks_without_a_network_attempt` count
  socket attempts; the launcher's `off_by_default_and_the_game_is_told_nothing` checks the environment.
- The held start is released by simulation ticks, counted from the moment the tick that learned the go time
  stands for (the clock less the time the tick clock has not given the world yet, so a slow frame does not start
  the race early). The green falls on the same tick at every display rate
  (`the_online_sprint_starts_the_same_at_30_60_120_and_200_fps`, which also stalls the game as the go time
  arrives). The server refuses a finish time longer than its own clock has run since the go time, plus a drift
  allowance.
- `scripts/checks/online_two_hosts.sh` races games on a test network of containers and simulated routers over real UDP (docs/developing/online-test-network.md).
