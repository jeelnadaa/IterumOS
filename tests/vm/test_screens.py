# SPDX-License-Identifier: GPL-3.0-or-later
"""Two graphics cards with a screen each: SPEC 2.9 "Screens" and 1.3, on (virtual) hardware.

Run on Linux:  python3 tests/vm/test_screens.py FILE.iso [OUTPUT FOLDER]
"""
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from desktop_vm import VMDesktop, start  # noqa: E402
from desktop import Checks, wait  # noqa: E402
from PIL import Image  # noqa: E402

# The second one is of another size, so that they can't be mistaken for each other.
SECOND = ("-device", "bochs-display,id=second,xres=1024,yres=768")


def main(iso, out):
    out.mkdir(parents=True, exist_ok=True)
    check = Checks("screens")
    with start(iso, extra=SECOND) as vm:
        d = VMDesktop(vm)
        time.sleep(4)
        d.keys("Return")
        time.sleep(2)
        d.keys("Return")
        now = lambda: {s["name"]: (s["x"], s["y"], s["width"], s["height"]) for s in d.state()["screens"]}  # noqa: E731
        off = lambda: [s["name"] for s in d.state()["screens_off"]]  # noqa: E731
        ctl = lambda words: vm.run(f"iterumctl screens {words}", user="live", check=False)  # noqa: E731

        def picture(name):
            """What the second screen really shows."""
            to = out / name
            to.unlink(missing_ok=True)
            vm.qmp("screendump", filename=str(to), format="png", device="second")
            with Image.open(to) as im:
                return im.convert("RGB")

        def colors(im):
            return len(set(im.resize((64, 48)).get_flattened_data()))

        check(len(now()) == 2 and sorted(v[2:] for v in now().values()) == [(1024, 768), (1280, 800)], "both screens are used", now())
        one = next(n for n, v in now().items() if v[2] == 1280)
        two = next(n for n, v in now().items() if v[2] == 1024)
        im = picture("second.png")
        # Holes are black. Nothing of the desktop is, except the edges of letters.
        holes = lambda im: sum(p == (0, 0, 0) for p in im.get_flattened_data())  # noqa: E731
        check(im.size == (1024, 768) and colors(im) > 20, "the second card shows the desktop too", (im.size, colors(im)))
        vm.screenshot(out / "first.png")
        code, said = ctl(f"place {two} left-of {one}")
        check(code == 0 and wait(lambda: now()[one][:2] == (1024, 0) and now()[two][:2] == (0, 0), 5), "one can stand on the other side", (said, now()))
        w = d.open("foot")["id"]
        d.do("move-to-screen", window=w, to=two)
        check(wait(lambda: d.window(w)["screen"] == two, 5), "a window goes over", d.window(w))
        time.sleep(1)
        before = im
        im = picture("second-window.png")
        check(sum(a != b for a, b in zip(im.resize((64, 48)).get_flattened_data(), before.resize((64, 48)).get_flattened_data())) > 100, "and is seen there")
        worst = 0
        for n in range(10):
            d.do("move", window=w, to=f"{100 + n * 37},{60 + n * 23}")
            time.sleep(0.15)
            worst = max(worst, holes(picture("second-moving.png")))
        check(worst < 250, "every picture is complete before it is shown", worst)
        # What a laptop does with its own screen.
        ctl(f"off {one}")
        check(wait(lambda: list(now()) == [two] and off() == [one], 5), "the first one can be switched off", (now(), off()))
        time.sleep(2)
        im = vm.screenshot(out / "first-off.png")
        # QEMU writes a line of its own into the middle then.
        dark = sum(sum(p) < 30 for p in im.resize((160, 100)).get_flattened_data()) / 16000
        check(dark > 0.98, "and shows nothing", dark)
        check(colors(picture("second-alone.png")) > 20, "while the other goes on")
        ctl(f"on {one}")
        check(wait(lambda: len(now()) == 2 and not off(), 5), "and on again", (now(), off()))
        time.sleep(2)
        check(colors(vm.screenshot(out / "first-again.png")) > 20, "with a picture")
        ctl(f"mode {two} 800x600")
        check(wait(lambda: now()[two][2:] == (800, 600), 5), "another resolution", now())
        time.sleep(1)
        check(picture("second-small.png").size == (800, 600), "which the card really uses")
        ctl(f"mirror {two} {one}")
        check(wait(lambda: now()[two][:2] == now()[one][:2], 5), "both can show the same", now())
        bad = [line for line in d.output().splitlines() if "panicked" in line or "Can't draw" in line]
        check(not bad, "without errors", bad[:3])
        check(vm.run("systemctl --failed --plain --no-legend") == "", "no service failed", vm.run("systemctl --failed --plain --no-legend"))
    print(f"[{check.name}] {check.count - len(check.failed)} of {check.count} passed", flush=True)
    print(f"Failed: {check.failed}" if check.failed else "All passed.")
    return not check.failed


if __name__ == "__main__":
    sys.exit(not main(Path(sys.argv[1]).resolve(), Path(sys.argv[2] if len(sys.argv) > 2 else "out").resolve()))
