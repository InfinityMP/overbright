# The verified-play protocol

The wire protocol between the game (or any client) and `ob-server --verified`: signing in with a key of the
player's own, submitting run files, time trials, attempt tokens, boards and ghosts. It is written from the code
(`crates/ob-net-proto/src/verified.rs`, `validate.rs`, `codec.rs`; the client in `crates/ob-net/src/verified.rs`; the
server in `crates/ob-server/src/verified.rs`) and tested against it: `crates/ob-net-proto/tests/verified_spec.rs`
holds a golden vector for every message, a second encoder written from the rules below that must give the same
bytes, and a check that fails when a message changes without a version bump. Running the server:
[Running a server](../running-a-server.md); what trials are: [trials.md](trials.md).

The room protocol (`PROTOCOL_VERSION`, ALPN `overbright/1`) is a different protocol with its own version, spec and
version table: [room-protocol.md](room-protocol.md). This page is about verified play only.

## Version rules

| Version | Built in | ALPN | Digest of the vectors |
|---|---|---|---|
| 1 | 0.12 (development) | `overbright-vp/1` | sha256:9d5b5675e6f14aef69ac94930aba702cfa7abe343cd4a6cfa5567e4cb8780ff4 |
| 2 | 0.12 | `overbright-vp/1` | sha256:6941583aaf32ee505d08fb3d9846e0d25b20cf1b9ebac27c4e8ff247caa38da7 |

The row above is the table the test reads: a row starts with `| <version> |` and carries `sha256:` and the digest of
the golden vectors (the SHA-256 of every vector's name, length and bytes, in the test's order).

