# Running a test server for Overbright's online play

A **test server** is a lobby and world server ([running-a-lobby-server.md](running-a-lobby-server.md)) that a small group
runs to try a build of Overbright's online play before it is released. It is not a public service and has no uptime
promise: it may be reset at any time, and nothing on it is kept for you. The project runs no server and endorses none.
The game, the launcher's defaults, the release notes and these docs carry **no server address**; a tester is given one by
the person who runs the test, and types it in.

This page is the operator's checklist (set-up, the smoke case after every deploy, the wipe) and, at the end, the note to
copy to your testers.

## 1. Set-up: pin the build

A test server takes only the builds under test. Add them to its config file:

```
accept-build = 0.14.0-test1
reset-notice-file = /var/lib/ob-server/reset-notice.txt
```

- `accept-build` names a build as the game says it in its hello: the version text of the Overbright window's About line.
  Repeat the line for a second build. A game of another build is **refused at the hello**, in words that name the build the
  server wants: *"This test server takes only build 0.14.0-test1 (this game is 0.13.9): install that build."* The online
  version (the protocol's number) is checked first and has its own words ("This game is older than the server ..."), so a
  game of another online version never reaches the build check. Without `accept-build` every build of the server's
  online version may join, which is what a public server does.
- `reset-notice-file` is where [the wipe](#3-the-wipe-and-its-notice) leaves the notice players see.
- `ob-server --config FILE --check-config` says both: *"test server: takes only build 0.14.0-test1; other builds are refused
  with those words"*.

Keep `identity` set (so a restart after a deploy keeps the codes) and chat on: the smoke case checks both.

## 2. The smoke case, after every deploy

After every start of a new build, run the smoke case against the server. It is two scripted games that do what a tester does
in the first minute, and it stops at the first step that fails:

```
ob-rv-probe smoke JOIN_CODE BUILD
```

`JOIN_CODE` is the `join code:` line the server printed; `BUILD` is the build the games say (the pinned one). It prints one
line per step and ends with `SMOKE-OK` (exit 0) or `SMOKE-FAIL` (exit 1):

```
SMOKE connect ok two games joined room smoke1a2b3c in 41 ms
SMOKE lobby ok the staged game "Smoke test" shows to both
SMOKE lobby-ready ok the ready mark shows to both
SMOKE chat ok each line reached both players, from the right sender
SMOKE race ok 2 racers loaded, the same results for both: host first, guest second
SMOKE challenge SKIP not run: the player challenge protocol (#778) is not in this build
SMOKE leave ok both games closed their connections
SMOKE-OK
```

- **connect**: both games reach the server and join a room of their own (named `smoke` plus a random tail, so a tester's room
  is never touched). A refused build fails here with the server's words; so does a stale join code.
- **lobby**: the first player stages a game, the second marks itself ready, both see it.
- **chat**: each player's line reaches both, from the right sender. A server with `no-chat` fails here.
- **race**: the host starts, both load, the countdown runs to the server's go time, both report a finish after it and both
  get the same results list in the same order.
- **challenge**: **skipped**, and printed as a skip so that it is never taken for a pass. It becomes a step with the player
  challenge protocol (#778).
- **leave**: both close their connections.

Beyond `ob-rv-probe smoke`, the project's check adds one **admin kick** to the same server (the server has an
`admin-socket`, [Admin access](running-a-lobby-server.md#admin-access)): a game joins, `ob-server admin kick` with a
category and a reason runs on the server's socket, the game is shown "Removed by the server's operator: cheating.", the audit
log holds the kick line with its reason, and `ob-server admin audit verify` says `chain checked to #N`. You can do the same
by hand after a deploy: `ob-server admin players`, then `kick conn:N --why other --reason "deploy check"`.

The same case runs in the project's checks on a container network (`scripts/checks/online_two_hosts.sh OUTDIR test-server`),
together with the pin and the wipe below, so a change to the server cannot break the checklist unnoticed.

A deploy is done when the smoke case passes. If it fails, say so to your testers instead of letting them find out.

## 3. The wipe and its notice

A reset removes what the server keeps and tells the players why:

```
deploy/server/wipe-test-server.sh --config /etc/ob-server/ob-server.conf \
    --notice "Test server reset: your place there is gone. Join again with the new code."
```

In this order, and the script stops at the first step that fails:

1. It writes the notice (one line, up to 120 characters of plain ASCII) to the file `reset-notice-file` names.
2. It stops the server (`systemctl stop ob-server`; `--stop-cmd` for another way, for instance `podman stop NAME`). As the server
   stops, **every connected game is shown the notice** as the reason it was disconnected, in place of "the server stopped".
3. It removes the identity file and its `.secret` (and the notice file once it was read). That is everything the server
   keeps: every join code, saved or typed, stops working and the server's key changes, so a game that pinned the old key
   asks its player to trust the new one. The config and the ban list are never touched, and neither are the admin side's files (`moderation.json` and the
   `admin-audit-*.jsonl` files, [Admin access](running-a-lobby-server.md#admin-access)): the audit log goes on across a wipe, and
   bans and mutes the admin made stay. Remove them by hand, with the server stopped, if a test server must start from nothing.
4. It starts the server again (`systemctl start ob-server`; `--start-cmd`) and prints what was removed.

Afterwards read the new join code from the server's log, run the smoke case with it, and hand the new code to your testers.
The project's check proves the steps on the container network: a game that is connected sees the notice, the identity
files are gone while the server is down, the new code differs, the old code no longer connects, and the smoke case passes
on the new server.

## 4. The checklist

Before each round of testing:

- [ ] The build under test is the one in `accept-build`; `--check-config` says so.
- [ ] `ob-rv-probe smoke` prints `SMOKE-OK` (the challenge step stays a printed skip until #778).
- [ ] A game of another build is refused with the build wanted (the project's check does this too).
- [ ] Your testers have the note below, and the current join address, **by message, never in a public place**.
- [ ] You know how to wipe and have said that you may.

## 5. What ships, and what does not

The game has no server address and no server list: the Servers screen is the player's own list, empty until they add a
server by hand, and an entry they add is theirs. The launcher's defaults write no address either. The release notes and
the public docs name none, and a check (`scripts/checks/shipped_addresses.sh`, a line of every gate) reads what ships and
fails on an address or a host name with a port. Never put the address of a test server in the repository, in an issue, a
release page or a doc: give it to testers privately.

## The note for testers

Copy this to the people who test with you, with the build and the address filled in:

> **Overbright online test.** This is a test, not a service: the server may be reset at any time, nothing on it is kept
> for you, and it may be down when you read this. Overbright itself runs no server; this one belongs to the person who
> sent you this note.
>
> 1. Install **build BUILD** (a game of another build is refused, and the message names the build wanted).
> 2. In the Overbright launcher, turn **Online play** on. Start the game and open **Online** in the main menu: that is
>    **Servers**, your own list, empty at first.
> 3. Choose **Add server** and type the address you were sent (`IP`, or `IP:PORT` for a port other than 27020; a name is not taken). The entry is yours: it is in
>    your own list because you added it, and the game ships no list of its own. **Refresh** shows whether the server is there
>    and speaks your build's online version.
> 4. **Connect**, choose your profile, and play: lobbies, a race, chat. Tell the person who runs the test what broke.
> 5. If the game says *"Test server reset: ..."* the server was reset: your place there is gone and its key is new. Connect
>    again; when the game warns that the server's key changed, accept the new one (only if the person who runs the test told
>    you they reset it).
