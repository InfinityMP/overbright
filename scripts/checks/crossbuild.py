#!/usr/bin/env python3
"""The cross-build determinism gate's runs, comparison and symbol check (crossbuild.sh; issue #704;
docs/developing/checks.md "Cross-build determinism gate").

  crossbuild.py runs REPO                       the runs, one a line: every world flow of the rate gate at every
                                                schedule (<flow>@<schedule>) and every recorded run (run:<file>)
  crossbuild.py run OUT REPO NAME=EXE[@wine]... every run with every build, one world per process; each run's ticks
                                                in OUT/runs/<build>/<run>.tsv, its output in <run>.log
  crossbuild.py compare OUT REF NAME...         every build's tables against REF's, tick for tick; the verdict lines
  crossbuild.py symbols EXE REPO                no simulation code (detmath.py's scope, not its tests) refers to a C
                                                library math function in EXE (a glibc build with line tables)
  crossbuild.py selfcheck OUT                   a planted call fails the symbol check (and its clean twin passes); a
                                                planted hash difference, a short table and a missing run fail the
                                                comparison (and identical tables pass)
  crossbuild.py make-run SEED WORLD SECONDS     a recorded run's file on stdout (how the files in
                                                scripts/checks/crossbuild/runs/ were made)

Environment: OB_CROSSBUILD_JOBS (runs side by side, default 4), NFSU2_ROOT (the game).
"""
import os, random, re, shutil, subprocess, sys, tempfile, time
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import detmath  # noqa: E402  (the simulation's scope and its test files)

# The world flows of the rate gate (crates/ob-world/src/restore_tests.rs FLOWS) and the drift race; its schedules.
FLOWS = ["firstrace", "firstdrag", "postrace", "racing", "explore", "outrun", "drift"]
SCHEDS = ["30", "60", "120", "200", "jitter:7"]
# The rate gate's flows with no world of their own (restore_tests.rs NO_WORLD): run by the game, not the world crate.
NO_WORLD = ["menus", "garage", "scenes", "replay"]
TEST = "crossbuild_tests::crossbuild_run"

# C library math functions whose last bit differs between libraries (and the compiler's integer-power helpers):
# the simulation must call none (ob_core::detmath instead). Exact functions (fmod, floor, ceil, trunc, round, rint,
# sqrt, fabs, copysign, fmin, fmax, ldexp, frexp) give the same bits everywhere and are not listed.
BANNED = {b + s for b in ("sin cos tan asin acos atan atan2 sinh cosh tanh asinh acosh atanh exp exp2 exp10 expm1 log "
                          "log2 log10 log1p pow cbrt hypot sincos fma erf erfc lgamma tgamma").split() for s in ("", "f")}
BANNED |= {"__powisf2", "__powidf2"}
REF = re.compile(r"^\s*([0-9a-f]+):.*# [0-9a-f]+ <([A-Za-z0-9_]+)(?:@[^>]*)?>")
CALL = re.compile(r"^\s*([0-9a-f]+):\s+(?:call|jmp)\s+[0-9a-f]+ <([A-Za-z0-9_]+)@plt>")


def runs(repo):
    out = [f"{f}@{s}" for f in FLOWS for s in SCHEDS]
    d = os.path.join(repo, "scripts/checks/crossbuild/runs")
    out += [f"run:{os.path.join(d, f)}" for f in sorted(os.listdir(d)) if f.endswith(".run")]
    return out


def label(run):
    return os.path.basename(run[4:])[:-4] if run.startswith("run:") else run.replace(":", "-")


def winpath(p):
    return "Z:" + os.path.abspath(p).replace("/", "\\")


