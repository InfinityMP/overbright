#!/usr/bin/env python3
"""Run `cargo test`'s test binaries side by side (docs/developing/checks.md "Test binaries side by side").

    test_par.py [--jobs N] [--work DIR] -- cargo test ARGS...

`cargo test` runs its test binaries one after another. This runs the same `cargo test` command with a runner
(CARGO_TARGET_<host>_RUNNER) that only records each binary's command line, working folder and environment, exactly as
cargo would start it, and returns at once; the recorded binaries then run here, up to N at a time (TEST_JOBS, default
4), the longest first (by the times of the last run in the target folder, else by file size). Each binary still runs
as one process with its own libtest harness and RUST_TEST_THREADS, as under cargo. Doc tests run in cargo as before
(rustdoc runs them itself), side by side with the binaries.

The log on stdout is cargo's own, in cargo's order: after each "Running ..." line the whole output of that binary, then,
for a binary that failed, cargo's own "error: test failed" lines; so the result accounting of checks.sh ("N test
binaries, N results", the data-test count) reads it unchanged. Exit status: cargo's when it failed (a build error, a
doc test), else 101 when any binary failed (cargo's code for a failed test), else 0.
TEST_JOBS=1 runs one binary at a time (still through the runner); TEST_JOBS=0 runs plain `cargo test` (no runner).

Long binaries run in shards (TEST_SHARDS, default 3; 1 = off): a binary whose last run took over TEST_SHARD_MIN seconds
(default 300; with no history, one over TEST_SHARD_SIZE_MB, default 40 MB: the game test binary is 58 MB, the rest under 25) is listed (`--list`), its tests split into
2 x TEST_SHARDS groups of about equal recorded time (per test, from the last run; longest group first), and each group
runs as a process of its own with `--exact` names, TEST_JOBS processes at a time. The shards' outputs are put together into the one output of the binary: the same test lines,
one summed "test result" line, so the accounting is that of plain cargo. A test missing from the shards or run twice
makes the binary fail.

Tests that talk over the network (LAN discovery by broadcast, rooms, the server's ports) must not run in two processes
at once: their isolation (test_isolation's slots, the lobby tests' SERIAL lock) lives inside one process, and a
broadcast reaches every process of the run. Those tests stay together in ONE group (TEST_SHARD_TOGETHER, names containing
any of the listed pieces; default below), which runs as a single process, as the whole binary did before.

TEST_SKIP="path::of::test another::test" leaves the named tests out of every libtest binary that has them (exact full
names, as `--list` prints them; a name no binary has changes nothing). They are not run and not counted (libtest counts
them as "filtered out", as with --skip); the log says `test_par: skipped by TEST_SKIP: NAME` after the binary's output.
"""
import json
import os
import re
import signal
import subprocess
import sys
import tempfile
import threading
import time

ME = os.path.abspath(__file__)


def host_triple():
    out = subprocess.run(["rustc", "-vV"], capture_output=True, text=True, check=True).stdout
    for line in out.splitlines():
        if line.startswith("host: "):
            return line[6:].strip()
    raise RuntimeError("rustc -vV names no host")


def runner_var(triple):
    return "CARGO_TARGET_" + triple.upper().replace("-", "_").replace(".", "_") + "_RUNNER"


def record(spool, argv):
    """The runner side: write one job file (atomic rename) and return at once, printing nothing. Only cargo's test
    binaries (in a target folder's deps/) are recorded; anything else cargo or rustdoc starts through the runner (the
    doc tests, from a temporary folder of rustdoc's) runs here and now, as without a runner."""
    if os.path.basename(os.path.dirname(os.path.abspath(argv[0]))) != "deps":
        # rustdoc sets this for a merged doc-test binary only when no runner is configured (the binary then runs each
        # doc test in a process of its own); set as rustdoc does without one, so the doc tests run exactly as before.
        os.environ.setdefault("RUSTDOC_DOCTEST_BIN_PATH", argv[0])
        os.execv(argv[0], argv)
    job = {"argv": argv, "cwd": os.getcwd(), "env": dict(os.environ), "t": time.time_ns()}
    name = "%020d-%d" % (job["t"], os.getpid())
    tmp = os.path.join(spool, "." + name)
    with open(tmp, "w") as f:
        json.dump(job, f)
    os.rename(tmp, os.path.join(spool, name + ".json"))
    return 0


def key_of(path):
    # target/gate/deps/ob_world-2c11a561b9db335f -> ob_world (the hash changes with every build)
    b = os.path.basename(path)
    return b.rsplit("-", 1)[0] if "-" in b else b


