# SPDX-License-Identifier: GPL-3.0-or-later
"""Runs the boot animation on real Plymouth in a virtual display and checks what appears.

Linux only, as root:  sudo python3 tests/boot_on_plymouth.py OUTPUT_FOLDER
Needs: plymouth plymouth-x11 plymouth-label plymouth-themes xvfb xdotool ffmpeg python3-pil
It changes the Plymouth settings of the machine, so use a virtual machine or CI.
"""
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

from PIL import Image, ImageChops

ROOT = Path(__file__).resolve().parent.parent
THEME = Path("/usr/share/plymouth/themes/iterum")
OUT = Path(sys.argv[1]).resolve()
W, H = 1280, 720
BG, FG, ACCENT = (0x15, 0x17, 0x1C), (0xF4, 0xF6, 0xF9), (0xF2, 0xB0, 0x1E)
failures = []


def run(*cmd, **kw):
    return subprocess.run(cmd, check=True, timeout=30, **kw)


def check(name, ok, detail=""):
    print(("PASS " if ok else "FAIL ") + name + (f"  ({detail})" if detail else ""), flush=True)
    if not ok:
        failures.append(name)


def wait_until(what, ready, seconds=30):
    end = time.monotonic() + seconds
    while not ready():
        if time.monotonic() > end:
            raise TimeoutError(f"Waited {seconds} seconds, but it never happened: {what}")
        time.sleep(0.05)


def shot(name, size=None):
    path = OUT / f"{name}.png"
    run("ffmpeg", "-loglevel", "error", "-y", "-f", "x11grab", "-video_size", size or f"{W}x{H}", "-draw_mouse", "0",
        "-i", os.environ["DISPLAY"], "-frames:v", "1", str(path))
    return Image.open(path).convert("RGB")


def count(image, color, box=None):
    """Number of pixels very close to a colour."""
    image = image.crop(box) if box else image
    near = ImageChops.difference(image, Image.new("RGB", image.size, color)).convert("RGB")
    return sum(max(p) <= 6 for p in near.getdata())


def text_pixels(image, box):
    """Pixels that stand out clearly from the background. Thin letters have coloured edges, so exact colour doesn't work."""
    part = image.crop(box)
    return sum(max(p) > 120 for p in ImageChops.difference(part, Image.new("RGB", part.size, BG)).getdata())


def differs(a, b, box=None):
    a, b = (i.crop(box) if box else i for i in (a, b))
    return sum(max(p) > 24 for p in ImageChops.difference(a, b).getdata())