def run_one(out, name, exe, wine, run):
    d = os.path.join(out, "runs", name)
    tsv, log = os.path.join(d, label(run) + ".tsv"), os.path.join(d, label(run) + ".log")
    p = winpath if wine else os.path.abspath
    env = dict(os.environ)
    spec = "run:" + p(run[4:]) if run.startswith("run:") else run
    env.update(OB_CROSSBUILD_RUN=spec, OB_CROSSBUILD_OUT=p(tsv), NFSU2_ROOT=p(os.environ["NFSU2_ROOT"]),
               NFSU2_CACHE_DIR=p(os.path.join(out, "cache-" + name)))
    cmd = (["wine"] if wine else []) + [exe, TEST, "--exact", "--ignored", "--nocapture", "--test-threads=1"]
    t = time.time()
    with open(log, "w") as f:
        rc = subprocess.run(cmd, env=env, stdout=f, stderr=subprocess.STDOUT, timeout=1800).returncode
    ok = judge(rc, open(log, errors="replace").read(), open(tsv, errors="replace").read() if os.path.exists(tsv) else None)
    return run, name, ok, rc, time.time() - t


def judge(rc, log, tsv):
    """Whether a run counts: the test passed and wrote its whole table (ending in the `end` line). Exit status 0, or
    -9 (SIGKILL) after all of that: a run that has already printed its verdict and written its table can be killed
    from outside while the process is still exiting (seen once in some thousands of Wine runs, at load 60-90 with the
    swap full; nothing in the gate or the project's tools sends it, and the kernel log shows no OOM kill). The kill
    changes no result: the verdict and the table are all the comparison reads. A kill before the test finished (no
    verdict, no `end` line), any other exit status, and a failed test still fail."""
    done = "test result: ok. 1 passed" in log and tsv is not None and tsv.rstrip("\n").rsplit("\n", 1)[-1].startswith("end\t")
    return done and rc in (0, -9)


def cmd_run(out, repo, builds):
    rs = runs(repo)
    bs = []
    for b in builds:
        name, exe = b.split("=", 1)
        wine = exe.endswith("@wine")
        bs.append((name, exe[:-5] if wine else exe, wine))
        os.makedirs(os.path.join(out, "runs", name), exist_ok=True)
        os.makedirs(os.path.join(out, "cache-" + name), exist_ok=True)
    jobs = max(1, int(os.environ.get("OB_CROSSBUILD_JOBS", "4")))
    bad = 0
    t0 = time.time()
    with ThreadPoolExecutor(jobs) as ex:
        for run, name, ok, rc, s in ex.map(lambda a: run_one(out, *a), [(n, e, w, r) for n, e, w in bs for r in rs]):
            if ok and rc != 0:
                print(f"NOTE: crossbuild {label(run)} {name}: finished (verdict and whole table written), then killed from outside (rc {rc}); counted")
            if not ok:
                bad += 1
                print(f"FAIL: crossbuild {label(run)} {name}: the run failed (rc {rc}; "
                      f"{os.path.join(out, 'runs', name, label(run) + '.log')})")
    for n, _, _ in bs:
        print(f"crossbuild runs: {n}: {len(rs)} runs")
    print(f"crossbuild runs: {len(rs) * len(bs)} processes in {time.time() - t0:.0f} s, {bad} failed")
    return 1 if bad else 0


def compare_tables(a, b):
    """None when the tables are equal, else where they first part (in words)."""
    la, lb = a.splitlines(), b.splitlines()
    if not la:
        return "the reference has no ticks"
    for i, (x, y) in enumerate(zip(la, lb)):
        if x != y:
            xa, ya = x.split("\t"), y.split("\t")
            if xa[0] == "end" or ya[0] == "end":
                return f"{'the end' if xa[0] == ya[0] else 'the length'} differs (line {i + 1})"
            if xa[1:2] != ya[1:2]:
                col = "the world's state hash"
            elif xa[2:3] != ya[2:3]:
                col = "the root hash"
            else:
                col = "the snapshot's checksum (a snapshot field)"
            return f"tick {xa[0]} differs ({col})"
    if len(la) != len(lb):
        return f"{len(lb)} lines against the reference's {len(la)}"
    return None


