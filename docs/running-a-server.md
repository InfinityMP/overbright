# Running a verified-play server

For anyone who wants to run a server for time trials and a daily run: a friend group, a community, a club. A server
keeps players' run files and times, re-drives each run to check it, and shows boards and ghosts. It is optional: the
game contains no server address, and players type the address of the server they want.

**You are responsible for the data your server holds.** Overbright supplies the program and the tools below; it does not
run any server and cannot see yours. Tell your players what you keep (a [notice template](server-privacy.md) is
included), answer requests to export or delete data, and keep the server up to date.

The protocol is written down in [the verified-play protocol](developing/verified-protocol.md); the code's own pages are
[ob-server.md](developing/ob-server.md), [trials.md](developing/trials.md) and
[the verify worker](developing/verify-worker.md).

A lobby and world server can offer the same on its own address: see
[challenges and rankings on the same address](running-a-lobby-server.md#challenges-and-rankings-on-the-same-address).
This page is for a server that offers verified play only.

## What you need

- A Linux machine you control (a small VPS is enough: one or two cores, 1 GB of memory, a few GB of disk), with
  a UDP port open. The server speaks QUIC, which is UDP only. Linux is the supported system: on Windows the verify
  worker has a time limit only and no sandbox layers.
- To offer trials and a daily run: **your own copy of Need for Speed Underground 2** (version 1.2) on that machine.
  The server reads it to check runs; nothing of it is sent to players, and Overbright does not ship it.
  [The server's game data](developing/operator-data.md) says what is read. Without it the server only stores runs.
- A kernel with Landlock (Linux 5.13 or later, Landlock enabled) so the verify worker can lock itself down. Without
  it the server refuses every run with a plain message; `--weak-sandbox` runs the worker unprotected and is not
  recommended.

## What the server's marks tell your players, and what they do not

Say this on your server's page, because players will read a board as more than it is:

- **Verified**: the server drove the player's recorded controls again, on its own copy of the game, and got the same
  run and the same time. A hand-edited run, a typed-in time and a run for another car, route or settings are refused.
  A run made by a program (a bot or a tool-assisted run) re-drives fine and is verified.
- **Witnessed**: also, the controls reached your server while they were driven, in step with its clock, and are the
  ones in the submitted run. That rules out driving the game in slow motion (or paused) and submitting afterwards; such
  a run is **verified** only. A short break in the connection is allowed (about 3 seconds in all, plus 0.5 % of the
  run's time).
- **What neither proves.** A run driven in advance in slow motion and then replayed live, in step with the clock, while
  the game streams it, looks the same to the server and can be marked **witnessed**: the mark proves the controls came
  in real time, not that a person made them then. A time on a board therefore says "this driving produces this time", not
  "a person at a pad drove it". Keep that in mind for any prize, and use the ban list below for keys you decide to
  keep out. A key is not a person: a banned player can come back with a new key.

The protocol's own account is in [the verified-play protocol](developing/verified-protocol.md#witnessed-runs) and
[the trials guide](developing/trials.md).

## Challenges and boards: what the server offers and keeps

Players reach your trials in two places: Quick Race's Time Trials (the launcher's verified-play list) and, for a server they
entered from the Online tab, the **Challenges** and **Rankings** items of the Online Main Menu
([for players](playing/online.md#challenges-and-rankings-in-the-online-tab)). Both ask the same service, so there is nothing
to switch on for the Online tab: the address players type there must be your verified-play server's.

- **What is offered** depends only on `--game-dir`: with your game copy the server lists every route and car class as a
  trial plus one **daily run**, and keeps one board for each; without it the server stores runs but offers no trials and
  the boards stay empty. The start line says what is offered.
- **The daily run** changes at 00:00 UTC and is picked from the server's seed (`--daily-seed`, or the one the store keeps
  from the first start). Two servers with different seeds have different daily runs. Yesterday's board stays readable.
- **A board** holds each player's best verified time on a trial, ordered by time (equal times share a place), with the mark
  **verified** or **witnessed**. The game labels every board "This server only, not verified worldwide": a time is
  your server's and nobody else's. Banning a key takes its times off the boards at once; deleting a player removes them.
- **What is stored** for boards: the SQLite store (`--store`) holds each player's key and chosen name, the run files
  they submitted, the attempts handed out (trial, token, time), the verify worker's result for each run (verified or not,
  the time, the reason when refused) and the ghosts of board runs. No address, e-mail or game file is stored; addresses are in
  the log's refusal lines only (see Logs).
- **Configuration** is the settings table below: `--game-dir` (trials on or off), `--daily-seed` (which daily runs),
  `--retain-days` (how long inactive players and their times stay), and the limits. There is no per-board setting: every
  trial has a board.
- **Wiping the boards.** Stop the server, take a backup if you may want it back, and move the store file away together with
  its `-wal` and `-shm` files; the next start makes an empty store: every board is empty, the players sign in again with the
  same keys as new players, and the daily seed is made again (give `--daily-seed` the old one to keep the same daily runs).
  To remove one player only, use `ob-server delete` ([below](#players-data-export-delete-ban)); to keep one key off the boards without
  deleting its data, `ob-server ban`. Keep the identity file (`--identity`) when you wipe, or every player's game asks
  whether to trust the new key.

## Set up on a VPS

1. Make a user and folders, and put the two programs and your game copy in place:

   ```
   sudo useradd --system --home /var/lib/ob-server --shell /usr/sbin/nologin ob-server
   sudo install -d -o ob-server -g ob-server -m 0750 /var/lib/ob-server
   sudo install -m 0755 ob-server ob-verify-worker /usr/local/bin/
   ```

   Build them with `cargo build --release -p ob-server -p ob-verify-worker` (programs in `target/release/`), or take a
   release's programs. Keep both in one folder: the server finds the worker beside itself.
2. Check your game copy (it prints what it found and exits 1 in plain words if something is wrong):

   ```
   ob-server prepare --game-dir /srv/nfsu2
   ```
3. Start it by hand once:

   ```
   sudo -u ob-server ob-server --verified --store /var/lib/ob-server/runs.sqlite \
        --identity /var/lib/ob-server/server.id --game-dir /srv/nfsu2 --port 27040
   ```

   It prints its address, the **certificate fingerprint** in groups of four (`3f2a-9c01-77de-4b10-...`), the store's
   path and the retention it will apply. Give players the address (`IP`, or `IP:PORT` when the port is not 27020; the start log prints the line "players type this") and the fingerprint; the launcher's Online page pins
   it the first time they test the server, and they can compare it by eye.
4. Open the UDP port in your firewall (`sudo ufw allow 27040/udp`, or the same in your provider's panel).
5. Run it as a service. The unit file is `deploy/server/ob-server.service` in the source: it restarts the server and gives
   it only its own folder (edit the paths if yours differ):

   ```
   # deploy/server/ob-server.service, installed as /etc/systemd/system/ob-server.service
   [Unit]
   Description=Overbright verified-play server
   After=network-online.target
   Wants=network-online.target

   [Service]
   User=ob-server
   Group=ob-server
   ExecStart=/usr/local/bin/ob-server --verified --store /var/lib/ob-server/runs.sqlite \
       --identity /var/lib/ob-server/server.id --game-dir /srv/nfsu2 --port 27040
   Environment=RUST_LOG=info
   Restart=on-failure
   RestartSec=5
   NoNewPrivileges=yes
   ProtectSystem=strict
   ProtectHome=yes
   PrivateTmp=yes
   ReadWritePaths=/var/lib/ob-server
   ReadOnlyPaths=/srv/nfsu2

   [Install]
   WantedBy=multi-user.target
   ```

   `sudo install -m 0644 deploy/server/ob-server.service /etc/systemd/system/`, then
   `sudo systemctl daemon-reload && sudo systemctl enable --now ob-server`; `journalctl -u ob-server -f` follows the log.
   The first time the server starts on a new store it prints a text in the log: what it keeps, that you are responsible
   for it, and where the [notice template](server-privacy.md) is. It is shown once, for the new store file.

**Keep `--identity`.** A player's key belongs to the server's certificate. Without the file every start makes a new
certificate, and every player becomes a new player with a new key (the server says so at its start). Back it up with
the store.

## Set up in a container

The same program in a container image, with the state and your game copy as mounts. The image is defined in
`deploy/server/Containerfile`; it holds the server and its verify worker on a small Debian base, runs as a user that is not
root, and **never holds game files**: your copy of the game is mounted into the running container, read-only, and stays on
your machine. The project's checks build this image, start it rootless with a read-only root, connect a test client and stop
it cleanly (`scripts/checks/server_image.sh`).

```
podman build -t ob-server -f deploy/server/Containerfile .
```

builds the programs inside the build from the source (it needs the network for the base image and the crates).
`--build-arg PROGRAMS=prebuilt` with a folder holding `ob-server` and `ob-verify-worker` as the build context packs programs
you already have (built for glibc 2.36 or older, as a release's Linux programs are). Then, as the user that runs it
(no root needed):

```
mkdir -p ~/ob-server-data
podman run -d --name ob-server --network=pasta --read-only --tmpfs /tmp:rw,noexec,nosuid,size=64m \
    --cap-drop=all --security-opt no-new-privileges --userns=keep-id:uid=10001,gid=10001 --user 10001:10001 \
    -p 27040:27040/udp -v ~/ob-server-data:/data -v /srv/nfsu2:/game:ro \
    -e OVERBRIGHT_SERVER_GAME_DIR=/game ob-server
podman logs ob-server        # the first-run text, the address and the certificate fingerprint
```

**Keep `--network=pasta`.** The server limits what one address may do (connections a minute, open connections). Rootless podman's
older network modes (rootlessport with slirp4netns) can show every player as the same address, and then the limits would hit
everybody at once; pasta keeps each player's own address (its documented behaviour). The project's check runs the server this way and fails when
the server sees an address that is neither the client's nor pasta's own gateway; a test client on the same machine is shown as
that gateway (169.254.1.2), so a remote player's address is not something one machine can confirm. **Check the sandbox once** with the container running: `podman exec ob-server ob-server sandbox-check`. It starts the verify
worker as the server does for a run and must say `sandbox: complete`; if it says the lockdown is not complete, the container
runtime or the kernel blocks Landlock or the system-call filter, and the server would refuse every run (fix that rather than
turning the sandbox off). On a machine without game files it is a probe of the lockdown, not a verified run.

Leave out the `/game` mount and the `-e` line to keep runs only, without trials. `podman stop ob-server` ends it cleanly
(exit code 0). The operator's commands run in the same image:
`podman run --rm --userns=keep-id:uid=10001,gid=10001 --user 10001:10001 -v ~/ob-server-data:/data --entrypoint ob-server ob-server players --store /data/runs.sqlite`
(and `export`, `delete`, `ban`, `prune`, `backup`).

As a service that starts at boot and restarts on failure, use `deploy/server/ob-server-container.service` (a user
service: copy it to `~/.config/systemd/user/ob-server.service`, edit the two folders, then
`systemctl --user daemon-reload && systemctl --user enable --now ob-server` and `loginctl enable-linger $USER`).

If runs are refused with a message about the sandbox, the kernel or the container runtime is not allowing Landlock;
fix that rather than turning the sandbox off.

## Settings

Everything is a command-line option of `ob-server --verified`. (`ob-server --help` lists them; the room, meeting
and relay servers have their own, see [ob-server.md](developing/ob-server.md).)

| Option | Default | What it does |
|---|---|---|
| `--store FILE` | required | The SQLite file of players, runs and results. Made if missing, readable by its owner only. |
| `--identity FILE` | none | The server's key and certificate. Keep it (see above). |
| `--port N`, `--bind ADDR` | 27020, 0.0.0.0 | The UDP port and address to listen on. |
| `--game-dir DIR` | none (or `OVERBRIGHT_SERVER_GAME_DIR`) | Your game copy; with it the server offers trials and a daily run. |
| `--max-run BYTES` | 4194304 | The largest run file taken (the protocol allows 16 MiB). |
| `--retain-days N` | 365 | Players not seen for N days are deleted with their runs, and a player's submissions older than N days go. 0 keeps everything until you delete it. |
| `--workers N` | half the cores | Runs re-driven at once, one process and one core each. |
| `--queue N` | 64 | Runs waiting for a worker; past it players are told to try again in 30 s and lose nothing. |
| `--worker PATH` | beside `ob-server` | The `ob-verify-worker` program. |
| `--daily-seed HEX` | made once, kept in the store | The daily run's seed (64 hex digits). Servers with different seeds have different daily runs. |
| `--weak-sandbox` | off | Verify even without Landlock. Not recommended. |
| `RUST_LOG` | `info` | The log level (see Logs). |

### Limits (rate limits)

The server limits what one client can cost it. The defaults are built in and not options yet (open); the firewall can
add its own limits on top.

| Limit | Default |
|---|---|
| New connections from one address | 10 in a burst, then 30 a minute; 8 open at once; 1024 open in all |
| Control messages on one connection | 40 in a burst, then 240 a minute (over it: refused and closed) |
| Run submissions from one key | 10 in a burst, then 60 an hour; 64 MiB of run bytes an hour |
| Attempts from one key | 20 in a burst, then 120 an hour; at most 50 open |
| Ghost downloads from one key | 512 MiB an hour |
| Runs received at once, in all | 32 |
| Time to sign in; silence of a signed-in connection | 10 s; 60 s |
| The store | 100000 players, 1000 runs a player, 4 GiB of runs |

A full store refuses new data; it never drops old data by itself. Retention (above) is what makes room.

## Logs

The server logs to its standard error (the journal, with the unit above). What it writes at the default level (`info`):

- at the start: the address, the certificate fingerprint, the store's path, the retention in days;
- one line for each verified run: the first 8 bytes of the run's hash, the trial and the time or the reason it was
  refused (no name, no key);
- one line for each closing refusal (a refused sign-in, a message flood): **the client's address** and the reason;
- warnings and errors from the store, the worker and the sandbox.

The store holds no addresses. Addresses are in the log only, and only on the refusal lines. Privacy-friendly defaults:

- keep logs 7 days: with systemd, `journalctl --vacuum-time=7d` once, or in `/etc/systemd/journald.conf.d/ob.conf`
  `MaxRetentionSec=7day` (this applies to the whole journal); in a container, a log driver with a size or age limit;
- `RUST_LOG=warn` leaves the refusal lines out, so no address is logged at all (you also lose the flood lines);
- your hosting provider, your firewall and your operating system keep their own logs. Those are yours to set.

## Players' data: export, delete, ban

These commands work on the store file, whether the server runs or not (the store is SQLite in WAL mode). A player
names themselves by the fingerprint the game shows (`3f2a-9c01-77de-4b10`); you can also give the start of the key
(at least 8 hex digits) from `players`. A name that matches nobody or more than one player is an error, never a guess.

```
ob-server players --store runs.sqlite [--name TEXT]       # fingerprint, name, first/last seen, runs, BANNED
ob-server export  --store runs.sqlite FINGERPRINT --out DIR   # player.txt and runs/<hash>.run
ob-server delete  --store runs.sqlite FINGERPRINT --yes       # without --yes it says what it would do and stops
ob-server ban     --store runs.sqlite FINGERPRINT|KEY [--note TEXT]
ob-server unban   --store runs.sqlite FINGERPRINT|KEY
ob-server bans    --store runs.sqlite
```

- **Export** writes everything held about one player: the key, name, first and last sign-in, each run submitted with
  its time and verdict, each attempt, and the run files themselves. Send it to the player who asked.
- **Delete** removes the player, their submissions and attempts, and every run that only that player submitted, with
  its result and ghost. A run another player submitted too (the same bytes) stays for them. Deleted bytes are
  overwritten in the file (`secure_delete`) and the log of changes is truncated. Backups you took before keep the data:
  see below. A player's deleted key can sign in again as a new player.
- **Ban** keeps a key out: its sign-in is refused (`Banned`), its times leave the boards at once, its data stays until you
  delete it. The ban list outlives a delete, so a banned key cannot come back by being deleted. A player with a new
  key is a new player; the ban list is not a person list.
- **Retention** runs on its own: at the start and every hour the server deletes what is past `--retain-days`. By hand:
  `ob-server prune --store runs.sqlite --retain-days 365`.

## Updates and backups

- **Backup** the store while the server runs: `ob-server backup --store runs.sqlite --to /backups/runs-$(date +%F).sqlite`
  writes a consistent copy and never overwrites a file. Copy `server.id` once (and again if it ever changes): it is the
  server's identity. Treat both as private (they hold keys and names); and remember that a backup older than your
  retention still holds what you deleted: delete old backups on the same schedule.
- **Update** by stopping the server, replacing both programs (always together) and starting it. The store is
  upgraded on open; take a backup first. The protocol has a version: a game older or newer than the server is refused
  with words that say which side to update, so update the server when a new Overbright version comes out, and tell
  your players which version they need.
- **Restore** by stopping the server, putting the backup in place of `runs.sqlite` (and removing a leftover
  `runs.sqlite-wal` and `-shm`) and starting it.

## Checklist before you open the server

- [ ] `ob-server prepare` is happy; the server's start line shows the trials it offers.
- [ ] The UDP port is open and a game on another machine can **Test** the server from the launcher.
- [ ] `--identity` is on a disk that is backed up; the store is backed up.
- [ ] Logs are kept no longer than you say in your notice (7 days is the suggested default).
- [ ] Your players can read your [privacy notice](server-privacy.md) and know how to ask for their data.