- **`VERIFIED_VERSION` is a single number** (a `u16`), independent of the room protocol's. Client and server must
  speak the same one: the client says its version in the hello, the server compares it with its own and refuses
  another with [`VpRefusal::Version { server }`](#refusals), which names the server's version. The client reads that
  as "the server is newer: update the game" (server version above its own) or "the server is older: ask its operator
  to update it". Nothing is negotiated; there are no feature flags.
- Version 2 adds [witnessed runs](#witnessed-runs): the messages `Witness`, `Inputs`, `WitnessEnd`, `Watching` and
  `WitnessVerdict` at the end of their enums and the limit `INPUTS_PART`. Every version 1 vector is unchanged; the hello
  is too, so the ALPN stays `overbright-vp/1` and a version 1 client still reaches the hello and gets the refusal that
  names version 2.
- **The variant order of every enum is the wire format.** A new variant goes at the end; a changed field, a
  reordered variant or a changed limit that alters an encoding bumps the version, adds a row to the table above with
  the new digest (the old row stays) and gets new vectors. The test `the_spec_names_this_versions_digest` fails when
  the vectors changed and the version did not.
- **The ALPN names the transport and the version of the layout together**: `overbright-vp/1` is version 1. A server
  that serves verified play on its own answers this ALPN only (a meeting server does not answer it, and it answers
  neither the game's nor the meeting server's). A lobby or world server started with a store (#991) answers it beside
  the game's ALPNs on the same socket and tells the connections apart by the ALPN the handshake chose; a game's server
  without one does not offer it, and the client reports the handshake's `no_application_protocol` alert as "This
  server has no challenges" (`VpError::NotOffered`). A later version that changes the hello would take a new ALPN (`/2`); until then an
  older client reaches the hello and gets the refusal with the words to update.
- A release that has shipped a version never changes its vectors. A change made before the first release of a
  version may extend the version (new variants at the end of the enums are covered by new vectors and a new digest
  in the same row); the row is rewritten only in the change that makes it.

## Transport and framing

- QUIC with TLS 1.3 (`quinn`/`rustls`). The server's certificate is self-signed and made once (`--identity FILE`);
  the client may pin its SHA-256 (the launcher's server list does) or accept the first one it sees for that address.
  A client that has no pin gets another key for another certificate, so a server planted in the middle learns
  nothing it could use elsewhere.
- One connection, one **bidirectional stream**, opened by the client. Both directions carry **frames**: a `u16`
  little-endian length, then that many bytes of one message, encoded with [postcard](https://docs.rs/postcard)
  (version 1 wire format). A frame announcing more than `MAX_CONTROL` bytes ends the stream; the frame header is not
  counted in the cap.
- A decoded message must consume the frame exactly (no bytes after it), be well formed, and pass the validators
  below. A message that fails any of these is a protocol error: the server closes the connection (it answers
  `OutOfOrder` first when it can).
- Nothing is sent as a datagram.

### How values are encoded (the second encoder's rules)

| Type | Bytes |
|---|---|
| `u8` | one byte |
| `u16`, `u32`, `u64` | LEB128 varint, 7 bits a byte, low bits first, the high bit set while more follow |
| `i64` | zig-zag (`(n << 1) ^ (n >> 63)`), then as `u64` |
| `bool` | one byte, 0 or 1 |
| `String`, `Vec<T>` | the length as a varint, then the bytes, or the items one after another |
| `[u8; N]` | exactly N bytes, no length |
| `Option<T>` | 0, or 1 followed by the value |
| struct, tuple | the fields in order, no names, no padding |
| enum | the variant's index (declaration order, from 0) as a varint, then its fields |

Decoders accept overlong varints (the same value in more bytes) and re-encode them shorter; every decoder in the
crate is fuzzed with random, mutated and cut input (`tests/fuzz.rs`), never panics and never allocates more than the
frame holds.

## Limits

These are protocol limits: a sender must keep to them, and a receiver must refuse what is past them. The test checks
this table against the constants.

| Constant | Value | What it caps |
|---|---|---|
| `MAX_CONTROL` | 4096 | bytes of one message (a frame's payload) |
| `RUN_PART` | 3072 | bytes of run data in one `RunPart` or `GhostPart` |
| `INPUTS_PART` | 3072 | bytes of input lines in one `Inputs` |
| `MAX_RUN_BYTES` | 16777216 | the size of a run under this protocol; a server's own cap (sent in the challenge) is usually lower (default 4 MiB) |
| `TRIALS_PAGE` | 16 | trials in one `TrialList` |
| `BOARD_PAGE` | 20 | rows in one `BoardPage` |
| `MAX_CLASSES` | 4 | classes in a `ClassList` |
| `MAX_CLASS_CARS` | 32 | cars in one class |
| `TRIAL_ID_CHARS` | 24 | a trial id, ASCII, no spaces |
| `CAR_CHARS` | 16 | a car name, ASCII |
| `SETTINGS_CHARS` | 120 | a trial's `settings` words (printable ASCII here; the worker takes only `a-z`, `0-9`, `+`, `-`) |
| `NOTE_CHARS` | 200 | a plain-words note (`NotTheTrial`, `RunState::Refused`) |
| `NAME_CHARS` | 24 | a display name, characters (1 or more, no control characters) |

The largest encoded page of each kind, measured by the test with every field at its maximum: trial list 3341
bytes, board page 3097 (names counted at four bytes a character), class list 2186, ghost part 3117, run part 3075; all
fit in `MAX_CONTROL`.

## A session

1. The client opens the stream and sends `Hello { version }`.
2. The server answers `Challenge { version, nonce, max_run }`: its version, 32 fresh random bytes and the largest
   run it takes (1 to `MAX_RUN_BYTES`). Or `Refused(Version)` and the connection ends.
3. The client answers `SignIn { key, name, sig }`: its Ed25519 public key, the name boards show and a signature
   over the [sign-in bytes](#signed-bytes). The server checks the signature, then its ban list, then makes or finds the
   player. It answers `SignedIn { new_player }`, or refuses (`BadSignature`, `Banned`, `Full`) and ends the connection.
4. The client may now send any of the messages below, one request at a time (it waits for the answer; uploads and
   ghosts are the multi-message exchanges). `Bye` ends the session; so does closing the stream.
5. A session that does not sign in within the server's sign-in time (default 10 s) or that is silent for the idle time
   once signed in (default 60 s) is closed.

Anything out of order (a run before the sign-in, a second hello, a `RunPart` nobody announced) is answered
`Refused(OutOfOrder)` and ends the connection.

## Messages

Variant indexes are the wire's. Sizes are the encoded message without its 2-byte frame header. Every vector named
here is in `tests/verified_spec.rs`.

### Client to server (`VpUp`)

| # | Message | Fields | Size | What the server does | Vector |
|---|---|---|---|---|---|
| 0 | `Hello` | `version: u16` | 2 to 4 | Compares with its own version. | `up-hello` |
| 1 | `SignIn` | `key: [u8;32]`, `name: String`, `sig: Signature` (64 bytes) | 99 to 194 | Checks the signature, the ban list; stores the name. | `up-sign-in` |
| 2 | `SubmitRun` | `size: u32` (1 to `MAX_RUN_BYTES`), `hash: [u8;32]` (SHA-256 of the bytes), `sig: Signature` | 98 to 101 | Checks the size against its cap, the signature, the key's run count and rates; then `SendRun`. | `up-submit-run` |
| 3 | `RunPart` | `Vec<u8>` (1 to `RUN_PART`) | 2 to 3075 | Adds the bytes; after the last one checks the hash and that it is a run file. | `up-run-part` |
| 4 | `Bye` | none | 1 | Ends the session. | `up-bye` |
| 5 | `Trials` | `from: u16` | 2 to 4 | Answers a page of trials from the `from`-th. | `up-trials` |
| 6 | `Classes` | none | 1 | Answers the cars of each class. | `up-classes` |
| 7 | `StartAttempt` | `trial: String` (a trial id, 1 to `TRIAL_ID_CHARS` ASCII) | up to 26 | Gives an attempt token for that trial, if it is open. | `up-start-attempt` |
| 8 | `RunStatus` | `hash: [u8;32]` | 33 | Answers how that attempt run fared. | `up-run-status` |
| 9 | `Board` | `trial: String`, `from: u32` | up to 31 | Answers a page of that trial's board. | `up-board` |
| 10 | `Ghost` | `hash: [u8;32]` | 33 | Answers the ghost of a board run, in parts. | `up-ghost` |
| 11 | `Witness` | `token: [u8;32]` (an attempt token) | 33 | Watches that attempt live: `Watching`, or refuses as for the attempt's run (`AttemptUnknown`, `AttemptUsed`, `AttemptExpired`; `UnknownTrial` without trials). A second `Witness` while one is open is `OutOfOrder`. Version 2. | `up-witness` |
| 12 | `Inputs` | `lines: String` (1 to `INPUTS_PART` bytes: `I` records as the run file writes them, each ended by `\n`, printable ASCII) | up to 3075 | Stamps the arrival and feeds the lines to the pacer; no answer. Without an open `Witness`: `OutOfOrder`. More lines than the server's run cap: `TooLarge`, the connection ends. Version 2. | `up-inputs` |
| 13 | `WitnessEnd` | none | 1 | Ends the stream: `WitnessVerdict`. Without an open `Witness`: `OutOfOrder`. Version 2. | `up-witness-end` |

`Signature` is two arrays of 32 bytes one after the other (serde has no 64-byte array): 64 bytes, no length.
Messages 5 to 10 need a server with trials (`--game-dir`); without them the server answers `UnknownTrial` (`NoGhost`
for a ghost).

### Server to client (`VpDown`)

| # | Message | Fields | When | Vector |
|---|---|---|---|---|
| 0 | `Challenge` | `version: u16`, `nonce: [u8;32]`, `max_run: u32` (1 to `MAX_RUN_BYTES`) | after the hello | `down-challenge` |
| 1 | `SignedIn` | `new_player: bool` | after a good sign-in | `down-signed-in` |
| 2 | `SendRun` | none | after a good `SubmitRun`: send the bytes | `down-send-run` |
| 3 | `RunStored` | `hash: [u8;32]`, `new: bool` | after the last part matched; `new` false: the same bytes were stored before | `down-run-stored` |
| 4 | `Refused` | `VpRefusal` | see [Refusals](#refusals) | `refused-*` |
| 5 | `TrialList` | `from: u16`, `total: u16`, `day: u32`, `trials: Vec<TrialInfo>` (at most `TRIALS_PAGE`) | answer to `Trials`; `day` is days since 1970-01-01, UTC | `down-trial-list` |
| 6 | `ClassList` | `Vec<CarClass>` (at most `MAX_CLASSES`, each with at most `MAX_CLASS_CARS` cars of `CAR_CHARS`) | answer to `Classes` | `down-class-list` |
| 7 | `Attempt` | `trial: String`, `token: [u8;32]`, `expires: i64` (Unix seconds) | answer to `StartAttempt` | `down-attempt` |
| 8 | `Status` | `hash: [u8;32]`, `state: RunState` | answer to `RunStatus` | `down-status-*` |
| 9 | `BoardPage` | `trial: String`, `from: u32`, `total: u32`, `rows: Vec<BoardRow>` (at most `BOARD_PAGE`) | answer to `Board` | `down-board-page` |
| 10 | `GhostPart` | `hash: [u8;32]`, `offset: u32`, `total: u32`, `data: Vec<u8>` (at most `RUN_PART`) | answers to `Ghost`: parts in order until `offset + len = total` | `down-ghost-part` |
| 11 | `Watching` | `token: [u8;32]`, `slack_ms: u32` (the allowance, see below) | answer to `Witness` (version 2) | `down-watching` |
| 12 | `WitnessVerdict` | `token: [u8;32]`, `kept: bool`, `note: String` (at most `NOTE_CHARS`, no control characters; empty when kept) | answer to `WitnessEnd`: whether the inputs kept pace, and why not (version 2) | `down-witness-kept`, `down-witness-not-kept` |

Structures:

- `TrialInfo`: `id: String`, `route: String` (both at most `TRIAL_ID_CHARS`), `track: u16`, `backward: bool`,
  `laps: u32`, `class: u8`, `clock: Option<u32>` (the world clock the trial starts at in whole seconds; None: the game's
  own), `settings: String` (at most `SETTINGS_CHARS`; the gameplay settings the run must be recorded with, empty: all
  native), `opens: i64`, `closes: i64` (Unix seconds; `closes` 0: open-ended), `daily: bool`.
  The trial id is `tt-<track>-<f|b>.c<class>` for a time trial and `daily-<yyyymmdd>` for the daily run.
- `CarClass`: `class: u8`, `cars: Vec<String>`.
- `BoardRow`: `place: u32` (1-based; equal times share one), `name: String` (at most `NAME_CHARS`), `key: [u8;8]` (the
  first 8 bytes of the player's key), `ms: u64`, `mark: Mark`, `run: [u8;32]` (the run's SHA-256: the ghost to fetch).
- `Mark`: 0 `Verified` (re-simulated from its inputs after it was recorded), 1 `Witnessed` (re-simulated, and its
  inputs reached the server live as they were driven).
- `RunState`: 0 `Unknown` (no attempt run of that hash here), 1 `Queued` (waiting for the verify worker or being
  re-simulated), 2 `Verified { ms: u64, mark: Mark }`, 3 `Refused { note: String }` (at most `NOTE_CHARS`, no control
  characters).

### Refusals

`Refused(VpRefusal)`. A refusal of the hello or the sign-in ends the connection; a refusal of a request (a run, a
trial) leaves it usable. "Ends" below is what the code does, and a client must expect it.

| # | Refusal | Fields | Sent when | Ends the connection |
|---|---|---|---|---|
| 0 | `Version` | `server: u16` | the hello's version is not the server's | yes |
| 1 | `BadSignature` | none | a sign-in or a run signature does not verify | at sign-in |
| 2 | `OutOfOrder` | none | a message the state does not allow, a part past the announced size, an undecodable message | yes |
| 3 | `TooLarge` | `max: u32` | `SubmitRun`'s size is over the server's cap | no |
| 4 | `SlowDown` | `retry_ms: u32` | a rate limit or the verify queue is full; try again after that many milliseconds | when over the message or byte rate |
| 5 | `HashMismatch` | none | the bytes received do not hash to the announced hash | no |
| 6 | `NotARun` | none | not UTF-8 text with no NUL starting with `OBSIM ` | no |
| 7 | `Full` | none | the store is full, the key holds as many runs as the server keeps, or the store failed | at sign-in |
| 8 | `UnknownTrial` | none | no trials on this server, or no trial of that id is open now | no |
| 9 | `NoAttempt` | none | the run's header has no `attempt=` and the server keeps trial attempts only | no |
| 10 | `AttemptUnknown` | none | the token is not one this server gave this key | no |
| 11 | `AttemptUsed` | none | an earlier submission used the token for another run | no |
| 12 | `AttemptExpired` | none | the attempt's time is over (a daily run's attempt ends with its day plus a grace) | no |
| 13 | `NotTheTrial` | `why: String` (at most `NOTE_CHARS`) | the header is not the trial the token is for (route, track, laps, car class, clock, settings, free roam, no inputs) | no |
| 14 | `NoGhost` | none | no ghost of that hash (only a board's verified runs have one) | no |
| 15 | `Banned` | none | the operator banned this key | yes |

## Signed bytes

No message carries a signature over itself; two byte strings are built by the protocol crate
(`sign_in_message`, `run_message`) and signed with Ed25519 (RFC 8032, `ring`). Both are plain concatenations.

- **Sign-in**: `"overbright verified-play sign-in v1\0"` (`SIGN_IN_DOMAIN`, the NUL included), then the 32 bytes of the
  TLS exporter, then the server certificate's SHA-256 (32 bytes), then the challenge's nonce (32 bytes), then the
  player's public key (32 bytes). The exporter is `EXPORTER-overbright-vp-sign-in` (RFC 8446 section 7.5) with an empty context:
  32 bytes both ends derive from their TLS session. A signature therefore holds for that one connection to that one
  server; replayed on another connection or relayed by a server in the middle it does not verify. Vector
  `bytes-sign-in`.
- **Run submission**: `"overbright verified-play run v1\0"` (`RUN_DOMAIN`), the server certificate's SHA-256, the run's
  SHA-256 and the run's size as a `u32` little-endian. It is bound to the server, not to the connection: the server
  keeps the signature beside the run as the player's own claim to it. Vector `bytes-run`.

## Runs and attempt tokens

- A run is a text file (`docs/modding/asset-format/runs.md`): UTF-8, no NUL, the first line the `OBSIM` header. A
  server stores nothing else (`NotARun`). Whether it re-simulates is the verify worker's question.
- Upload: `SubmitRun` (size, hash, signature) is answered `SendRun`; the client sends the bytes as `RunPart`s of at
  most `RUN_PART` bytes until `size` bytes were sent (a part that would pass `size` is `OutOfOrder`); the server
  answers once, `RunStored` or a refusal. One run is in flight per connection; a `SubmitRun` while one is open is
  `OutOfOrder`.
- Attempt tokens (servers with trials): `StartAttempt { trial }` gives 32 random bytes bound to this key and this
  trial, used once, valid until `expires`. The run names it in its header as `attempt=` and 64 lowercase hex digits
  (`attempt_word`; exactly one such word, else the run is refused as `NotTheTrial`). The server checks, in this
  order: the header reads and names one token (`NoAttempt`); the token is this key's (`AttemptUnknown`); it is
  unused (`AttemptUsed`; the same run sent again under its own token is answered `RunStored { new: false }`, so a
  submission repeated after a broken link learns the run is in); it is not past its end (`AttemptExpired`); the header is the token's trial
  (`NotTheTrial`); only then is the run stored, the token marked used and the run queued for the worker. A full
  verify queue gives the token back and answers `SlowDown { retry_ms: 30000 }`.
- `RunStatus { hash }` is answered `Queued` until the worker has a verdict, then `Verified` (with the re-simulation's
  time, never the run's claim) or `Refused` with the reason in words.

## Witnessed runs

Version 2 (#732). A run recorded offline can be driven with the whole game slowed down and still verify (every tick is
the game's own). A witnessed run rules that out: its inputs reached the server while they were driven, in step with the
server's clock.

1. Right after `Attempt`, on the same connection, the client sends `Witness { token }`; the server answers `Watching`.
2. While the player drives, the client sends the run's `I` lines as the recording writes them (`Inputs`, about every
   100 ms of real time; the game sends whatever it recorded since the last one). Nothing comes back.
3. The server stamps each `Inputs` with its own monotonic clock on arrival. It checks that the ticks follow one
   another from 0 and that each `dt` is one the game makes (above 0, at most 0.1 s), sums the `dt`s into the run's own
   time `r`, and takes the **lag** `a - r` (arrival minus run time, at the batch's last tick). Driving in step with the
   clock keeps the lag at the network's delay, whatever the frame rate (the game sends the lines of the ticks each
   frame took). A game slowed down or paused falls behind: the lag grows. Inputs replayed faster than driven run
   ahead: it shrinks.
4. **The pacing rule**: the lag's range over the whole stream (largest minus smallest) must stay within the allowance
   `slack + drift × r`: by default 3 s plus 0.5 % of the run's time (`VpConfig::witness`; `slack_ms` in `Watching`
   says the slack). The slack covers latency changes, jitter, QUIC retransmissions and a short drop (the lines then
   arrive late and in a burst); the drift covers two machines' clocks. Past it, the stream is not kept, with the
   reason in words (how far behind or ahead, at which run time).
5. `WitnessEnd` (after the finish) is answered `WitnessVerdict`. The server keeps, in memory and for this attempt only,
   whether the stream was kept, its tick count and the SHA-256 of its lines (each line and a newline, in order).
6. The run is then submitted as any attempt run (`SubmitRun`, usually on the same connection). The attempt's run is
   **witnessed** when the stream was kept, by the same key, and the run's `I` lines are exactly the lines that came
   live (same count, same hash). It is then re-simulated as before; a verified, witnessed run has `Mark::Witnessed` in
   `RunState::Verified` and on its board row. Any other run of the attempt (no stream, a stream not kept, other
   inputs, a server restarted in between) is `Mark::Verified` if it verifies. The stream is used up only when its
   attempt takes the run: an upload refused on the way (a full verify queue, or the same run already in through another
   connection) leaves the mark to the upload that gets the run in.

A client whose link fails on the way stops streaming but keeps recording; the run is submitted as before (a new
connection when the old one is gone) and verifies without the mark. The game never waits on the stream: the lines go
through a channel to the network thread.

Limits: `Inputs` have their own rate (default a burst of 200, 1,800 a minute per connection) beside the other
messages'; a stream's lines may not pass the server's run cap. At most `max_witnessed` (4,096) ended streams wait for
their runs; past that the oldest goes (its run is then verified only).

What it does not rule out: a run driven in advance (slowed down) and replayed live in step with the clock. A time
trial's drive does not depend on its token (no traffic, no rivals), so such a replay re-simulates. The mark proves the
inputs came in real time, not that a person made them then.

## Boards and ghosts

- `Board { trial, from }`: the trial's best verified time per key, 20 rows a page, equal times share a place and the
  earlier submission comes first. A banned key's rows are left out. The key bytes in a row are the first 8 of the
  player's key (two players of one name stay apart).
- `Ghost { hash }`: the run's ghost as `GhostPart`s in order, each at most `RUN_PART` bytes; `offset` of the first is 0
  and the last ends at `total`. A ghost is the run without its input lines (`inputs=0`, no `attempt=`): positions
  only, so it never verifies as anyone's run. A receiver must refuse a part whose `offset + data.len()` passes
  `total`, and a `total` over `MAX_RUN_BYTES`.

## What a server must refuse

A conforming server refuses, and keeps no state for:

1. another protocol version (at the hello); a sign-in with a bad signature; a banned key;
2. any message the session's state does not allow, a second upload in flight, a part over `RUN_PART` or past the
   announced size, a frame over `MAX_CONTROL`, bytes after a message, an unknown variant, an invalid value (a name
   with control characters or over `NAME_CHARS`, a trial id that is not ASCII or too long, a run size of 0 or over
   `MAX_RUN_BYTES`);
3. a run over its own cap (before it takes any bytes), a run whose signature does not verify against its key and
   its own certificate hash, bytes that do not match the hash, a file that is not a run;
4. a run when the key holds as many as the server allows or the store is full (a full store never drops data by
   itself);
5. an attempt run that fails any check of [attempt tokens](#runs-and-attempt-tokens), free-roam runs and races that
   are not time trials, a run without inputs, a copy of another key's inputs;
6. more than its limits allow: messages, connections, submissions and bytes per connection, address and key. The
   limits are the operator's policy (the defaults are in [ob-server.md](ob-server.md#verified-play-server---verified));
   the protocol only says that a server answers `SlowDown` (or ends the connection past the message rate) and does not
   hold unbounded state for a client.

A conforming client refuses a `Challenge` whose version is not its own, a `max_run` of 0 or over `MAX_RUN_BYTES`, and
any message that fails the validators; it sends nothing before the challenge.

## The verify worker's pipes (version 2)

A server hands each run to a separate, locked-down process ([verify-worker.md](verify-worker.md)). The request and the
answer have their own version, independent of the network protocol's; both sides read with caps.

- **Request** (worker's stdin): `OBVQ`, one byte `2`, the head's length as a `u32` little-endian (at most 1024), the
  head (postcard: the verifier's limits `max_bytes: usize`, `max_line: usize`, `max_lines: usize`, `max_ticks: u64`,
  `max_seconds: Option<f64>`, then `settings: String` of at most 120 bytes of `a-z0-9+-`), the run's length as a `u64`
  little-endian, and the run's bytes. The settings come from the server (the trial's, after it checked the run's own),
  never from the run. A worker refuses a run past the limits' `max_bytes` (or 256 MiB) without reading it.
- **Answer** (worker's stdout): `OBVA`, one byte `2`, a `u32` little-endian length, then exactly that many bytes of
  postcard `Answer { report, sandbox }`, and nothing after. The server reads at most its `max_answer` (1 MiB) and
  refuses anything else in words ("a broken or missing answer" refuses the run; it never errors the server).
- A different version byte, magic or length is refused by either side; there is no negotiation.

## Tests

- `crates/ob-net-proto/tests/verified_spec.rs`: this page's vectors, second encoder, version table and limits table.
- `crates/ob-net-proto/tests/fuzz.rs`: every message is round-tripped, mutated, cut and thrown random bytes.
- `crates/ob-net-proto/tests/vectors.rs`: the older golden bytes (room protocol and the first verified vectors).
- `crates/ob-server/tests/verified.rs`, `trials.rs`: the protocol over loopback QUIC, with the real worker;
  `trials.rs` `witnessed_runs_on_lossy_links_at_any_frame_rate` drives bots live at 30, 60, 120 and 200 fps over
  seeded lossy links (witnessed), at half speed and through a 4 s outage (verified only).
- `crates/ob-server/src/witness.rs`: the pacing rule's unit tests (latency, jitter, batching, slow and fast streams,
  short and long drops, gaps).
- `crates/ob-server/tests/trials.rs` `a_whole_session_over_a_lossy_link`: the network gate. A server and three bots
  (30, 60 and 200 fps) over a seeded link of 40 ms ± 10 ms and 2 % loss in both directions (the `linux-netem` case's
  link): each signs in, reads the trial and class lists, takes an attempt, streams its inputs live, submits, polls its
  verdict and reads the board on ONE connection, with no fall-back to another. Every run must be verified and witnessed at
  the time its own world reached and have its row on the board; a round trip must take at least two one-way delays, so a
  link that shaped nothing fails. It runs in the same process as the server (a link of `ob_net::LinkProfile`), not
  through `tc netem` in containers: the verified protocol has no client in the dev game for a container to run, and the
  in-process link is seeded, so a failure repeats. Not covered here: kernel-level loss on real sockets, and reordering
  (`LinkProfile::poor` and `broadband` in `witnessed_runs_on_lossy_links_at_any_frame_rate` have it).
- Stalls of the test machine: the bots, their client and the server share one process and are judged against the
  server's wall clock, so a machine that stops running the process for seconds (a loaded gate machine, swapping) makes
  every stream fall behind at once, exactly as a paused game does, and the server rightly does not witness them. Both
  live tests run a stall meter (a thread that notes each wake 250 ms or more late) and accept a bot in time with the
  clock as verified only when the server said it fell *behind* by no more than the longest stall in its stream plus
  1.5 s of link; a stream that falls behind with no stall to explain it still fails.
- Stalls and the game's own tests (`trials_e2e`, `server_boards`): a game and a server in one process also lose their
  connections when the machine does not run the process for longer than QUIC's idle time (6 s) or the client's read wait
  (8 s): the list never comes ("timed out waiting for the list", the dialog says "Could not connect") and a witnessed
  stream is "not witnessed: the link to the server broke". Those tests give both ends minutes instead
  (`tests::PATIENCE`: `VpConfig::quic_idle`, the server's sign-in and idle times, and the trials client's
  `Config::patience`, which sets its waits and `ob_net::verified::connect_idle`'s QUIC idle time); the player's own
  client never has a patience. Reproduce with SIGSTOP of the test process for 8 s while its connections are open
  (about 1 s after it starts); `a_patient_connection_lives_through_a_stall_of_its_process` has the control. Not
  covered: a stall longer than `WITNESS_STALL` (10 s) during a witnessed stream, and the world server's closing wait
  (`online_world` tests).

The lobby protocol and the shared world room are versions of the room protocol (`PROTOCOL_VERSION`), not of this one;
this protocol changes its version only when a message layout changes (2: witnessed runs).
