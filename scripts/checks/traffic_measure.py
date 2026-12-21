#!/usr/bin/env python3
"""The traffic measure's numbers (#864, T9; online_two_hosts.sh case `traffic-measure`).

    traffic_measure.py DIR      DIR/{local,shared}/game{1..4}/report.txt (win_* lines of `traffic_phase` steady mode),
                                DIR/{local,shared}/server_cpu_ticks.txt and server.log

Prints one line per fact, report-only: each game's download, upload and CPU over the window with the server's traffic
`local` (no shared traffic on the wire) and `shared`, the difference (what traffic costs), the server's own byte rates and
CPU, and the budget the protocol sets (room-protocol.md, "Shared traffic": a member's allowance 250 cars a second, the
owner's sends 120 a second, a car on the wire about 50 bytes, 456 bytes the largest datagram of nine) with a verdict
(within / OVER). Never fails the case: the numbers are the result.
"""
import re
import statistics
import sys

CAR_BYTES = 456 / 9  # the largest traffic datagram holds nine cars
MEMBER_CARS = 250.0
OWNER_CARS = 120.0
SERVER_CORE_SHARE = 0.75  # the 256-player measure's bar: the server thread under three quarters of one core


def kv(path):
    d = {}
    with open(path) as fh:
        for line in fh:
            k, _, v = line.strip().partition("=")
            d[k] = v
    return d


def game(dir_, n):
    r = kv(f"{dir_}/game{n}/report.txt")
    secs = float(r["win_secs"])
    return {
        "secs": secs,
        "rx": int(r["win_rx_bytes"]) / secs,
        "tx": int(r["win_tx_bytes"]) / secs,
        "cpu": int(r["win_cpu_ms"]) / secs / 10.0,  # percent of one core
        "cars": int(r.get("win_traffic_cars", 0)),
    }


def server(dir_):
    out = {}
    try:
        c0, c1 = open(f"{dir_}/server_cpu_ticks.txt").read().split()
        out["cpu_ticks"] = (int(c1) - int(c0))
    except (OSError, ValueError):
        out["cpu_ticks"] = None
    rates = []
    with open(f"{dir_}/server.log") as fh:
        for line in fh:
            m = re.match(r"traffic: (\d+) players in \d+ rooms, (\d+) B/s in, (\d+) B/s out", line)
            if m and int(m.group(1)) == 4:
                rates.append((int(m.group(2)), int(m.group(3))))
    out["rates"] = rates
    return out


def main():
    d = sys.argv[1]
    res = {}
    for m in ("local", "ghost", "shared"):
        try:
            res[m] = {n: game(f"{d}/{m}", n) for n in (1, 2, 3, 4)}
        except (OSError, KeyError):
            print(f"{m}: no numbers (a game did not finish its window)")
            continue
        res[m]["server"] = server(f"{d}/{m}")
    if "local" not in res:
        sys.exit("no local run")
    fps = {1: 30, 2: 60, 3: 120, 4: 200}
    member_budget = MEMBER_CARS * CAR_BYTES / 1024
    owner_budget = OWNER_CARS * CAR_BYTES / 1024
    print(f"budget: member download {member_budget:.1f} KB/s ({MEMBER_CARS:.0f} cars a second at {CAR_BYTES:.1f} bytes), "
          f"owner upload {owner_budget:.1f} KB/s ({OWNER_CARS:.0f} cars a second); server thread under {SERVER_CORE_SHARE*100:.0f} % of one core")
    for on in ("ghost", "shared"):
        if on not in res:
            continue
        for n in (1, 2, 3, 4):
            a, b = res["local"][n], res[on][n]
            print(f"{on} game{n} ({fps[n]} fps): download local {a['rx']/1024:.1f} -> {on} {b['rx']/1024:.1f} KB/s (+{(b['rx']-a['rx'])/1024:.1f}); "
                  f"upload {a['tx']/1024:.1f} -> {b['tx']/1024:.1f} KB/s (+{(b['tx']-a['tx'])/1024:.1f}); "
                  f"CPU {a['cpu']:.1f} -> {b['cpu']:.1f} % of one core (+{b['cpu']-a['cpu']:.1f})")
        adds_rx = {n: (res[on][n]["rx"] - res["local"][n]["rx"]) / 1024 for n in (1, 2, 3, 4)}
        adds_tx = {n: (res[on][n]["tx"] - res["local"][n]["tx"]) / 1024 for n in (1, 2, 3, 4)}
        owner = max(adds_tx, key=adds_tx.get)
        members = [n for n in (1, 2, 3, 4) if n != owner]
        mx = max(adds_rx[n] for n in members)
        print(f"{on}: the owner (game {owner}) uploads {adds_tx[owner]:.1f} KB/s more: {'within' if adds_tx[owner] <= owner_budget else 'OVER'} budget {owner_budget:.1f}; "
              f"a member (games {','.join(map(str, members))}) downloads at most {mx:.1f} KB/s more: {'within' if mx <= member_budget else 'OVER'} budget {member_budget:.1f}")
    for m in res:
        s = res[m]["server"]
        win = res[m][1]["secs"]
        line = f"server {m}:"
        if s["rates"]:
            i = statistics.mean(r[0] for r in s["rates"])
            o = statistics.mean(r[1] for r in s["rates"])
            line += f" {i/1024:.1f} KB/s in, {o/1024:.1f} KB/s out for four players ({len(s['rates'])} lines of 10 s);"
        if s["cpu_ticks"] is not None:
            share = s["cpu_ticks"] / 100.0 / win * 100.0
            line += f" CPU {share:.1f} % of one core over the window ({s['cpu_ticks'] * 10} ms in {win:.0f} s): {'within' if share < SERVER_CORE_SHARE * 100 else 'OVER'}"
        print(line)


main()
