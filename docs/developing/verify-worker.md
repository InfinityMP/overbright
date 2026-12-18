# The verify worker (`ob-verify-worker`)

A verified-play server (#689) re-simulates every submitted run with the re-simulation library
([Re-simulating a run](verify.md)). That means reading and running a file a stranger wrote. The verifier itself is
bounded (file size, lines, ticks, time; a panic in the world is caught), but the server does not rely on that alone:
each run is checked in a separate, locked-down process, the **verify worker** (crate `crates/ob-verify-worker`).

## What it does

```
server                                   worker process (one per run)
------                                   ----------------------------
Pool::submit(run) ── full? → Busy        lock down (no_new_privs, Landlock, seccomp)
   │ queue (bounded)                     read the request on stdin (limits, run)
   ▼                                     load the operator's data → world source (#729)
worker thread: run_one ── spawn ──────►  ob_verify::verify(run, here, source, limits)
   │  rlimits, clean env, cwd /           write the answer on stdout (report, sandbox layers)
   │  wall-clock deadline → kill          exit
   ▼
Verified { report, sandbox, log } ──► the caller stores it (the run store's results table, #730/#733)
```

- **`pool::Pool`**: `workers` threads (one worker process each at a time: the CPU cap) and a queue of `queue` runs.
  `submit` (a `Ticket` to wait on) and `submit_with` (a callback, for an async server) never block: a full queue
  answers `Busy` at once, so the server's own loop keeps answering while every worker is busy.
- **`pool::run_one`**: one run in one process, without the pool.
- **`child::serve`**: the worker's side. The `ob-verify-worker` program is `child::main` with the operator's data as
  its world source; a test or another tool can serve with any `WorldSource`.

Whatever the worker does, the caller gets a `Verified` whose report is an `ob_verify::Report`. A worker that crashes,
panics, passes a limit, runs out of time, writes no answer or a broken one is a run **refused** in plain words, never
an error of the server's:

| What happened | Report |
|---|---|
| The file is larger than `verify.max_bytes` | `Refused(Limit)`, before any process starts |
| Past the wall-clock limit | `Refused(Limit)`: "passed its time limit (N s) and was stopped" |
| Past the CPU limit (SIGXCPU) | `Refused(Limit)`: "passed its CPU limit" |
| Out of memory (allocation failed) | `Refused(Limit)`: "passed its memory limit" |
| Killed by another signal, a panic outside the verifier, a broken or missing answer, the program missing | `Refused(Stopped)` in words |
| The operator's data cannot be loaded | `Refused(CannotHere)`: "the server's game data: …" |
| Everything else | the verifier's own report, bit for bit the same as in-process |

## The pipes

The request (stdin): `OBVQ`, version 2, a head block (postcard, u32 length: the verifier's `Limits` and the gameplay
settings the run is verified under, as a run's `settings=` words them, at most 120 bytes of `a-z0-9+-`), the run's
length (u64) and its bytes. The settings come from the server (a trial's, after it checked the run's `settings=`
against them; [trials.md](trials.md)), never from the run; the worker verifies under them in place of its own. The answer (stdout): `OBVA`, version 2, a u32 length and a postcard `Answer { report, sandbox }`
(`crates/ob-verify-worker/src/wire.rs`). Both sides read with caps: the worker refuses a request whose run is past its
`max_bytes` (or 256 MiB) without reading it; the server reads at most `max_answer` bytes of answer and `max_log` of
error output.

## Threat model

**What it protects:** the server process, the machine it runs on, the operator's files and network, and other runs.
**Against:** a run file crafted to crash, hang or exhaust the verifier, or (the worst case) one that found a bug that
gives it control of the worker process.

- A crash, panic, hang or memory blow-up ends one worker process and refuses that one run. The server does not share
  memory with the worker, and the queue keeps answering.
- A worker taken over still cannot: open a file for writing or create one anywhere; read any file outside the
  operator's data folder; open any socket (TCP, UDP, Unix) or reach the network; start a program or another
  process; signal processes outside itself; gain privileges (setuid programs); map new executable memory.
- **What it does not protect:** a worker taken over can lie about **its own** run's verdict (it writes the answer).
  Rust's memory safety and the verifier's checked parsing make that unlikely; the answer still only reaches the
  board through the caller's checks (#733). It can also read the operator's prepared data (game files the operator
  already has) and burn CPU up to its limits.

## Limits (`pool::WorkerLimits`)

| Limit | Default | How |
|---|---|---|
| `verify` | `ob_verify::Limits::default()`: 64 MiB, 30 min of ticks, 120 s | the verifier's own checks ([Limits](verify.md#limits)) |
| `wall` | 180 s | the server kills the worker's process group (SIGKILL) at the deadline |
| `cpu_seconds` | 150 s | RLIMIT_CPU (soft; the hard limit one second later) |
| `memory_bytes` | 3 GiB | RLIMIT_AS (address space; a 30-minute race with its world fits with room) |
| `open_files` | 64 | RLIMIT_NOFILE |
| — | 0 | RLIMIT_FSIZE (any write to a file kills it), RLIMIT_CORE, RLIMIT_MEMLOCK, RLIMIT_MSGQUEUE |
| `max_answer` | 1 MiB | the answer read from stdout |
| `max_log` | 8 KiB | the error output kept for the log |

`PoolConfig::workers` is the number of runs checked at once (about one CPU core each; on a small server 1 or 2);
`queue` the number waiting. #727's budget is a three-minute run in 20 s or less on the reference CPU.

The worker also starts with a cleared environment (only `MALLOC_ARENA_MAX=2`), `/` as its working folder, its own
process group, `no_new_privs`, and dies with the server thread that started it (`PR_SET_PDEATHSIG`).

## The sandbox (Linux, no root needed)

Applied by the worker itself, before it reads a byte of the run (`crates/ob-verify-worker/src/lockdown.rs`):

1. **`no_new_privs`.**
2. **Landlock** (kernel 5.13+ for files, 6.7+ for TCP, 6.12+ for the scopes; the crate `landlock`, MIT OR
   Apache-2.0): files readable only beneath the `--data` folder, nothing writable anywhere; no TCP bind or connect;
   no abstract Unix sockets or signals reaching outside.
3. **seccomp**, a system-call allowlist (the crate `seccompiler` from Firecracker, Apache-2.0 OR BSD-3-Clause):
   reading files and folders, memory, threads, clocks, the pipes, exit. `openat` only without a write mode,
   create, truncate or append; `mmap`/`mprotect` never executable; `clone` only for threads; `tgkill` only on itself.
   Everything else (`socket`, `connect`, `execve`, `fork`, `ptrace`, `kill`, `ioctl`, …) answers ENOSYS.

The answer lists the layers that were applied (`Verified::sandbox`), e.g. `landlock: files read-only beneath the
data folder, no network` and `seccomp: system-call allowlist`; a missing one is named (an older kernel without
Landlock). Start the worker with `--require-sandbox` to refuse every run when a layer is missing.

**Other systems.** macOS and the BSDs get the resource limits and the clean start only. A Windows server's worker
(a job object and low integrity) is tracked in #691.

### More for operators

The worker's own sandbox needs nothing from the operator. To add another wall around the whole server, any of these
fit (the worker runs inside them unchanged):

- **systemd**: run `ob-server` as a service with `DynamicUser=yes`, `ProtectSystem=strict`, `ProtectHome=yes`,
  `PrivateTmp=yes`, `NoNewPrivileges=yes`, `ReadWritePaths=` the store's folder, `ReadOnlyPaths=` the prepared data,
  `MemoryMax=` and `CPUQuota=` for the whole server, `RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX`.
- **bubblewrap**: `bwrap --ro-bind / / --bind STORE STORE --dev /dev --proc /proc --unshare-pid -- ob-server …`.
- A container or VM of its own.

## Hooking in the operator's data (#729)

The worker asks a loader for what the verifier needs (`child::Loaded`): the `Here` it verifies under (build, math, the
data's hash, the gameplay settings) and a `Box<dyn WorldSource>`. The loader runs inside the sandbox, with the
`--data` folder readable and threads allowed (the game's car loaders work there: tested). The `ob-verify-worker`
program's loader (`operator_data` in `crates/ob-verify-worker/src/main.rs`) reads the operator's own copy at `--data`
(`OperatorCopy::open`, `OperatorData::load`) and hands the verifier an `ob_operator::OwnedOperatorSource`, the
time-trial world source that owns its data. Without `--data`, or on a copy that is not the known edition, it refuses
the run in words. The server (#733) starts a `Pool` with
`WorkerCommand { program: <path of ob-verify-worker>, args: ["--data", <prepared folder>] }` and stores each
`Verified::report` in the run store's results table.

Each run loads the operator's data afresh in its new process. Measured on the development machine (optimised test profile): the whole worker for a 2-tick run takes about 0.17 s,
of which the data load is most; the in-process load alone is about 0.2 s. If that proves too slow under load, a worker that loads once and then
forks a locked-down child per run is the next step (#733 measures it).

## Tests

`crates/ob-verify-worker/tests/worker.rs` (no libtest harness: the test binary is also the worker, started with
stub world sources, so the real lockdown and limits run):

- a recorded run verifies through the worker with the same report as in-process, and a changed input differs at the
  same tick; on Linux both sandbox layers are reported;
- a hostile source inside the worker can read the data folder and start a thread, and cannot read `/etc`, list `/` or
  `/home`, write or create a file in the data folder or `/tmp`, connect over TCP (a listener sees nothing), bind UDP,
  use a Unix socket, start a program or signal another process; the same probes outside the worker get through (the
  control);
- a source that loops is stopped at the wall limit, and at the CPU limit; one that eats memory at the memory limit;
- a panicking source or data loader is refused, with its message;
- a too-big file is refused before a worker starts; a request announcing a run past the limit is refused by the
  worker without reading it;
- garbage as the run, as the request and as the answer, a missing worker program and a bad option are refused in
  words;
- twelve runs submitted to a pool of two workers and a queue of three: some are `Busy` at once, every taken run
  verifies, never more than two workers run; with the worker stuck the queue still answers `Busy` at once;
- with `NFSU2_ROOT`: the game's car loader works inside the worker on the operator's copy.

`crates/ob-verify-worker/src/wire.rs` and `child.rs` hold the frame and option unit tests.
