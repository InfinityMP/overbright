#!/usr/bin/env python3
"""Large synthetic AV1 movies for the playback shots and the decode-time measurement (docs/developing/media-licences.md).

  make_big.py OUTDIR

Writes, in OUTDIR, WebM files (AV1 from SVT-AV1, Opus 440 Hz sound, BT.709 limited) of 50 frames at 25 fps whose picture
tells the frame: the frame number in 16 black/white blocks across the top, a marching bar, a circle (round at every
aspect), and a coloured square in each corner (nothing cropped). Also bench1080.webm: 1080p with noise (a hard picture
for a decoder), 125 frames. Needs ffmpeg with libsvtav1 and libopus, and numpy. Nothing here is from the game.
"""
import subprocess, sys, os
import numpy as np

out = sys.argv[1]
os.makedirs(out, exist_ok=True)
FRAMES, FPS = 50, 25


def frame(i, w, h):
    y, x = np.mgrid[0:h, 0:w]
    img = np.zeros((h, w, 3), np.uint8)
    img[..., 0] = (40 + 60 * x / w).astype(np.uint8)
    img[..., 1] = (40 + 60 * y / h).astype(np.uint8)
    img[..., 2] = 90
    # the marching bar
    bx = int(i * (w - w // 32) / (FRAMES - 1))
    img[:, bx:bx + w // 32] = (255, 255, 0)
    # a circle of a tenth of the height, centre
    r = h // 4
    m = (x - w // 2) ** 2 + (y - h // 2) ** 2 < r * r
    img[m] = (240, 240, 240)
    # the frame number, 16 blocks wide as a thirty-second of the width
    bw, bh = w // 32, h // 12
    for b in range(16):
        on = (i >> (15 - b)) & 1
        img[0:bh, b * bw:(b + 1) * bw] = (255, 255, 255) if on else (0, 0, 0)
    # corners
    s = max(2, min(w, h) // 16)
    img[:s, -s:] = (255, 0, 0)
    img[-s:, :s] = (0, 255, 0)
    img[-s:, -s:] = (0, 0, 255)
    img[:s, :s] = (255, 0, 255) if i % 2 else (0, 255, 255)
    return img


def encode(name, w, h, frames_iter, nframes, extra):
    cmd = ["ffmpeg", "-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{w}x{h}", "-r", str(FPS), "-i", "-",
           "-f", "lavfi", "-i", f"sine=frequency=440:sample_rate=48000:duration={nframes / FPS}",
           "-vf", "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p", "-c:v", "libsvtav1", "-g", "25", *extra,
           "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv",
           "-c:a", "libopus", "-b:a", "64k", "-ac", "2", "-shortest", os.path.join(out, name)]
    p = subprocess.Popen(cmd, stdin=subprocess.PIPE)
    for f in frames_iter:
        p.stdin.write(f.tobytes())
    p.stdin.close()
    if p.wait():
        sys.exit("ffmpeg failed")


for name, w, h in [("coded_1280x720.webm", 1280, 720), ("coded_2560x1080.webm", 2560, 1080), ("coded_5120x1440.webm", 5120, 1440),
                   ("coded_1920x1080.webm", 1920, 1080), ("coded_1080x1080.webm", 1080, 1080), ("coded_640x480.webm", 640, 480)]:
    encode(name, w, h, (frame(i, w, h) for i in range(FRAMES)), FRAMES, ["-preset", "10", "-crf", "30"])


def noisy():
    rng = np.random.default_rng(7)
    for i in range(125):
        f = frame(i % FRAMES, 1920, 1080).astype(np.int16)
        f += rng.integers(-18, 19, f.shape, dtype=np.int16)
        yield np.clip(f, 0, 255).astype(np.uint8)


encode("bench1080.webm", 1920, 1080, noisy(), 125, ["-preset", "8", "-crf", "28"])
print("done")
