# The admin protocol

The protocol between an operator's tools (Studio's Live page, `ob-server admin …`) and a running `ob-server`: health
numbers, sessions, players, and moderation (kick, mute, ban, undo, cases, the audit log). It is written from the code
(`crates/ob-net-proto/src/admin.rs`, `codec.rs`, `validate.rs`) and tested against it:
`crates/ob-net-proto/tests/admin_spec.rs` reads the vector table at the end of this page, encodes every message a second
time from the rules below and fails when a message changes without a version bump; `tests/fuzz.rs` throws random,
mutated, cut and oversized bytes at the decoders. The server side is `crates/ob-server/src/admin/`; the client is the
crate `ob-admin` ([below](#the-client-and-the-command-line)); the key way's server side is
`crates/ob-server/src/admin/remote.rs` and `keys.rs`, its transport `crates/ob-net/src/admin_remote.rs`.

The room protocol ([room-protocol.md](room-protocol.md), `overbright/1`) and verified play
([verified-protocol.md](verified-protocol.md), `overbright-vp/1`) are different protocols with their own versions. The
admin protocol changes neither: a kicked or banned player sees the room protocol's existing `Kicked(Banned)`,
`Kicked(Barred { secs })` or `Kicked(Other(text))`, and a muted one the existing `ChatRefused`.

## Decisions this protocol keeps

- **Remote sign-in by operator keys**: an operator's own Ed25519 key signs the TLS session's exported secret (as verified
  play's sign-in does). No X.509 client certificates, no passwords.
- **Actions take effect at once** and can be undone exactly within an undo window, 10 minutes by default
  (`DEFAULT_UNDO_SECS`; the server's `admin-undo-minutes`).
- **Moderators ban for at most 30 days** (`MODERATOR_MAX_BAN_SECS`); permanent bans, and timed bans longer than that,
  are the server's local owner's only.
- **No JSON on the socket**: the socket speaks the frames below only. Scripts and bots use `ob-server admin … --json`,
  which prints every answer as one JSON line.
- **Windows-hosted servers**: no admin socket in this version; a named pipe with an owner-only ACL comes later as its
  own small part (#1079). Windows operators reach a server through the key path meanwhile.

## Version rules

| Version | Built in | ALPN | Digest of the vectors |
|---|---|---|---|
| 1 | 0.16 | `overbright-admin/1` | sha256:74fad8ec263b2899266b330b3a5b136487b01b08cfa46343f752956e2b21ad5a |

The row above is the table the test reads: a row starts with `| <version> |` and carries `sha256:` and the digest of
the golden vectors (the SHA-256 of every vector's name, a zero byte, its length as a `u32` little-endian and its bytes,
in the table's order).

- **`ADMIN_VERSION` is a single number** (a `u16`), independent of the room protocol's and verified play's. The client
  says its version in `Hello`; the server compares it with its own and refuses another with `Refused { id: None, why:
  Version { server } }`, then closes. The client words it with `admin::version_words`: "This program is older than
  the server … update Overbright", or "The server is older than this program … update the server's ob-server".
  Nothing is negotiated; there are no feature bits.
- **The variant order of every enum is the wire format.** A new variant goes at the end; a changed field, a reordered
  variant or a changed limit that alters an encoding bumps the version, adds a row to the table above (the old row
  stays) and gets new vectors. `the_spec_names_this_versions_digest` fails when the vectors changed and the version
  did not.
- **The ALPN names the transport**: `overbright-admin/1` stays while the hello's layout stays, so an older client still
  reaches the hello and gets the refusal with words.
- A release that has shipped a version never changes its vectors. Before the first release of a version, new variants
  at the end extend it (new vectors, a new digest in the same row).

## Transports

The same frames go over either transport; the protocol above the frames is the same.

### The local socket (default)

- `admin-socket = PATH`; by default `$RUNTIME_DIRECTORY/admin.sock` (the service's `/run/ob-server/admin.sock`), else
  `$XDG_RUNTIME_DIR/ob-server-PORT/admin.sock`, else off (the start says so). `admin-socket = off` turns it off.
- The folder is the server's user's, mode 0700 (0750 with `admin-group`), not a symlink, not writable by group or
  others; otherwise the server refuses to open the socket (the game server still starts). A leftover socket is removed
  only when it is the server user's and nothing answers on it.
- Who may connect is checked per connection with the kernel's peer credentials (`SO_PEERCRED`, `getpeereid`): the
  server's own user and root are **owner**; members of `admin-group` (only when set) are **moderate**; members of
  `admin-watch-group` are **watch**. Anyone else is closed before a byte is read.
- There is no sign-in on the socket: `Welcome` carries the role at once. A `Prove` on the socket is `OutOfOrder`.
- The audit log names a local operator by uid and user name (`Actor::Local`).
- File modes (`crates/ob-server/src/admin/socket.rs`): no group set, folder 0700 and socket 0600; with `admin-group`,
  folder 0750 and socket 0660, both of that group (the server's user must be in it); with `admin-watch-group`, folder
  0711 and socket 0666, because one file mode cannot name two groups: every local user can then connect and the peer
  check alone decides. The server only adds the bits it needs to an existing folder (systemd's `RuntimeDirectory`,
  0700), never takes any away. The socket is bound inside the checked folder and then given its mode (the process's
  umask is not changed).
- A session sends its `Hello` within 10 s of connecting. At most `admin-sessions` (`LOCAL_SESSIONS`) are open at once;
  one more gets `Busy` after its hello. The server removes its own socket file when it stops.
- Windows has no admin socket yet (a named pipe comes later, #1079); a Windows server starts without one and says so.

### An SSH tunnel (the recommended remote way)

The operator's account on the server is in `admin-group`; their PC forwards a local socket to the server's:

```
ssh -N -L ~/.local/state/overbright/live/NAME.sock:/run/ob-server/admin.sock user@server
```

Studio and `ob-server admin --ssh user@server` start that `ssh` themselves (`-o ExitOnForwardFailure=yes -o
ServerAliveInterval=15`), keep the local end in a folder of their own (mode 0700) and remove it when the session ends.
SSH does all the authentication; nothing opens on the server's network side. To the server the session is a local one
of the operator's account.

### Operator keys over the game's port (off by default)

- On only with `admin-keys = FILE` and `admin-remote = on`. Otherwise the server does not offer the ALPN
  `overbright-admin/1` at all, and a scanner sees the game's ALPNs only. On, it shares the server's UDP port and is
  told apart by the ALPN the handshake chose, as verified play is.
- The client pins the server certificate's SHA-256 (the long code) when the operator adds the server; another
  certificate is refused.
- Sign-in: the client sends `Hello`; the server answers `Welcome` with a fresh 32-byte `challenge` and no `role`; the
  client answers `Prove { key, sig }`, an Ed25519 signature over the [signed bytes](#signed-bytes); the server checks
  the key against the keys file (role, `until=`) and answers `SignedIn { role }`, or `Refused { id: None, why:
  BadProof }` and closes.
- Before the proof the server takes `Hello` and `Prove` only, each at most `PRE_AUTH_FRAME` bytes (the frame reader's
  cap is raised to `MAX_FRAME` after `SignedIn`), within `AUTH_TIMEOUT_SECS` of the handshake. Anything else closes
  the connection. `PROOF_FAILURES` failed proofs from one address lock it out for `PROOF_LOCKOUT_SECS`
  (`LockedOut { secs }`); `SERVER_PROOF_FAILURES` a minute server-wide close the ALPN for `SERVER_LOCKOUT_SECS`.
- Keys file lines: `ed25519:<64 hex> ROLE [until=YYYY-MM-DD] NOTE`, roles `watch` or `moderate` (owner is local only).
  Removing a line revokes the key and closes its live sessions within 2 s.

How the server does it (`crates/ob-server/src/admin/remote.rs`, `keys.rs`; `ob_net::admin_remote`):

- **Offered only where allowed.** The endpoint's own settings never name `overbright-admin/1`. A connection is accepted
  with the settings that do (`ob_net::game_server_config`, `quinn::Incoming::accept_with`) only when the key way is
  on, its address is in `admin-from` (when set; spaces or commas between ranges, `192.0.2.0/24`, `2001:db8::/32`, an
  IPv4 address seen as `::ffff:a.b.c.d` matches its IPv4 range) and the ALPN is not closed server-wide. Any other
  handshake has no admin ALPN to pick and fails as with a server that never had one; a player's connection gets the
  game's settings exactly as before. The server's handshake limit per address applies first, and an admin connection
  counts against the address's connections while it lasts.
- **The keys file** is read at the start (a file or a line that does not read stops the start, naming the line) and
  again every quarter second; when its bytes changed and it reads, the new list holds, otherwise the last good one does
  (`HealthWarning::AdminKeysUnreadable`). `until=` is the last day the key holds, UTC. At most `MAX_KEYS` keys, each
  once. A signed-in session ends with `Refused { id: None, why: BadProof }` and the connection closes as soon as its
  key leaves the file, passes its `until=` or gets another role (it signs in again with the new one). A reload writes
  `key-added` and `key-removed` lines (actor `server`, the key as the target, the file's note).
- **Sign-in checks.** The key must be in force in the file and the signature must verify over the
  [signed bytes](#signed-bytes) of this connection's exporter, the server's certificate hash, this welcome's challenge
  (32 bytes from the system's random source) and the key. A failure writes `auth-failed` naming the claimed key
  (never the address). A hello of another version gets `Version` and is not a failure; a hello or proof that is
  late, missing, of another kind, or over `PRE_AUTH_FRAME` closes the connection and counts as a failure.
- **Lockouts** count by address (an IPv6 address by its /64): `PROOF_FAILURES` failures within `PROOF_LOCKOUT_SECS`
  lock it out for that long (its next hello gets `LockedOut { secs }`); a good sign-in clears its count.
  `SERVER_PROOF_FAILURES` failures within a minute anywhere close the ALPN (as above) for `SERVER_LOCKOUT_SECS`, logged
  once without an address. `Health::lockouts_now` counts the addresses locked out.
- `REMOTE_SESSIONS` signed-in sessions at once; another gets `Busy`. Once signed in, a remote session is the same as a
  socket session (requests, budget, live updates), its actor `Actor::Key { key, note }`. `Keys` (owner, local socket)
  lists the keys in force with their last sign-in.
- Turned on with `admin-remote = on` and `admin-keys = FILE` (`--admin-remote --admin-keys FILE [--admin-from …]`);
  `admin-remote` without a keys file stops the start; a keys file without `admin-remote` leaves the way off and says
  so. `--check-config` prints `admin key way: off …` or `admin key way: on, N key(s) in FILE, from …`.

## Framing and encoding

- One bidirectional stream (the socket itself, or one QUIC stream opened by the client). Both directions carry
  **frames**: a `u16` little-endian length, then that many bytes of one message in [postcard](https://docs.rs/postcard)
  (version 1 wire format), as the room protocol's. The admin protocol's own caps: `MAX_FRAME` bytes once the session
  is open, `PRE_AUTH_FRAME` before a remote proof (`admin::frame_reader`, `admin::decode_up`, `admin::decode_down`,
  `admin::encode`). A frame announcing more ends the stream.
- A decoded message must use the frame exactly (no bytes after it), be well formed and pass the validators: a message
  that fails is a protocol error and ends the session.

| Type | Bytes |
|---|---|
| `u8` | one byte |
| `u16`, `u32`, `u64` | LEB128 varint, 7 bits a byte, low bits first, the high bit set while more follow |
| `bool` | one byte, 0 or 1 |
| `String`, `Vec<T>` | the length as a varint, then the bytes, or the items one after another |
| `[u8; N]` | exactly N bytes, no length |
| `Option<T>` | 0, or 1 followed by the value |
| struct, tuple | the fields in order, no names, no padding |
| enum | the variant's index (declaration order, from 0) as a varint, then its fields |

A signature is `Signature(a, b)`: its 64 bytes as two 32-byte arrays. Times are Unix milliseconds (`*_ms`) or seconds
of a span (`*_s`, `*_secs`); `FOREVER` (`u64::MAX`) is "until lifted".

## Limits

Protocol limits: a sender keeps to them, a receiver refuses what is past them. The rate limits are the server's
defaults (some are settings); the server enforces them and answers `RateLimited { limit, secs }`, never queuing. The
test checks this table against the constants.

| Constant | Value | What it caps |
|---|---|---|
| `MAX_FRAME` | 65535 | bytes of one message once the session is open |
| `PRE_AUTH_FRAME` | 512 | bytes of a message before a remote proof |
| `AUTH_TIMEOUT_SECS` | 5 | seconds from a remote handshake to an accepted proof |
| `REASON_MIN_CHARS` | 3 | the shortest reason text, characters |
| `REASON_CHARS` | 200 | the longest reason text, characters |
| `NOTE_CHARS` | 400 | a case note, characters |
| `CLIENT_CHARS` | 40 | the client's and the server's build words |
| `FIND_CHARS` | 32 | a player search |
| `USER_CHARS` | 32 | a local operator's user name |
| `KEY_NOTE_CHARS` | 60 | an operator key's note |
| `SESSIONS_PAGE` | 100 | rows in one `Sessions` |
| `PLAYERS_PAGE` | 100 | rows in one `Players` |
| `BANS_PAGE` | 40 | rows in one `Bans` |
| `MUTES_PAGE` | 40 | rows in one `Mutes` |
| `AUDIT_PAGE` | 20 | rows in one `Audit` |
| `REPORTS_PAGE` | 10 | rows in one `Reports` |
| `CASES_PAGE` | 20 | rows in one `Cases` |
| `MAX_KEYS` | 100 | operator keys in a keys file and in `Keys` |
| `DETAIL_ACTIONS` | 20 | the newest actions in a `PlayerDetail` |
| `CASE_REPORTS` | 4 | the newest reports in a `Case` answer |
| `CASE_HISTORY` | 10 | the newest audit lines in a `Case` answer |
| `REPORT_LINES` | 20 | chat lines in one report |
| `MAX_WARNINGS` | 16 | warnings in one `Health`, each code once |
| `MIN_ACTION_SECS` | 60 | the shortest timed mute or ban |
| `MAX_MUTE_SECS` | 2592000 | the longest mute (30 days) |
| `MAX_BAN_SECS` | 31622400 | the longest timed ban (366 days; longer is permanent) |
| `MODERATOR_MAX_BAN_SECS` | 2592000 | the longest ban a moderator may give (30 days) |
| `DEFAULT_UNDO_SECS` | 600 | the undo window's default |
| `KICK_BAR_SECS` | 600 | how long a kicked key stays barred |
| `LOCAL_SESSIONS` | 8 | admin sessions on the socket at once (`admin-sessions`) |
| `REMOTE_SESSIONS` | 4 | remote admin sessions at once |
| `REQUEST_BURST` | 20 | a session's request burst |
| `REQUESTS_PER_SEC` | 10 | a session's requests a second after the burst |
| `ACTION_BURST` | 10 | an operator's action burst |
| `ACTIONS_PER_MINUTE` | 10 | an operator's actions a minute after the burst (`admin-actions-per-minute`) |
| `ACTIONS_PER_HOUR` | 120 | actions on the whole server an hour (`admin-actions-per-hour`) |
| `PROOF_FAILURES` | 3 | failed remote proofs from one address before a lockout |
| `PROOF_LOCKOUT_SECS` | 600 | that lockout |
| `SERVER_PROOF_FAILURES` | 20 | failed remote proofs a minute, server-wide, before the ALPN closes |
| `SERVER_LOCKOUT_SECS` | 60 | that closing |
| `EVENTS_PER_SEC` | 2 | live updates a session gets a second (coalesced; a full queue drops and sends `Missed`) |

The largest encoded answer of each kind, every field at its maximum and text at four bytes a character, measured by
`the_largest_page_of_each_kind_fits_a_frame_and_is_valid`: status 355 bytes, sessions 7512, players 15912, player
57098, bans 46572, mutes 48092, audit 56969, reports 50142, cases 59612, keys 29207, case 51500; all fit in
`MAX_FRAME`.

## A session

1. The client sends `Hello { version, client }`.
2. The server answers `Welcome { version, server_build, room_protocol, features, role, challenge, undo_secs,
   server_name }`. On the socket `role` is the peer's and `challenge` is `None`; remote, `challenge` is 32 fresh bytes
   and `role` is `None`. Exactly one of the two is set. Or `Refused { id: None, why }` (`Version`, `Busy`,
   `LockedOut`) and the session ends.
3. Remote only: `Prove { key, sig }` → `SignedIn { role }`, or `Refused { id: None, why: BadProof }` and the end.
4. Requests, each with an `id: u32` the client chooses; its answer, or `Refused { id: Some(id), why }`, echoes it.
   Requests may be pipelined; answers come in request order. `Event`s (after `Subscribe`) carry no id and may come
   between answers.
5. `Bye`, or closing the stream, ends the session. The server writes `session-open` and `session-close` lines to the
   audit log (the close line counts the session's reads; reads are not logged one by one).

## Roles

| Role | Comes from | May |
|---|---|---|
| `Watch` | `admin-watch-group`, or a key line with `watch` | every query and live updates |
| `Moderate` | `admin-group`, or a key line with `moderate` | watch, and `Kick`, `Mute`, `Unmute`, `Ban` up to `MODERATOR_MAX_BAN_SECS`, `Unban`, `Undo` within the window, `CaseNote` |
| `Owner` | the server's own user or root on the local socket | moderate, and permanent and longer bans, `Undo` after the window, `Keys`, `AuditVerify` |

A request the role may not make is `NotAllowed`; a ban longer than the role may give is `TooLong { max_secs }` (0:
only the owner may give it).

## Messages

Variant indexes are the wire's. The vector named in each row is in the [table at the end](#vectors).

### Client to server (`AdminUp`)

| # | Message | Fields | Role | Vector |
|---|---|---|---|---|
| 0 | `Hello` | `version: u16`, `client: String` (1 to `CLIENT_CHARS`, admin text) | any | `up-hello` |
| 1 | `Prove` | `key: [u8; 32]`, `sig: Signature` (remote only) | any | `up-prove` |
| 2 | `Status` | `id` | watch | `up-status` |
| 3 | `Sessions` | `id`, `from: u32`, `n: u8` (1 to `SESSIONS_PAGE`) | watch | `up-sessions` |
| 4 | `Players` | `id`, `from`, `n` (1 to `PLAYERS_PAGE`), `filter: PlayerFilter { session: Option<SessionId>, text: Option<String> (1 to FIND_CHARS), keyed_only: bool }` | watch | `up-players` |
| 5 | `Player` | `id`, `target: Target` | watch | `up-player` |
| 6 | `Bans` | `id`, `from`, `n` (1 to `BANS_PAGE`), `scope: Option<Scope>` | watch | `up-bans` |
| 7 | `Mutes` | `id`, `from`, `n` (1 to `MUTES_PAGE`) | watch | `up-mutes` |
| 8 | `Audit` | `id`, `before_seq: Option<u64>` (None: from the newest), `n` (1 to `AUDIT_PAGE`), `target: Option<[u8; 32]>` | watch | `up-audit` |
| 9 | `Reports` | `id`, `from`, `n` (1 to `REPORTS_PAGE`) | watch | `up-reports` |
| 10 | `Cases` | `id`, `open_only: bool`, `from`, `n` (1 to `CASES_PAGE`) | watch | `up-cases` |
| 11 | `Subscribe` | `id`, `topics: u8` (bits: 1 health, 2 players, 4 sessions, 8 moderation, 16 reports; others must be 0) | watch | `up-subscribe` |
| 12 | `Kick` | `id`, `target: Target`, `reason: Reason` | moderate | `up-kick` |
| 13 | `Mute` | `id`, `target`, `for_secs: u32` (`MIN_ACTION_SECS` to `MAX_MUTE_SECS`), `reason` | moderate | `up-mute` |
| 14 | `Unmute` | `id`, `target`, `reason` | moderate | `up-unmute` |
| 15 | `Ban` | `id`, `target`, `scope: Scope`, `for_secs: Option<u32>` (`MIN_ACTION_SECS` to `MAX_BAN_SECS`; None: permanent), `reason` | moderate (see Roles) | `up-ban`, `up-ban-permanent` |
| 16 | `Unban` | `id`, `key: [u8; 32]`, `scope`, `reason` | moderate | `up-unban` |
| 17 | `Undo` | `id`, `action: u64` (the action's audit seq), `reason` | moderate; owner after the window | `up-undo` |
| 18 | `CaseNote` | `id`, `case: u32`, `text: String` (1 to `NOTE_CHARS`, admin text), `close: bool` | moderate | `up-case-note` |
| 19 | `Keys` | `id` | owner | `up-keys` |
| 20 | `Bye` | — | any | `up-bye` |
| 21 | `AuditVerify` | `id`: walk the audit log's hash chain | owner | `up-audit-verify` |
| 22 | `Case` | `id`, `case: u32`: one case in detail | watch | `up-case` |

Shared types:

- `Target`: `Key([u8; 32])` (0), the full key; or `Conn { conn: u64, since_ms: u64 }` (1), a connection without a
  proven key, with its start time so a reused number never hits another player. A keyless target takes `Kick` and a
  `Mute` for as long as it stays; `Ban` of one is refused `NeedsKey`. A target that has gone is `TargetLeft`.
- `SessionId`: `Room(u32)` (0), `Game(u32)` (1), `World(u16)` (2), `Hub` (3).
- `Scope`: `Server` (0: rooms, games, the world and the Server Lobby, what `ban-file` does), `Chat` (1: what
  `chat-ban` does), `Rankings` (2: the verified store's ban table; `NoStore` on a server without one).
- `Reason { category: Category, text: String }`, required on every action, `Undo` and `Unban` included.
- `Role`: `Watch` (0), `Moderate` (1), `Owner` (2).

### Server to client (`AdminDown`)

| # | Message | Fields | Vector |
|---|---|---|---|
| 0 | `Welcome` | `version: u16`, `server_build: String` (1 to `CLIENT_CHARS`), `room_protocol: u16`, `features: u32` (room-protocol feature bits), `role: Option<Role>`, `challenge: Option<[u8; 32]>` (exactly one set), `undo_secs: u32`, `server_name: String` (remote text, 0 to 24) | `down-welcome-local`, `down-welcome-remote` |
| 1 | `Refused` | `id: Option<u32>` (None: the session), `why: AdminRefusal` | `down-refused-session`, `refused-*` |
| 2 | `Status` | `id`, `health: Health` | `down-status` |
| 3 | `Sessions` | `id`, `total: u32`, `rows: Vec<SessionRow>` | `down-sessions` |
| 4 | `Players` | `id`, `total`, `rows: Vec<PlayerRow>` | `down-players` |
| 5 | `Player` | `id`, `detail: PlayerDetail` | `down-player` |
| 6 | `Bans` | `id`, `total`, `rows: Vec<BanRow>` | `down-bans` |
| 7 | `Mutes` | `id`, `total`, `rows: Vec<MuteRow>` | `down-mutes` |
| 8 | `Audit` | `id`, `rows: Vec<AuditRow>` (newest first), `head_seq: u64`, `checked: Option<AuditCheck>` (the chain's last check) | `down-audit` |
| 9 | `Reports` | `id`, `total`, `rows: Vec<ReportRow>` | `down-reports` |
| 10 | `Cases` | `id`, `total`, `rows: Vec<CaseRow>` | `down-cases` |
| 11 | `Subscribed` | `id`, `topics: u8` | `down-subscribed` |
| 12 | `Done` | `id`, `action: u64` (its audit seq), `undo_until_ms: u64`, `affected: u16` (connections removed) | `down-done` |
| 13 | `Event` | `AdminEvent` (below) | `event-*` |
| 14 | `Keys` | `id`, `rows: Vec<KeyRow>` | `down-keys` |
| 15 | `SignedIn` | `role: Role` (remote, after the proof) | `down-signed-in` |
| 16 | `AuditChecked` | `id`, `check: AuditCheck` | `down-audit-checked` |
| 17 | `Case` | `id`, `row: CaseRow`, `reports: Vec<ReportRow>` (≤ `CASE_REPORTS`), `history: Vec<AuditRow>` (≤ `CASE_HISTORY`) | `down-case` |

### Refusals (`AdminRefusal`)

| # | Refusal | Meaning |
|---|---|---|
| 0 | `Version { server: u16 }` | the server speaks this admin version (session refusal) |
| 1 | `NotAllowed` | the role may not make this request |
| 2 | `BadProof` | the proof does not verify, or the key is not in force (session refusal) |
| 3 | `LockedOut { secs: u32 }` | too many failed proofs (session refusal) |
| 4 | `RateLimited { limit: Limit, secs: u32 }` | `Limit`: `Requests` (0), `OperatorActions` (1), `ServerActions` (2); frees up in `secs` |
| 5 | `NoSuchTarget` | no such player, ban or mute |
| 6 | `TargetLeft` | the connection has left |
| 7 | `NeedsKey` | a ban needs a proven key |
| 8 | `NoStore` | `Rankings` on a server without a store |
| 9 | `UndoExpired` | the undo window is over (a moderator) |
| 10 | `AlreadyUndone` | the action was undone already |
| 11 | `TooLong { max_secs: u32 }` | longer than the role may give |
| 12 | `InFile { file: FileKind, line: u32 }` | the entry is in a hand-written file: `BanFile` (0), `ChatBanFile` (1), `CommandLine` (2, line 0); lines count from 1 |
| 13 | `Busy` | the admin sessions are all taken (session refusal) |
| 14 | `OutOfOrder` | a request before the session is open, a `Prove` on the socket, a second `Hello` |
| 15 | `NoSuchAction` | no audit line of that seq |
| 16 | `NoSuchCase` | no case of that number |
| 17 | `NoReports` | the server takes no chat reports |
| 18 | `AuditFailing` | the action did not reach the audit log, so the server changed nothing |
| 19 | `Invalid { field: BadField }` | a value of the request is out of range; the session stays open and nothing changed. `BadField`: `Length` (0, a mute or ban shorter than 60 s), `Page` (1), `Reason` (2), `Text` (3), `Topics` (4). A mute over 30 days or a ban over 366 days is `TooLong` with the longest allowed instead |

`AdminRefusal::words` words each for a person (the CLI's stderr, Studio's status line), for example "This entry is in
your ban file, line 12; remove it there."

### Live updates (`AdminEvent`)

| # | Update | Topic |
|---|---|---|
| 0 | `Health(Health)` | health (at most `EVENTS_PER_SEC`) |
| 1 | `Joined(PlayerRow)` | players: a player came, or its row changed |
| 2 | `Left { conn: u64 }` | players |
| 3 | `Session(SessionRow)` | sessions: started or changed |
| 4 | `SessionEnded(SessionId)` | sessions |
| 5 | `Action(AuditRow)` | moderation: every new audit line of an action |
| 6 | `Report(ReportRow)` | reports |
| 7 | `Missed(u32)` | any: this many updates were dropped for a slow reader; read the lists again |

How the server sends them (`crates/ob-server/src/admin/live.rs`): at most `EVENTS_PER_SEC` times a second it hands
each session what changed since the last time, coalesced: a player's newest row (or `Left`), a session's newest row (or
`SessionEnded`), the newest health numbers; audit lines and reports one by one (more than 64 between two sends drop the
oldest). `Joined` is sent when a player comes or its name, key, session, activity, flags, strikes or mute change, and
`Session` when a session starts or its name, players, capacity, state, mode or track change; a player's ping and
traffic and a session's age are read with `Players` and `Sessions`. Updates start with `Subscribe` (a new subscriber
reads the lists once after it; `Subscribe` with 0 stops them). The server never waits for a session to read: a
session whose queue is full loses what does not fit, and gets `Missed(n)` first as soon as there is room again.

### Rows

- `Health`: `uptime_s: u64`, `build: String`, `room_protocol: u16`, `players`, `max_players`, `connections`, `rooms`,
  `games`, `world_instances`, `world_players`, `hub_players` (each `u32`), `bytes_in_per_s: u64`, `bytes_out_per_s:
  u64`, `kicks_total: u64`, `refusals_last_min: u32`, `lockouts_now: u32`, `hub_tick_us_p50: u32`, `hub_tick_us_p99:
  u32` (microseconds), `event_queue: u32`, `rss_mib: u32`, `store: Option<StoreHealth { players: u64, runs: u64,
  bytes: u64, verify_queue: u32, workers_busy: u16 }>`, `rendezvous: Rendezvous` (`Off`, `Up`, `Failing`),
  `relay_channels: Option<u16>`, `report_sink: Option<ReportSink { written: u64, dropped: u64 }>`, `warnings:
  Vec<HealthWarning>`. Warning codes, in order: `TickOverBudget`, `QueueNearFull`, `StoreWriteFailing`,
  `BanFileUnreadable`, `ReportSinkDropping`, `AdminKeysUnreadable`, `AuditWriteFailing`, `StateWriteFailing`.
- `SessionRow`: `id: SessionId`, `name: String` (a game's name; empty for the world and the hub), `players: u16`,
  `capacity: u16` (0: none), `state: SessionState` (`Lobby`, `Countdown`, `Racing`, `Results`, `Roaming`), `mode:
  Option<u8>` (the room protocol's `RaceMode` index), `track: Option<u32>`, `age_s: u32`.
- `PlayerRow`: `conn: u64`, `since_ms: u64`, `number: u16`, `name: String` (remote text, 1 to 24), `key: Option<[u8;
  32]>`, `fp: Option<String>` (set exactly when `key` is), `session: Option<SessionId>`, `activity` (the room
  protocol's `Activity`), `rtt_ms: u16`, `kbps_in: u32`, `flags: u16` (world pose flags), `strikes: u16`,
  `muted_until: Option<u64>`.
- `PlayerDetail`: `row: PlayerRow`, `car: u16`, `reports: u16`, `actions: Vec<AuditRow>` (≤ `DETAIL_ACTIONS`), `case:
  Option<u32>`.
- `Actor`: `Local { uid: u32, user: String }` (0), `Key { key: [u8; 32], note: String }` (1), `Server` (2: start,
  stop, expiry, a file reload).
- `Source`: `Admin { action: u64, by: Actor, reason: Reason, since_ms: u64 }` (0), or `File { file: FileKind, line:
  u32 }` (1).
- `BanRow`: `key: Option<[u8; 32]>` (a file names keys by fingerprint only), `fp: String`, `scope`, `until_ms:
  Option<u64>` (None: permanent), `source: Source`.
- `MuteRow`: `target: Option<Target>`, `fp: Option<String>`, `name: Option<String>`, `until_ms: u64` (`FOREVER`: until
  lifted, or while a keyless connection stays), `source`. A row names a target or a fingerprint.
- `AuditRow`: `seq: u64`, `time_ms: u64`, `actor: Actor`, `act: Act`, `target: Option<AuditTarget { who: Target, fp:
  Option<String>, name: Option<String> }>`, `scope: Option<Scope>`, `for_secs: Option<u32>`, `reason: Option<Reason>`
  (set on every action), `note: Option<String>` (a case note), `case: Option<u32>`, `undo_of: Option<u64>`,
  `undo_until_ms: Option<u64>`, `affected: u16`, `undone_by: Option<u64>`.
- `ReportRow`: `seq: u64`, `time_ms: u64`, `key: [u8; 32]`, `fp: String`, `lines: Vec<ReportLine { secs_before: u32,
  text: String }>` (≤ `REPORT_LINES`, each a valid chat line). Never the reporter.
- `CaseRow`: `case: u32`, `key`, `fp`, `last_name: String` (empty: never seen), `opened_ms`, `updated_ms`, `state:
  CaseState` (`Open`, `Closed`), `reports: u16`, `actions: u16`, `last_action: Option<AuditRow>`.
- `KeyRow`: `key: [u8; 32]`, `role` (`Watch` or `Moderate`), `until_day: Option<u32>` (days since 1970-01-01, the last
  day it holds), `note: String`, `last_used_ms: Option<u64>`.
- `AuditCheck`: `checked_to: u64`, `broken_at: Option<u64>` (the first line whose hash does not follow), `when_ms`.

No row anywhere holds an address.

## Reasons, categories and text

- `Category`: `Cheating` (0), `Abuse` (1), `Griefing` (2), `Spam` (3), `Name` (4), `Other` (5). The audit log's words:
  `cheating`, `abuse`, `griefing`, `spam`, `name`, `other`.
- A reason's text is `REASON_MIN_CHARS` to `REASON_CHARS` characters of admin text. `Reason::new` cleans what a person
  typed (`admin_text_clean`: dropped characters, line breaks to spaces, runs of spaces made one, trimmed, cut) and
  refuses what is then too short. An empty reason is never accepted.
- Each category has a default sentence that Studio puts in the field (editable), so a pad user can act without typing:

  | Category | Default reason |
  |---|---|
  | `Cheating` | an impossible result or a modified game |
  | `Abuse` | insults or harassment of other players |
  | `Griefing` | spoiling other players' races on purpose |
  | `Spam` | flooding the chat or the server |
  | `Name` | an offensive or misleading name |
  | `Other` | against this server's rules |

- A kicked player sees `Kicked(Other("Removed by the server's operator: <words>."))` with the category's fixed words
  (`admin::kick_text`): never the moderator's own text, which may hold names or notes not meant for the player. Each
  such text passes the room protocol's own check (tested).
- **Admin text** (reasons, notes, user names, key notes, the build words, a search): any character except control
  characters, bidirectional overrides and isolates (U+200E, U+200F, U+202A–U+202E, U+2066–U+2069), line and paragraph
  separators (U+2028, U+2029) and the byte-order mark; no space at either end; at most four bytes a character. Nothing
  in it can break a log line or make a terminal or a list show other text than it holds. Player names, game names and
  chat lines keep the room protocol's remote-text rules; fingerprints are four groups of four lowercase hex digits
  (`0123-4567-89ab-cdef`).

## Actions and the undo window

- Every action takes effect at once and opens an undo window of `undo_secs` (the welcome's; `DEFAULT_UNDO_SECS` by
  default). `Done` gives the action's audit seq and `undo_until_ms`. `Undo { action, reason }` reverses it exactly (a
  lifted kick bar, an unmuted key, a removed ban) and is itself an audit line with `undo_of`. After the window a
  moderator reverses with the plain opposite (`Unban`, `Unmute`, with its own reason); the owner may still `Undo`.
- `Kick` removes the target and bars its key for `KICK_BAR_SECS`. `Mute` refuses the target's chat lines server-wide.
  `Ban` with `Server` removes a proven connection at once (`Kicked(Banned)`) and refuses it at every later proof; with
  `Rankings` it writes the verified store's ban table.
- An entry from the operator's own files or command line is never edited: `Unban` or `Unmute` of one is `InFile`.
- An action the server could not write to its audit log is refused `AuditFailing` and changes nothing.

How the server takes an action (`crates/ob-server/src/admin/core.rs`, in the hub's own step, no locks): the role
(`NotAllowed`), the target (`NoSuchTarget` for a kick of a key not online, `TargetLeft`, `NeedsKey`), the scope
(`NoStore`), the role's ceiling (`TooLong`), the files (`InFile`), the rate limits (`RateLimited`), then the audit line
(`AuditFailing`); only then does anything change. Details a client sees:

- A `Kick`, `Mute` or `Ban` of a `Conn` target whose connection has proven a key acts on the key (the audit line names
  the key). A keyless mute ends with its connection.
- A `Ban` or `Mute` over an admin's own entry of the same key (and scope) replaces it; its undo puts the older one back
  when that has not ended meanwhile. `Undo` of an `Unban` or `Unmute` puts the lifted entry back unless a newer one is
  in place or it has ended (`NoSuchTarget`). An undo line is not undone (`NoSuchAction`); an action too old for the
  server's bookkeeping (the last 4096 actions) has nothing left to reverse (`NoSuchTarget`).
- `Unban` or `Unmute` of a key that the operator's files also hold is `InFile` even when the admin's own entry exists:
  lifting the admin's would not let the key back, and the refusal says where it holds.
- Timed bans and mutes end on the hub's tick, when the operator's ban file is read again, and at the start (entries
  that ran out while the server was off); each end is an `expire` line by `Actor::Server`.
- The admin's state is the server's own file (`admin-state`, default `moderation.json` beside the identity file),
  machine-written JSON replaced atomically with mode 0600: the admin's bans, mutes, cases and undo bookkeeping. A
  file that does not read stops the start with its path and the reason. The operator's `ban-file`, `chat-ban-file`
  and command line are read and listed with `Source::File` and their line, and never written.
- Cases are opened (or reopened) by the first action on a key and by a chat report on it, and closed by a
  `CaseNote` with `close`. Reports are kept in memory (the newest 500) for `Reports` and `Case`.

## The audit log's acts

`AuditRow::act` and the log's `act` word (`Act::word`): `start`, `stop`, `session-open`, `session-close`,
`auth-failed`, `key-added`, `key-removed`, `kick`, `mute`, `unmute`, `ban`, `unban`, `undo`, `expire`, `case-note`,
`case-close`, `state-repair`. The log's format, its hash chain and its anchors are the server's (below) and are not
part of the wire.

## The audit log on disk

The server's side, `crates/ob-server/src/admin/audit.rs`. Not part of the wire: the rows reach a client as `AuditRow`.

- **Files.** `admin-audit = FILE` (default `admin-audit.jsonl` beside the state file) names the log; its lines go to one
  file per UTC month beside it, `admin-audit-2026-12.jsonl`, `admin-audit-2027-01.jsonl`, … (a line's own time picks
  the month; the log never goes back to an older month's file when the clock does). Files are made with mode 0600 and
  opened for appending only; a missing folder is made with 0700. Lines are never rewritten. The operator guide suggests
  `chattr +a` on the files.
- **A line** is one JSON object, keys in this order, absent values left out:
  `{"v":1,"seq":42,"time":"2026-12-20T14:03:11.000Z","actor":{"via":"key","key":"<64 hex>","note":"laptop"},
  "act":"ban","target":{"key":"<64 hex>","fp":"0123-4567-89ab-cdef","name":"Racer"},"scope":"server",
  "for_secs":604800,"category":"cheating","reason":"impossible lap on Docks sprint","note":"…","case":7,"undo_of":40,
  "undo_until":"2026-12-20T14:13:11.000Z","affected":1,"prev":"<64 hex>"}`. `actor` is `{"via":"local","uid":1001,
  "user":"…"}`, `{"via":"key",…}` or `{"via":"server"}`; a target without a key is `{"conn":12,"since_ms":…}` (plus
  `fp`, `name` when known). Words are `Act::word`, `Scope::word`, `Category::word`. `undone_by` is not stored: a reader
  fills it in from the later line whose `undo_of` names the action.
- **The chain.** `seq` counts from 1 without gaps across all files. `prev` is the SHA-256 (64 lowercase hex digits) of
  the previous line's bytes without the line break; the log's first line has 64 zeros. A month's first line therefore
  carries the previous month's last hash, and the oldest files may be removed (`admin-audit-retain-months`, default
  12, 0 keeps all) without breaking the newer ones.
- **Write-ahead, the rule for every action.** The hub builds the whole line first (including `affected`, counted in the
  same step) and changes its state only once the line is on disk (`Audit::append` returned `Ok`, after `fdatasync`).
  When the write fails the action is refused `AuditFailing` and nothing changes; `HealthWarning::AuditWriteFailing`
  then shows until a write succeeds again. A write that fails halfway (a full disk) is cut back to the last whole
  line, so the next line still follows the chain.
- **Off the server's loop.** In the server the disk work is done by one writer thread (`admin/writer.rs`), never in the
  loop that serves the players: a slow or busy disk (one `fdatasync` can take seconds) holds up only the admin waiting
  for an answer. The flow of an action: the hub checks it (role, target, limits) and builds its line, hands the line to
  the writer and goes on serving; the writer appends it (giving it its `seq` and `prev`) and reports back; the hub then
  applies the action and answers the admin, or, when the write failed, answers `AuditFailing` with nothing changed.
  While a line or the state file is with the writer, the loop takes no further admin request (they wait in their
  channel), so an action is applied with no other admin change between its check and its line, and lines keep the
  order they were decided in. Session lines (`session-open`, `session-close`), the key way's lines (`auth-failed`, `key-added`, `key-removed`) and `expire` lines (the hub's tick; the
  expiry itself happens at once, as before) are handed over the same way without anyone waiting; the daily anchor
  and the state file (written after each change) go through the same queue. Entries an action names are found again
  when it is applied (an expiry may have ended one meanwhile; a kick of a key also takes a connection of the key that
  came meanwhile). At a stop the server waits up to 10 s for what is still with the writer. A hub driven in-process
  (tests) writes in its own step (`Hub::admin_request`).
- **A torn last line** (power lost during a write; it was never acknowledged, so no action stands on it) is cut off when
  the log opens, with a warning naming the file and the bytes dropped. If the file cannot be cut (append-only
  attribute), the log does not open, the server starts and refuses every action until the owner removes the torn bytes.
- **Anchors.** At every start, every 100th line and once a day (the hub's tick) the server writes
  `admin audit head SEQ HASH` to its own log (the journal), which a moderator cannot write.
- **The check** (`AuditVerify`, `ob-server admin audit verify [--from-journal]`) walks every file: each line must read,
  carry the next `seq` and the hash of the line before (the first line on disk may follow a removed file; seq 1 must
  carry the zeros), and match any anchor of its seq. An anchor past the newest line means lines were removed from the
  end. `broken_at` is the first seq whose line is missing, out of place, unreadable or does not follow (an edited line
  shows at the line after it, or at its own seq when an anchor names it); `checked_to` the last seq that holds. The
  newest lines after the last anchor are protected by the chain only.
- **For the hub** (L3): the `Audit` trait (`append`, `failing`, `next_seq`, `head`, `page`, `find`, `all`, `verify`,
  `tick`), implemented by `AuditLog` (on disk: `AuditLog::open(base)`, `segments`, `prune`) and `MemoryAudit` (tests;
  `fail = true` makes appends fail). `Anchor::parse_all` reads anchors from journal text.

## The client and the command line

The crate `crates/ob-admin` is the protocol's client; `ob-server admin …` (`crates/ob-server/src/admin/cli.rs`) and
Studio's Live page use it. No window, no server code, no async runtime.

- **One session** (`ob_admin::Client`): connects the local socket (`Way::Socket`), an ssh tunnel (`Way::Ssh`) or the
  key way (`Way::Remote`), says `Hello` as `ob-server-admin VERSION` or `studio VERSION`, on the key way answers the
  challenge with `Prove` and takes `SignedIn` (a welcome with a role there, or a challenge on another way, is refused),
  and words a version refusal with `version_words`. Requests get ids from 1 and are answered in
  order; live updates between answers wait in a queue (`next_event`). Lists are read page by page to the end
  (`sessions`, `players`, `bans`, `mutes`, `reports`, `cases`, `audit`). The client keeps to the server's request
  budget itself (a little under `REQUESTS_PER_SEC` after a burst of `REQUEST_BURST` - 2), so a long read waits
  instead of meeting `RateLimited`; one that comes anyway is waited out and sent again once.
- **The socket's check**: before it connects, the client checks the socket and its folder
  (`ob_admin::folder::client_problem`, the server's `folder_problem` rule from the other side): a socket, in a real
  folder (not a symbolic link) that neither group nor others may write, owned by the socket's owner (the server's
  user), by root, or by the client's own user. A socket somebody planted in a folder they can write is not used.
- **The SSH way** (`ob_admin::ssh`): `ssh -N -o ExitOnForwardFailure=yes -o ServerAliveInterval=15 -o
  StreamLocalBindUnlink=yes -o StreamLocalBindMask=0177 -L LOCAL:REMOTE -- DEST`, from the PATH. The local end is
  `$XDG_STATE_HOME/overbright/live/HOST-PID-N.sock` (`~/.local/state/…`; `$XDG_RUNTIME_DIR/ob-live` when that path is
  too long for a socket) in a folder made 0700; it is removed as soon as the client is connected (the ssh child keeps the
  forward) and at the end, and the child is stopped with the session. A destination that starts with `-` or holds a
  space or a control character is refused before anything starts. A failure shows ssh's own error words. To the
  server the session is a local one of the operator's account on that machine.
- **Live, on a thread** (`ob_admin::live::Live`): for a window that must never wait. It subscribes to every topic,
  reads the lists once, keeps a `Snapshot` (link state, welcome, health, sessions, players, the newest 50 audit lines
  and reports) from the updates, reads the lists again on `Missed` and every 2 s (ping, traffic and age come by
  polling), and opens a lost session again after 1, 2, 4 … 15 s (another version, a refused key and a wrong pin
  stop it, `Link::Stopped`; a lockout is waited out without a try, `Link::Waiting`). Requests go through
  `Live::request` and are answered on a channel.
- **Windows**: the crate builds; the socket and the SSH way say they are not available there (the standard library
  has no Unix sockets on Windows). Windows reaches a server with an operator key (`Way::Remote`); an ssh forward to a
  TCP loopback port is a possible later addition.

### `ob-server admin`

```
ob-server admin [--socket PATH | --ssh USER@HOST [--remote-socket PATH] | --remote HOST[:PORT] --pin CODE [--key FILE]]
                [--json] COMMAND
```

Commands: `status`, `sessions`, `players [--in SESSION] [--find TEXT] [--keyed]`, `player T`, `kick T`, `mute T --for
D`, `unmute T`, `ban T [--scope S] (--for D | --permanent)`, `unban T [--scope S]`, `undo N`, `bans [--scope S]`,
`mutes`, `reports`, `cases [--all]`, `case N [--note TEXT] [--close]`, `audit [--target T] [--last N]`, `audit verify`,
`audit verify --from-journal --audit FILE < JOURNAL`, `watch`, `keys`, `key new [--out FILE] [--name NAME] [--role
watch|moderate] [--note TEXT]`, `state repair --state FILE [--audit FILE]`, `record FILE`. Actions take `--why
CATEGORY` (needed for kick, mute and ban; `other` by default for unmute, unban and undo) and `--reason TEXT` (always).
`ob-server admin --help` lists them.

- **The key way** (`--remote HOST[:PORT] --pin CODE [--key FILE]`): the server's game port (27020 when none is given);
  `--pin` is its certificate fingerprint as the server shows it (the long code's 32 hex digits, groups joined by `-`
  allowed, or the certificate's whole 64); `--key` the operator key file, by default the only `*.key` in the default
  key folder. The key file is read before anything goes on the network.
- **Targets** (`ob_admin::target`): the full key (64 hex digits, `ed25519:` allowed), a fingerprint, or `conn:N`. A
  fingerprint is looked up in what the server lists (players, bans, mutes, cases) and must name exactly one key; two
  are refused with both keys named. `conn:N` is looked up among the players to carry its start time.
- **The socket by default**: `$XDG_RUNTIME_DIR/ob-server-PORT/admin.sock` (`--port`, default 27020) when it is
  there, else the service's `/run/ob-server/admin.sock`.
- **Exit codes**: 0 done, 2 refused (the refusal's `words` on stderr), 1 could not connect, broke, or a wrong command
  line (checked before anything connects).
- **`--json`**: the answer as one JSON line (`ob_admin::json`): the protocol's types as serde writes them (an enum is
  `{"Variant":{…}}`), with every 32-byte key as 64 hex digits. A list is one answer with every page's rows; a refusal
  is `{"Refused":{"id":null,"why":…}}` (and exit 2); `watch --json` prints one line per update.
- **`watch`** subscribes to every topic and prints a line per update until Ctrl+C (health at most every 10 s without
  `--json`).
- **`key new`** makes an operator key (`ob_admin::keys`): `OBOK1` and the key's PKCS#8 bytes in a new file, mode 0600,
  folder 0700, never overwritten; by default `~/.config/overbright/operator-keys/HOST.key` (Windows: `%APPDATA%\
  overbright\operator-keys`). It prints the line for the server's keys file, `ed25519:<64 hex> ROLE NOTE`; the private
  key is never printed or sent.
- **`audit verify --from-journal`** reads the log's files without writing (`AuditLog::open_read_only`) and compares
  the chain with the anchors in the journal text on stdin (`journalctl -u ob-server | ob-server admin audit verify
  --from-journal --audit /var/lib/ob-server/admin-audit.jsonl`). Exit 1 when the chain breaks.
- **`state repair`** (`crates/ob-server/src/admin/repair.rs`; the server stopped): replays the audit log into the
  admin's state as the hub took the actions (bans, mutes, undo bookkeeping, cases with their numbers), keeps the old
  file as `FILE.broken-<seconds>`, writes the new one atomically and adds a `state-repair` line. Not rebuilt: cases a
  chat report alone opened, report counts, mutes of keyless connections (they ended with the connection).

### Fixtures (`record`, Studio's `--live-fixture`)

`ob-server admin record FILE` saves what the Live page shows, so Studio can draw it with no server
(`ob_admin::fixture::Fixture`, `Fixture::load`, `Fixture::snapshot`). The file is one JSON object in the plain serde
form of the protocol's types (it reads back exactly; a 32-byte key is an array of 32 numbers): `format`
(`"overbright-admin-fixture"`), `version` (1; another is refused), `admin_version`, `recorded_ms`, `way`, `welcome`
(`version`, `server_build`, `room_protocol`, `features`, `role`, `undo_secs`, `server_name`), `health`, `sessions`,
`players`, `player_details` (the first 50), `bans`, `mutes`, `audit` (`rows` newest first, at most 200, `head_seq`,
`checked`), `reports` (newest first), `cases`, `case_details` (the first 50: `row`, `reports`, `history`), `keys`
(empty unless recorded by the owner). Hand-made fixtures for pictures start from a recorded one.

## Signed bytes

A remote operator signs, with its Ed25519 key, `admin::sign_in_message`:

| Bytes | What |
|---|---|
| 28 | `overbright admin sign-in v1` and a zero byte (`SIGN_IN_DOMAIN`) |
| 32 | the TLS exporter's output, label `EXPORTER-overbright-admin` (`SIGN_IN_EXPORT_LABEL`), empty context |
| 32 | the SHA-256 of the server's certificate |
| 32 | the welcome's `challenge` |
| 32 | the operator's public key (the `Prove`'s `key`) |

The exporter binds the proof to this TLS session, the certificate hash to this server, the nonce to this connection;
the domain string keeps a player-key or verified-play signature from passing as an admin one, and back. Vector:
`bytes-sign-in` (exporter 32 × `01`, certificate hash 32 × `02`, nonce 32 × `03`, key 32 × `04`).

## What a server must refuse

1. another version (at the hello); on the remote path a bad or late proof, an unknown or expired key, and anything but
   `Hello` and `Prove` before the proof, or a frame over `PRE_AUTH_FRAME`;
2. a frame over `MAX_FRAME`, bytes after a message, an unknown variant, an invalid value (a page size of 0 or over its
   kind's cap, unknown topic bits, a reason too short or too long or with characters admin text may not hold, a mute or
   ban length out of range, a note too long);
3. a request the role may not make; a ban over the role's ceiling; a ban of a keyless target;
4. more than its limits allow (sessions, requests, actions), with `Busy` or `RateLimited`, never queued.

A conforming client refuses a `Welcome` with both or neither of `role` and `challenge`, and any message that fails the
validators.

## What is not done

No web panel, no HTTP API, no plaintext TCP listener, no password option, no JSON on the socket, no admin over a
player's connection. No verb runs anything, reads or writes a file or changes a setting. A player's game never learns
that the admin ALPN exists.

## Tests

- `crates/ob-net-proto/tests/admin_spec.rs`: the vectors below, the second encoder, the version table, the limits
  table, the names on this page, the largest page of each kind, the words.
- `crates/ob-net-proto/tests/fuzz.rs`: every admin message round-tripped, cut, mutated, thrown random bytes, unknown
  variant numbers and oversized frames.
- `crates/ob-net-proto/tests/vectors.rs`, `room_spec.rs`, `verified_spec.rs`: the other protocols' bytes, unchanged.
- `crates/ob-server/tests/admin_socket.rs`: the socket end to end (roles, hello, caps, budget, live updates, folders).
- `crates/ob-server/tests/admin_remote.rs`: the key way end to end: no admin ALPN while off or from an address outside
  `admin-from`, another certificate refused, roles, a wrong key, a forged signature and an expired key refused, a proof
  replayed on a second connection and one bound to another connection's exporter refused, a revoked key's and a
  changed role's live session closed within 2 s, the lockout after 3 failures, only a small `Hello` and `Prove` before
  the proof and the auth timeout, the session cap, a player joining on the same port while an operator is signed in.
- `crates/ob-server/tests/admin_cli.rs`: every `ob-server admin` command through the socket as the program runs it,
  the audit lines each action writes, `watch`, `record`, `key new`, `--from-journal`, `state repair`, and the SSH way
  through a fake `ssh` (python3) that forwards a socket as `-L` does.
- `crates/ob-admin` unit tests: the folder rule, targets and durations, `--json`'s keys, operator keys, ssh's
  arguments.

## Vectors

Each message's postcard bytes (without the frame header), in hex. `PRINT_VECTORS=1 cargo test -p ob-net-proto --test
admin_spec -- --nocapture` prints them; the test reads this table.

<!-- vectors -->
| Name | Bytes |
|---|---|
| `up-hello` | `00010d73747564696f20302e31362e30` |
| `up-prove` | `01090909090909090909090909090909090909090909090909090909090909090901010101010101010101010101010101010101010101010101010101010101010202020202020202020202020202020202020202020202020202020202020202` |
| `up-status` | `0201` |
| `up-sessions` | `03020064` |
| `up-players` | `04030032010201010372616301` |
| `up-player` | `0504012a98f28d9ea934` |
| `up-bans` | `060528280101` |
| `up-mutes` | `0706000a` |
| `up-audit` | `0807012a14010707070707070707070707070707070707070707070707070707070707070707` |
| `up-reports` | `0908000a` |
| `up-cases` | `0a09010014` |
| `up-subscribe` | `0b0a1f` |
| `up-kick` | `0c0b012a98f28d9ea9340029696d706f737369626c65206c6170206f6e20446f636b7320737072696e742c2033207265706f727473` |
| `up-mute` | `0d0c000707070707070707070707070707070707070707070707070707070707070707901c0029696d706f737369626c65206c6170206f6e20446f636b7320737072696e742c2033207265706f727473` |
| `up-unmute` | `0e0d0007070707070707070707070707070707070707070707070707070707070707070029696d706f737369626c65206c6170206f6e20446f636b7320737072696e742c2033207265706f727473` |
| `up-ban` | `0f0e000707070707070707070707070707070707070707070707070707070707070707000180f5240029696d706f737369626c65206c6170206f6e20446f636b7320737072696e742c2033207265706f727473` |
| `up-ban-permanent` | `0f0f00070707070707070707070707070707070707070707070707070707070707070702000029696d706f737369626c65206c6170206f6e20446f636b7320737072696e742c2033207265706f727473` |
| `up-unban` | `10100707070707070707070707070707070707070707070707070707070707070707000029696d706f737369626c65206c6170206f6e20446f636b7320737072696e742c2033207265706f727473` |
| `up-undo` | `11112a050c77726f6e6720706c61796572` |
| `up-case-note` | `1212071b61736b656420666f72206120636c6970206f6620746865206c617000` |
| `up-keys` | `1313` |
| `up-bye` | `14` |
| `up-audit-verify` | `1514` |
| `up-case` | `161507` |
| `down-welcome-local` | `000106302e31362e3006ff03010200d8040e4c616b6573696465206c6f626279` |
| `down-welcome-remote` | `000106302e31362e3006ff0300010808080808080808080808080808080808080808080808080808080808080808d80400` |
| `down-refused-session` | `01000001` |
| `refused-version` | `0101090002` |
| `refused-not-allowed` | `01010901` |
| `refused-bad-proof` | `01010902` |
| `refused-locked-out` | `01010903d804` |
| `refused-rate-limited` | `010109040106` |
| `refused-no-such-target` | `01010905` |
| `refused-target-left` | `01010906` |
| `refused-needs-key` | `01010907` |
| `refused-no-store` | `01010908` |
| `refused-undo-expired` | `01010909` |
| `refused-already-undone` | `0101090a` |
| `refused-too-long` | `0101090b809a9e01` |
| `refused-in-file` | `0101090c000c` |
| `refused-busy` | `0101090d` |
| `refused-out-of-order` | `0101090e` |
| `refused-no-such-action` | `0101090f` |
| `refused-no-such-case` | `01010910` |
| `refused-no-reports` | `01010911` |
| `refused-audit-failing` | `01010912` |
| `refused-invalid-length` | `0101091300` |
| `down-status` | `0201a03806302e31362e30061740190402010b02a8c002f0840e03000084079c18026001788407808080800401020101030105000100` |
| `down-sessions` | `03020202010c0c446f636b7320737072696e74060802010101dd24f00103000200000000a038` |
| `down-players` | `040301012a98f28d9ea934030552616365720107070707070707070707070707070707070707070707070707070707070707070113303132332d343536372d383961622d6364656601010c01301f030100` |
| `down-player` | `05042a98f28d9ea934030552616365720107070707070707070707070707070707070707070707070707070707070707070113303132332d343536372d383961622d6364656601010c01301f0301001103012a98f28d9ea934010909090909090909090909090909090909090909090909090909090909090909186c6170746f70206f6620746865206576656e74206c6561640a010007070707070707070707070707070707070707070707070707070707070707070113303132332d343536372d383961622d636465660105526163657201000180f524010029696d706f737369626c65206c6170206f6e20446f636b7320737072696e742c2033207265706f7274730001070001d8c1b29ea93401000107` |
| `down-bans` | `0605020201070707070707070707070707070707070707070707070707070707070707070713303132332d343536372d383961622d63646566000198fabfbeab34002a00e907026f700029696d706f737369626c65206c6170206f6e20446f636b7320737072696e742c2033207265706f72747398f28d9ea9340013666564632d626139382d373635342d33323130000001000c` |
| `down-mutes` | `0706010101012a98f28d9ea93400010878585f4772316566ffffffffffffffffff01002b020029696d706f737369626c65206c6170206f6e20446f636b7320737072696e742c2033207265706f72747398f28d9ea934` |
| `down-audit` | `0807012a98f28d9ea934010909090909090909090909090909090909090909090909090909090909090909186c6170746f70206f6620746865206576656e74206c6561640a010007070707070707070707070707070707070707070707070707070707070707070113303132332d343536372d383961622d636465660105526163657201000180f524010029696d706f737369626c65206c6170206f6e20446f636b7320737072696e742c2033207265706f7274730001070001d8c1b29ea93401002a012a0098f28d9ea934` |
| `down-reports` | `090801010598f28d9ea934070707070707070707070707070707070707070707070707070707070707070713303132332d343536372d383961622d63646566010c0d796f7520616c6c206368656174` |
| `down-cases` | `0a09010107070707070707070707070707070707070707070707070707070707070707070713303132332d343536372d383961622d63646566055261636572b89d8a9ea93498f28d9ea934000301012a98f28d9ea934010909090909090909090909090909090909090909090909090909090909090909186c6170746f70206f6620746865206576656e74206c6561640a010007070707070707070707070707070707070707070707070707070707070707070113303132332d343536372d383961622d636465660105526163657201000180f524010029696d706f737369626c65206c6170206f6e20446f636b7320737072696e742c2033207265706f7274730001070001d8c1b29ea9340100` |
| `down-subscribed` | `0b0a0b` |
| `down-done` | `0c0e2ad8c1b29ea93401` |
| `event-health` | `0d00a03806302e31362e30061740190402010b02a8c002f0840e03000084079c18026001788407808080800401020101030105000100` |
| `event-joined` | `0d012a98f28d9ea934030552616365720107070707070707070707070707070707070707070707070707070707070707070113303132332d343536372d383961622d6364656601010c01301f030100` |
| `event-left` | `0d022a` |
| `event-session` | `0d03010c0c446f636b7320737072696e74060802010101dd24f001` |
| `event-session-ended` | `0d04004d` |
| `event-action` | `0d052a98f28d9ea934010909090909090909090909090909090909090909090909090909090909090909186c6170746f70206f6620746865206576656e74206c6561640a010007070707070707070707070707070707070707070707070707070707070707070113303132332d343536372d383961622d636465660105526163657201000180f524010029696d706f737369626c65206c6170206f6e20446f636b7320737072696e742c2033207265706f7274730001070001d8c1b29ea9340100` |
| `event-report` | `0d060598f28d9ea934070707070707070707070707070707070707070707070707070707070707070713303132332d343536372d383961622d63646566010c0d796f7520616c6c206368656174` |
| `event-missed` | `0d0711` |
| `down-keys` | `0e1301090909090909090909090909090909090909090909090909090909090909090901019aa101186c6170746f70206f6620746865206576656e74206c6561640198f28d9ea934` |
| `down-signed-in` | `0f01` |
| `down-audit-checked` | `10142a011198f28d9ea934` |
| `down-case` | `111507070707070707070707070707070707070707070707070707070707070707070713303132332d343536372d383961622d63646566055261636572b89d8a9ea93498f28d9ea934000301012a98f28d9ea934010909090909090909090909090909090909090909090909090909090909090909186c6170746f70206f6620746865206576656e74206c6561640a010007070707070707070707070707070707070707070707070707070707070707070113303132332d343536372d383961622d636465660105526163657201000180f524010029696d706f737369626c65206c6170206f6e20446f636b7320737072696e742c2033207265706f7274730001070001d8c1b29ea9340100010598f28d9ea934070707070707070707070707070707070707070707070707070707070707070713303132332d343536372d383961622d63646566010c0d796f7520616c6c206368656174012a98f28d9ea934010909090909090909090909090909090909090909090909090909090909090909186c6170746f70206f6620746865206576656e74206c6561640a010007070707070707070707070707070707070707070707070707070707070707070113303132332d343536372d383961622d636465660105526163657201000180f524010029696d706f737369626c65206c6170206f6e20446f636b7320737072696e742c2033207265706f7274730001070001d8c1b29ea9340100` |
| `bytes-sign-in` | `6f7665726272696768742061646d696e207369676e2d696e207631000101010101010101010101010101010101010101010101010101010101010101020202020202020202020202020202020202020202020202020202020202020203030303030303030303030303030303030303030303030303030303030303030404040404040404040404040404040404040404040404040404040404040404` |
<!-- /vectors -->
