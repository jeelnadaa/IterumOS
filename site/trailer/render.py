# SPDX-License-Identifier: GPL-3.0-or-later
"""Draws every frame of the trailer in a browser and puts picture and sound together.

Run:  python render.py SOUND.wav OUTPUT.mp4 [--fps 60] [--jobs 6]
      python render.py --stills FOLDER 3.5 12 40       single moments, to look at
Needs playwright with its Chromium, and ffmpeg. Frames don't depend on each other, so several browsers share the work.
"""
import base64
import functools
import http.server
import subprocess
import sys
import tempfile
import threading
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[2]
LENGTH = 121.0


class Quiet(http.server.SimpleHTTPRequestHandler):
    extensions_map = {**http.server.SimpleHTTPRequestHandler.extensions_map, ".js": "text/javascript", ".webp": "image/webp"}

    def log_message(self, *_):
        pass


class Server(http.server.ThreadingHTTPServer):
    request_queue_size = 128  # The usual five are too few for a page that asks for everything at once.


def serve():
    s = Server(("127.0.0.1", 0), functools.partial(Quiet, directory=str(ROOT)))
    threading.Thread(target=s.serve_forever, daemon=True).start()
    return s.server_port


def page(p):
    b = p.chromium.launch(args=["--force-color-profile=srgb", "--disable-gpu"])
    tab = b.new_page(viewport={"width": 1920, "height": 1080})
    faults = []
    tab.on("pageerror", lambda e: faults.append(str(e)))
    tab.goto(f"http://127.0.0.1:{serve()}/site/trailer/film.html")
    try:
        tab.wait_for_function("window.ready", timeout=20000)
    except Exception:
        sys.exit("The page didn't start: " + "; ".join(faults))
    return tab


def part(job):
    first, last, fps, out = job
    with sync_playwright() as p:
        tab = page(p)
        encoder = subprocess.Popen(["ffmpeg", "-loglevel", "error", "-y", "-f", "image2pipe", "-c:v", "mjpeg", "-r", str(fps), "-i", "-", "-c:v", "libx264", "-preset", "medium", "-crf", "16",
                                    "-threads", "3", "-vf", "scale=out_color_matrix=bt709:out_range=tv", "-pix_fmt", "yuv420p", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", out], stdin=subprocess.PIPE)
        for n in range(first, last):
            encoder.stdin.write(base64.b64decode(tab.evaluate(f"frame({n / fps})")))
        encoder.stdin.close()
        if encoder.wait():
            sys.exit("ffmpeg failed")
    return out


def main():
    if sys.argv[1] == "--stills":
        folder = Path(sys.argv[2])
        folder.mkdir(parents=True, exist_ok=True)
        with sync_playwright() as p:
            tab = page(p)
            for t in sys.argv[3:]:
                (folder / f"{float(t):06.2f}.jpg").write_bytes(base64.b64decode(tab.evaluate(f"frame({t})")))
        return
    option = lambda name, usual: int(sys.argv[sys.argv.index(name) + 1]) if name in sys.argv else usual  # noqa: E731
    fps, jobs = option("--fps", 60), option("--jobs", 6)
    frames, pieces = round(LENGTH * fps), jobs * 3
    with tempfile.TemporaryDirectory() as tmp:
        cuts = [round(frames * i / pieces) for i in range(pieces + 1)]
        with ProcessPoolExecutor(jobs) as pool:
            files = list(pool.map(part, [(a, b, fps, f"{tmp}/{i:02}.mp4") for i, (a, b) in enumerate(zip(cuts, cuts[1:]))]))
        (Path(tmp) / "list.txt").write_text("".join(f"file '{f}'\n" for f in files))
        subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-f", "concat", "-safe", "0", "-i", f"{tmp}/list.txt", "-i", sys.argv[1], "-c:v", "copy",
                        "-af", "loudnorm=I=-14:TP=-1.2:LRA=11", "-ar", "48000", "-c:a", "aac", "-b:a", "256k", "-shortest", "-movflags", "+faststart", sys.argv[2]], check=True)
    print("Made", sys.argv[2])


if __name__ == "__main__":
    main()
