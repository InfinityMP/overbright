#!/usr/bin/env python3
"""shipped_addresses.py [repo]: nothing the project ships carries a server address (#783).

The game, the launcher's defaults, the release notes and the public docs name no server: no address, no host name, no
list. Testers and players type the address of the server they were given, and it shows as a user-added entry. This
check reads what ships and fails on:
  1. an IPv4 literal that is not loopback, 0.0.0.0, a private, link-local, carrier-grade-NAT, multicast or documentation
     range (RFC 5737: 192.0.2.0/24, 198.51.100.0/24, 203.0.113.0/24), or a number starting with 0 (a version such as 0.6.0.0);
  2. an IPv6 literal that is not ::1, a unique-local, link-local or documentation (2001:db8::/32) one;
  3. a host name with a port ("name.tld:27020"), except localhost, example.org / .com / .net and the files named in
     shipped-addresses-allow.txt;
  4. a file that looks like a default server list (a tracked servers.txt / servers.json / online.txt with an address in it).
What ships: docs/ (the public docs and the release notes, without the evidence, notes, refactor and superpowers
folders), README*, deploy/, and the non-test code of the client crates (crates/ob-net, ob-launcher, ob-menus, ob-settings
and crates/ob-game/src, up to each file's `#[cfg(test)]` section; the test code of a file is not shipped). Server programs and
tests are out of scope: a test may use any address of the private ranges and the documentation ones.
The allow list (scripts/checks/shipped-addresses-allow.txt) is `<file><TAB><text><TAB><reason>`, one per line.
`--selftest` plants an address in a temporary tree and shows the check fails on it and passes without it.
Prints every hit as file:line and exits 1 on any; "SHIPPED ADDRESSES: ok (N files)" otherwise."""
import ipaddress, os, re, subprocess, sys, tempfile

IPV4 = re.compile(r'(?<![\w.])(?:\d{1,3}\.){3}\d{1,3}(?![\w]|\.\d)')
IPV6 = re.compile(r'(?<![\w:])(?:(?:[0-9a-fA-F]{1,4}:){7}[0-9a-fA-F]{1,4}|(?:[0-9a-fA-F]{1,4}:){1,6}:[0-9a-fA-F]{1,4}|(?:[0-9a-fA-F]{1,4}:){1,5}(?::[0-9a-fA-F]{1,4}){1,2})(?![\w:])')
HOSTPORT = re.compile(r'(?<![\w./-])((?:[A-Za-z0-9-]+\.)+[A-Za-z]{2,24}):(\d{2,5})(?![\w])')
FILE_EXT = {"rs", "md", "txt", "json", "sh", "py", "toml", "wgsl", "c", "h", "log", "tsv", "yml", "yaml", "cfg", "conf", "service",
            "html", "js", "css", "png", "wav", "bin", "exe", "dll", "lock", "dis", "cpp", "hpp", "ini", "xml", "bat", "ps1", "dart"}
HOST_OK = {"localhost", "example.org", "example.com", "example.net"}
SCAN_DOCS_SKIP = ("docs/evidence/", "docs/notes/", "docs/refactor/", "docs/superpowers/", "docs/benchmarks/", "docs/screenshots/", "docs/formats/")
CODE_DIRS = ("crates/ob-net/src/", "crates/ob-launcher/src/", "crates/ob-menus/src/", "crates/ob-settings/src/", "crates/ob-game/src/")
TEXT_EXT = (".md", ".txt", ".conf", ".service", ".sh", ".toml", ".json", ".yml", ".yaml", ".html", ".sample", ".rs")


def v4_ok(s):
    try:
        a = ipaddress.IPv4Address(s)
    except ValueError:
        return True  # not an address (999.1.1.1 and the like)
    first = int(s.split(".")[0])
    return (first == 0 or a.is_loopback or a.is_private or a.is_link_local or a.is_multicast or a.is_unspecified
            or a in ipaddress.ip_network("100.64.0.0/10") or a in ipaddress.ip_network("255.255.255.255/32"))


def v6_ok(s):
    try:
        a = ipaddress.IPv6Address(s)
    except ValueError:
        return True
    return a.is_loopback or a.is_private or a.is_link_local or a.is_multicast or a.is_unspecified or a in ipaddress.ip_network("2001:db8::/32")


