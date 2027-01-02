# SPDX-License-Identifier: GPL-3.0-or-later
"""Starts the ISO and uses its desktop: SPEC task 1.3 on (virtual) hardware.

Run on Linux:  python3 tests/vm/test_desktop.py FILE.iso [OUTPUT FOLDER]
"""
import json
import subprocess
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
        begun = time.monotonic()
        seen = lambda: len(set(vm.screenshot(out / "desktop.png").resize((64, 40)).get_flattened_data())) > 10  # noqa: E731
        check(wait(seen, 10), "and shows something", f"after {time.monotonic() - begun:.1f} s")
        panels = lambda: [p["name"] for p in d.ask("panels")["panels"]]  # noqa: E731
        check(wait(lambda: "iterum-menu-welcome" in panels(), 15), "it asks where the user comes from", panels())
        wait(lambda: any(p["name"] == "iterum-menu-welcome" and p["keyboard"] for p in d.ask("panels")["panels"]), 30)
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
        # The Start menu is still closing, and at each full minute the clock draws the new time. Both are something.
        vm.run("sleep 4; s=$(date +%-S); [ $s -lt 52 ] || sleep $((62 - s))", timeout=20)
        idle = vm.run("p=$(pgrep -x iterum-composit); a=$(cut -d' ' -f14,15 /proc/$p/stat | tr ' ' +); sleep 5; b=$(cut -d' ' -f14,15 /proc/$p/stat | tr ' ' +); echo $(( (b) - (a) )); grep VmRSS /proc/$p/status", timeout=20)
        programs = [line for line in (Path(__file__).parents[1] / "programs.txt").read_text().splitlines() if line and not line.startswith("#")]
        gone = vm.run("for p in " + " ".join(programs) + "; do command -v $p > /dev/null || echo $p; done").split()
        check(not gone, "every program that ours start is here", gone)
        kinds = "avdec_h264 avdec_h265 avdec_aac vp9dec dav1ddec opusdec flacdec mpg123audiodec"
        lost = vm.run(f"for k in {kinds}; do gst-inspect-1.0 --exists $k 2>/dev/null || echo $k; done").split()
        check(not [k for k in lost if k != "dav1ddec"], "usual videos and music can be played", lost)
        check(vm.run("ls /usr/share/vulkan/icd.d").count("json") >= 2, "games find Vulkan for Intel and AMD", vm.run("ls /usr/share/vulkan/icd.d"))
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
        failed += sticks(vm, d, out)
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
    check(any(line.split() == ["eve", "Eve", "Example"] for line in vm.run("iter people").splitlines()) and vm.run("ls -d /home/eve", check=False)[0] == 0, "a new person has a home", vm.run("iter people"))
    old = vm.run("grep ^eve: /etc/shadow")
    vm.run("echo second-word | iter people password eve; iter people admin eve on")
    check(vm.run("grep ^eve: /etc/shadow") != old and "Eve Example  (administrator)" in vm.run("iter people"), "a new password, and rights", vm.run("iter people"))
    vm.run("iter people remove eve")
    check("eve" not in vm.run("iter people") and vm.run("ls -d /home/eve", check=False)[0] == 0, "removed, but the files stay", vm.run("iter people"))
    check("only administrator" in vm.run("iter people admin live off 2>&1", check=False)[1], "the last administrator stays one", vm.run("iter people"))
    # A child: time, websites and programs.
    vm.run("echo a-word | iter people add kim Kim")
    code, said = vm.run("iter people limit kim day 1h block gnome-text-editor 2>&1", check=False)
    check(code != 0 and "USB stick" in said and "60 minutes" not in vm.run("iter people limit kim"), "on the stick no program can be closed, which is said, and nothing is half done", (said, vm.run("iter people limit kim")))
    vm.run("iter people limit kim day 1h hours 0:00-24:00 websites family")
    check("60 minutes left" in vm.run("iter people limit kim"), "a child has an hour", vm.run("iter people limit kim"))
    check("5354" in vm.run("nft list table inet iterum_family") and vm.run("systemctl is-active iterum-family-names.service iterum-limits.timer").split() == ["active", "active"], "and its names are looked up elsewhere", vm.run("nft list table inet iterum_family; systemctl --no-pager status iterum-family-names.service iterum-limits.timer", check=False)[1])
    check(vm.run("PAM_USER=kim iter people may-enter", check=False)[0] == 0, "it may enter now")
    vm.run("iter people limit kim day 0m")
    code, said = vm.run("PAM_USER=kim iter people may-enter", check=False)
    check(code == 1 and "used up" in said, "and not when the time is over", (code, said))
    vm.run("iter people more kim 30m")
    check(vm.run("PAM_USER=kim iter people may-enter", check=False)[0] == 0, "unless somebody gives more", vm.run("iter people limit kim"))
    vm.run("iter people limit kim off")
    check(vm.run("systemctl is-active iterum-limits.timer", check=False)[1].strip() != "active", "without limits nobody counts any more")
    vm.run("iter people remove kim --files")

    # A guest, whose folder is only in the memory.
    vm.run("iter people guest on")
    n = vm.run("id -u guest").strip()
    vm.run(f"systemctl start user@{n}.service; runuser -u guest -- sh -c 'echo secret > ~/left-behind'")
    check("tmpfs" in vm.run("findmnt -no FSTYPE /home/guest") and "left-behind" in vm.run("ls /home/guest"), "a guest works in the memory", vm.run("findmnt /home/guest; ls -la /home/guest"))
    vm.run(f"systemctl stop user@{n}.service")
    check(wait(lambda: "left-behind" not in vm.run("ls -A /home/guest") and not vm.run("findmnt -no FSTYPE /home/guest", check=False)[1].strip(), 10), "and nothing is left", vm.run("ls -la /home/guest"))
    vm.run("iter people guest off")
    check("guest" not in vm.run("iter people") and vm.run("iter people guest").strip() == "off", "switched off, the guest is gone")
    # The system's own way to the internet, for updates and services, without the user's settings.
    vm.run("iter proxy proxy.school.example:3128 '*.school.example'")
    check("http_proxy=http://proxy.school.example:3128" in vm.run("systemctl show-environment; systemctl show --property DefaultEnvironment"), "services get the proxy", vm.run("systemctl show --property DefaultEnvironment"))
    check("proxy.school.example" in vm.run("systemd-run --pipe --wait --quiet curl -sS --max-time 20 http://archlinux.org 2>&1", check=False)[1], "and use it", vm.run("systemd-run --pipe --wait --quiet curl -sS --max-time 20 http://archlinux.org 2>&1", check=False))
    vm.run("iter proxy off")
    check("proxy" not in vm.run("systemctl show --property DefaultEnvironment") and vm.run("iter proxy").strip() == "off", "and forget it again", vm.run("iter proxy"))
    check(vm.run("iter programs tools | wc -l").strip() not in ("", "0"), "the list of programs is on the PC")
    print(f"[{check.name}] {check.count - len(check.failed)} of {check.count} passed", flush=True)
    return check.failed


