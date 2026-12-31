# SPDX-License-Identifier: GPL-3.0-or-later
"""Starts the ISO and uses its desktop: SPEC task 1.3 on (virtual) hardware.

Run on Linux:  python3 tests/vm/test_desktop.py FILE.iso [OUTPUT FOLDER]
"""
import sys
import time
import traceback
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from desktop_vm import VMDesktop, start  # noqa: E402
import test_windows  # noqa: E402  (from tests/desktop)
from desktop import Checks, wait  # noqa: E402


def main(iso, out):
    out.mkdir(parents=True, exist_ok=True)
    failed = []
    with start(iso) as vm:
        check = Checks("start")
        d = VMDesktop(vm)
        check(True, "the desktop starts by itself", f"{time.monotonic() - vm.started:.0f} s after power on")
        time.sleep(3)
        im = vm.screenshot(out / "desktop.png")
        check(len(set(im.resize((64, 40)).get_flattened_data())) > 10, "and shows something")
        panels = lambda: [p["name"] for p in d.ask("panels")["panels"]]  # noqa: E731
        check(wait(lambda: "iterum-menu-welcome" in panels(), 15), "it asks where the user comes from", panels())
        time.sleep(2)  # As long as anyone needs to read it.
        d.keys("Return")
        check(wait(lambda: "iterum-menu-welcome" not in panels() and "iterum-taskbar" in panels(), 10), "Enter takes Windows and shows the taskbar", panels())
        check(wait(lambda: "iterum-menu-install" in panels(), 5), "on the USB stick it offers to install", panels())
        time.sleep(1)
        vm.screenshot(out / "windows-style.png")
        d.keys("Return")
        check(wait(lambda: "iterum-menu-install" not in panels(), 5), "Enter goes on trying")
        d.keys("super")
        check(wait(lambda: "iterum-menu-start" in panels(), 5), "the Windows key opens the Start menu")
        time.sleep(1)
        vm.screenshot(out / "start-menu.png")
        d.keys("Escape")
        s = d.state()["screens"][0]
        check((s["width"], s["height"]) == vm.size, "in the size of the screen", s)
        check(vm.run("systemctl --failed --plain --no-legend") == "", "no service failed", vm.run("systemctl --failed --plain --no-legend"))
        check("On. Nothing from outside" in vm.run("iter firewall") and "policy drop" in vm.run("nft list table inet iterum"), "the firewall is on", vm.run("iter firewall"))
        idle = vm.run("p=$(pgrep -x iterum-composit); a=$(cut -d' ' -f14,15 /proc/$p/stat | tr ' ' +); sleep 5; b=$(cut -d' ' -f14,15 /proc/$p/stat | tr ' ' +); echo $(( (b) - (a) )); grep VmRSS /proc/$p/status", timeout=20)
        check("Inter" in vm.run("fc-match Inter"), "the interface font is there", vm.run("fc-match Inter"))
        check(int(idle.split()[0]) <= 5, "nothing is drawn while nothing happens", idle.replace("\n", " "))
        failed += check.failed
        for group in (test_windows.snapping, test_windows.focus, test_windows.desktops, test_windows.tiling, test_windows.overlapping):
            check = Checks(group.__name__)
            # The tests open their own desktop. Here all of them share this one.
            test_windows.Desktop = shared(d)
            try:
                d.reset()
                group(check)
            except Exception:
                traceback.print_exc()
                check(False, "ran to the end")
                print(d.output())
                vm.screenshot(out / f"failed-{group.__name__}.png")
            print(f"[{check.name}] {check.count - len(check.failed)} of {check.count} passed", flush=True)
            failed += check.failed
        failed += permission(vm, d, out)
        failed += locking(vm, d, out)
        bad = [line for line in d.output().splitlines() if "panicked" in line]
        if bad:
            failed.append(bad[0])
        print(vm.run("systemd-analyze; free -m | head -2"))
    print(f"Failed: {failed}" if failed else "All passed.")
    return not failed


