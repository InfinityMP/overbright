"""The launcher's folder browser by the mouse in a private, headless Wayland session (tests/launcher_wayland.sh).

Runs inside that session's own D-Bus: scales mutter's virtual monitor (org.gnome.Mutter.DisplayConfig), then
moves the pointer, clicks and scrolls through org.gnome.Mutter.RemoteDesktop (relative motion; the window's
origin is found from the launcher's own cursor lines), and reads the screens from the launcher's log.

  launcher_wayland.py scale <factor>
  launcher_wayland.py drive <launcher log> <scale>
Prints one line per step and "RESULT PASS" or "RESULT FAIL <why>".
"""

import re
import sys
import time

from gi.repository import Gio, GLib


def bus():
    return Gio.bus_get_sync(Gio.BusType.SESSION)


def set_scale(want):
    dc = Gio.DBusProxy.new_sync(bus(), 0, None, "org.gnome.Mutter.DisplayConfig", "/org/gnome/Mutter/DisplayConfig",
                                "org.gnome.Mutter.DisplayConfig")
    serial, monitors, _logical, _props = dc.call_sync("GetCurrentState", None, 0, -1).unpack()
    (conn, _vendor, _product, _ser), modes, _mprops = monitors[0]
    mode = next(m for m in modes if m[6].get("is-current", False))
    best = min(mode[5], key=lambda s: abs(s - want))
    cfg = GLib.Variant("(uua(iiduba(ssa{sv}))a{sv})", (serial, 1, [(0, 0, best, 0, True, [(conn, mode[0], {})])], {}))
    dc.call_sync("ApplyMonitorsConfig", cfg, 0, -1)
    print("monitor %s %s at scale %s (asked %s)" % (conn, mode[0], best, want))