def sticks(vm, d, out):
    """SPEC 2.9: a USB stick connects itself, and can be pulled out safely. Also an encrypted one."""
    check = Checks("sticks")
    d.reset()
    stick, safe = out / "stick.img", out / "safe.img"
    for f in (stick, safe):
        f.unlink(missing_ok=True)
        with open(f, "wb") as x:
            x.truncate(64 << 20)
    letter = out / "letter.txt"
    letter.write_text("from the stick")
    subprocess.run(["mkfs.vfat", "-n", "HOLIDAY", str(stick)], check=True, capture_output=True)
    subprocess.run(["mcopy", "-i", str(stick), str(letter), "::letter.txt"], check=True, capture_output=True)
    drives = lambda: json.loads(vm.run("iterumctl drives --json"))  # noqa: E731
    mine = lambda: next((x for x in drives() if x["name"] == "HOLIDAY"), None)  # noqa: E731
    panels = lambda: [p["name"] for p in d.ask("panels")["panels"]]  # noqa: E731

    def run(command):
        """As a program of the desktop. Only who sits at the PC may use sticks without a password."""
        vm.run("rm -f /tmp/said /tmp/code")
        d.do("run", run=f"sh -c '{command} > /tmp/said 2>&1; echo $? > /tmp/code'")
        wait(lambda: vm.run("cat /tmp/code", check=False)[1].strip().isdigit() or "iterum-menu-permission" in panels(), 60, 0.3)
        # A stick belongs to whoever has it in their hand, so nothing with it asks for the administrator.
        if "iterum-menu-permission" in panels():
            d.keys("Escape")
            return False, "It asked for the password of an administrator."
        return vm.run("cat /tmp/code").strip() == "0", vm.run("cat /tmp/said").strip()

    check(any(x["system"] for x in drives()), "the drive the system runs from is listed", drives())
    vm.plug_in(stick)
    check(wait(lambda: mine() and mine()["folder"] == "/run/media/live/HOLIDAY", 20, 0.5), "a stick is connected by itself", drives())
    check(vm.run("cat /run/media/live/HOLIDAY/letter.txt", check=False)[1].strip() == "from the stick", "and its files can be read")
    check(wait(lambda: "iterum-notifications" in panels(), 5), "the desktop says so", panels())
    time.sleep(0.5)
    vm.screenshot(out / "stick.png")
    run("echo back home | tee /run/media/live/HOLIDAY/answer.txt")
    fine, said = run("iterumctl drives remove holiday")
    check(fine and (not mine() or mine()["folder"] == ""), "a command lets go of it", (said, drives()))
    vm.pull_out()
    got = subprocess.run(["mcopy", "-i", str(stick), "::answer.txt", "-"], capture_output=True, text=True).stdout
    check(got.strip() == "back home", "and what was written is on it", got)
    check(wait(lambda: not mine(), 10, 0.5), "pulled out, it is gone from the list", drives())

    d.configure('drives { when-plugged-in "nothing"; }\n')
    vm.plug_in(stick)
    wait(mine, 15, 0.5)
    time.sleep(3)
    check(mine() and mine()["folder"] == "", "it is left alone when the settings say so", drives())
    fine, said = run("iterumctl drives connect HOLIDAY")
    check(fine and said == "/run/media/live/HOLIDAY", "and a command connects it", said)
    run("iterumctl drives remove HOLIDAY")
    vm.pull_out()

    # An encrypted one, made in the virtual machine.
    vm.plug_in(safe, "safe")
    disk = lambda: vm.run("lsblk -dnro PATH,TRAN | awk '$2==\"usb\"{print $1}' | tail -1").strip()  # noqa: E731
    wait(disk, 15, 0.5)
    vm.run(f"d={disk()}; printf open-sesame | cryptsetup luksFormat -q --type luks2 --pbkdf pbkdf2 --pbkdf-force-iterations 1000 $d - && printf open-sesame | cryptsetup open $d made - && mkfs.ext4 -q -L SAFE -E root_owner=1000:1000 /dev/mapper/made && cryptsetup close made", timeout=60)
    vm.pull_out("safe")
    time.sleep(1)
    d.configure("")
    windows = len(d.windows())
    vm.plug_in(safe, "safe")
    check(wait(lambda: len(d.windows()) > windows, 20, 0.5), "an encrypted one asks for its password", d.windows())
    time.sleep(1.5)
    vm.screenshot(out / "stick-password.png")
    d.xdo("type", "open-sesame")
    d.keys("Return")
    check(wait(lambda: any(x["name"] == "SAFE" and x["folder"] for x in drives()), 20, 0.5), "and opens with it", drives())
    fine, said = run("iterumctl drives remove SAFE")
    check(fine and "crypt" not in vm.run("lsblk -nro TYPE"), "and is locked again afterwards", (said, vm.run("lsblk -nro NAME,TYPE")))

    # Formatting, with the real UDisks. Nobody types the name, so the command is told that it is sure.
    vm.pull_out("safe")
    time.sleep(1)
    d.configure('drives { when-plugged-in "nothing"; }\n')
    vm.plug_in(stick)
    wait(mine, 15, 0.5)
    fine, said = run("iterumctl drives format HOLIDAY exfat TRIP --yes")
    trip = lambda: next((x for x in drives() if x["name"] == "TRIP"), None)  # noqa: E731
    check(fine and wait(lambda: trip() and trip()["format"] == "exfat", 10, 0.5), "a stick is formatted", (said, drives()))
    fine, said = run("iterumctl drives connect TRIP")
    check(fine and run("touch /run/media/live/TRIP/mine")[0], "and can be written to by its owner", said)
    fine, said = run("iterumctl drives format TRIP exfat AGAIN --yes")
    check(fine and wait(lambda: any(x["name"] == "AGAIN" for x in drives()), 10, 0.5), "also while it is connected", (said, drives()))
    run("iterumctl drives remove AGAIN")
    vm.pull_out()
    print(f"[{check.name}] {check.count - len(check.failed)} of {check.count} passed", flush=True)
    return check.failed


