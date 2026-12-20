#!/usr/bin/env python3
"""The shared-traffic case's judge (#864, online_two_hosts.sh case `server-traffic`).

    traffic_trace.py scenario DIR   four games' traces DIR/game{1..4}/trace.txt (dev::traffic_tap), the scenario of
                                    `traffic_phase`: game 1 the owner and leaving, game 4 late, game 3 split away and back

Prints KEY=value lines and, per broken rule, `FAIL: ...`; exit 1 when any rule broke. The rules (see the case in
online_two_hosts.sh and docs/developing/online-test-network.md, "The server-traffic case"):
  agree      every car a game received is, to the bit, the car some game sent at that same send time; two games never
             disagree about a car at one time; every member receives plenty
  drawn      the cars as drawn at the same grid time of the server's clock agree to the bit in every game that draws them
  once       a game's send lists each car once (the server refuses a batch that names a car twice and removes the player)
  takeover   after the owner leaves one of the others becomes the owner within 3 s, and the cars it sends carry on from
             where the old owner's were (identities kept, no jump); every car of the old owner's that the new owner had
             received and that was within the despawn distance (250 m) of a game still there is sent on by the new owner
  near       every car a game sends is within 600 m (the group's keep distance) of a player of its group (`pos` lines):
             a game that joins hands over only the cars near the group, never the ones it placed far away
  late       the late game gets cars the owner had sent before it came, within 3 s of entering
  split      the game put far away is alone within 2 s and gets no cars while away; back, it is in the group again
             within 3 s; one owner in the group at the end; never two owners of one group at once
"""
import re
import sys
from collections import defaultdict

fails = []


def fail(msg):
    fails.append(msg)
    print("FAIL: " + msg)


def parse(path):
    S, R, D, E = {}, {}, {}, []
    with open(path) as fh:
        for line in fh:
            f = line.split()
            if not f:
                continue
            if f[0] in ("S", "R"):
                (S if f[0] == "S" else R).setdefault((int(f[1]), int(f[2])), []).append(
                    (f[3], float(f[4]), float(f[5]), float(f[6]), float(f[7])))
            elif f[0] == "D":
                D[(int(f[1]), int(f[2]))] = f[3]
            elif f[0] == "E":
                E.append((int(f[1]), " ".join(f[2:])))
    return S, R, D, E


def finish():
    print("TRAFFIC_TRACE: " + ("FAIL" if fails else "PASS"))
    sys.exit(1 if fails else 0)


