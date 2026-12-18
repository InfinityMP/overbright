#!/usr/bin/env python3
"""Reads a game screenshot of a coded AV1 test movie (crates/ob-assets/tests/media/make_big.py) and says which frame it shows.

  av1_shot_check.py SHOT.png WIDTHxHEIGHT EXPECTED_FRAME [--fit]

Finds the movie's rectangle (the pixels that are not the black bars), reads the 16 black/white blocks of the frame number
across its top, checks the rectangle has the movie's shape (width : height) and the coloured corner squares are at its corners
(nothing cropped, nothing mirrored). Prints one line, exits 0 when the frame and the shape are right. Needs numpy.
"""
import struct, sys, zlib
import numpy as np


def read_png(path):
    d = open(path, "rb").read()
    assert d[:8] == b"\x89PNG\r\n\x1a\n", "not a PNG"
    pos, idat, w = 8, b"", None
    while pos < len(d):
        n, t = struct.unpack(">I4s", d[pos:pos + 8])
        body = d[pos + 8:pos + 8 + n]
        if t == b"IHDR":
            w, h, depth, ctype = struct.unpack(">IIBB", body[:10])
            assert depth == 8 and ctype in (2, 6), f"PNG depth {depth} type {ctype}"
        elif t == b"IDAT":
            idat += body
        pos += 12 + n
    ch = 3 if ctype == 2 else 4
    raw = zlib.decompress(idat)
    stride = w * ch
    out = np.zeros((h, stride), np.uint8)
    prev = np.zeros(stride, np.uint8)
    p = 0
    for y in range(h):
        f = raw[p]; line = np.frombuffer(raw, np.uint8, stride, p + 1).copy(); p += 1 + stride
        if f == 1:
            for i in range(ch, stride): line[i] = (int(line[i]) + int(line[i - ch])) & 255
        elif f == 2:
            line = (line.astype(np.int16) + prev).astype(np.uint8)
        elif f == 3:
            for i in range(stride):
                a = int(line[i - ch]) if i >= ch else 0
                line[i] = (int(line[i]) + ((a + int(prev[i])) >> 1)) & 255
        elif f == 4:
            for i in range(stride):
                a = int(line[i - ch]) if i >= ch else 0
                b = int(prev[i]); c = int(prev[i - ch]) if i >= ch else 0
                pa, pb, pc = abs(b - c), abs(a - c), abs(a + b - 2 * c)
                pr = a if pa <= pb and pa <= pc else (b if pb <= pc else c)
                line[i] = (int(line[i]) + pr) & 255
        out[y] = line; prev = line
    return out.reshape(h, w, ch)[..., :3]


def main():
    shot, size, want = sys.argv[1], sys.argv[2], int(sys.argv[3])
    mw, mh = (int(v) for v in size.split("x"))
    img = read_png(shot)
    lit = img.max(axis=2) > 24
    ys, xs = np.where(lit)
    if not len(ys):
        print(f"{shot}: nothing but black"); sys.exit(1)
    x0, x1, y0, y1 = xs.min(), xs.max() + 1, ys.min(), ys.max() + 1
    rw, rh = x1 - x0, y1 - y0
    bw, bh = rw / 32.0, rh / 12.0
    code = 0
    # Only the low 8 bits are read: the corner square covers the first blocks.
    for b in range(16):
        px = img[int(y0 + bh / 2), int(x0 + (b + 0.5) * bw)]
        code = (code << 1) | (1 if px.mean() > 128 else 0)
    code &= 0xFF
    shape = (rw / rh) / (mw / mh)
    s = max(2, min(mw, mh) // 16) * rw / mw
    near = lambda x, y, rgb: all(abs(int(c) - t) < 60 for c, t in zip(img[int(y), int(x)], rgb))
    corners = near(x1 - s / 2, y0 + s / 2, (255, 0, 0)) and near(x0 + s / 2, y1 - s / 2, (0, 255, 0)) and near(x1 - s / 2, y1 - s / 2, (0, 0, 255))
    ok = code == want and abs(shape - 1) < 0.02 and corners
    print(f"{shot}: movie rectangle {rw}x{rh} at {x0},{y0} (shape {shape:.3f} of {mw}x{mh}), frame {code} (want {want}), corners {'ok' if corners else 'WRONG'}: {'PASS' if ok else 'FAIL'}")
    sys.exit(0 if ok else 1)


main()