def cmd_compare(out, ref, names, repo=None):
    rs = sorted(f[:-4] for f in os.listdir(os.path.join(out, "runs", ref)) if f.endswith(".tsv"))
    if repo:
        want = sorted(label(r) for r in runs(repo))
        rs = want
    bad, ticks = [], 0
    for r in rs:
        try:
            a = open(os.path.join(out, "runs", ref, r + ".tsv")).read()
        except OSError:
            bad.append(f"{r}@{ref}")
            print(f"FAIL: crossbuild {r}: no table from {ref}")
            continue
        n = sum(1 for l in a.splitlines() if not l.startswith("end"))
        why = []
        for b in names:
            try:
                d = compare_tables(a, open(os.path.join(out, "runs", b, r + ".tsv")).read())
            except OSError:
                d = "no table"
            if d:
                why.append(f"{b}: {d}")
        if why:
            bad.append(r)
            print(f"FAIL: crossbuild {r}: " + "; ".join(why))
        else:
            ticks += n
            print(f"crossbuild {r}: {n} ticks equal in {', '.join([ref] + names)}, and the end")
    return bad, ticks, len(rs)


def symbol_uses(exe):
    """(address, function) of every reference to a banned function in EXE's code."""
    dis = subprocess.run(["objdump", "-d", "--no-show-raw-insn", exe], capture_output=True, text=True, check=True).stdout
    uses = []
    for line in dis.splitlines():
        m = REF.match(line) or CALL.match(line)
        if m and m.group(2) in BANNED:
            uses.append((m.group(1), m.group(2)))
    return uses


def frames(exe, addrs):
    """Each address's inline chain, innermost first: [(function, file)]."""
    out = {}
    for i in range(0, len(addrs), 500):
        chunk = addrs[i:i + 500]
        text = subprocess.run(["addr2line", "-i", "-f", "-C", "-a", "-e", exe] + ["0x" + a for a in chunk],
                              capture_output=True, text=True, check=True).stdout.splitlines()
        cur = None
        j = 0
        while j < len(text):
            l = text[j]
            if l.startswith("0x") and re.fullmatch(r"0x[0-9a-f]+", l):
                cur = format(int(l, 16), "x")
                out[cur] = []
                j += 1
                continue
            fn = l
            loc = text[j + 1] if j + 1 < len(text) else "??:0"
            out[cur].append((fn, loc.rsplit(":", 1)[0].split(" (discriminator")[0]))
            j += 2
    return out


def in_sim(path, repo):
    """The repo-relative path when PATH is simulation code (detmath.py's scope, not a test file), else None."""
    rel = os.path.relpath(path, repo) if os.path.isabs(path) else path
    if rel.startswith(".."):
        return None
    if rel in detmath.SKIP_FILE or detmath.is_test_file(rel):
        return None
    return rel if any(rel.startswith(d + "/") for d in detmath.DIRS) else None


def workspace(path, repo):
    if path.startswith("/rustc/") or "/.cargo/registry/" in path or "/rustlib/" in path or path.startswith("??"):
        return False
    rel = os.path.relpath(path, repo) if os.path.isabs(path) else path
    return not rel.startswith("..")


def cmd_symbols(exe, repo):
    uses = symbol_uses(exe)
    chains = frames(exe, [a for a, _ in uses]) if uses else {}
    hits, outside = {}, 0
    for a, fn in uses:
        chain = chains.get(format(int(a, 16), "x"), [])
        # The innermost frame in this repository decides: the library's inlined wrappers (std's f32::sin, glam's)
        # are passed over, a test's own call is a test's.
        first = next(((f, p) for f, p in chain if workspace(p, repo)), None)
        rel = first and in_sim(first[1], repo)
        if rel and "::tests::" not in first[0] and "_tests::" not in first[0]:
            hits.setdefault((rel, fn), set()).add(first[0])
        else:
            outside += 1
    for (rel, fn), fs in sorted(hits.items()):
        print(f"{rel}: calls the C library's {fn} (in {', '.join(sorted(fs))[:200]}): use ob_core::detmath")
    if hits:
        print(f"SYMBOLS: FAIL ({len(hits)} C library math calls in the simulation)")
        return 1
    print(f"SYMBOLS: ok (no C library math call in the simulation; {len(uses)} references to such functions, "
          f"{outside} of them outside it: tests, loaders, third-party crates)")
    return 0


