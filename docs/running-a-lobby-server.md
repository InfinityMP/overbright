# Running a lobby and world server

For anyone who wants a server for lobby games, a shared free roam or both: a friend group, a community, a club. The
server keeps rooms in memory, relays the players' traffic, keeps the clock the race times come from and checks what
players report. It is optional: the project **runs no server and endorses none**, the game ships no server address and
no list, and players type the address of the server they want: the IP alone when the server uses the default port 27020 (the start log's "players type this" line shows exactly what to type), `IP:PORT` for another port.

**You run it, so what it holds is yours.** Overbright supplies the program and this guide and cannot see your server.
Tell your players what you keep (below: almost nothing) and keep the server up to date. Time trials, a daily run and
their boards can run in the same process, on the same address ([below](#challenges-and-rankings-on-the-same-address)),
or on their own in [the verified-play server](running-a-server.md); its set-up (user, folders, unit file, container) is
the same, and this page says only what differs. The options one by one are in
[ob-server.md](developing/ob-server.md); the messages in [the room protocol](developing/room-protocol.md). For a short-lived server for testing a build with
friends (a pinned build, a smoke case, a wipe) see [running a test server](testing-an-online-test-server.md).

Challenges and Rankings in the Online tab (a daily run, time trials and their boards) can run in the same process and on
the same address when you give the server a `store` ([below](#challenges-and-rankings-on-the-same-address)); without one
a lobby or world server offers none, and the Online tab tells the player so.

## What you need

- A Linux machine you control (a small VPS is enough: one core and 512 MB of memory carry a few rooms; the shared world's
  size is yours to judge, see [the measure](developing/online-test-network.md#the-shared-world-measure-759)) with **one
  UDP port** open. The server speaks QUIC, which is UDP only.
- The `ob-server` program of the same Overbright version your players run. The release packages hold the game, not the
  server: build it from the source of that version (`cargo build --release --locked -p ob-server` at its tag, which makes
  `target/release/ob-server`), or run the [container](#set-up-in-a-container) image, which builds it for you.
- Optionally **your own copy of Need for Speed Underground 2** (version 1.2) on that machine, for the track checks
  (`game-dir`: a time shorter than the track can be driven is refused). Nothing of it is sent to players. Without it the
  server still works and says so at its start ([the server's game data](developing/operator-data.md)).

## The config file

Everything is in one file, `ob-server.conf`: lines of `name = value`, where the names are the command-line options
without the dashes, `#` for comments, and a switch written alone (`world`) or as `world = on` / `world = off`. The
annotated sample, with every setting and its default, is `deploy/server/ob-server-lobby.conf` in the source.

```
port = 27020
advertise = 203.0.113.7
identity = /var/lib/ob-server/server.id
name = My server
game-rooms
world
hub
max-players = 64
chat-ban-file = /etc/ob-server/bans.txt
```

`ob-server --config /etc/ob-server/ob-server.conf` starts the server with it. An option on the command line wins over
the file. The file is read once, at the start. A mistake is a plain error with the line (`line 3: unknown setting
'wrold'`) and the server does not start; `ob-server --config FILE --check-config` reads everything, prints what would
run and stops, without opening a port:

```
players: at most 64 at once, 8 in a room
server-info query: on; typed chat: on; player challenges: on
chat: 4 lines per 8 s per player; 0 key(s) banned from chat
join code tries: 3 per address (10 minute lockout), 8 connections open per address, 8 handshakes in a burst then 12 a minute
game rooms: on, 16 at most, 2 per address; 5 wrong game codes lock an address out for 10 minutes
shared world: on, 64 players per instance, 4 instances at most
config: ok
```

| Setting | Default | What it does |
|---|---|---|
| `port`, `bind`, `advertise` | 27020, 0.0.0.0, the bind address | Where it listens, and the address the join code names (set `advertise` to the address players reach you at). |
| `identity` | none | Keeps the server's key and certificate and the room code (`FILE.secret`) across restarts. Without it every start makes new ones. |
| `name` | none | The name the players' Servers screen shows (up to 24 characters). Nothing else about you is told. |
| `game-rooms`, `max-games`, `rooms-per-address` | off, 16, 2 | Lobby games that hosts create here, each with a join code the server makes; the most rooms at once, the most one address may hold. |
| `world`, `world-capacity`, `world-instances`, `world-pose-cap`, `traffic` | off, 64, 4, 240, shared | The shared free roam, its players per instance, its instances, the most poses a second one player is sent (nearest players first; 0 for no cap), and how traffic cars are shared: `shared` (the same cars for all), `ghost` (shared, but cars go through each other) or `local` (each player its own, as offline). |
| `pose-batch-ms` | 20 | How long the position of a car more than 1 km away in the world may wait to leave together with others for the same player (0 to 200). Nearer cars and races are never held. Raise it to send fewer datagrams on a crowded server, 0 to send each at once. |
| `hub` | off | The Server Lobby: players see who is on the server and what each is doing (in the lobby, in a game, racing, in the world), the lobby games pushed to them, and invites into lobby games. |
| `max-players`, `room-capacity`, `countdown` | 64 plus the world's seats, 8, 14 | The players at once (rooms and world together), the players in a room (8 is the most), seconds from "everyone ready" to the green. Without `max-players` the world's seats (`world-capacity` times `world-instances`) are added to the 64; a value you give is kept, and the server warns at its start when it is below the world's seats. |
| `no-chat`, `chat-burst`, `chat-window-secs` | off, 4, 8 | Typed chat off; lines one player may send per window. |
| `no-challenges` | off | Offer no player challenges between players in the lobby or the world (a switch like `no-chat`: alone or `no-challenges = on`). `--check-config` shows `player challenges: on` or `off`. |
| `chat-ban-file`, `chat-ban` | none | The chat ban list (below). |
| `world-chat-rate` | 2 | Chat lines one shared world instance relays per second, all its players together (a burst of four seconds' worth). |
| `report-log`, `report-url`, `report-lines` | none, none, 5 | Where a player's chat Report goes, and how many of the reported player's last lines it holds (1 to 20). Off unless one of the two is set ([Chat reports](#chat-reports)). |
| `ban-file`, `ban`, `name-filter` | none | Bans and kicks from the whole server by key, and words a player name may not contain (below). |
| `admin-socket`, `admin-group`, `admin-watch-group`, `admin-sessions`, `admin-state`, `admin-audit`, `admin-audit-retain-months`, `admin-undo-minutes`, `admin-actions-per-minute`, `admin-actions-per-hour`, `admin-remote`, `admin-keys`, `admin-from` | see [Admin access](#admin-access) | The admin side: a local socket, operator keys on the game's port, the audit log and the limits. |
| `world-key-wait` | 10 | Seconds a world player has to prove its player key after entering; 0 asks for none, and then no ban by key holds in the world. |
| `no-query`, `no-long-codes` | off, off | Do not answer the server-info question; long codes only give a dropped player their slot back. |
| `game-dir` | none | Your game copy, for the track checks. |
| `tries-per-address`, `lockout-minutes`, `connections-per-address`, `handshake-burst`, `handshakes-per-minute`, `game-code-misses`, `game-lockout-minutes` | see the next section | The rate limits. |

## Player challenges and tuned cars

Two things of online version 6 need no setting except one switch that turns challenges off. Both are in rooms and the
shared world alike, and both live in memory only: nothing is written to disk.

**Player challenges.** A player can challenge another player of the same room or world instance to a two-player race
from the pause menu ([for players](playing/online.md#challenge-a-player-from-the-pause-menu)). They are **on** by default.

- `--no-challenges` turns them off: the server's hello leaves the feature out and every challenge is refused, and the
  players' pause menus show no **Challenge** item. In the config file it is the line `no-challenges` (or
  `no-challenges = on`), like `no-chat`.
- The server decides everything: who may challenge whom, that both are free, the race (the track must be in your track
  data and run the mode), the 20 second wait for an answer, who raced and who won. A result is announced only when it
  saw both cars race (30 positions over at least 5 seconds, 100 m each; half the race's own time for a shorter race), and
  not when a result is doubted by the [plausibility checks](playing/online.md#fair-play). These numbers are fixed in
  this version; there are no settings for them.
- Asking draws on the same per-player allowance as the lobby's other requests, so a player cannot flood another with
  popups; past it they are told to wait.
- A challenge race runs beside the room's or world's own free roam for the two players only. It is a plain race: nothing
  in it touches anybody's career, and the server keeps nothing of it after the verdict (the log has one line per
  challenge, `challenge N: verdict`, with numbers and no names or addresses).

**Tuned cars.** A game tells the room how its car looks (the part numbers of the game's own part list: parts, paint,
vinyls, decals, rims, and the fitted performance parts), and the server passes it on to the others of the room. It
reads no game file and holds only numbers, in memory, until the player leaves; a message that is too large or malformed
is refused. A player's allowance is a burst of 3 looks per 10 seconds; past it the server keeps the newest and sends it
when the allowance has room again. There is no setting. The shared world passes no looks on: players see each other as
the stock car of the model.

## Challenges and rankings on the same address

The Online Main Menu's Challenges and Rankings read time trials, a daily run and their boards from the server the
player is on. A lobby and world server offers them when you give it a `store` (they are off without one, so nothing is
kept that you did not ask for). The same process then answers verified play on the same port and with the same
certificate as the lobby: players need no second address.

```
store = /var/lib/ob-server/runs.sqlite
game-dir = /srv/nfsu2
```

- `store`: the SQLite file of players' keys, names, runs and results, made if missing and readable by its owner only.
  The first start prints what is kept and whose duty it is; the [notice template](server-privacy.md) is for your
  players. Export, delete and ban work as for [the verified-play server](running-a-server.md#players-data-export-delete-ban)
  (`ob-server players|export|delete|ban --store FILE`).
- `game-dir` as well: time trials and a daily run, each run re-driven by the verify worker (it needs `ob-verify-worker`
  beside `ob-server` and Landlock, as [there](running-a-server.md#what-you-need)). Without `game-dir` the store only keeps
  runs and the players' Challenges say "This server has no challenges."
- `retain-days`, `max-run`, `workers`, `queue`, `worker`, `daily-seed` and `weak-sandbox` mean what they mean for the
  verified-play server ([Settings](running-a-server.md#settings)).
- Keep `identity`: the players' keys for your server are bound to its certificate, so a new certificate means new
  keys and an empty board for everyone.
- The limits stay each service's own. A connection for the lobby or the world is held to the limits above; one for
  challenges to [verified play's](running-a-server.md#limits-rate-limits) (its connections per address, its rate, its
  messages, its submissions). A challenge connection that verified play takes does not use up the lobby's handshakes.
- A server without `store` answers the lobby only. A player who opens Challenges there gets "This server has no
  challenges." at once, not a failed connection. A stand-alone verified-play server (`ob-server --verified`) works as
  before.

`--check-config` says which it is: `challenges and rankings: off (give store = FILE to offer them on this address)`, or
`challenges and rankings: on, store FILE; time trials and the daily run: on`.

## Set up on a VPS

1. A user and folders (as for [a verified-play server](running-a-server.md#set-up-on-a-vps), without the worker):

   ```
   sudo useradd --system --home /var/lib/ob-server --shell /usr/sbin/nologin ob-server
   sudo install -d -o ob-server -g ob-server -m 0750 /var/lib/ob-server
   sudo install -d -m 0755 /etc/ob-server
   sudo install -m 0755 ob-server /usr/local/bin/
   sudo install -m 0644 deploy/server/ob-server-lobby.conf /etc/ob-server/ob-server.conf    # then edit it
   ```
2. Check the file: `ob-server --config /etc/ob-server/ob-server.conf --check-config`.
3. Open the UDP port (below), then start it by hand once as the service user and read what it prints: its address, the
   join code, the room code and the long code. A player pastes a code in the launcher's Online page, in **Join a game** mode.
4. Run it as a service: `deploy/server/ob-server-lobby.service` restarts it, gives it only its own folder, and checks the
   config file before every start so that a typo stops the start with a message in the journal rather than a server
   that runs with half its settings:

   ```
   sudo install -m 0644 deploy/server/ob-server-lobby.service /etc/systemd/system/ob-server.service
   sudo systemctl daemon-reload && sudo systemctl enable --now ob-server
   journalctl -u ob-server -f
   ```

**Keep `identity`.** The join code's secret and the server's certificate are in it; without it every restart makes new
codes and players' saved codes stop working.

## Set up in a container

The image of [the verified-play guide](running-a-server.md#set-up-in-a-container) holds the same `ob-server`; run it
with another entrypoint and your config file in the state folder. Nothing of the game is in the image. Put
`port = 27040` (the image's port), `identity = /data/server.id` and your other settings in `~/ob-server-data/ob-server.conf`:

```
podman run -d --name ob-lobby --network=pasta --read-only --tmpfs /tmp:rw,noexec,nosuid,size=64m \
    --cap-drop=all --security-opt no-new-privileges --userns=keep-id:uid=10001,gid=10001 --user 10001:10001 \
    -p 27040:27040/udp -v ~/ob-server-data:/data --entrypoint ob-server ob-server \
    --config /data/ob-server.conf
podman logs ob-lobby
```

`podman stop ob-lobby` ends it cleanly (exit code 0). The config, the ban list and the identity are all in the one folder you mount.

**Admin access in the container.** Put the socket in the mounted state folder, in a folder of its own, and the keys file there
too: `admin-socket = /data/admin/admin.sock` and `admin-keys = /data/admin-keys` in `~/ob-server-data/ob-server.conf`. (Name a
folder that does not exist yet: the server makes it with the right mode. If you use the key way, make the keys file first, even
empty, with `touch ~/ob-server-data/admin-keys`: a server whose `admin-keys` file is missing does not start and says it cannot
read it.) With
`--userns=keep-id:uid=10001,gid=10001` the host user who owns `~/ob-server-data` is the container's user, so the socket is theirs
and needs no group:

```
ob-server admin --socket ~/ob-server-data/admin/admin.sock status
podman exec ob-lobby ob-server admin --socket /data/admin/admin.sock status     # the same, with the image's own program
```

The second line needs no `ob-server` on the host. Either way the audit log names the moderator as the container's user
(`ob-server`, id 10001), not your own account: that is who the server sees on the socket. To test on one machine only, publish the
port on the loopback address, `-p 127.0.0.1:27040:27040/udp`; the start log then still says the code "names 127.0.0.1".

Nothing is published for the socket; the container's one port is `-p 27040:27040/udp`. The key way (`admin-remote = on`)
uses that same UDP port, so a moderator connects to `HOST:27040` and nothing else has to be opened. The mounted folder must be
the server user's and closed to other users' writes, as for any admin socket. With `admin-group` inside a container the groups
are the container's: use SSH to the host, or the key way, for other people. Do not mount the socket's folder into another container.

**Keep `--network=pasta`.** Every limit below counts per address. A network mode that shows every player as the same
address (rootless podman's older modes, a userland proxy, a UDP load balancer or a proxy in front of the port) makes the
whole server look like one player: three join attempts at once then lock **everybody** out. After any change of
network set-up, join from two machines at once and read the next section's lockout line.

## Rate limits and their tuning

The server limits what one address can cost it. The defaults suit a small server; each can be changed in the file.

| Limit | Setting | Default |
|---|---|---|
| Join code tries one address may have under way or wrong. A try counts when it starts and is given back when it succeeds. More than this at once, from one address, is **locked out**: the fourth at the same time, or the fourth wrong one. | `tries-per-address` | 3 |
| How long a locked address waits, from its last try (knocking again does not shorten it) | `lockout-minutes` | 10 |
| Connections one address may have open (players behind one address share it) | `connections-per-address` | 8 |
| New connections one address may start at once, then per minute | `handshake-burst`, `handshakes-per-minute` | 8, 12 |
| Wrong room codes in all, before the code is renewed (the players in are not touched) | fixed | 5 |
| Wrong game codes one address may send within 10 minutes before it is locked out of game codes, and for how long | `game-code-misses`, `game-lockout-minutes` | 5, 10 |
| Games one address may hold | `rooms-per-address` | 2 |
| What one player may send: KiB a second (every message counted), the longest control message in bytes | `player-bandwidth`, `max-message` | 8, 4096 |
| Silence after which a connection is closed, seconds (0 never) | `idle-timeout` | 60 |
| Game creations one address may make: at once, then a minute | fixed | 3, 3 |
| Game creations and wrong game codes on the whole server | fixed | 16 then 1 a second; 20 then one every 2 seconds |
| Chat lines per player | `chat-burst`, `chat-window-secs` | 4 per 8 s |
| Server-info questions per address | fixed | rate limited; an answer is never larger than the question |
| Messages from one client | fixed | rate limited per kind; a client that floods or sends malformed messages is removed |

**Who gets locked out.** A joiner whose address has used up its tries is refused with the words "the host is not taking
tries from here right now (too many wrong codes)" and a wait, and the server logs `a joiner was not accepted: Locked`.
It is not a fault in the server. The usual causes are people who really did type a wrong code several times, and
**players who share one address** (a household, a school, a venue, a mobile network with carrier-grade NAT) joining
together: with the default, the fourth player from one address who starts joining while three others are still
joining, or who got the code wrong, waits out the lockout. If you serve a place like that, raise `tries-per-address`
(and `connections-per-address`) a little and tell the others to join one after the other. Do not raise it far: the
limit is what keeps someone from guessing a code by trying many; the code renewal after 5 wrong tries in all stays on
whatever you set.

## The world room: what players see and what it costs you

With `world` on, a player on the Online Main Menu can enter your **shared world**: a free roam with no host that your
server keeps, with the other players' cars and names and, with `traffic = shared`, the same traffic. What a player does to
get there is in [the player's walk-through](playing/online.md#the-online-tab-a-walk-through); this is the server's side of it.

- **Instances.** A world player goes into the lowest-numbered instance that has room (`world-capacity` seats each, at
  most `world-instances` instances); when every running one is full a new one starts, and when all are full the player is
  told so with the server's own words and nothing is loaded. Players in one instance see each other; players in
  different instances never do. An instance ends when its last player has gone (the log says `world W is empty`).
- **What a refusal says.** The player's game shows the server's words over the Online Main Menu: no world on this server,
  the instance seats full, the name or the car not allowed (`name-filter`, the car table), a banned key (`ban-file`), or a
  build that is not the server's (`accept-build`). Check these with a second game before you announce the server.
- **What it costs.** One world player sends a pose at the game's rate (about 30 a second) and receives the nearest players
  at the full rate and the farther ones slower, never more than `world-pose-cap` poses a second. The measured CPU, memory and
  bandwidth for 16 and for 256 players are in [the test network's measures](developing/online-test-network.md#the-shared-world-measure-759);
  size `world-capacity` from them and from your own link, and start with fewer seats than you think you need.
- **Traffic.** `shared` makes one game of each group run the traffic cars for the others, so a group's traffic costs the
  server only the relay; `local` makes every game run its own and the cars players see differ. Pick `local` if your players are
  mostly far apart or on slow links.
- **A player who loses you** keeps driving offline from the same place, with a note; nothing of your server stays in their
  save. Restarting the server therefore does not end anybody's free roam, it ends their shared one. A restart ends every
  instance: do it when few are playing, and expect players to enter again by hand (their game does not reconnect by itself).
- **Trust.** A world pose is checked on the server (speed, a jump, the car table; see [trust and moderation](developing/ob-server.md#trust-model-and-moderation-760));
  a flagged one is not relayed, and a player flagged three times is taken out of the world and barred from it for ten
  minutes. A key that does not prove itself within `world-key-wait` seconds is removed. A ban or a kick from `ban-file` reaches a
  player already in the world within seconds.
- **Checking your server.** From a machine that is not yours, add the address on the Servers screen, press Refresh (the row
  shows your `name`, the player count and OK), Connect, and enter the world with Free Run; then Quit to Main Menu and Logoff. The
  project's own check of that whole walk, with four games on a test network, is `server-world`
  ([the cases](developing/online-test-network.md#the-server-world-case-775)); the smoke case of
  [the test server guide](testing-an-online-test-server.md) is the quick check after a deploy.

## Logs and privacy

The server writes its log to its standard error (the journal; `podman logs`). At the default level (`info`):

- at the start (standard output): its address and the codes, and whether it has track data;
- `a joiner was not accepted: WrongSecret | Locked | Busy | Version | Protocol`: **no address, no name**;
- `game N created` and `game N closed` (numbers only), `an address is locked out of game codes` (no address),
  `player N enters world W (n players)`, `world W is empty`;
- every 10 seconds while players are on, `traffic: P players in R rooms, X B/s in, Y B/s out` (counts only), and when a
  connection goes, a line with its bytes, its rate and what was dropped for the bandwidth or size limit;
- `kick conn N: reason`;
- `challenge N: verdict` when a player challenge's race ends (numbers only: no name, no address);
- chat: `player N chats as FINGERPRINT`, a muted key coming back, a banned key's try, a failed key proof: the **key
  fingerprint** (what you ban by), **never the text of a line**;
- the admin side ([Admin access](#admin-access)): `admin: ban FINGERPRINT by operator key ed25519:XXXXXXXX… (audit #N)` or by
  a user name and id for each action (the act, the target's fingerprint and who: no reason, no address), `admin audit head N HASH`
  lines that anchor the audit log, and a line when the admin socket refuses a local user or the key way locks an address
  out (with the start of the key it last tried, without the address).

What it keeps: nothing on disk except what you configure (the identity file and its `.secret`, your ban list and config)
and, once you use the admin side, its two files: `moderation.json` (the bans, mutes and cases the admin made) and the
[audit log](#the-audit-log), which hold the key, fingerprint and name of the players moderated and the moderator's reason
([what a server holds](server-privacy.md#a-lobby-or-world-server-and-its-admin-side)).
Rooms, players, positions and chat live in memory and end with the process; **a chat line is relayed and forgotten**; no
player's address is stored or logged by the server. Your operating system, firewall and provider keep their own logs
(address and time of packets), which are yours to set. Suggested defaults:

- keep the journal 7 days: `journalctl --vacuum-time=7d` once, or `MaxRetentionSec=7day` in
  `/etc/systemd/journald.conf.d/ob.conf`; in a container a log driver with a size or age limit;
- leave `RUST_LOG` at `info`; `debug` and `trace` are for developers and say more;
- `RUST_LOG=warn` drops the lines above (and with them the fingerprints you ban by).

A key fingerprint is a pseudonym, but it is still data about a person if you know who they are: say so in your notice
(the [template](server-privacy.md) is for the verified-play server; its first part, what you keep and for how long,
applies; for this server the answer is the list above, plus the admin side's files if you use it).

## Moderation: the ban list

Bans are by **key** (a name can change). The ban list is a text file you own: one fingerprint per line, as the log writes
it (`0123-4567-89ab-cdef`), `#` for comments, and the rest of a line is your note:

```
# /etc/ob-server/bans.txt
0123-4567-89ab-cdef  spam in the lobby, 2026-12-02
```

Name it as `chat-ban-file` in the config and restart the server: a banned key's chat lines are refused and reach nobody
(it can still race). A player with a new key is a new player: the list is not a person list. The server reads the file
at its start, and a bad line stops it with the line number. A restart ends the rooms, so do it when few are playing.
A room's host can also mute a player for the room.

To take a key off the **whole server** (rooms, games and the world), name a second file as `ban-file`. It has the same
lines, read by the same rules, plus `kick FINGERPRINT [note]`: that key is taken off once and kept out for 10 minutes.
The server reads this file again within seconds of every change, so a ban or a kick needs no restart; a file that does
not read keeps the last list in force. `name-filter` names a file of words a player name may not contain, one per line
(case, spaces and punctuation are ignored); such a name is refused with words that say why.

## Chat reports

Reports are **off** unless you set `report-log` or `report-url`. With both unset the server keeps no chat line: it
relays each one and forgets it.

With one set, the server keeps each player key's own last `report-lines` lines (default 5) in memory, for ten minutes
after its last line (in a room, the shared world or the Server Lobby), and a player's Report on another player in the
same place writes one report:

```
{"chat_report":1,"time":1767225600,"key":"<64 hex digits>","fingerprint":"0123-4567-89ab-cdef","lines":[{"secs_before":12,"text":"..."}]}
```

That is all a report holds: the reported key, its fingerprint (as the logs and the ban list write it) and its last
lines with how many seconds before the report each was said. Never the reporter, a name, an address, the room or
another player's words; the lines are the server's own copy of what it relayed, so a player cannot forge them.

- `report-log FILE`: each report is one line appended to `FILE`, made readable by the server's user only (mode 600).
  Rotate it with your other logs.
- `report-url http://HOST:PORT/PATH`: each report is posted as JSON (`Content-Type: application/json`) to a program on
  this machine or your own network (`localhost`, a loopback or private address). A public address is refused at the
  start, because the report would cross the internet unencrypted: run a small relay on the server that forwards to
  where you read them (a chat webhook, a mail). An answer other than 2xx is logged; a report is not retried.
- Players see Report only on a server that takes reports: the server offers the `REPORT` feature bit only when
  `report-log` or `report-url` is set (and chat is on), and a game shows Report only then (the protocol's
  `ChatReport`, docs/developing/room-protocol.md "Chat reports").
- Limits: a reporter needs a proven key and must be where the reported player is (or was, for a player who just
  left); each reporter may report a key once in ten minutes and at most three keys in ten minutes; the server writes at
  most 20 reports a minute and drops reports when its queue of 32 is full. A refused report is not answered.
- A report is a pointer, not proof of a person: act on it with `chat-ban` or the server's `ban-file` by the
  fingerprint. Reports are personal data of the reported player: keep them only as long as you need them, and list
  them in your privacy notice (the operator kit, [#735](https://github.com/j0braun/overbright/issues/735), and
  [what a server holds](server-privacy.md)).

Players see **Report Player** in a game room, in the Server Lobby and in the shared world, and only while the server
offers the `REPORT` bit above. The game asks once, in words that say what goes out, before it sends anything.

## Admin access

The server has an admin side for the operator and the people who help moderate: see who is online, kick, mute and ban by
key, undo a mistake, read the audit log. [Studio](modding/studio.md)'s Live page and the command line `ob-server admin`
both speak to it. It has **no web page, no HTTP interface and no password**. There are two ways in, and the second is off
until you turn it on:

| Way | Where it reaches the server | Who it is for |
|---|---|---|
| **The local admin socket** (on by default where the server has a runtime folder) | a file on the server; from your own PC through an SSH tunnel | you, and moderators who have an account on the machine |
| **Operator keys** on the server's own UDP port (`admin-remote`, off) | the game's port; no new port opens | moderators who cannot have an account on the machine |

What an admin can do is limited by design: look at who is online and at the bans, mutes, reports, cases and audit log,
and take the moderation actions below. Nothing in it runs a program, reads or writes a file, or changes a setting.
Every action is in the [audit log](#the-audit-log).

### Set up without SSH: the local socket

Do nothing: with the sample service (`deploy/server/ob-server-lobby.service`) the server opens
`/run/ob-server/admin.sock`, in a folder systemd makes for it (`RuntimeDirectory=ob-server`, mode 0700). Only the
server's own user and root can use it, and both are the **owner**. On the server, as one of them:

```
sudo -u ob-server ob-server admin status
```

(Or `sudo ob-server admin status`, as root.) The command looks for the socket in `$XDG_RUNTIME_DIR/ob-server-PORT/` first
(`--port N` names the port; without it 27020's, else the one other server that runs under your user) and then in
`/run/ob-server/admin.sock`; `--socket PATH` names it. Studio's *This machine* looks in the same places. When
you run the server by hand, with no systemd folder, the default is `$XDG_RUNTIME_DIR/ob-server-PORT/admin.sock`; with
neither the socket is off and the start says so. Settings (all optional):

| Setting | Default | What it does |
|---|---|---|
| `admin-socket` | see above | The socket's path. `off` turns the socket off. |
| `admin-group` | none | Members of this system group are **moderators** on the socket. Make a group for this and nothing else. |
| `admin-watch-group` | none | Members of this group may only **watch**. |
| `admin-sessions` | 8 | Sessions open on the socket at once. |
| `admin-state` | `moderation.json` beside `identity` | The admin's own bans, mutes and cases, written by the server (never edit it). |
| `admin-audit` | `admin-audit.jsonl` beside the state file | The [audit log](#the-audit-log). |
| `admin-audit-retain-months` | 12 | Month files of the [audit log](#the-audit-log) the server keeps; older ones are removed at the start and once a day. `0` keeps every file. |
| `admin-undo-minutes` | 10 | How long an action can be undone exactly. |
| `admin-actions-per-minute`, `admin-actions-per-hour` | 10, 120 | Actions one operator may take a minute (after a burst of 10), and all operators together in an hour. A refused action says which limit and when it frees up. |

How it is kept closed: the folder must be a real folder (not a symbolic link) that belongs to the server's user and that
group and others cannot write, or the socket is not opened (one log line; the game server still starts). The server asks
the system who is on the other end of every connection and closes anyone who is not the server's user, root or in a
group you named, with the log line `admin: refused local user UID`.

With `admin-group`, the socket gets mode 0660 and group `admin-group`, and the server's user must be in the group. The
folder must let the group in: the **server gives a folder it makes itself** group `admin-group` and mode 0750, but it
**never changes a folder that was there before it started** (neither its group nor its mode). Either **give the socket a
folder that does not exist yet** (`admin-socket = /var/lib/ob-server/admin/admin.sock`, in a parent folder the group may
enter), or set an existing folder yourself: `chgrp GROUP FOLDER && chmod 750 FOLDER`. If an existing folder does not fit, the
server **does not start** and says what to set (for example: its folder `/run/ob-server` was there before the server and its
group may not enter it (mode 700); set it yourself (chmod 750 /run/ob-server)). Under systemd, the sample service's
`RuntimeDirectory=ob-server` is such a folder: for `admin-group` add `RuntimeDirectoryMode=0750` and run the service with
`Group=` set to the admin group, or use a folder of your own as above.
With `admin-watch-group` the folder must be 0711 (the socket is 0666): every local user can connect, and the check of who is on
the other end alone decides who gets in. Keep such a server's machine to people you trust.

`ob-server --config FILE --check-config` prints what it will do:

```
admin state: /var/lib/ob-server/moderation.json
admin audit log: /var/lib/ob-server/admin-audit.jsonl (one file a month)
admin actions: undo within 10 minute(s); 10 a minute per operator after a burst of 10; 120 an hour in all
admin socket: /run/ob-server/admin.sock
admin socket: who may connect: the server's own user and root (owner), group obmods (moderate); at most 8 sessions at once
admin socket: folder 750, socket 660
admin audit retention: month files older than 12 month(s) are removed (admin-audit-retain-months = 12; 0 keeps them all)
admin key way: off (the admin ALPN is not offered; set admin-keys = FILE and admin-remote = on)
admin pin: 386e-6d27-26e9-d013-bdd8-6101-f6ba-f9f3 (the certificate's fingerprint: operators on the key way give it to ob-server admin --pin)
```

The `admin pin` line is the server's certificate fingerprint (read from the `identity` file; without that file, or before its
first start, the line says it is not known yet). The server prints the same line when it starts.

Without `identity` (and without `admin-state`) the server keeps the admin's state in memory and has no audit log, and
then **every moderation action is refused**: while an action cannot be written to the audit log it does not happen. Give
the server an `identity` file, as above, before you use the admin side.

### Set up with SSH (recommended for a remote operator)

Give each moderator a normal account on the server, put them in `admin-group` (or `admin-watch-group`), and let them
reach the socket through SSH. From their own PC:

```
ob-server admin --ssh moderator@server.example status
```

The command starts `ssh -N -L` itself, with the account's own keys, agent and `known_hosts`; Overbright stores no
password and no host key for this. A failure shows ssh's own words (`Permission denied (publickey)`). The tunnel's local end is
in a folder only the user can open and is removed when the command ends. `--remote-socket PATH` names the socket on the
server when it is not `/run/ob-server/admin.sock`. Nothing opens on the server's network side: SSH is the only door. The
server sees the session as the moderator's account, so the role is the one the account's groups give, and the audit log
names the account and its user id.

### Set up with operator keys (no accounts on the machine)

For moderators who cannot have an account. It is **off** until both settings are given: with either missing the server
does not offer the admin connection at all, and a port scan sees only what the game's connections look like today.

```
admin-remote = on
admin-keys = /etc/ob-server/admin-keys
admin-from = 192.0.2.0/24, 2001:db8::/32
```

It uses the server's existing UDP port (27020, or the container's 27040), told apart from players by its own name inside the
connection. `admin-from` is optional: connections from other addresses are refused. The server never writes the keys file;
you do, and it has to exist (an empty file is fine) when the server starts.

1. **The moderator makes a key** on their PC:

   ```
   ob-server admin key new --note "Sam, event lead"
   ```

   It writes the private key to `~/.config/overbright/operator-keys/HOSTNAME.key` (mode 0600, never overwritten; `--out FILE`
   chooses another place, `--name NAME` the file's name, `--role watch` the role in the printed line) and prints one line:

   ```
   ed25519:3b6a27bcceb6a42d62a3a8d02a6f0d73653215771de243a63ac048a18b59da29 moderate Sam, event lead
   ```

   The private key never leaves that PC and is never printed or sent. One key per person, one per device. The moderator sends
   you the printed line (it is public).
2. **You add the line** to the keys file. The file is read at the start and again within about 2 seconds of every change:

   ```
   # ed25519:PUBLIC-KEY-64-HEX   ROLE       [until=YYYY-MM-DD]  NOTE
   ed25519:3b6a27bcceb6a42d62a3a8d02a6f0d73653215771de243a63ac048a18b59da29 moderate until=2027-06-30 Sam, event lead
   ed25519:9c1f0d7e5a4b8c2d6e3f1a0b9c8d7e6f5a4b3c2d1e0f9a8b7c6d5e4f3a2b1c0d watch stream helper
   ```

   The role is `watch` or `moderate`; **owner is never a key's role**. `until=` is the last day the key works (UTC). The note
   (60 characters) is what the audit log shows. Empty lines and `#` lines are skipped. A line that does not read stops the
   start, with its number; after a change while running, the last good list stays in force and `ob-server admin status` warns
   "the admin keys file does not read (the last good list holds)". At most 100 keys, each once.
3. **The moderator needs your server's pin**, to be sure they reach your server and nobody in between. It is the first 16
   bytes of the certificate's SHA-256, the same 32 hex digits the long code holds. The server prints it: the `admin pin:` line
   of `ob-server --config FILE --check-config` and of its start log (`journalctl -u ob-server | grep 'admin pin'`):

   ```
   admin pin: 386e-6d27-26e9-d013-bdd8-6101-f6ba-f9f3 (the certificate's fingerprint: ...)
   ```

   Send the digits to them over a channel you trust, together with the address and port.
4. **The moderator connects**:

   ```
   ob-server admin --remote server.example.org:27020 --pin 386e-6d27-26e9-d013-bdd8-6101-f6ba-f9f3 \
       --key ~/.config/overbright/operator-keys/laptop.key status
   ```

   `--pin` takes the 32 digits (dashes allowed between groups of four) or the certificate's whole 64. Without `--key` the
   only `*.key` file in the operator-keys folder is used. A different certificate than the pin is refused, and the
   command names both: `the server's certificate is not the pinned one: pinned 5555-…, the server showed 386e-…`.

The server proves itself by its certificate, and the operator proves themselves by signing the connection with their private
key. The signature covers this one connection and this one server, so a proof someone records cannot be used again anywhere. There
are no passwords to guess.

**Revoking a key.** Delete its line, or put `#` before it. Within about 2 seconds the server closes every session of that key
and writes `key-removed` to the audit log. `until=` stops a key by itself on that day. A lost laptop is one line.
`ob-server admin keys` (as owner) lists the keys in force with their last use.

**Lockouts.** Before a key is proven, the server takes only a hello and a proof, each small, within 5 seconds. Three failed
sign-ins from one address (an IPv6 address counts by its first 64 bits) lock that address out of the admin connection for 10
minutes; 20 failures in a minute from anywhere close it for everyone for 1 minute, with one log line that holds no address. At
most 4 remote sessions are open at once. The players' connections on the same port are not affected.

### Roles

| Role | Comes from | May |
|---|---|---|
| **watch** | `admin-watch-group`, or a key line with `watch` | Every read: players, sessions, bans, mutes, reports, cases, the audit log, live updates. |
| **moderate** | `admin-group`, or a key line with `moderate` | Watch, and kick, mute, unmute, ban (up to **30 days**), unban, undo, case notes. |
| **owner** | the server's own user, or root, on the local socket | Moderate, and **permanent bans** (and timed bans longer than 30 days), `undo` after the window, `keys`, `audit verify`. |

A mute lasts 30 days at most, for every role. Every action needs a category (`cheating`, `abuse`, `griefing`, `spam`, `name` or
`other`) and a reason of 3 to 200 characters. A kicked player sees fixed words for the category ("Removed by the server's
operator: cheating"), never the moderator's own text. A kick of a player with a key also keeps that
key out of the server for 10 minutes (the audit line says `kick 10 min`); a player without a key can rejoin at once.
A ban or mute that comes from your own files (`ban-file`, `chat-ban-file`, the command line) cannot be lifted through the
admin side: the answer names the file and the line, and you remove it there.
Every action takes effect at once and can be undone exactly for `admin-undo-minutes`; after that a moderator lifts it with the
opposite action (`unban`, `unmute`) and the owner may still `undo` it.

### The command line

`ob-server admin --help` lists everything. One of three ways in, then a command:

```
ob-server admin [--socket PATH | --ssh USER@HOST [--remote-socket PATH] | --remote HOST[:PORT] --pin CODE [--key FILE]] [--json] COMMAND
```

```
ob-server admin status                          # health numbers and warnings
ob-server admin players --find Racer            # who is online; 'sessions' lists rooms, games and the world
ob-server admin players --in "Room 1"           # the rooms are called what Studio calls them
ob-server admin player 0123-4567-89ab-cdef      # one key: its actions, reports and case
ob-server admin kick 0123-4567-89ab-cdef --why griefing --reason "rammed the room's lobby after the start"
ob-server admin mute conn:12 --for 1h --why spam --reason "same line ten times"
ob-server admin ban KEY64HEX --for 7d --why cheating --reason "impossible lap on Docks, three reports"
ob-server admin ban KEY64HEX --scope chat --permanent --why abuse --reason "slurs"      # owner only
ob-server admin undo 24 --reason "wrong player"  # the number printed when the action was done
ob-server admin bans | mutes | reports | cases   # the lists
ob-server admin audit --target 0123-4567-89ab-cdef --last 20
ob-server admin watch                           # live updates, one line each, until Ctrl+C
ob-server admin --ssh moderator@server.example ban KEY64HEX --for 7d --why spam --reason "link spam"
ob-server admin --remote server.example.org:27020 --pin 386e-6d27-26e9-d013-bdd8-6101-f6ba-f9f3 --json players
```

A target is a full key (64 hex digits), a fingerprint (`0123-4567-89ab-cdef`), `conn:N` for a player without a key, or the
name of a player who is on the server, when exactly one has it (`kick "Ghost Rider"`; with two, the answer lists both and you
name one by `conn:N`). A fingerprint has to name exactly one key the server knows (online, banned, muted or in a case): for a player who is
offline, give the full key from the audit log or a report. `--scope` is `server` (the default; removes a proven key from
rooms, games and the world), `chat` or `rankings` (the verified-play store's ban list). Durations are `90s`, `10m`, `1h`,
`7d`, `2w`; the shortest is 60 seconds, a mute is at most 30 days and a ban at most 366 days. A length or value the server does not accept is refused with words (exit 2) and the session stays open. Exit codes: 0 done, 2 refused (the words on standard error), 1 could not connect.
`--json` prints each answer as one line of JSON, for scripts. An action that is over its rate limit is refused with the time it
frees up; it is never queued.

### The audit log

Every action, and every admin session, is one line in the audit log, written to disk **before** the action takes effect. If the
line cannot be written (disk full, a file that is locked), the action is refused and nothing changes.

- **Where.** `admin-audit` names the log; the lines go to one file a month beside it, `admin-audit-2026-12.jsonl`,
  `admin-audit-2027-01.jsonl` and so on (UTC). The files are made readable by the server's user only (mode 0600) and are only
  ever appended to. The folder is made with mode 0700 when it is missing.
- **A line** is one JSON object: a sequence number, the time, who acted (`local` with the user id and name, `key` with the
  key and its note, or `server`), what (`kick`, `mute`, `unmute`, `ban`, `unban`, `undo`, `expire`, `case-note`,
  `case-close`, `key-removed`, `key-added`, `auth-failed`, `start`, `stop`, `session-open`, `session-close`, `state-repair`; `start` when the server begins and `stop` on a clean stop, both by `server`), the target's key, fingerprint and name at that moment, the
  scope, the duration, the category and the reason, the case, how many connections it removed and until when it can be undone.
  Reading is not logged line by line: a session's close line says how many reads it made. A failed sign-in is one
  `auth-failed` line with the key that tried; **never an address**.
- **Retention.** `admin-audit-retain-months` (default 12; `0` keeps every file) is how many months of files the server keeps,
  counting the current month. It removes the older files when it starts and once a day, and logs each removal. The newest file
  is never removed. Copy what you want to keep before it goes (see [what the server holds](server-privacy.md)). The chain
  (below) goes on across files, so a removed old file does not break the newer ones: the check starts at the oldest file
  kept and says where the log now starts. (Removing a file by hand works the same; removing one from the middle breaks the chain.)
- **Tamper-evident.** Each line holds the SHA-256 of the line before it, so changing, removing or moving a line breaks the
  chain from there on. The server also writes `admin audit head SEQ HASH` to its normal log (the journal, which a moderator
  cannot write) at every start, every 100th line and once a day. To check:

  ```
  ob-server admin audit verify                                  # as owner, on a running server
  journalctl -u ob-server | ob-server admin audit verify --from-journal --audit /var/lib/ob-server/admin-audit.jsonl
  ```

  The first walks the chain and says `chain checked to #N`, or `the chain breaks at #N`. The second needs no running
  server: it reads the journal on standard input, walks the files and compares the chain with the heads the journal holds.
  It exits 1 when the chain is broken. This is **tamper-evident, not tamper-proof**: someone who can write both the files and
  the journal (root) can rewrite both, and changing only the newest line is seen only against a later head in the journal.
  Remote moderators have no file access at all.
- **`chattr +a`.** On a Linux file system that supports it, `sudo chattr +a /var/lib/ob-server/admin-audit-2026-12.jsonl`
  makes the file append-only even for its own user. The server only appends, so it keeps working. The server makes a new file
  every month: set the flag on each new file (a monthly cron job, or after the first action of a month), and remove it
  (`chattr -a`) before you delete an old file. If a crash leaves a half-written last line, the server cuts it off
  when it starts, and an append-only file does not allow that: the log then says so, and the server runs but refuses every
  action until you run `chattr -a` on that file and restart it.
- **State.** `admin-state` holds the bans and mutes the admin made, the open cases and the bookkeeping for undo. If it
  cannot be read at the start, the server does not start and names the file. If it is lost, stop the server and run
  `ob-server admin state repair --state /var/lib/ob-server/moderation.json`: it rebuilds the file from the audit log.

## Updates, backups and firewall

**Updating.** The online protocol has a version, and a game and a server speak the same version or the join is refused
with words that say which side is older and to update it, never a crash. Overbright 0.13 speaks version 4; 0.14 adds
version 5 (game rooms, the shared world and the Server Lobby), which a 0.13 game cannot join: with `game-rooms`, `world` or `hub` on, update the
server when the release your players use comes out, and tell them which version they need. 0.15 speaks version 6
(player challenges, tuned cars, and career events in a race's pick), which a 0.14 game cannot join: a server on 0.15 and
players on 0.14, or the other way round, are refused with words that say which side to update. 0.16 and 0.17 speak version 6
too, so games and servers of 0.15, 0.16 and 0.17 work together in any mix. To move:

1. Read the release notes for new settings; put the new program beside the old (`ob-server.new`).
2. `ob-server.new --config /etc/ob-server/ob-server.conf --check-config` (a setting that is gone or changed is an error here, not
   in the middle of the night).
3. Back up (below), stop the server (SIGTERM; the rooms end with it), replace the program, start it.
4. Check the log's first lines and join from a game.

To go back, put the old program back; the files above are not changed by the program.

**Backups.** Copy `/etc/ob-server/` (the config, the ban list and the admin keys file) and the identity file with its `.secret` (private: they
hold the server's key and code secret). They change rarely: copy them after every change. **Restore** by putting them
back (the identity files readable by the service user only) and starting the server: players' saved codes work again.
With the admin side in use, also copy `moderation.json` and the `admin-audit-*.jsonl` files (private: they hold keys, names
and reasons), and keep a copy of the journal's `admin audit head` lines, which let you check the audit log later. Nothing else needs a backup.

**Firewall and port.** One UDP port (`port`, 27020 unless you change it) in; nothing else. QUIC is UDP: a firewall or a
provider rule that opens TCP only does nothing. The server-info question comes in on the same port. The server
also answers local-network discovery questions on UDP 27021, only from private addresses; no internet player needs it, so leave it closed.
`sudo ufw allow 27020/udp` is the whole firewall change on a plain Ubuntu or Debian VPS; in a provider's panel add the
same rule to the machine's security group. Do not put the port behind a TCP proxy or a UDP forwarder that hides the
player's address (see the container section).

## Checklist before you open the server

- [ ] `ob-server --config FILE --check-config` prints `config: ok` and the lines you expect.
- [ ] The UDP port is open, and a game on another machine can join with the code the server printed.
- [ ] Two joiners from two machines at once are not locked out (the address limits see real addresses).
- [ ] `identity` is on a disk that is backed up; so are the config and the ban list.
- [ ] The journal is kept no longer than you tell your players.
- [ ] If you use the [admin side](#admin-access): `--check-config` shows its lines, `ob-server admin status` works as the
      server's user, the keys file lists only people you know, and old audit files go on the schedule your notice says.
- [ ] You know how to update: the protocol version your players have and the one your server speaks match.