class Splash:
    """One run of plymouthd with a given theme configuration."""

    def __init__(self, name, mode="boot", caps_lock_forced_on=False, video=None, **settings):
        self.name = name
        self.video = video
        base = json.loads((ROOT / "boot/settings.json").read_text())
        base["wordmark"] = str(ROOT / "boot" / base["wordmark"])
        path = OUT / f"{name}.json"
        path.write_text(json.dumps(base | settings))
        run(sys.executable, str(ROOT / "boot/build.py"), "--settings", str(path), "--out", str(THEME), stdout=subprocess.DEVNULL)
        if caps_lock_forced_on:
            script = THEME / "iterum.script"
            text = script.read_text()
            assert text.count("Plymouth.GetCapslockState()") == 1
            script.write_text(text.replace("Plymouth.GetCapslockState()", "1"))
        self.log = OUT / f"{name}.log"
        self.daemon = subprocess.Popen(
            ["plymouthd", "--no-daemon", "--debug", f"--debug-file={self.log}", f"--mode={mode}",
             "--kernel-command-line=quiet splash plymouth.ignore-serial-consoles"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    def __enter__(self):
        # Plymouth's first start can take several seconds on a slow machine.
        wait_until("Plymouth is ready", lambda: subprocess.run(["plymouth", "--ping"]).returncode == 0)
        if self.video:
            self.record()
        run("plymouth", "show-splash")
        return self

    def record(self):
        """Starts recording and returns once the first frame is saved, so the start of the animation is never missed."""
        progress = OUT / "recording-progress.txt"
        progress.write_text("")
        self.recorder = subprocess.Popen(
            ["ffmpeg", "-loglevel", "error", "-y", "-stats_period", "0.1", "-progress", str(progress),
             "-f", "x11grab", "-framerate", "50", "-video_size", f"{W}x{H}", "-draw_mouse", "0",
             "-i", os.environ["DISPLAY"], "-t", "60", "-c:v", "libx264", "-qp", "0", "-preset", "ultrafast",
             str(self.video)], stdin=subprocess.PIPE)
        wait_until("the recording has started", lambda: re.search(r"^frame=[1-9]", progress.read_text(), re.M))

    def stop_recording(self):
        self.recorder.communicate(b"q", timeout=30)

    def __exit__(self, *_):
        crashed = self.daemon.poll() is not None
        subprocess.run(["plymouth", "quit"], timeout=10)
        try:
            code = self.daemon.wait(10)
            check(f"{self.name}: Plymouth keeps running and ends normally", not crashed and code == 0, f"exit code {code}")
        except subprocess.TimeoutExpired:
            self.daemon.kill()
            check(f"{self.name}: Plymouth quits when asked", False)
        text = self.log.read_text(errors="replace") if self.log.exists() else ""
        bad = [l for l in text.splitlines() if "iterum.script" in l and "rror" in l or "Parser error" in l]
        check(f"{self.name}: script has no errors", bool(text) and not bad, "; ".join(bad[:3]) or f"{len(text)} log bytes")


# Where things are on a 1280x720 screen (see the layout part of iterum.script).
MARK = (560, 222, 720, 382)
WORD = (480, 415, 800, 480)
PROMPT = (0, 500, W, 540)
FIELD = (470, 530, 810, 580)
NOTE = (0, 640, W, 690)
CAPS = (0, 590, W, 625)


def boot_and_password():
    video = OUT / "boot.mkv"
    with Splash("boot", video=video) as splash:
        time.sleep(8)  # the intro and at least two loops, counted from when the animation starts
        splash.stop_recording()
        full = shot("logo")
        check("background colour", full.getpixel((5, 5)) == BG, str(full.getpixel((5, 5))))
        check("logo is drawn", count(full, FG, MARK) > 4500, f"{count(full, FG, MARK)} light pixels")
        check("amber square is drawn", count(full, ACCENT, MARK) > 900, f"{count(full, ACCENT, MARK)} amber pixels")
        check("name is drawn", count(full, FG, WORD) > 1200, f"{count(full, FG, WORD)} light pixels")
        check("no prompt before it is needed", count(full, FG, FIELD) == 0 and differs(full, Image.new("RGB", full.size, BG), PROMPT) == 0)

        ask = subprocess.Popen(["plymouth", "ask-for-password", "--prompt=Enter the password for your disk"], stdout=subprocess.PIPE)
        time.sleep(1.5)
        empty = shot("password-empty")
        check("password prompt is readable", text_pixels(empty, PROMPT) > 400, f"{text_pixels(empty, PROMPT)} text pixels")
        run("xdotool", "type", "--delay", "60", "abcde")
        time.sleep(0.6)
        five = shot("password-five")
        per_dot = count(five, FG, FIELD) / 5
        check("typing shows dots", per_dot > 30 and differs(five, empty, FIELD) > 150, f"{per_dot:.0f} light pixels per key")
        check("no Caps Lock warning when it is off", text_pixels(five, CAPS) == 0)
        run("xdotool", "key", "BackSpace")
        time.sleep(0.5)
        four = count(shot("password-four"), FG, FIELD)
        check("deleting removes one dot", abs(four - 4 * per_dot) < per_dot / 2, f"{four} light pixels left of {5 * per_dot:.0f}")
        run("xdotool", "type", "--delay", "20", "0123456789012345678901234567890123456789")
        time.sleep(0.6)
        many = shot("password-many")
        check("long passwords stay inside the field", differs(many, empty, (0, 530, 470, 580)) == 0 and differs(many, empty, (810, 530, W, 580)) == 0)
        run("xdotool", "key", "Return")
        answer = ask.communicate(timeout=10)[0].decode()
        check("the typed password is passed on", answer == "abcd0123456789012345678901234567890123456789", f"{len(answer)} characters")
        time.sleep(1)
        check("prompt disappears afterwards", differs(shot("after-password"), full, (0, 490, W, H)) == 0)

        run("plymouth", "display-message", "--text=Checking disk: 42% complete")
        time.sleep(0.5)
        check("messages are readable", text_pixels(shot("message"), NOTE) > 300)
        run("plymouth", "display-message", "--text=")
        time.sleep(0.5)
        check("an empty message clears the text", text_pixels(shot("message-hidden"), NOTE) == 0)

        ask = subprocess.Popen(["plymouth", "ask-question", "--prompt=Which disk?"], stdout=subprocess.PIPE)
        time.sleep(0.6)
        run("xdotool", "type", "--delay", "60", "second")
        time.sleep(0.5)
        check("a typed answer is shown as text", text_pixels(shot("question"), FIELD) > 150)
        run("xdotool", "key", "Return")
        answer = ask.communicate(timeout=10)[0].decode()
        check("the typed answer is passed on", answer == "second", answer)
    return video


def movement(video):
    """Reads the recording frame by frame: the intro happens, and the loop repeats without a jump."""
    raw = subprocess.run(["ffmpeg", "-loglevel", "error", "-i", str(video), "-vf", "crop=160:260:560:222,scale=80:130", "-f", "rawvideo",
                          "-pix_fmt", "gray", "-"], check=True, stdout=subprocess.PIPE, timeout=60).stdout
    n = 80 * 130
    frames = [raw[i:i + n] for i in range(0, len(raw) - n + 1, n)]
    change = [sum(abs(a - b) for a, b in zip(x, y)) / n for x, y in zip(frames, frames[1:])]
    moving = [i for i, c in enumerate(change) if c > 0.05]
    check("something moves", len(moving) > 40, f"{len(moving)} of {len(change)} frames")
    if not moving:
        return
    check("the recording has the whole intro and two loops", len(change) - moving[0] > 50 * 6.6, f"{(len(change) - moving[0]) / 50:.1f} seconds from the first movement")
    after = [i for i in moving if i > moving[0] + 75]
    starts = [i for i, before in zip(after, [-99] + after) if i - before > 25]
    gaps = [(b - a) / 50 for a, b in zip(starts, starts[1:])]
    check("the loop repeats", bool(gaps) and all(2.2 < g < 3.2 for g in gaps), f"seconds between repeats: {gaps}")
    check("the loop has no jump", bool(after) and max(change[i] for i in after) < 6, f"largest change {max((change[i] for i in after), default=0):.2f}")


def updates():
    with Splash("updates", mode="updates"):
        time.sleep(2.2)
        bars = []
        for percent in (0, 50, 100):
            run("plymouth", "system-update", f"--progress={percent}")
            time.sleep(0.4)
            bars.append(count(shot(f"update-{percent}"), ACCENT, (0, 490, W, 540)))
        check("update bar grows", bars[0] == 0 and bars[1] > 500 and abs(bars[2] - 2 * bars[1]) < 0.1 * bars[2], str(bars))


def custom():
    green = (0x35, 0xD0, 0x8A)
    with Splash("custom", background="#000000", accent="#35D08A", motion=False):
        time.sleep(0.7)
        first = shot("custom")
        check("own colours are used", first.getpixel((5, 5)) == (0, 0, 0) and count(first, green, MARK) > 900 and count(first, ACCENT) == 0)
        time.sleep(1.1)
        moved = [differs(first, shot("custom-later"))]
        time.sleep(0.4)
        moved.append(differs(first, shot("custom-later")))
        check("motion off means nothing moves", moved == [0, 0], str(moved))


def caps_lock_warning():
    """Checks that the warning is drawn. Plymouth's virtual-display driver can't report Caps Lock,
    so this forces that one value. Detecting the real key is NOT tested here (see boot/README.md)."""
    with Splash("caps", caps_lock_forced_on=True):
        time.sleep(0.3)
        ask = subprocess.Popen(["plymouth", "ask-for-password", "--prompt=Password"], stdout=subprocess.PIPE)
        time.sleep(1.8)
        check("Caps Lock warning is drawn (key state forced)", text_pixels(shot("caps-lock"), CAPS) > 150)
        run("xdotool", "key", "Return")
        ask.communicate(timeout=10)
        time.sleep(0.4)
        check("Caps Lock warning leaves with the prompt", text_pixels(shot("caps-lock-off"), CAPS) == 0)


def shutdown():
    with Splash("shutdown", mode="shutdown"):
        time.sleep(0.25)
        image = shot("shutdown")
        check("shutdown shows the whole logo at once", count(image, ACCENT, MARK) > 900 and count(image, FG, WORD) > 1200)


def large_screen():
    """Screens 1600 pixels high or more use pictures drawn at twice the size."""
    before = os.environ["DISPLAY"]
    os.environ["DISPLAY"] = ":98"
    screen = subprocess.Popen(["Xvfb", ":98", "-screen", "0", "2560x1600x24", "-nocursor"])
    try:
        time.sleep(1.5)
        with Splash("large"):
            time.sleep(2)
            image = shot("large", "2560x1600")
            amber = count(image, ACCENT, (1120, 512, 1440, 832))
            check("large screens get a logo twice the size", 4 * 1000 < amber < 4 * 1300, f"{amber} amber pixels")
    finally:
        screen.terminate()
        os.environ["DISPLAY"] = before


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    Path("/etc/plymouth").mkdir(exist_ok=True)
    Path("/etc/plymouth/plymouthd.conf").write_text("[Daemon]\nTheme=iterum\nShowDelay=0\n")
    os.environ["DISPLAY"] = ":99"
    screen = subprocess.Popen(["Xvfb", ":99", "-screen", "0", f"{W}x{H}x24", "-nocursor"])
    try:
        time.sleep(1.5)
        video = boot_and_password()
        updates()
        custom()
        caps_lock_warning()
        shutdown()
        large_screen()
        movement(video)
    finally:
        screen.terminate()
    print(f"\n{len(failures)} failed" if failures else "\nAll passed")
    sys.exit(bool(failures))


if __name__ == "__main__":
    main()
