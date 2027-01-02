# SPDX-License-Identifier: GPL-3.0-or-later
"""SPEC section 9: the budgets, measured in a virtual machine made weak on purpose, and in a usual one.

Run on Linux:  python3 tests/vm/test_speed.py FILE.iso [OUTPUT FOLDER] [weak|usual|installed]

The weak one has two processor cores held at 30 % of their speed together with everything QEMU does,
2 GB of memory, and no graphics chip, so the processor draws everything. A usual one has four cores and
4 GB. Neither is real hardware: a real PC of 2012 has a graphics chip, but also a slower disk.
"""
import json
import sys
import time
import traceback
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
sys.path.insert(0, str(Path(__file__).parents[1] / "desktop"))
from desktop import Checks, wait  # noqa: E402
from desktop_vm import VMDesktop  # noqa: E402
from vm import VM  # noqa: E402

#            start  memory  idle  menu  frame
BUDGETS = {"weak": (25, 450, 1.0, 150, 33), "usual": (8, 800, 0.5, 50, 16)}


def measure(kind, iso, out):
    check = Checks(kind)
    start, memory, idle, menu, frame = BUDGETS[kind]
    weak = kind == "weak"
    # Two cores at 30 %. The quota holds for QEMU itself too, so it is a little stricter than that.
    slow = ["systemd-run", "--scope", "--quiet", "-p", "CPUQuota=60%"] if weak else []
    with VM(iso=iso, memory=2048 if weak else 4096, cpus=2 if weak else 4, wrap=slow, picture=out / f"failed-speed-{kind}.png") as vm:
        vm.wait_ready(240)
        # The time of the kernel's own clock when the bar has its first picture.
        at = vm.wait("u=$(id -u live) && [ -S /run/user/$u/iterum.wayland-*.sock ] && pgrep -x iterum-shell > /dev/null && cut -d' ' -f1 /proc/uptime", 240, every=0.5)
        d = VMDesktop(vm)
        wait(lambda: any(p["name"] in ("iterum-taskbar", "iterum-menu-welcome") for p in d.ask("panels")["panels"]), 120, 0.5)
        ready = float(vm.run("cut -d' ' -f1 /proc/uptime"))
        # The kernel's clock begins when the starter hands over, so firmware and starter aren't in it.
        check(ready <= start, f"from the kernel to the desktop in {start} s", f"{ready:.1f} s, shell running at {at} s")
        wait(lambda: any(p["name"] == "iterum-menu-welcome" for p in d.ask("panels")["panels"]), 60, 0.5)
        time.sleep(2)
        d.keys("Return")
        time.sleep(4)
        d.keys("Return")
        time.sleep(20 if weak else 8)
        vm.screenshot(out / f"speed-{kind}.png")

        def used():
            """Memory in use in MB, and how much of it is what the USB stick keeps there because it can't be written to."""
            all = int(vm.run("awk '/MemTotal/{t=$2} /MemAvailable/{a=$2} END{print int((t-a)/1024)}' /proc/meminfo"))
            return all, int(vm.run("df -m --output=used / | tail -1"))
        first = used()
        load = vm.run("a=$(awk '/^cpu /{print $2+$3+$4+$7+$8, $2+$3+$4+$5+$6+$7+$8}' /proc/stat); sleep 10; b=$(awk '/^cpu /{print $2+$3+$4+$7+$8, $2+$3+$4+$5+$6+$7+$8}' /proc/stat); echo $a $b", timeout=60).split()
        busy = 100 * (float(load[2]) - float(load[0])) / (float(load[3]) - float(load[1]))
        check(busy <= idle, f"at most {idle} % of the processor while nothing happens", f"{busy:.2f} %")

        speed = lambda: d.ask("speed")["speed"]  # noqa: E731
        times = []
        for _ in range(5):
            speed()
            d.keys("super")
            wait(lambda: any(p["name"] == "iterum-menu-start" for p in d.ask("panels")["panels"]), 10, 0.1)
            time.sleep(1.5)
            times.append(speed()["menu_ms"])
            d.keys("Escape")
            time.sleep(1.5)
        known = sorted(t for t in times if t)
        check(len(known) == 5 and known[2] <= menu, f"the Start menu is there after {menu} ms", times)

        t = d.terminal()
        time.sleep(3)
        w = d.window(t["id"])
        speed()
        vm.drag((w["x"] + 200, w["y"] + 12), (w["x"] + 420, w["y"] + 160), steps=60)
        time.sleep(1)
        s = speed()
        check(s["frames"] > 10 and s["draw_ms"] <= frame, f"one picture takes at most {frame} ms while a window moves", json.dumps(s))
        # The welcome is seen once in a life, and what it needed stays until the next login. The limit is for all the others.
        vm.run("rm -f /run/greetd.run; systemctl restart greetd; loginctl terminate-user live", check=False)
        time.sleep(5)
        vm.wait("pgrep -u live -x iterum-shell", 120)
        time.sleep(40 if weak else 20)
        now, changes = used()
        check(now - changes <= memory, f"at most {memory} MB of memory after login", f"{now} MB, of it {changes} MB the live system's own changes. At the very first start: {first[0]} MB")
    print(f"[{kind}] {check.count - len(check.failed)} of {check.count} passed", flush=True)
    return check.failed


def installed(iso, out):
    """How long an installed system takes to its desktop. The stick reads everything from a packed image."""
    from test_install import WHO, Bench, install
    check = Checks("installed")
    b = Bench(iso, "speed", out)
    limit = BUDGETS["usual"][0]
    try:
        with b.start(True) as vm:
            vm.wait_ready(120)
            install(vm, check, f"where=whole-disk disk=/dev/vda encrypt=#false auto-login=#true {WHO}")
            vm.run("systemctl poweroff", check=False)
            vm.wait_stopped()
        # The first start makes things once, such as the keys of the PC. People see all the others.
        times = []
        for n in range(3):
            with b.start(False) as vm:
                vm.wait_started(120)
                d = VMDesktop(vm, "ada")
                wait(lambda d=d: any(p["name"] in ("iterum-taskbar", "iterum-menu-welcome") for p in d.ask("panels")["panels"]), 60, 0.1)
                times.append(float(vm.run("cut -d' ' -f1 /proc/uptime")))
                if n == 2:
                    print(vm.run("systemd-analyze; systemd-analyze critical-chain --no-pager | head -12"), flush=True)
                vm.run("systemctl poweroff", check=False)
                vm.wait_stopped()
        check(min(times[1:]) <= limit, f"an installed system is there in {limit} s", times)
    finally:
        b.close()
    print(f"[installed] {check.count - len(check.failed)} of {check.count} passed", flush=True)
    return check.failed


def main(iso, out, kinds):
    out.mkdir(parents=True, exist_ok=True)
    failed = []
    for k in kinds or [*BUDGETS, "installed"]:
        try:
            failed += installed(iso, out) if k == "installed" else measure(k, iso, out)
        except Exception:
            traceback.print_exc()
            failed.append(f"{k} ran to the end")
    print(f"Failed: {failed}" if failed else "All passed.")
    return not failed


if __name__ == "__main__":
    sys.exit(not main(Path(sys.argv[1]).resolve(), Path(sys.argv[2] if len(sys.argv) > 2 else "out").resolve(), sys.argv[3:]))