# ---- recorded runs ---------------------------------------------------------------------------------------------
ACT = dict(throttle=1, brake=2, left=3, right=4, ebrake=5, nitrous=6, up=7, down=8)


def bits(*names):
    return sum(1 << ACT[n] for n in names)


def make_run(seed, world, secs):
    """Held actions in segments of 0.3–3 s (drag: the throttle held, gears up by taps, nitrous later)."""
    rnd = random.Random(seed)
    frames = secs * 60
    lines = [f"# a recorded run: made by crossbuild.py make-run {seed} {world} {secs} (a seeded script at the "
             f"controls, not a person)", f"world {world}", f"frames {frames}"]
    f, last = 0, None
    while f < frames:
        if world == "drag":
            held = ["throttle"] + (["nitrous"] if f > frames // 2 else [])
            tap = rnd.random() < 0.25
            if tap:
                held.append("up")
            n = 6 if tap else rnd.randint(40, 120)
        else:
            held = []
            r = rnd.random()
            held.append("brake" if r < 0.12 else "throttle" if r < 0.9 else None)
            s = rnd.random()
            held.append("left" if s < 0.25 else "right" if s < 0.5 else None)
            held.append("ebrake" if rnd.random() < 0.07 else None)
            held.append("nitrous" if rnd.random() < 0.15 else None)
            n = rnd.randint(18, 180)
        h = bits(*[x for x in held if x])
        if h != last:
            lines.append(f"{f} {h:x}")
            last = h
        f += n
    return "\n".join(lines) + "\n"


# ---- the gate's own test -----------------------------------------------------------------------------------------
PLANT_MAIN = """
mod sim {{ include!("{sim}"); }}
fn main() {{
    let x = std::hint::black_box(0.5f32);
    println!("{{}}", sim::step(x) + sim::generic::<f32>(x));
}}
"""
PLANT_SIM = """
#[inline(never)]
pub fn step(x: f32) -> f32 {{ {body} }}
#[inline]
pub fn generic<T: Into<f32>>(x: T) -> f32 {{ let x: f32 = x.into(); {body2} }}
"""


def plant(tmp, rel_sim, body, body2):
    """A small program whose simulation file REL_SIM holds BODY (out of line) and BODY2 (inlined into main)."""
    sim = os.path.join(tmp, rel_sim)
    os.makedirs(os.path.dirname(sim), exist_ok=True)
    with open(sim, "w") as f:
        f.write(PLANT_SIM.format(body=body, body2=body2))
    main = os.path.join(tmp, "src/bin/plant/main.rs")
    os.makedirs(os.path.dirname(main), exist_ok=True)
    with open(main, "w") as f:
        f.write(PLANT_MAIN.format(sim=sim))
    exe = os.path.join(tmp, "plant")
    subprocess.run(["rustc", "--edition", "2021", "-O", "-C", "debuginfo=line-tables-only", "-o", exe, main],
                   check=True, capture_output=True, text=True)
    return exe


def selfcheck(out):
    os.makedirs(out, exist_ok=True)
    tmp = tempfile.mkdtemp(prefix="crossbuild-self-", dir=out)
    fails = []
    try:
        # The symbol check: a planted call (out of line, and inlined into a caller outside the simulation) fails;
        # the same calls in a test file or outside the simulation's crates, and exact functions in it, pass.
        cases = [
            ("a planted sin() in ob-sim", "crates/ob-sim/src/planted.rs", "x.sin()", "1.0", 1),
            ("a planted powf() in ob-world, inlined", "crates/ob-world/src/planted.rs", "1.0", "x.powf(1.7)", 1),
            ("a planted atan2() in the game's sim", "crates/ob-game/src/sim/planted.rs", "x.atan2(0.3)", "1.0", 1),
            ("the same call in a test file", "crates/ob-sim/src/planted_tests.rs", "x.sin()", "x.cos()", 0),
            ("the same call outside the simulation", "crates/ob-assets/src/planted.rs", "x.sin()", "x.cos()", 0),
            ("exact functions in the simulation", "crates/ob-sim/src/planted.rs", "x % 0.3 + x.floor()", "x.sqrt()", 0),
        ]
        for what, rel, body, body2, want in cases:
            d = tempfile.mkdtemp(dir=tmp)
            exe = plant(d, rel, body, body2)
            print(f"--- {what}:")
            rc = cmd_symbols(exe, d)
            if rc != want:
                fails.append(f"{what}: symbols rc {rc}, want {want}")
        # The comparison: identical tables pass; a planted hash difference, a short table, a changed end and a
        # missing run fail, each naming where.
        base = "".join(f"{i}\t{i * 7919:016x}\t{i * 104729:016x}\n" for i in range(1, 101)) + "end\t00000000deadbeef\n"
        planted = base.replace(f"57\t{57 * 7919:016x}", f"57\t{57 * 7919 + 1:016x}")
        tables = {"same": base, "hash": planted, "short": "".join(base.splitlines(True)[:80]),
                  "end": base.replace("deadbeef", "deadbeee")}
        for name, other in tables.items():
            d = os.path.join(tmp, "cmp-" + name)
            for b, t in (("ref", base), ("other", other)):
                os.makedirs(os.path.join(d, "runs", b))
                with open(os.path.join(d, "runs", b, "flow@60.tsv"), "w") as f:
                    f.write(t)
            if name == "same":
                with open(os.path.join(d, "runs", "ref", "missing@60.tsv"), "w") as f:
                    f.write(base)
            print(f"--- compare: {name}:")
            bad, _, _ = cmd_compare(d, "ref", ["other"])
            want = ["missing@60"] if name == "same" else ["flow@60"]
            if bad != want:
                fails.append(f"compare {name}: failed runs {bad}, want {want}")
            if name == "hash" and compare_tables(base, planted) != "tick 57 differs (the world's state hash)":
                fails.append(f"compare hash: names {compare_tables(base, planted)!r}, want tick 57")
        # A run's verdict: killed (SIGKILL) after its verdict and its whole table still counts; killed before them, a
        # failed test, a short table and any other status do not.
        okl, tab = "test result: ok. 1 passed; 0 failed", "1\ta\tb\tc\nend\tb\tc\n"
        for what, rc, log, t, want in [
                ("clean run", 0, okl, tab, True), ("killed after finishing", -9, okl, tab, True),
                ("killed before the verdict", -9, "running", tab, False), ("killed before the end line", -9, okl, "1\ta\tb\tc\n", False),
                ("killed before any table", -9, okl, None, False), ("a failed test", 101, "test result: FAILED. 0 passed", tab, False),
                ("a crash after finishing", -11, okl, tab, False), ("a clean exit without verdict", 0, "", tab, False)]:
            if judge(rc, log, t) != want:
                fails.append(f"judge: {what}: want {want}")
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    if fails:
        print("\n".join("FAIL: " + f for f in fails))
        print("CROSSBUILD selfcheck: FAIL")
        return 1
    print("CROSSBUILD selfcheck: ok (planted C math calls fail the symbol check, out of line and inlined; tests, "
          "loaders and exact functions pass; a planted hash difference, a short table, a changed end and a missing "
          "run fail the comparison; a run killed after its verdict and table counts, one killed before them does not)")
    return 0


if __name__ == "__main__":
    a = sys.argv[1:]
    if not a:
        sys.exit(__doc__)
    c = a.pop(0)
    if c == "runs":
        print("\n".join(runs(a[0])))
    elif c == "run":
        sys.exit(cmd_run(a[0], a[1], a[2:]))
    elif c == "compare":
        bad, ticks, n = cmd_compare(a[0], a[1], a[2:], os.environ.get("OB_CROSSBUILD_REPO"))
        print(f"crossbuild compare: {n - len(bad)} of {n} runs equal, {ticks} ticks")
        sys.exit(1 if bad else 0)
    elif c == "symbols":
        sys.exit(cmd_symbols(a[0], a[1]))
    elif c == "selfcheck":
        sys.exit(selfcheck(a[0]))
    elif c == "make-run":
        sys.stdout.write(make_run(int(a[0]), a[1], int(a[2])))
    else:
        sys.exit(__doc__)