def list_tests(job):
    """The tests of a binary, in its own order, or None (it runs whole). Only a plain run is split: no arguments of
    its own (a filter, --ignored or --skip would change what a shard runs)."""
    if len(job["argv"]) != 1:
        return None
    try:
        r = subprocess.run([job["argv"][0], "--list", "--format", "terse"], cwd=job["cwd"], env=job["env"],
                           capture_output=True, text=True, timeout=300, stdin=subprocess.DEVNULL)
    except (OSError, subprocess.TimeoutExpired):
        return None
    if r.returncode != 0:
        return None
    names = []
    for l in r.stdout.splitlines():
        if not l.strip():
            continue
        if not l.endswith(": test"):
            return None            # a benchmark or something else: not split
        names.append(l[:-6])
    if len(names) != len(set(names)) or not names:
        return None
    return names


# The game's network tests (docs/developing/checks.md "Shards"): the LAN / online / lobby / room / trial test modules.
TOGETHER_DEFAULT = "tests::online_ tests::lan_ tests::lobby_results tests::room_chat tests::trials_e2e"


def split_tests(names, times, n, together=()):
    """n groups of about equal time (greedy: longest test first onto the lightest group); a test with no recorded
    time counts as the median of the recorded ones (1 s when none)."""
    known = sorted(times[x] for x in names if x in times)
    dflt = known[len(known) // 2] if known else 1.0
    w = {x: times.get(x, dflt) for x in names}
    tog = [x for x in names if any(t in x for t in together)]
    names = [x for x in names if x not in set(tog)]
    n = max(1, n - 1) if tog else n
    groups = [[] for _ in range(n)]
    load = [0.0] * n
    for x in sorted(names, key=lambda x: (-w[x], x)):
        i = min(range(n), key=lambda i: (load[i], i))
        groups[i].append(x)
        load[i] += w[x]
    out = [(g, load[i]) for i, g in enumerate(groups) if g]
    if tog:
        out.append((tog, sum(w[x] for x in tog)))      # one process: its isolation is per process
    return out


TIME_RE = re.compile(r"\s<(\d+(?:\.\d+)?)s>\s*$")
TEST_RE = re.compile(r"^test (.+?) \.\.\. (ok|FAILED|ignored)\b")
RESULT_RE = re.compile(r"^test result: (\w+)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured;")
RUNNING_RE = re.compile(r"^running \d+ tests?$")


def merge_group(g):
    """The shards of one binary are done: one output in cargo's shape, one result, and a check that every listed test
    ran exactly once. Returns (rc, seconds of all shards, text, per-test seconds)."""
    out = ["", "running %d tests" % len(g["names"])]
    fails = []            # the shards' failure blocks, after all the test lines (as in one libtest run)
    seen = []
    times = {}
    tot = [0, 0, 0, 0]
    nres = 0
    rc = 0
    sumsecs = maxsecs = 0.0
    for c in g["children"]:
        sumsecs += c["secs"]
        maxsecs = max(maxsecs, c["secs"])
        rc = rc or c["rc"]
        with open(c["out"], "rb") as f:
            lines = f.read().decode("utf-8", "replace").splitlines()
        first = next((i for i, l in enumerate(lines) if RUNNING_RE.match(l)), None)
        last = max((i for i, l in enumerate(lines) if RESULT_RE.match(l)), default=None)
        if last is not None:
            m = RESULT_RE.match(lines[last])
            nres += 1
            for i in range(4):
                tot[i] += int(m.group(i + 2))
        infail = False
        skip = {x for x in (first, last) if x is not None}
        skip |= {x - 1 for x in skip if x > 0 and lines[x - 1] == ""}      # the blank line before each
        for i, l in enumerate(lines):
            if i in skip:
                continue
            if l == "failures:":
                infail = True
            if not infail:
                t = TIME_RE.search(l)
                if t:
                    l = l[:t.start()]
                tm = TEST_RE.match(l)
                if tm:
                    seen.append(tm.group(1))
                    if t:
                        times[tm.group(1)] = float(t.group(1))
            if l == "" and not infail:
                continue
            (fails if infail else out).append(l)
    out += fails
    out.append("")
    if nres == len(g["children"]):
        # (a shard that died has no result line: the binary has none either, as in plain cargo)
        out.append("test result: %s. %d passed; %d failed; %d ignored; %d measured; %d filtered out; finished in %.2fs" % (
            "FAILED" if tot[1] or rc else "ok", tot[0], tot[1], tot[2], tot[3], g["nskip"], maxsecs))
    cnt = {}
    for x in seen:
        cnt[x] = cnt.get(x, 0) + 1
    want = set(g["names"])
    problems = []
    missing = [x for x in g["names"] if x not in cnt]
    twice = sorted(x for x in cnt if cnt[x] > 1)
    extra = sorted(x for x in cnt if x not in want)
    if missing:
        problems.append("%d test(s) in no shard's output, e.g. %s" % (len(missing), ", ".join(missing[:5])))
    if twice:
        problems.append("%d test(s) run more than once, e.g. %s" % (len(twice), ", ".join(twice[:5])))
    if extra:
        problems.append("%d test(s) not in the list, e.g. %s" % (len(extra), ", ".join(extra[:5])))
    if sum(tot[:3]) != len(g["names"]) and nres == len(g["children"]):
        problems.append("the shards' results add up to %d tests, the list has %d" % (sum(tot[:3]), len(g["names"])))
    for p in problems:
        out.append("error: test_par: shards of %s: %s" % (g["key"], p))
    if problems:
        rc = rc or 1
    return rc, sumsecs, "\n".join(out) + "\n", times


def main(argv):
    jobs = int(os.environ.get("TEST_JOBS", "4") or "4")
    shards = int(os.environ.get("TEST_SHARDS", "3") or "3")
    skip = os.environ.get("TEST_SKIP", "").split()
    shard_min = float(os.environ.get("TEST_SHARD_MIN", "300") or "300")
    together = os.environ.get("TEST_SHARD_TOGETHER", TOGETHER_DEFAULT).split()
    shard_size = float(os.environ.get("TEST_SHARD_SIZE_MB", "40") or "40") * 1048576
    work = None
    while argv and argv[0] != "--":
        a = argv.pop(0)
        if a == "--jobs":
            jobs = int(argv.pop(0))
        elif a == "--work":
            work = argv.pop(0)
        else:
            print("test_par.py: unknown option %s" % a, file=sys.stderr)
            return 2
    if not argv or argv[0] != "--" or len(argv) < 2:
        print(__doc__, file=sys.stderr)
        return 2
    cmd = argv[1:]
    if jobs <= 0:
        os.execvp(cmd[0], cmd)
    triple = host_triple()
    rv = runner_var(triple)
    if os.environ.get(rv):
        # A runner of the caller's own (an emulator, a wrapper): cargo's plain order, nothing recorded.
        print("test_par: %s is set (%s): plain cargo test" % (rv, os.environ[rv]), flush=True)
        os.execvp(cmd[0], cmd)
    if work is None:
        work = tempfile.mkdtemp(prefix="test-par-", dir=os.environ.get("TMPDIR"))
    os.makedirs(work, exist_ok=True)
    work = os.path.abspath(work)
    spool = os.path.join(work, "spool")
    outd = os.path.join(work, "out")
    os.makedirs(spool, exist_ok=True)
    os.makedirs(outd, exist_ok=True)
    if any(c.isspace() for c in ME + spool + sys.executable):
        print("test_par: a path holds a space (%s, %s): plain cargo test" % (ME, spool), flush=True)
        os.execvp(cmd[0], cmd)
    tdir = os.environ.get("CARGO_TARGET_DIR", "target")
    hist_path = os.path.join(tdir, ".test-par-times.json")
    try:
        with open(hist_path) as f:
            hist = json.load(f)
    except (OSError, ValueError):
        hist = {}
    thist_path = os.path.join(tdir, ".test-par-test-times.json")      # per test: {binary key: {test: seconds}}
    try:
        with open(thist_path) as f:
            thist = json.load(f)
    except (OSError, ValueError):
        thist = {}
    groups = {}           # binary file name -> its shards

    env = dict(os.environ)
    env[rv] = "%s -I %s record %s" % (sys.executable, ME, spool)
    t0 = time.time()
    cargo = subprocess.Popen(cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    lines = []
    head_done = [False]
    in_doc = [False]

    def pump():
        # cargo's build output goes out live up to the first "Running" line; the rest is put together at the end.
        for raw in cargo.stdout:
            line = raw.decode("utf-8", "replace")
            lines.append(line)
            if line.lstrip().startswith("Doc-tests "):
                in_doc[0] = True
            if not head_done[0]:
                if line.lstrip().startswith(("Running ", "Doc-tests ")):
                    head_done[0] = True
                else:
                    sys.stdout.write(line)
                    sys.stdout.flush()

    pt = threading.Thread(target=pump, daemon=True)
    pt.start()

    seen = set()
    pending = []          # job dicts not started yet
    running = {}          # pid -> (job, Popen, start)
    done = {}             # basename -> job (with rc, secs, out)
    lock = threading.Lock()
    stop = [False]
    last_new = [time.time()]

    def on_term(sig, _frm):
        # The step's timeout (or a kill from outside): pass it on to the binaries started here, by their PIDs.
        stop[0] = True
        for pid in list(running):
            try:
                os.kill(pid, sig)
            except OSError:
                pass
        try:
            cargo.send_signal(sig)
        except OSError:
            pass

    signal.signal(signal.SIGTERM, on_term)
    signal.signal(signal.SIGINT, on_term)

    def scan():
        for n in sorted(os.listdir(spool)):
            if n.startswith(".") or not n.endswith(".json") or n in seen:
                continue
            seen.add(n)
            with open(os.path.join(spool, n)) as f:
                job = json.load(f)
            exe = job["argv"][0]
            k = key_of(exe)
            try:
                size = os.path.getsize(exe)
            except OSError:
                size = 0
            job["key"] = k
            # Longest first: the last run's seconds, else the file size as a stand-in (bigger binaries hold more tests).
            job["prio"] = (1, hist[k]) if k in hist else (0, size)
            job["env"].pop(rv, None)
            last_new[0] = time.time()
            long = shards > 1 and ((hist[k] >= shard_min) if k in hist else (size >= shard_size))
            names = list_tests(job) if (long or skip) else None
            hits = [x for x in skip if names and x in names]
            if hits:
                job["skipped"] = hits
                names = [x for x in names if x not in hits]
                if not (long and len(names) >= 4 * shards):
                    # not split: the binary runs whole, with libtest's own exact skips
                    job["argv"] = job["argv"] + [a for x in hits for a in ("--skip", x)] + ["--exact"]
            if not long or names is None or len(names) < 4 * shards:
                pending.append(job)
                continue
            # Twice as many groups as shards, longest first through the TEST_JOBS slots: a group that was weighed wrong (a
            # test's recorded seconds include its wait for test_isolation::exclusive()) no longer holds one shard back.
            parts = split_tests(names, thist.get(k, {}), shards * 2, together)
            g = {"key": k, "names": names, "children": [], "left": len(parts), "job": job, "nskip": len(hits)}
            groups[os.path.basename(exe)] = g
            for i, (grp, _load) in enumerate(parts):
                env = dict(job["env"])
                env["RUSTC_BOOTSTRAP"] = "1"          # libtest's --report-time: per-test seconds for the next split
                c = {"argv": [exe, "-Z", "unstable-options", "--report-time", "--exact"] + grp, "cwd": job["cwd"],
                     "env": env, "key": k, "group": g, "ntests": len(grp),
                     "outname": os.path.basename(exe) + ".shard%d.log" % (i + 1),
                     "prio": (1, _load) if _load > 0 and k in thist else ((1, hist[k] / len(parts)) if k in hist else (0, size / len(parts)))}
                g["children"].append(c)
                pending.append(c)

    def start(job):
        out = os.path.join(outd, job.get("outname") or os.path.basename(job["argv"][0]) + ".log")
        f = open(out, "wb")
        p = subprocess.Popen(job["argv"], cwd=job["cwd"], env=job["env"], stdout=f, stderr=subprocess.STDOUT,
                             stdin=subprocess.DEVNULL)
        f.close()
        job["out"] = out
        running[p.pid] = (job, p, time.time())

    while True:
        scan()
        # Reap.
        for pid, (job, p, st) in list(running.items()):
            rc = p.poll()
            if rc is not None:
                job["rc"] = rc
                job["secs"] = time.time() - st
                del running[pid]
                g = job.get("group")
                if g is None:
                    done[os.path.basename(job["argv"][0])] = job
                    continue
                g["left"] -= 1
                if g["left"] == 0:
                    j = g["job"]
                    j["rc"], j["secs"], text, tms = merge_group(g)
                    j["out"] = os.path.join(outd, os.path.basename(j["argv"][0]) + ".log")
                    with open(j["out"], "w") as f:
                        f.write(text)
                    if tms:
                        thist[g["key"]] = tms
                    done[os.path.basename(j["argv"][0])] = j
        cargo_done = cargo.poll() is not None
        if cargo_done and not os.path.exists(os.path.join(work, "cargo-done")):
            # cargo (its builds and the doc tests) has ended and freed the build folder: checks.sh's lanes go on.
            open(os.path.join(work, "cargo-done"), "w").close()
        # Start: once cargo has run through its binaries (it is in its doc tests, which come after every binary, or done;
        # or no new job for 5 s), so the longest is known before the first starts.
        settled = cargo_done or in_doc[0] or (pending and time.time() - last_new[0] > 5.0)
        if settled and not stop[0]:
            pending.sort(key=lambda j: j["prio"], reverse=True)
            while pending and len(running) < jobs:
                start(pending.pop(0))
        if cargo_done and not running and (not pending or stop[0]):
            scan()
            if not pending or stop[0]:
                break
        time.sleep(0.2)
    pt.join()
    crc = cargo.wait()
    wall = time.time() - t0

    # The log in cargo's order, each binary's output after its "Running" line.
    used = set()
    nfail = 0
    out = sys.stdout
    started = False
    for line in lines:
        s = line.lstrip()
        if not started:
            if s.startswith(("Running ", "Doc-tests ")):
                started = True
            else:
                continue
        out.write(line)
        if s.startswith("Running ") and line.rstrip().endswith(")") and "(" in line:
            path = line.rstrip()[:-1].rsplit("(", 1)[1]
            b = os.path.basename(path)
            job = done.get(b)
            if job is None:
                out.write("test_par: %s was not run (%s)\n" % (b, "stopped" if stop[0] else "no job recorded"))
                nfail += 1
                continue
            used.add(b)
            with open(job["out"], "rb") as f:
                out.write(f.read().decode("utf-8", "replace"))
            for x in job.get("skipped", []):
                out.write("test_par: skipped by TEST_SKIP: %s\n" % x)
            if job["rc"] != 0:
                nfail += 1
                why = ("signal: %d, %s" % (-job["rc"], signal.Signals(-job["rc"]).name) if job["rc"] < 0
                       else "exit status: %d" % job["rc"])
                out.write("error: test failed\n\nCaused by:\n  process didn't exit successfully: `%s` (%s)\n"
                          % (" ".join(job["argv"]), why))
    for b, job in sorted(done.items()):
        if b not in used:
            # A binary that ran but whose "Running" line cargo did not print: shown, and a failure.
            out.write("     Running %s (unmatched)\n" % job["argv"][0])
            with open(job["out"], "rb") as f:
                out.write(f.read().decode("utf-8", "replace"))
            nfail += 1
    failed = sorted(j["key"] for j in done.values() if j["rc"] != 0)
    if failed:
        out.write("error: %d test binaries failed:\n%s" % (len(failed), "".join("    %s\n" % k for k in failed)))
    if any("No rustdoc doctest environment variable provided" in l for l in lines):
        # The doc tests would have run differently from cargo without a runner (all in one process): a failure here.
        out.write("error: test_par: a merged doc-test binary ran without RUSTDOC_DOCTEST_BIN_PATH\n")
        nfail += 1
    busy = sum(j["secs"] for j in done.values())
    slow = sorted(done.values(), key=lambda j: -j["secs"])[:5]
    out.write("test_par: %d binaries, %d failed, %d at a time; %.0f s wall, %.0f s of binaries; slowest: %s\n" % (
        len(done), nfail, jobs, wall, busy, ", ".join("%s %.0f s" % (j["key"], j["secs"]) for j in slow)))
    out.flush()
    for g in groups.values():
        if g["left"] == 0:
            out.write("test_par: %s in %d shards of %s tests, %s s each\n" % (
                g["key"], len(g["children"]), "/".join(str(c["ntests"]) for c in g["children"]),
                "/".join("%.0f" % c["secs"] for c in g["children"])))
    out.flush()
    for j in done.values():
        hist[j["key"]] = round(j["secs"], 1)      # (a sharded binary: the shards' seconds added, so it stays "long")
    try:
        tmp = thist_path + ".%d" % os.getpid()
        with open(tmp, "w") as f:
            json.dump(thist, f, sort_keys=True)
        os.replace(tmp, thist_path)
    except OSError:
        pass
    try:
        tmp = hist_path + ".%d" % os.getpid()
        with open(tmp, "w") as f:
            json.dump(hist, f, indent=0, sort_keys=True)
        os.replace(tmp, hist_path)
    except OSError:
        pass
    if crc != 0:
        return crc
    return 101 if nfail else 0


if __name__ == "__main__":
    if len(sys.argv) >= 3 and sys.argv[1] == "record":
        sys.exit(record(sys.argv[2], sys.argv[3:]))
    sys.exit(main(sys.argv[1:]))