def drive(log, scale):
    rd = Gio.DBusProxy.new_sync(bus(), 0, None, "org.gnome.Mutter.RemoteDesktop", "/org/gnome/Mutter/RemoteDesktop",
                                "org.gnome.Mutter.RemoteDesktop")
    path = rd.call_sync("CreateSession", None, 0, -1).unpack()[0]
    s = Gio.DBusProxy.new_sync(bus(), 0, None, "org.gnome.Mutter.RemoteDesktop", path,
                               "org.gnome.Mutter.RemoteDesktop.Session")
    s.call_sync("Start", None, 0, -1)

    def call(name, sig, args, wait=0.0):
        s.call_sync(name, GLib.Variant(sig, args), 0, -1)
        time.sleep(wait)

    def text():
        return open(log, errors="replace").read()

    def cursor():
        m = re.findall(r"cursor ([\d.]+),([\d.]+) scale ([\d.]+)", text())
        return tuple(map(float, m[-1])) if m else None

    def box(kind, id_):
        m = re.findall(r"\[%s %s @(-?\d+),(-?\d+) (\d+)x(\d+)\]" % (kind, id_), text())
        return tuple(map(float, m[-1])) if m else None

    def screen():
        m = re.findall(r"launcher::screen\] screen (\S+)", text())
        return m[-1] if m else None

    def rows():
        m = re.findall(r"rows first=(\d+) shown=(\d+) sel=(\d+) len=(\d+) row_h=(\d+) pad=(\d+)", text())
        return tuple(map(int, m[-1])) if m else None

    def here():
        m = re.findall(r"\[link crumb\d+ [^\]]*\] [^⟨\n]* ⟨([^⟩]*)⟩", text())
        return m[-1] if m else None

    def until(f, secs=5.0):
        end = time.time() + secs
        while time.time() < end:
            v = f()
            if v:
                return v
            time.sleep(0.1)
        return f()

    def fail(why):
        print("RESULT FAIL " + why)
        sys.exit(1)

    # The window must be up before the pointer is put on it (a pointer resting where a window then maps gets no
    # motion event from the compositor), and a window under load is placed and sized in more than one step, so
    # its origin is not taken once: every move is checked against the cursor line the launcher logs for it, and
    # when the launcher saw the pointer elsewhere than expected (the window moved meanwhile) the origin is taken
    # again and the move repeated.
    if not until(screen, 90):
        fail("the launcher showed no screen in 90 s")
    pos = [0.0, 0.0]
    org = [None, None]
    sc = [None]
    call("NotifyPointerMotionRelative", "(dd)", (-5000.0, -5000.0), 0.15)

    def ncursors():
        return len(re.findall(r"cursor ([\d.]+),([\d.]+) scale", text()))

    def move(tx, ty, wait=0.2):
        """Moves the pointer to the logical screen point and returns the launcher's cursor line for it (or None)."""
        n = ncursors()
        if (tx, ty) == tuple(pos):  # no motion, no event: step off first
            call("NotifyPointerMotionRelative", "(dd)", (1.0, 1.0), 0.1)
            pos[:] = [tx + 1.0, ty + 1.0]
            n = ncursors()
        call("NotifyPointerMotionRelative", "(dd)", (tx - pos[0], ty - pos[1]), wait)
        pos[:] = [tx, ty]
        until(lambda: ncursors() > n, 4)
        return cursor() if ncursors() > n else None

    def locate():
        """Finds the window's origin from where the launcher sees a pointer put on the screen's middle."""
        for i in range(12):
            c = move(960.0 + (i % 3), 540.0 + (i % 2), 0.4)
            if c:
                sc[0] = c[2]
                org[:] = [pos[0] - c[0] / c[2], pos[1] - c[1] / c[2]]
                return True
        return False

    if not locate():
        fail("the launcher saw no pointer (the window is not under the screen's middle)")
    if abs(sc[0] - scale) > 0.01:
        fail("winit reports scale %s, the monitor has %s" % (sc[0], scale))
    print("scale %s: the window's origin at %.1f,%.1f (logical); cursor in physical pixels %s"
          % (sc[0], org[0], org[1], cursor()[:2]))

    def goto(px, py):
        """The pointer to the physical window point (px, py); checked, and the origin taken again if it moved."""
        for _ in range(6):
            c = move(org[0] + px / sc[0], org[1] + py / sc[0])
            if c and abs(c[0] - px) < 1.5 and abs(c[1] - py) < 1.5:
                return
            print("the window moved (expected the cursor at %.1f,%.1f, saw %s): locating it again" % (px, py, c and c[:2]))
            if not locate():
                fail("the launcher saw no pointer after the window moved")
        fail("the window kept moving")

    def click(n=1):
        for _ in range(n):
            for st in (True, False):
                call("NotifyPointerButton", "(ib)", (272, st), 0.04)
        time.sleep(0.5)

    # The window may still be laid out again after the first frame (a loaded machine): the button is looked up
    # again for each try, and a click that opened nothing is repeated.
    for _ in range(4):
        b = until(lambda: box("button", "browse"), 20)
        if not b:
            fail("no Browse… button")
        goto(b[0] + b[2] / 2, b[1] + b[3] / 2)
        click()
        if until(lambda: screen() == "browse", 4):
            break
    if screen() != "browse":
        fail("a click on Browse… did not open the browser (screen %s)" % screen())
    print("a click on Browse… opened the browser")
    lb = box("list", "dirs")
    goto(lb[0] + lb[2] / 2, lb[1] + lb[3] / 2)
    r0 = rows()
    call("NotifyPointerAxisDiscrete", "(ui)", (0, 1), 0.5)
    # The launcher draws on its own time (slow under load): wait for the list to reach the expected row.
    r1 = until(lambda: (lambda r: r if r and r[0] - r0[0] == 3 else None)(rows()), 15) or rows()
    if r1[0] - r0[0] != 3:
        fail("a wheel notch moved the list from %d to %d (3 expected)" % (r0[0], r1[0]))
    print("a wheel notch: first row %d -> %d" % (r0[0], r1[0]))
    # A touchpad: 10 small steps of 10 logical px, then the scroll's end.
    for _ in range(10):
        call("NotifyPointerAxis", "(ddu)", (0.0, 10.0, 0), 0.02)
    call("NotifyPointerAxis", "(ddu)", (0.0, 0.0, 1), 0.5)
    r2 = rows()
    want = int(100 * sc[0] // r2[4])
    r2 = until(lambda: (lambda r: r if r and r[0] - r1[0] == want else None)(rows()), 15) or rows()
    if r2[0] - r1[0] != want:
        fail("100 logical px of touchpad scrolling moved %d rows (%d expected at %d px a row)"
             % (r2[0] - r1[0], want, r2[4]))
    print("100 logical px of touchpad scrolling: first row %d -> %d (%d px a row)" % (r1[0], r2[0], r2[4]))
    before = here()
    k = 3
    goto(lb[0] + lb[2] / 3, lb[1] + r2[5] + (k + 0.5) * r2[4])
    click(2)
    after = until(lambda: here() if here() != before else None)
    if not after:
        fail("a double click on a row did not open it")
    print("a double click on the shown row %d opened %s" % (k, after.rsplit("/", 1)[-1]))
    print("RESULT PASS")


if __name__ == "__main__":
    if sys.argv[1] == "scale":
        set_scale(float(sys.argv[2]))
    else:
        drive(sys.argv[2], float(sys.argv[3]))