def main():
    if len(sys.argv) != 3 or sys.argv[1] != "scenario":
        sys.exit("usage: traffic_trace.py scenario DIR")
    d = sys.argv[2]
    G = {}
    for n in (1, 2, 3, 4):
        try:
            G[n] = parse(f"{d}/game{n}/trace.txt")
        except OSError:
            fail(f"game {n} wrote no trace")
    if len(G) != 4:
        finish()
    # Server times as seconds from the first event of all (the clock is the server's, 32 bits of microseconds).
    ref = min(t for g in G.values() for t, _ in g[3])

    def sec(t):
        return (((t - ref) + 2**31) % 2**32 - 2**31) / 1e6

    # ---- once
    twice = {n: sorted({k[1] for k, v in G[n][0].items() if len(v) > 1}) for n in G}
    for n, ids in twice.items():
        print(f"game{n}_cars_sent_twice_in_one_send={len(ids)}" + (f" {ids[:8]}" if ids else ""))
        if ids:
            fail(f"game {n} listed {len(ids)} cars twice in one send: {ids[:8]}")

    # ---- agree
    sent = {}
    for n, (S, R, D, E) in G.items():
        for k, v in S.items():
            for x in v:
                if k in sent and sent[k][0] != x[0]:
                    fail(f"game {n} and game {sent[k][1]} sent different cars at {sec(k[0]):.3f} s (car {k[1]})")
                sent.setdefault(k, (x[0], n, x))
    tot = bad = lone = 0
    for n, (S, R, D, E) in G.items():
        got = 0
        for k, v in R.items():
            for x in v:
                got += 1
                tot += 1
                if k not in sent:
                    lone += 1
                elif sent[k][0] != x[0]:
                    bad += 1
        print(f"received_game{n}={got}")
        if n != 1 and got < 100:  # game 1 is the owner and receives none
            fail(f"game {n} received only {got} cars")
    print(f"received_total={tot} differing_from_sent={bad} without_a_send={lone} sends={len(sent)}")
    if bad or lone:
        fail(f"{bad} received cars differ from the car sent at that time and {lone} have no send")

    # ---- drawn
    seen = defaultdict(dict)
    for n, (S, R, D, E) in G.items():
        for k, h in D.items():
            seen[k][n] = h
    both = sum(1 for v in seen.values() if len(v) > 1)
    differ = sum(1 for v in seen.values() if len(set(v.values())) > 1)
    print(f"drawn_cars_in_two_or_more_games={both} drawn_differing={differ}")
    if both < 10:
        fail(f"only {both} cars drawn in two games at one grid time")
    if differ:
        fail(f"{differ} of {both} cars drawn at one grid time differ between games")

    # ---- events
    ev = {n: [(sec(t), x) for t, x in G[n][3]] for n in G}

    def first(n, pat, after=-1e9):
        return next(((t, x) for t, x in ev[n] if t >= after and re.search(pat, x)), None)

    # Each game's player place over time (`pos` lines), and when it is in a group (a role of a group until another
    # role, `role alone`, or its leaving).
    pos = {n: [(t, float(x.split()[1]), float(x.split()[2])) for t, x in ev[n] if x.startswith("pos ")] for n in G}
    in_group = {}
    for n in G:
        spans, cur = [], None
        end = max([t for t, _ in ev[n]] + [0])
        for t, x in ev[n]:
            m = re.match(r"role group (\d+) epoch \d+ (owner|member)", x)
            if m or x == "role alone" or x in ("owner leaves", "leaves"):
                if cur is not None:
                    spans.append((cur, t))
                    cur = None
                if m:
                    cur = t
        if cur is not None:
            spans.append((cur, end))
        in_group[n] = spans

    def place(n, t):
        p = [q for q in pos[n] if q[0] <= t]
        return (p[-1][1], p[-1][2]) if p else None

    def grouped(n, t):
        return any(a <= t <= b for a, b in in_group[n])

    owner_spans = {}  # n -> [(from, to, group)]
    for n in G:
        spans, cur = [], None
        end = max([t for t, _ in ev[n]] + [0])
        for t, x in ev[n]:
            m = re.match(r"role group (\d+) epoch \d+ (owner|member)", x)
            if m or x == "role alone" or x in ("owner leaves", "leaves"):
                if cur:
                    spans.append((cur[0], t, cur[1]))
                    cur = None
                if m and m.group(2) == "owner":
                    cur = (t, int(m.group(1)))
        if cur:
            spans.append((cur[0], end, cur[1]))
        owner_spans[n] = spans
        print(f"game{n}_owner_spans=" + ";".join(f"{a:.1f}-{b:.1f}" for a, b, _ in spans))

    # ---- takeover
    gone = first(1, r"^owner leaves$")
    if not gone or not owner_spans[1]:
        fail("game 1 was never the owner or never left")
        finish()
    tl = gone[0]
    nxt = sorted((a, n) for n in (2, 3, 4) for a, b, g in owner_spans[n] if a >= tl - 0.5)
    if not nxt:
        fail("nobody took over after the owner left")
        finish()
    tn, new = nxt[0]
    print(f"owner_left_at={tl:.2f} new_owner=game{new} took_over_after_s={tn - tl:.2f}")
    if tn - tl > 3.0:
        fail(f"the new owner took over {tn - tl:.1f} s after the old one left")
    old_last, new_first = {}, {}
    for (t, i), v in G[1][0].items():
        if tl - 1.5 <= sec(t) <= tl + 0.5:
            old_last[i] = (sec(t), v[0][1], v[0][2], v[0][3], v[0][4])  # time, x, y, vx, vy
    for (t, i), v in sorted(G[new][0].items(), key=lambda kv: kv[0][0]):
        if sec(t) >= tn - 0.2 and i not in new_first:
            new_first[i] = (sec(t), v[0][1], v[0][2])
    carried = [i for i in old_last if i in new_first]
    errs = []
    for i in carried:
        t0, x, y, vx, vy = old_last[i]
        t1, nx, ny = new_first[i]
        errs.append(((nx - (x + vx * (t1 - t0))) ** 2 + (ny - (y + vy * (t1 - t0))) ** 2) ** 0.5)
    errs.sort()
    jmax = errs[-1] if errs else -1.0
    jmed = errs[len(errs) // 2] if errs else -1.0
    print(f"old_owner_cars={len(old_last)} carried_on_by_new_owner={len(carried)} jump_max_m={jmax:.1f} jump_median_m={jmed:.1f}")
    # Report-only: what the new owner could draw of the old owner's cars (the ones it had received) and whether it
    # sends them on. A car that is not on a lane when adopted (resting after a hit) is not sent.
    had = {i for (t, i) in G[new][1] if tl - 1.5 <= sec(t) <= tl + 0.5} & set(old_last)
    stay = [p for p in (place(n, tl) for n in G if n != 1) if p]
    had_near = {i for i in had if any(((old_last[i][1] - x) ** 2 + (old_last[i][2] - y) ** 2) ** 0.5 <= 250.0 for x, y in stay)}
    lost = sorted(had_near - set(carried))
    print(f"takeover_cars: of the old owner's {len(old_last)} cars the new owner had {len(had)} in its feed "
          f"({len(had_near)} within 250 m of a game still there) and sends on {len(carried)}" + (f"; not sent on: {lost}" if lost else ""))
    if lost:
        fail(f"the new owner does not send on {len(lost)} cars it had in view near the players (they vanish for the others): {lost}")
    if jmax > 15.0:
        fail(f"a car jumped {jmax:.1f} m when the owner changed")

    # ---- late joiner
    enter4 = first(4, r"^enter$")
    if not enter4:
        fail("game 4 never entered")
    else:
        te = enter4[0]
        old_ids = {i for (t, i) in sent if sec(t) < te - 1.0}
        r4 = sorted((sec(t), i) for (t, i) in G[4][1])
        gotold = {i for tt, i in r4 if i in old_ids}
        lag = (r4[0][0] - te) if r4 else -1.0
        print(f"late_game_entered_at={te:.2f} first_cars_after_s={lag:.2f} cars_from_before_it_came={len(gotold)}")
        if not r4 or lag > 3.0:
            fail("the late game got no cars within 3 s of entering")
        if not gotold:
            fail("the late game did not get cars that were there before it came")

    # ---- split and merge
    away, back = first(3, r"^away "), first(3, r"^back$")
    if not away or not back:
        fail("game 3 was not sent away and back")
    else:
        ta, tb = away[0], back[0]
        alone = first(3, r"^role alone$", ta - 0.1)
        al = (alone[0] - ta) if alone else -1.0
        print(f"split_at={ta:.2f} alone_after_s={al:.2f} merged_back_at={tb:.2f} ({away[1]})")
        if not alone or al > 2.0:
            fail("the game sent away was not alone within 2 s")
        got_away = sum(1 for (t, i) in G[3][1] if ta + 2.0 < sec(t) < tb)
        print(f"cars_received_while_away={got_away}")
        if got_away:
            fail(f"the game sent away still received {got_away} cars while away")
        again = first(3, r"^role group \d+ epoch \d+ (owner|member)$", tb - 0.1)
        ag = (again[0] - tb) if again else -1.0
        print(f"back_in_group_after_s={ag:.2f}")
        if not again or ag > 3.0:
            fail("the game back from afar was not in a group within 3 s")
        got_back = sum(1 for (t, i) in G[3][1] if tb < sec(t) < tb + 5.0)
        if not got_back:
            fail("the game back from afar received no cars within 5 s")
        # the end of the merge: one owner among the games still there
        last = {}
        for n in (2, 3, 4):
            r = [x for t, x in ev[n] if x.startswith("role") and t < tb + 12]
            last[n] = r[-1] if r else "none"
        print("roles_after_merge=" + "; ".join(f"game{n}: {v}" for n, v in last.items()))
        owners = [n for n, v in last.items() if v.endswith("owner")]
        groups = {re.match(r"role group (\d+)", v).group(1) for v in last.values() if v.startswith("role group")}
        if len(owners) != 1 or len(groups) != 1:
            fail(f"after the merge: {len(owners)} owners and {len(groups)} groups among games 2 to 4")
    # ---- near: every car sent is near a player of the group
    far, worst = 0, 0.0
    for n, (S, R, D, E) in G.items():
        for (t, i), v in S.items():
            ts = sec(t)
            ps = [p for p in (place(m, ts) for m in G if grouped(m, ts)) if p]
            if not ps:
                continue
            for x in v:
                d = min(((x[1] - px) ** 2 + (x[2] - py) ** 2) ** 0.5 for px, py in ps)
                worst = max(worst, d)
                if d > 600.0:
                    far += 1
    print(f"cars_sent_beyond_600_m={far} farthest_sent_m={worst:.0f}")
    if not any(pos.values()):
        fail("the games wrote no pos lines")
    if far:
        fail(f"{far} cars were sent over 600 m from every player of the group (farthest {worst:.0f} m)")

    # never two owners of one group for over 0.5 s
    over = 0.0
    for a in G:
        for b in G:
            if a < b:
                for s1, e1, g1 in owner_spans[a]:
                    for s2, e2, g2 in owner_spans[b]:
                        if g1 == g2:
                            over = max(over, min(e1, e2) - max(s1, s2))
    print(f"longest_two_owners_s={max(over, 0):.2f}")
    if over > 0.5:
        fail(f"two games owned one group at once for {over:.1f} s")
    finish()


main()
