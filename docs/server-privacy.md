# What a verified-play server holds, and a notice for your players

For operators of a verified-play server ([running one](running-a-server.md)). The first page of a player's trip to a
server is the game's own notice, shown once when they first open Time Trials: it says what the game sends and that the
operator is responsible for what is kept. This page is the other half: **what your server holds** (the data map) and a
**notice you can publish** next to the server's address.

## Data map

| What | Where | Why | How long |
|---|---|---|---|
| The player's **public key** (Ed25519, made on their PC for your server) | the store (`players`, `submissions`, `attempts`) | it is the player's identity; there is no account, no password and no e-mail | until deleted, or `--retain-days` after the last sign-in |
| The **display name** the player chose | the store (`players`) | boards show it | the same |
| **Run files** the player submitted (the recorded inputs of a race; the car, the track, the build) | the store (`runs`) | re-driving them is the check | the same (a run goes when nobody who submitted it is kept) |
| When a key first and last signed in, when a run was submitted, attempts (token, trial, times) | the store | rate limits, boards, the daily run | the same |
| The **inputs streamed live** while a trial is driven (the same input lines its run file carries) and when each part arrived | memory only, while the stream lasts and until its run is submitted (lost on a restart) | checking that the run was driven in real time (the "witnessed" mark) | not stored: only the mark below is kept |
| Whether a run was **witnessed** (one flag per attempt) | the store (`attempts`) | the board's mark | goes with its run |
| The **verdict** of each run (the time, the reason it was refused) and a verified run's **ghost** (positions, no inputs) | the store (`results`, `ghosts`) | boards and ghosts | goes with its run |
| The **ban list** (key, date, your note) | the store (`banned`) | keeping a banned key out | until you lift it |
| The client's **IP address** | the log only, on a refusal line; not in the store | finding floods and abuse | as long as you keep logs (suggested 7 days) |

A lobby or world server (`ob-server --world`, `--hub`, game rooms) with **chat reports** on (`report-log` or
`report-url`, [Chat reports](running-a-lobby-server.md#chat-reports)) also holds each chatting key's last few chat
lines in memory for ten minutes after its last line, and writes a report (the reported key, its fingerprint and those
lines) only when a player presses Report. Add the report file to your data map and your notice if you turn them on;
with reports off no chat line is held.

What the server does not hold: names, e-mail addresses, accounts, game files, other files from the player's PC, a
device id. A run file carries the recorded driving and the build that recorded it, nothing about the player's PC.

Outside this program: your hosting provider, your firewall and your system logs see addresses and traffic of their
own. Add them to your notice if you keep them.

## Notice template

Copy this, replace the words in brackets and publish it where players find the server's address.

> **Privacy notice for [server name]**
>
> [Name or group] runs this server for time trials and a daily run. [Contact: e-mail or other way to reach you.]
>
> **What we receive.** A public key your game made on your own PC for this server, the display name you chose, and the
> run files you submit (the recorded inputs of a race, with the car, the track and the game build). While you drive a
> time trial, your game also sends its inputs live, as you drive, so we can check the run was driven in real time;
> we keep only whether it was (the "witnessed" mark), not the stream. While you are connected we can also see your IP
> address.
>
> **What we keep.** The key, the name, the dates of your first and last visit, your runs and their results (with the
> "witnessed" mark), and the best times on the boards. We do not ask for or keep an e-mail address, a real name or any file of yours. IP addresses
> are written to our log only when a connection is refused, and we keep logs for [7] days.
>
> **How long.** Until you ask us to delete it, or [12] months after you last signed in, whichever is first. Anything
> older than [12] months goes from your submissions too.
>
> **Your data.** Send us the fingerprint of your key (the launcher's Online page shows it, for example
> `3f2a-9c01-77de-4b10`) and we will send you everything we hold about it, or delete it, within [30] days. Deleting your
> key on your PC makes you a new player here; it does not delete what we hold.
>
> **Who sees it.** The boards show your name and time to everyone who connects. Run files and ghosts are visible to
> players who download a ghost. We do not sell or share the data. [Add any backups, hosting provider or other processing you do.]
>
> **Rules.** We can ban a key that cheats or floods the server; the ban list holds the key and our note.

Adjust the numbers to what your server does (`--retain-days`, your log retention). If you keep more than this page
lists, say so.

## Requests: what to do

1. The player sends their fingerprint. Find them: `ob-server players --store runs.sqlite --name "Their Name"` and match the
   fingerprint.
2. Export: `ob-server export --store runs.sqlite FINGERPRINT --out /tmp/export-x`; send them `player.txt` and the run files.
3. Delete: `ob-server delete --store runs.sqlite FINGERPRINT --yes`. Delete the matching entries from backups when
   they come up for rotation.
4. Log lines with their address age out of the log on your schedule; delete earlier by hand if you promised to.

The checklist, per request, is: the store (done by the commands), the log, the backups, anything of your own you copied.
