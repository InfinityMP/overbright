# The online test network

`scripts/checks/online_two_hosts.sh OUTDIR [CASE...]` proves the online code without people at real PCs. It needs
only rootless podman (no root, no sudo): the networks, routers and games are containers, the routers are nftables
rules inside a container with two interfaces.

```
 public 10.NB.0.0/24 (the "internet")
   .10 host game        .20 rendezvous / relay slot (a UDP echo today)      .30 a game placed directly on it
   .41 router of client 1   .42 router of client 2   .43 router of the host
 lan-c1 10.NB.1.0/24   router .2, client 1 .10      (internal networks: no way out but the router)
 lan-c2 10.NB.2.0/24   router .2, client 2 .10
 lan-h  10.NB.3.0/24   router .2, the host .10       (host behind a router: cases nat-blocked, nat-forwarded)
```

`NB` is 77 (`NET_BASE` changes it). Networks and containers are named `ob-online-<pid>-...` and are removed at the end.

## Routers

- cone: rewrites the source address and keeps the game's own port for every destination.
- symmetric: picks a new random port for each destination (`masquerade random`); this defeats hole punching.
- Both answer only the destination a game wrote to first, drop everything else from outside, and forward a UDP port to
  a game inside only when asked to (`nat-forwarded`).

## Cases

| case | what it proves |
|---|---|
| `linux-60-144`, `linux-30-200`, `linux-netem`, `three-games` | a race to the results with each client behind a router; the third game is a second client |
| `circuit-30-200`, `url-60-144`, `streetx-60-120` | a lapped race of three games (the host and two clients, each in another car so the finishes are well apart): every game ran the mode and counted its laps, the games took different grid slots, the live order's place at the line is the results' place (unless two finishes are within 400 ms), and the green falls on the go time at 30, 60, 120 and 200 fps |
| `wine-60-144` | the Windows client under Wine, still on this machine through a published port (#709 moves it behind a router) |
| `nat-blocked` | a host behind a router without a forwarded port cannot be reached: the client fails with a connection error, no race (a passing negative check) |
| `nat-forwarded` | the same topology with the port forwarded: the race is played, so `nat-blocked` fails only because of the router |
| `nat-upnp` | the host behind a router with no forwarded port; the router container runs miniupnpd (UPnP and NAT-PMP, nftables build, rootless). The game with port mapping on asks, the join code takes the router's reported address, a client races it, the router holds the mapping while the host runs and none after it quits. Run once per protocol (`nat-upnp-upnp`, `nat-upnp-natpmp`; the game is forced to one protocol with `OVERBRIGHT_ONLINE_PORTMAP=upnp\|natpmp`). The test network has only private addresses, so the game is told (`OVERBRIGHT_ONLINE_PORTMAP_PRIVATE_OK=1`, tests only) to accept one as the router's public one |
| `nat-upnp-off` | a router without such a service and the port forwarded by hand: the game says "port not opened automatically" and the hand-made join code still races |
| `routers` | the cone router keeps port 5555 for two destinations, the symmetric one does not, an unsolicited datagram from another port of the echo is dropped |
| `socket-trace` | online off: the game under gdb makes no `socket`/`socketpair` call; the check passes only if a planted socket and the game with online on are seen by the same tracer |

The test flow takes the race mode from `OB_ONLINE_MODE` (`sprint`, `circuit`, `url` or `streetx`; another value is an
error, so a case naming a mode the room cannot play yet fails instead of racing a sprint) and the laps of a lapped mode
from `OB_ONLINE_LAPS` (default 2). `OB_ONLINE_CAR` picks each game's car.

## No skips

A case that cannot run (no `tc netem` in the container, no gdb, no Xvfb, no free network range, a router that did
not start) is reported as `FAIL (reason)` and fails the run: a skipped network case proves nothing.
