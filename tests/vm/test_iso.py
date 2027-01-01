# SPDX-License-Identifier: GPL-3.0-or-later
"""Boots the ISO in virtual machines and checks SPEC task 1.2.

Run on Linux:  python3 tests/vm/test_iso.py FILE.iso [OUTPUT FOLDER]
"""
import sys
import time
import traceback
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from vm import VM, Checks, near  # noqa: E402

ACCENT, FOREGROUND, BACKGROUND = (0xF2, 0xB0, 0x1E), (0xF4, 0xF6, 0xF9), (0x15, 0x17, 0x1C)
# Asks for a password during the real start, before the login screen, the way
# unlocking an encrypted disk does.
ASK = """[Unit]
Description=Ask for a password while starting
DefaultDependencies=no
After=plymouth-start.service systemd-udev-settle.service
Before=plymouth-quit.service plymouth-quit-wait.service sysinit.target
[Service]
Type=oneshot
ExecStart=/bin/bash -c 'plymouth ask-for-password --prompt="Disk password" > /run/answer'
"""


def start_checks(iso, out, uefi):
    check = Checks("uefi" if uefi else "bios")
    with VM(iso=iso, uefi=uefi, memory=1536) as vm:
        amber, frames, black, done = 0, 0, 0, False
        while time.monotonic() - vm.started < 90 and not done:
            im = vm.screenshot()
            animated = near(im, BACKGROUND) > 0.8 * im.width * im.height and near(im, FOREGROUND) > 500
            if animated:
                frames += 1
                # Only what comes after the last picture of it counts. Before it, the kernel is being read.
                black = 0
                if near(im, ACCENT) > 300:
                    amber += 1
                    im.save(out / f"{check.name}-animation.png")
            elif frames and not im.getbbox():
                black += 1
            try:
                vm._read_until(b"__READY__\n", 0.01)
                vm.agent_ready = True
            except Exception as e:
                if "stopped" in str(e):
                    raise
            if vm.agent_ready:
                done = vm.run("pgrep -u live -x iterum-shell", check=False)[0] == 0
        check(frames >= 3, "the boot animation is on screen while starting", f"{frames} pictures")
        check(amber >= 1, "the logo reaches its finished shape", f"{amber} pictures")
        check(black <= 1, "no black screen between the animation and the desktop", f"{black} of the pictures")
        check(done, "the desktop appears", f"{time.monotonic() - vm.started:.0f} s after power on")
        vm.wait("systemctl is-system-running | grep -qE 'running|degraded'", 60)
        check(vm.run("cat /sys/firmware/efi/fw_platform_size 2>/dev/null || echo none") == ("64" if uefi else "none"), "started with the right firmware type")
        failed = vm.run("systemctl --failed --plain --no-legend")
        check(failed == "", "no service failed", failed)
        time.sleep(3)
        vm.screenshot(out / f"{check.name}-desktop.png")
        check(vm.run("runuser -u live -- sudo -n id -u", check=False)[1].strip() == "0", "the live user can do admin tasks")
        check(vm.run("passwd -S root | cut -d' ' -f2") == "L", "root can't log in with a password")
        try:
            vm.wait("nmcli -t -f STATE general | grep -qx connected", 30)
            vm.wait("curl -fsS -o /dev/null --max-time 10 https://archlinux.org", 30)
            check(True, "the network works, including names and encryption")
        except Exception as e:
            check(False, "the network works", e)
        # udp 68 and 546 are how the PC gets its network address. Avahi (5353) hears of printers, and its
        # own ports are for answers to its questions; the firewall lets nobody else in. The clock asks a time server
        # now and then, and holds a port for the answer that long.
        listening = vm.run("ss -Hltnup | grep -vE '127\\.0\\.0\\.|\\[::1\\]|%lo|:68 |:546 ' | grep -vE 'avahi|systemd-timesyn' || true")
        check(listening == "", "no program accepts connections from the network", listening.replace("\n", " | "))
        print(vm.run("systemd-analyze; free -m | head -2; df -h / | tail -1"), flush=True)
        vm.run("systemctl poweroff", check=False)
        try:
            vm.wait_stopped(40)
            check(True, "it shuts down cleanly")
        except Exception:
            check(False, "it shuts down cleanly", "still on after 40 s")
    return check.finish()


def caps_checks(iso, out):
    """The password screen with a real keyboard driver (left over from task 1.1)."""
    check = Checks("password")
    with VM(iso=iso, memory=1536, units={"iterum-ask.service": ASK}) as vm:
        vm.wait_ready(90)
        vm.wait("pgrep -f 'plymouth ask-for-password'", 60)
        # The box comes a moment after the question. Its upper and lower edge are long bright lines.
        edge = lambda im: sum(all(sum(im.getpixel((x, y))) > 250 for x in range(im.width // 2 - 140, im.width // 2 + 140)) for y in range(im.height // 2, im.height))  # noqa: E731
        end = time.monotonic() + 30
        while edge(vm.screenshot()) < 2 and time.monotonic() < end:
            time.sleep(0.3)
        time.sleep(0.5)
        plain = vm.screenshot(out / "password.png")
        # The warning is the only thing below the password box.
        below = (plain.width // 4, plain.height * 78 // 100, plain.width * 3 // 4, plain.height * 85 // 100)
        warning = lambda im: near(im.crop(below), FOREGROUND, 40)  # noqa: E731
        vm.keys("caps_lock")
        time.sleep(1)
        on = vm.screenshot(out / "password-caps.png")
        vm.keys("caps_lock")
        time.sleep(1)
        off = vm.screenshot(out / "password-caps-off.png")
        check(near(plain, FOREGROUND) > 500 and edge(plain) >= 2, "the password screen is shown during a real start")
        check(warning(plain) == 0, "no Caps Lock warning before the key is pressed", f"{warning(plain)} pixels")
        check(warning(on) > 60, "Caps Lock on shows the warning", f"{warning(on)} pixels")
        check(warning(off) == 0, "Caps Lock off removes it", f"{warning(off)} pixels")
        vm.type("Again 42!")
        time.sleep(0.5)
        vm.screenshot(out / "password-typed.png")
        vm.type("\n")
        vm.wait("test -s /run/answer", 10)
        check(vm.run("cat /run/answer") == "Again 42!", "the typed password arrives unchanged", vm.run("cat /run/answer"))
        vm.wait("pgrep -u live -x iterum-shell", 60)
        check(True, "the start continues afterwards, to the desktop")
    return check.finish()


def guarded(job, *args):
    try:
        return job(*args)
    except Exception:
        traceback.print_exc()
        # One that broke off has to be seen in every count, not only in the last line.
        print(f"[{job.__name__}] FAIL ran to the end", flush=True)
        return False


if __name__ == "__main__":
    iso, out = Path(sys.argv[1]).resolve(), Path(sys.argv[2] if len(sys.argv) > 2 else "out").resolve()
    out.mkdir(parents=True, exist_ok=True)
    with ThreadPoolExecutor() as pool:
        jobs = [pool.submit(guarded, start_checks, iso, out, True), pool.submit(guarded, start_checks, iso, out, False),
                pool.submit(guarded, caps_checks, iso, out)]
        good = [j.result() for j in jobs]
    print("All passed." if all(good) else "Some checks failed.")
    sys.exit(not all(good))
