# What a verified-play server holds, and a notice for your players

For operators of a verified-play server ([running one](running-a-server.md)) or a [lobby and world server](running-a-lobby-server.md) (its own section: [what it holds, with the admin side](#a-lobby-or-world-server-and-its-admin-side)). The first page of a player's trip to a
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

## A lobby or world server, and its admin side

A lobby and world server ([running one](running-a-lobby-server.md)) holds less than a verified-play server: with no `store` it
has no database. Rooms, players, positions and chat live in memory and end with the process, and a chat line is relayed and
forgotten. What it holds on disk depends on what you switch on. The first rows are the program's own files; the others
exist only if you use the [admin side](running-a-lobby-server.md#admin-access) or turn chat reports on.

| What | Where | Why | How long |
|---|---|---|---|
| Who is online: **display name**, **public key** and its fingerprint, what the player is doing, ping | memory only | rooms, the lobby, the world, moderation | until the player leaves or the server stops |
| The server's **identity** (its certificate and secret) | `identity` and its `.secret` | stable join codes | until you delete it |
| **Ban lists** you wrote (key fingerprint, your note) | your `ban-file`, `chat-ban-file` | keeping a key out | until you edit them |
| **Bans, mutes and cases made through the admin side**: the key, fingerprint and last name of the player, the scope, the end date, the category and the reason, who acted | `moderation.json` (`admin-state`), mode 0600 | the bans and mutes that hold, the undo window, open cases | a ban or mute while it lasts; a case until the server's owner removes it (cases are not removed by the program); the undo records of the last 4096 actions |
| The **audit log**: one line for every moderation action and every admin session: who acted (a user name and id, or an operator key and its note), the target's key, fingerprint and name at that moment, the scope, the duration, the category, the reason, the case | `admin-audit-YYYY-MM.jsonl`, mode 0600, one file a month | accountability for moderators, undo, the check that nobody changed the log | **`admin-audit-retain-months` months** (default 12, `0` keeps every file): the server removes older monthly files when it starts and once a day |
| Journal lines about the admin side: the act, the target's fingerprint and the actor (`admin: ban 0123-… by …`), and the audit log's head hashes | the server's normal log | the second copy the tamper check compares against | as long as you keep the journal (suggested 7 days; keep the hash lines as long as the audit log) |
| **Chat reports**, only when `report-log` or `report-url` is set: the reported key, its fingerprint, its last chat lines | the report file or your own program; the admin side also holds the newest 500 in memory | judging a report | the file, as long as you keep it; in memory until the server stops |
| The **operator keys file** (public keys and your notes) | `admin-keys`, written by you | who may administer | until you edit it |

**What the server never stores.** No player's address is written to the audit log, the state file or a report, and no admin
screen or command shows one. An address appears in two places only: in memory, for the rate limits and the lockouts (a lockout
of a failed admin sign-in holds the address for its 10 minutes), and in your operating system's, firewall's and provider's own logs, which
are yours to set. The server stores **no password** (the admin side has none: it uses system accounts or keys), **no e-mail
address**, and **no chat text**, except the lines of a report when you turned reports on. The kick message a player sees holds a
fixed category word, not the moderator's reason.

**Who can see what.**

| Role | Sees |
|---|---|
| **watch** | Everything the admin side reads: who is online (name, fingerprint, what they do, ping), bans, mutes, cases, **reports and their chat lines**, and the audit log with the reasons and the moderators' names. It can change nothing. |
| **moderate** | The same, and can take actions, which are then in the audit log under their name or key note. |
| **owner** (the server's user, root) | The same, plus the list of operator keys with their last use, and the check of the audit log. Root and the server's user can also read the files themselves. |

Every role sees reasons and reports, which are personal data: give `watch` only to people you would show the reports to.
Remote operators have no access to files at all. Reading is not logged line by line: a session's close line in the audit log
says how many reads it made, not which.

**Retention, in one place.** You set it; say it in your notice.

- Audit log: the server keeps `admin-audit-retain-months` months of files (12 by default, `0` keeps every file) and removes older
  ones when it starts and once a day. Say the number in your notice. The chain check still works on what is left.
- State file: a ban or mute leaves it when it ends or is lifted. A case (the key, the last name, counts of reports and actions)
  stays: the program does not remove cases. The reasons are in the audit log, not in the case.
- Journal: as long as you set (see [Logs and privacy](running-a-lobby-server.md#logs-and-privacy)).
- Reports: the file you named, as you rotate it.

**A player asks what you hold.** The player sends the fingerprint of their key (the launcher's Online page shows it). On the
server:

```
ob-server admin player 0123-4567-89ab-cdef            # the case, actions and reports on that key
ob-server admin audit --target 0123-4567-89ab-cdef --last 200   # every audit line about it
ob-server admin bans                                  # a ban or mute of it, with its reason
```

A key that was ever moderated (kicked, muted, banned, noted) has a case, so the server knows its fingerprint. Send them what these show about their key (and nothing about other players or moderators' private notes you do not want to
share). A ban or mute you made for a reason stands until you lift it with `unban` or `unmute`. The audit log is
tamper-evident by design, so a line is not edited: it ages out with its month file, and until then it holds the key,
fingerprint, name at the time and reason. If you promised deletion earlier than your retention, delete that month's file
after copying what you must keep (the chain check names where the log now starts).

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