def permission(vm, d, out):
    """The window for the administrator's password, with the real polkit, and a real change of the PC
    by the same command as in the Store."""
    check = Checks("permission")
    d.reset()
    vm.run("echo live:correct-horse | chpasswd")
    panels = lambda: [p["name"] for p in d.ask("panels")["panels"]]  # noqa: E731
    d.do("run", run="sh -c 'pkexec id -u > /tmp/who 2>&1; echo done >> /tmp/who'")
    check(wait(lambda: "iterum-menu-permission" in panels(), 15), "a program that needs more rights gets the question", panels())
    time.sleep(1)
    vm.screenshot(out / "permission.png")
    d.xdo("type", "wrong-horse")
    d.keys("Return")
    time.sleep(4)
    check("iterum-menu-permission" in panels() and vm.run("cat /tmp/who") == "", "a wrong password doesn't help", vm.run("cat /tmp/who"))
    d.xdo("type", "correct-horse")
    d.keys("Return")
    check(wait(lambda: vm.run("cat /tmp/who").split() == ["0", "done"], 10), "the right one gives the rights", vm.run("cat /tmp/who"))
    check(wait(lambda: "iterum-menu-permission" not in panels(), 5), "and the window goes")

    check("gnome-calculator" in vm.run("pacman -Qq"), "there is a program to remove")
    d.do("run", run="sh -c 'pkexec /usr/bin/iter --yes remove gnome-calculator > /tmp/removed 2>&1; echo done >> /tmp/removed'")
    check(wait(lambda: "iterum-menu-permission" in panels(), 15), "the Store's command asks too", vm.run("cat /tmp/removed"))
    time.sleep(1)
    vm.screenshot(out / "permission-store.png")
    d.keys("Escape")
    check(wait(lambda: "done" in vm.run("cat /tmp/removed"), 8) and "gnome-calculator" in vm.run("pacman -Qq"), "saying no changes nothing", vm.run("cat /tmp/removed"))
    d.do("run", run="sh -c 'pkexec /usr/bin/iter --yes remove gnome-calculator > /tmp/removed 2>&1; echo done >> /tmp/removed'")
    wait(lambda: "iterum-menu-permission" in panels(), 15)
    time.sleep(1)
    d.xdo("type", "correct-horse")
    d.keys("Return")
    wait(lambda: "done" in vm.run("cat /tmp/removed"), 60)
    check("gnome-calculator" not in vm.run("pacman -Qq"), "saying yes removes it", vm.run("cat /tmp/removed")[-600:])
    # Somebody new, a password, rights, and gone again.
    vm.run("echo first-word | iter people add eve Eve Example")
    check("eve            Eve Example\n" in vm.run("iter people; echo") and vm.run("ls -d /home/eve", check=False)[0] == 0, "a new person has a home", vm.run("iter people"))
    old = vm.run("grep ^eve: /etc/shadow")
    vm.run("echo second-word | iter people password eve; iter people admin eve on")
    check(vm.run("grep ^eve: /etc/shadow") != old and "Eve Example  (administrator)" in vm.run("iter people"), "a new password, and rights", vm.run("iter people"))
    vm.run("iter people remove eve")
    check("eve" not in vm.run("iter people") and vm.run("ls -d /home/eve", check=False)[0] == 0, "removed, but the files stay", vm.run("iter people"))
    check("only administrator" in vm.run("iter people admin live off 2>&1", check=False)[1], "the last administrator stays one", vm.run("iter people"))
    check(vm.run("iter programs tools | wc -l").strip() not in ("", "0"), "the list of programs is on the PC")
    print(f"[{check.name}] {check.count - len(check.failed)} of {check.count} passed", flush=True)
    return check.failed


def locking(vm, d, out):
    """The lock screen, with a real password checked by the system."""
    check = Checks("locking")
    d.reset()
    vm.run("echo live:correct-horse | chpasswd")
    locked = lambda: d.state()["locked"]  # noqa: E731
    w = d.terminal("Secret")["id"]
    d.keys("super+l")
    check(wait(locked, 8), "Win+L locks")
    time.sleep(1.5)
    vm.screenshot(out / "locked.png")
    check(d.under(640, 400) == "lock screen", "nothing of the desktop can be reached", d.under(640, 400))
    for keys in ("super", "super+r", "alt+Tab", "ctrl+alt+Delete", "alt+F4"):
        d.keys(keys)
    check(locked() and not [p for p in d.ask("panels")["panels"] if "menu" in p["name"]], "shortcuts do nothing", d.ask("panels"))
    d.xdo("type", "wrong-horse")
    d.keys("Return")
    time.sleep(4)
    vm.screenshot(out / "wrong-password.png")
    check(locked(), "a wrong password doesn't unlock")
    old = vm.run("pgrep -x iterum-lock")
    vm.run("pkill -9 -x iterum-lock")
    time.sleep(0.3)
    check(locked(), "when the lock screen crashes the PC stays locked")
    check(wait(lambda: vm.run("pgrep -x iterum-lock", check=False)[1].strip() not in ("", old), 8), "and a new one starts")
    time.sleep(2)
    d.xdo("type", "correct-horse")
    d.keys("Return")
    check(wait(lambda: not locked(), 8), "the right password unlocks")
    check(d.window(w), "and the window is still there")

    d.configure("power { lock-after 1; screen-off-after 0; sleep-after 0; sleep-after-battery 0; }\n")
    time.sleep(40)
    check(not locked(), "after 40 seconds without use it isn't locked")
    check(wait(locked, 40), "after a minute it is")
    time.sleep(1.5)
    d.xdo("type", "correct-horse")
    d.keys("Return")
    check(wait(lambda: not locked(), 8), "and unlocks again")

    # Logging out shows the login screen, and logging in brings a new desktop.
    d.configure("")
    d.vm.run("loginctl terminate-user live")
    check(wait(lambda: vm.run("pgrep -u greeter -x iterum-lock", check=False)[0] == 0, 20), "after logging out there is a login screen")
    time.sleep(4)
    vm.screenshot(out / "login.png")
    vm.type("correct-horse")
    vm.keys("ret")
    check(wait(lambda: vm.run("pgrep -u live -x iterum-shell", check=False)[0] == 0, 20), "the password logs in")
    time.sleep(3)
    vm.screenshot(out / "after-login.png")
    check(wait(lambda: vm.run("pgrep -u greeter -x iterum-composit", check=False)[0] != 0, 5), "and the login screen is gone")
    print(f"[{check.name}] {check.count - len(check.failed)} of {check.count} passed", flush=True)
    return check.failed


def shared(d):
    class Shared:
        def __new__(cls, config="", **_):
            d.reset()
            if config:
                d.configure(config)
            return Opened(d)
    return Shared


class Opened:
    def __init__(self, d):
        self.d = d

    def __enter__(self):
        return self.d

    def __exit__(self, *_):
        pass


if __name__ == "__main__":
    sys.exit(not main(Path(sys.argv[1]).resolve(), Path(sys.argv[2] if len(sys.argv) > 2 else "out").resolve()))