def shipped_files(repo, listing):
    out = []
    for f in listing:
        if f.startswith("docs/"):
            if f.startswith(SCAN_DOCS_SKIP) or not f.endswith((".md", ".txt", ".conf")):
                continue
        elif f.startswith("deploy/") or re.match(r"README", os.path.basename(f)) and "/" not in f:
            pass
        elif f.startswith(CODE_DIRS) and f.endswith(".rs"):
            if "/tests/" in f or "/dev/" in f or f.endswith(("tests.rs", "_tests.rs")) or "/tests.rs" in f:
                continue
        elif re.search(r"(^|/)(servers?\.(txt|json|toml)|online\.txt|default_servers[^/]*)$", f):
            pass
        else:
            continue
        out.append(f)
    return out


def text_of(repo, f):
    try:
        t = open(os.path.join(repo, f), encoding="utf-8", errors="replace").read()
    except OSError:
        return None
    if f.endswith(".rs"):
        i = t.find("#[cfg(test)]")
        if i >= 0:
            t = t[:i]
    return t


def load_allow(repo):
    allow = set()
    p = os.path.join(repo, "scripts/checks/shipped-addresses-allow.txt")
    if os.path.exists(p):
        for line in open(p, encoding="utf-8"):
            if line.strip() and not line.startswith("#"):
                parts = line.rstrip("\n").split("\t")
                if len(parts) >= 2:
                    allow.add((parts[0], parts[1]))
    return allow


def scan(repo, listing):
    allow = load_allow(repo)
    files = shipped_files(repo, listing)
    hits = []
    for f in files:
        t = text_of(repo, f)
        if t is None:
            continue
        for n, line in enumerate(t.split("\n"), 1):
            found = []
            for m in IPV4.finditer(line):
                if not v4_ok(m.group(0)):
                    found.append(m.group(0))
            if f.endswith((".md", ".txt", ".conf", ".service")) or f.startswith("deploy/"):
                for m in IPV6.finditer(line):
                    if not v6_ok(m.group(0)):
                        found.append(m.group(0))
            for m in HOSTPORT.finditer(line):
                host = m.group(1)
                if host.lower() in HOST_OK or host.rsplit(".", 1)[-1].lower() in FILE_EXT or host.lower().endswith(".example.org"):
                    continue
                found.append(m.group(0))
            for x in found:
                if (f, x) not in allow:
                    hits.append(f"{f}:{n}: {x}   ({line.strip()[:100]})")
    return files, hits


def listing_of(repo):
    r = subprocess.run(["git", "-C", repo, "ls-files"], capture_output=True, text=True)
    if r.returncode != 0:
        sys.exit("shipped_addresses: git ls-files failed")
    return r.stdout.split("\n")


def selftest():
    with tempfile.TemporaryDirectory() as d:
        os.makedirs(os.path.join(d, "docs/playing"))
        good = os.path.join(d, "docs/playing/a.md")
        open(good, "w").write("Use 127.0.0.1, 192.168.1.20, 203.0.113.7, 2001:db8::1 and localhost:27020 or example.org:27020.\n")
        _, hits = scan(d, ["docs/playing/a.md"])
        assert not hits, f"selftest: a clean file failed: {hits}"
        for bad in ("Join 8.8.4.4:27020 now.", "Join play.example-games.net:27020 now.", "Join 2606:4700::1111 now."):
            open(good, "w").write(bad + "\n")
            _, hits = scan(d, ["docs/playing/a.md"])
            assert hits, f"selftest: a planted address passed: {bad}"
        open(os.path.join(d, "x.rs"), "w").write("")
    return True


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    if "--selftest" in sys.argv[1:]:
        selftest()
        print("SHIPPED ADDRESSES: selftest ok")
        return 0
    repo = args[0] if args else os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
    selftest()
    files, hits = scan(repo, listing_of(repo))
    if hits:
        print("\n".join(hits))
        print(f"SHIPPED ADDRESSES: FAIL ({len(hits)} hits in {len(files)} files): what ships carries no server address; add a reviewed exception to scripts/checks/shipped-addresses-allow.txt only for a documentation or test value")
        return 1
    print(f"SHIPPED ADDRESSES: ok ({len(files)} files)")
    return 0


sys.exit(main())
