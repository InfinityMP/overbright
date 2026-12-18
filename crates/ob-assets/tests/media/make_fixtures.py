#!/usr/bin/env python3
"""Makes the synthetic test media of crates/ob-assets/tests/media (picture and tones of our own; nothing from the game).

  make_fixtures.py [OUTDIR]        needs ffmpeg with libsvtav1, libopus, libmp3lame and the native vorbis encoder

Frame i of every picture is split in two halves: the left one has COLORS[i % 8], the right one COLORS[(i + 3) % 8], so a test
can tell which frame is on the screen and whether range, matrix and chroma are right. The sound is a 440 Hz sine, 0.64 s.
The files are kept small (a few hundred bytes of video each).
"""
import math, os, struct, subprocess, sys, wave

OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.dirname(os.path.abspath(__file__))
COLORS = [(0, 0, 0), (255, 255, 255), (255, 0, 0), (0, 255, 0), (0, 0, 255), (128, 128, 128), (255, 128, 0), (0, 200, 200)]


def frames(w, h, n):
    for i in range(n):
        a, b = COLORS[i % 8], COLORS[(i + 3) % 8]
        left = bytes(a) * (w // 2 + w % 2)
        right = bytes(b) * (w // 2)
        yield (left + right) * h


def ffmpeg(args, raw=None):
    cmd = ["ffmpeg", "-hide_banner", "-loglevel", "error", "-y"] + args
    subprocess.run(cmd, input=raw, check=True)


def video(name, w=64, h=36, n=16, rate="25", pix="yuv420p", matrix="bt709", rng="tv", audio=None, extra=()):
    raw = b"".join(frames(w, h, n))
    src = ["-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{w}x{h}", "-r", rate, "-i", "-"]
    if audio:
        src += ["-i", os.path.join(OUT, audio[0])]
    scale = f"scale=out_color_matrix={matrix}:out_range={rng}:flags=accurate_rnd+full_chroma_int,format={pix}"
    enc = ["-vf", scale, "-c:v", "libsvtav1", "-preset", "10", "-crf", "8", "-g", "8",
           "-colorspace", matrix, "-color_primaries", "bt709" if matrix != "smpte170m" else "smpte170m",
           "-color_trc", "bt709" if matrix != "smpte170m" else "smpte170m", "-color_range", rng]
    if audio:
        enc += ["-c:a", audio[1], "-b:a", "48k", "-shortest"] + list(audio[2:])
    ffmpeg(src + enc + list(extra) + [os.path.join(OUT, name)], raw=raw)


def tone(name, rate, seconds=0.64, channels=1, amp=0.5):
    w = wave.open(os.path.join(OUT, name), "wb")
    w.setnchannels(channels); w.setsampwidth(2); w.setframerate(rate)
    n = int(rate * seconds)
    data = b"".join(struct.pack("<" + "h" * channels, *([int(32767 * amp * math.sin(2 * math.pi * 440 * i / rate))] * channels)) for i in range(n))
    w.writeframes(data); w.close()


def aom_video(name, pix, profile, w=64, h=36, n=16, rate="25", bits=8):
    y4m = os.path.join(OUT, name + ".y4m")
    raw = b"".join(frames(w, h, n))
    ffmpeg(["-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{w}x{h}", "-r", rate, "-i", "-",
            "-vf", f"scale=out_color_matrix=bt709:out_range=tv:flags=accurate_rnd+full_chroma_int,format={pix}", "-strict", "-1", "-f", "yuv4mpegpipe", y4m], raw=raw)
    subprocess.run(["aomenc", "--ivf", f"--profile={profile}", f"--bit-depth={bits}", f"--input-bit-depth={bits}", "--end-usage=q", "--cq-level=8", "--cpu-used=8", "--kf-max-dist=8",
                    "--color-primaries=bt709", "--transfer-characteristics=bt709", "--matrix-coefficients=bt709", "--limit=" + str(n),
                    "-o", os.path.join(OUT, name), y4m], check=True, stderr=subprocess.DEVNULL)


# sounds
tone("tone48.wav", 48000, channels=2)
tone("tone22.wav", 22050)
for name, args in [("tone.flac", ["-c:a", "flac"]), ("tone.ogg", ["-c:a", "vorbis", "-strict", "-2", "-ar", "44100", "-ac", "2"]),
                   ("tone.opus", ["-c:a", "libopus", "-b:a", "48k"]), ("tone.mp3", ["-c:a", "libmp3lame", "-b:a", "64k", "-ar", "44100"])]:
    ffmpeg(["-i", os.path.join(OUT, "tone22.wav")] + args + [os.path.join(OUT, name)])
tone("tone_a.wav", 48000, channels=2)   # the soundtrack source of the movies
# movies
video("bars.ivf")
video("bars.webm", audio=("tone_a.wav", "libopus"))
video("bars.mkv", audio=("tone_a.wav", "vorbis", "-strict", "-2", "-ar", "44100", "-ac", "2"))
video("bars_flac.mkv", audio=("tone_a.wav", "flac"))
video("bars_601_full.ivf", matrix="smpte170m", rng="pc")
aom_video("bars_10bit.ivf", pix="yuv420p10le", profile=0, bits=10)
# SVT-AV1 makes 4:2:0 only: the 4:4:4 and 4:2:2 movies come from aomenc (libaom; profile 1 and 2).
aom_video("bars_444.ivf", pix="yuv444p", profile=1)
aom_video("bars_422.ivf", pix="yuv422p", profile=2)
video("odd.ivf", w=65, h=37)
video("bars_ntsc.ivf", rate="30000/1001")
video("bars_60.ivf", n=24, rate="60")
for f in ("tone_a.wav", "tone22.wav", "tone48.wav", "bars_444.ivf.y4m", "bars_422.ivf.y4m"):
    os.remove(os.path.join(OUT, f))
for f in sorted(os.listdir(OUT)):
    if not f.endswith(".py"):
        print(f, os.path.getsize(os.path.join(OUT, f)))