def locking(vm, d, out):
    """The lock screen, with a real password checked by the system."""
    check = Checks("locking")
    d.reset()
    vm.run("echo live:correct-horse | chpasswd")
    locked = lambda: d.state()["locked"]  # noqa: E731

    def takes_letters():
        """The field for the password has a bright ring as soon as it does."""
        im = vm.screenshot().crop((vm.size[0] // 2, vm.size[1] // 2, *vm.size))
        return sum(all(abs(a - b) <= 12 for a, b in zip(p, (116, 184, 255))) for p in im.get_flattened_data()) > 400

    w = d.terminal("Secret")["id"]
    d.keys("super+l")
    check(wait(locked, 2), "Win+L locks at once")
    check(wait(lambda: d.under(640, 400) == "lock screen", 15), "and the lock screen comes", d.under(640, 400))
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
    check(wait(takes_letters, 20), "which takes letters")
    # Somebody plugs in a stick while the owner is away. This is the real kernel with the real udev.
    drives = lambda: vm.run("lsblk -dnro NAME,TRAN").split()  # noqa: E731
    Path(out / "away.img").write_bytes(b"\0" * (8 << 20))
    vm.plug_in(out / "away.img", "away")
    check(wait(lambda: vm.run("ls /run/iterum/usb-waiting", check=False)[1].strip(), 8), "a USB stick that is plugged in now has to wait", vm.run("journalctl -b -u 'iterum-usb@*' --no-pager | tail -5", check=False)[1])
    time.sleep(3)
    check("usb" not in drives(), "and isn't used", drives())
    vm.screenshot(out / "locked-usb.png")
    d.xdo("type", "correct-horse")
    d.keys("Return")
    check(wait(lambda: not locked(), 8), "the right password unlocks")
    check(wait(lambda: "usb" in drives(), 8), "and then the stick is there", drives())
    vm.pull_out("away")
    check(d.window(w), "and the window is still there")

    d.configure("power { lock-after 1; screen-off-after 0; sleep-after 0; sleep-after-battery 0; }\n")
    time.sleep(40)
    check(not locked(), "after 40 seconds without use it isn't locked")
    check(wait(locked, 40), "after a minute it is")
    wait(takes_letters, 20)
    d.xdo("type", "correct-horse")
    d.keys("Return")
    check(wait(lambda: not locked(), 8), "and unlocks again")

    # Somebody whose time is limited, with the real logind. Only who is no administrator can be.
    vm.run("echo a-word | iter people add boss Boss; iter people admin boss on; iter people admin live off; iter people limit live day 1h")
    vm.run("iter people tick")
    left = lambda: vm.run("iter people limit live")  # noqa: E731
    check("59 minutes left" in left() or "58 minutes left" in left(), "each minute at the PC counts", left())
    vm.run("iter people limit live day 0m; iter people tick")
    check(wait(locked, 5), "when the time is over the screen locks")
    wait(takes_letters, 20)
    d.xdo("type", "correct-horse")
    d.keys("Return")
    time.sleep(3)
    check(locked(), "and the right password doesn't open it")
    vm.run("iter people more live 30m")
    wait(takes_letters, 20)
    d.xdo("type", "correct-horse")
    d.keys("Return")
    check(wait(lambda: not locked(), 10), "with more time it does")
    vm.run("iter people limit live off; iter people admin live on; iter people remove boss --files")

    # Logging out shows the login screen, and logging in brings a new desktop.
    d.configure("")
    d.vm.run("loginctl terminate-user live")
    check(wait(lambda: vm.run("pgrep -u greeter -x iterum-lock", check=False)[0] == 0, 20), "after logging out there is a login screen")
    wait(takes_letters, 20)
    vm.screenshot(out / "login.png")
    vm.type("correct-horse")
    vm.keys("ret")
    check(wait(lambda: vm.run("pgrep -u live -x iterum-shell", check=False)[0] == 0, 20), "the password logs in")
    time.sleep(3)
    vm.screenshot(out / "after-login.png")
    check(wait(lambda: vm.run("pgrep -u greeter -x iterum-composit", check=False)[0] != 0, 5), "and the login screen is gone")

    assistant(vm, d, check)

    # Settings that break the desktop: here its bar can't start at all.
    def log_in():
        wait(lambda: vm.run("pgrep -u greeter -x iterum-lock", check=False)[0] == 0, 30)
        wait(takes_letters, 20)
        vm.type("correct-horse")
        vm.keys("ret")

    vm.run("mount --bind /usr/bin/false /usr/bin/iterum-shell")
    vm.run("loginctl terminate-user live")
    for n in range(2):
        log_in()
        wait(lambda: vm.run("pgrep -u greeter -x iterum-lock", check=False)[0] != 0, 15)
        check(wait(lambda: vm.run("pgrep -u greeter -x iterum-lock", check=False)[0] == 0, 40), f"a desktop without its bar ends, and the login screen is back ({n + 1})")
    vm.run("umount /usr/bin/iterum-shell")
    log_in()
    safe = lambda: "ITERUM_SAFE=1" in vm.run("tr '\\0' '\\n' < /proc/$(pgrep -u live -x iterum-shell)/environ", check=False)[1]  # noqa: E731
    check(wait(safe, 25), "after two of them it starts in safe mode")
    time.sleep(4)
    vm.screenshot(out / "safe-mode.png")
    print(f"[{check.name}] {check.count - len(check.failed)} of {check.count} passed", flush=True)
    return check.failed


def assistant(vm, d, check):
    """Kuroko on a PC where everything is real: the login opened the store for passwords, and it works the desktop."""
    def mine(command):
        """As the person who is logged in, with the surroundings of their desktop."""
        vars = "tr '\\0' '\\n' < /proc/$(pgrep -u live -x iterum-shell | head -1)/environ | grep -E '^(DBUS_SESSION_BUS_ADDRESS|XDG_[A-Z_]*|WAYLAND_DISPLAY|ITERUM_SOCKET|HOME|PATH|LANG)='"
        return vm.run(f"runuser -u live -- env $({vars} | tr '\\n' ' ') sh -c '{command}'", check=False)

    # After logging in again it is another desktop, with another address.
    d = VMDesktop(vm)
    d.configure('kuroko {\n    enabled #true\n    service "mine" {\n        address "http://127.0.0.1:9/v1"\n    }\n}\n', "kuroko.kdl")
    check(wait(lambda: vm.run("pgrep -u live -x iterum-kuroko", check=False)[0] == 0, 10), "the assistant starts when it is switched on")
    code, said = mine("echo not-a-real-key | timeout 20 iterum-kuroko keep mine && timeout 20 iterum-kuroko has mine")
    check(code == 0, "the login opened the store for passwords, and nobody is asked again", (code, said))
    code, said = mine("timeout 30 iterumctl kuroko do open the files")
    check(code == 0 and wait(lambda: any(w["app"] == "org.iterum.Files" for w in d.windows()), 10), "it opens a program", (code, said, d.windows()))
    code, said = mine("timeout 20 iterumctl kuroko do move this window to the left")
    check(code == 0 and wait(lambda: any(w["app"] == "org.iterum.Files" and w["snapped"] for w in d.windows()), 5), "and moves its window", (code, said))
    check("not found" not in vm.run("ldd /usr/bin/iterum-ears"), "what it needs to hear is installed", vm.run("ldd /usr/bin/iterum-ears"))
    check(vm.run("ls /usr/lib/libonnxruntime.so", check=False)[0] == 0, "and what a natural voice needs")
    size = int(vm.run("awk '/^Pss:/ {print $2}' /proc/$(pgrep -u live -x iterum-kuroko)/smaps_rollup").strip() or 0) / 1024
    check(0 < size < 60, "and it needs little memory", f"{size:.0f} MB")
    d.configure('kuroko {\n    enabled #true\n    only-here #true\n}\n', "kuroko.kdl")
    shut = lambda: vm.run("nsenter -t $(pgrep -u live -x iterum-kuroko | tail -1) -n ip -o link", check=False)[1].strip().count("\n") == 0  # noqa: E731
    check(wait(shut, 12), "only on this PC means without any network", vm.run("nsenter -t $(pgrep -u live -x iterum-kuroko | tail -1) -n ip -o link", check=False))
    d.configure("", "kuroko.kdl")
    check(wait(lambda: vm.run("pgrep -u live -x iterum-kuroko", check=False)[0] != 0, 8), "switched off, nothing of it is left")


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
