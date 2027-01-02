# SPDX-License-Identifier: GPL-3.0-or-later
"""SPEC 4.2: a broken update recovers by itself, and going back works.

Run on Linux:  python3 tests/vm/test_updates.py FILE.iso [OUTPUT FOLDER]

Needs the internet, because it installs a real package.
"""
import subprocess
import sys
import time
import traceback
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from test_install import WHO, Bench, Checks, install  # noqa: E402
from vm import VMError, near  # noqa: E402


def off(vm):
    """Switches the PC off. That takes two seconds. One that takes much longer has to say what it waits for."""
    vm.run("systemctl poweroff", check=False)
    try:
        return vm.wait_stopped(20)
    except subprocess.TimeoutExpired:
        ask = ("systemctl list-jobs --no-pager; systemctl list-units --all --no-pager --no-legend --state=deactivating; ps -eo pid,etimes,stat,wchan:20,args | grep -v ']$' | tail -40;"
               "journalctl -b --no-pager -o short-monotonic | tail -30")
        try:
            said = vm.run(ask, check=False, timeout=15)[1]
        except Exception as e:  # noqa: BLE001
            said = f"nothing: {e!r}"[:300]
    raise VMError(f"still on 20 s after switching off. It says:\n{said}")


def start_until_it_works(b, check, out, tries=4):
    """Starts the PC like a person would: when it restarts or hangs, once more."""
    for n in range(1, tries + 1):
        vm = b.start(False)
        try:
            vm.wait_started(70)
            return n, vm
        except VMError:
            try:
                vm.screenshot(out / f"broken-start-{n}.png")
            except VMError:
                pass  # it restarted by itself, which ends the virtual machine
            vm.close()
    check(False, "the PC starts again", f"not after {tries} tries")
    raise RuntimeError("it never started")


def main(iso, out):
    out.mkdir(parents=True, exist_ok=True)
    check = Checks("updates")
    b = Bench(iso, "updates", out)
    try:
        with b.start(True) as vm:
            install(vm, check, f"where=whole-disk disk=/dev/vda encrypt=#false auto-login=#true {WHO}")
            off(vm)
        with b.start(False) as vm:
            vm.wait_started()
            entries = lambda: vm.run("ls /boot/loader/entries").split()  # noqa: E731
            vm.wait("systemctl is-system-running --wait; true", 60)
            check(entries() == ["iterum.conf"], "one system in the start menu", entries())
            vm.run("echo mine > /home/ada/letter.txt")
            # What somebody does first on a new PC, before any update.
            code, said = vm.run("iter install --yes sl", timeout=300, check=False)
            check(code == 0 and vm.run("pacman -Q sl", check=False)[0] == 0, "a fresh system can install a program at once", said[-600:])
            # While programs are changed, nobody switches the PC off by mistake. This is the real systemd.
            vm.run("systemd-run --quiet --unit=changes iter install --yes lolcat figlet", check=False)
            busy = vm.wait("iterumctl turn off busy | grep .", 30, user="ada", every=0.1)
            check("Programs are being changed" in busy, "during a change of programs the PC wants to stay on", busy)
            code, said = vm.run("iterumctl turn off 2>&1", check=False, user="ada")
            check(code != 0 and "Not now" in said, "and isn't switched off", said)
            vm.wait("! systemctl is-active -q changes", 200)
            check(vm.run("iterumctl turn off busy", user="ada").strip() == "", "afterwards nothing holds it any more")
            # A program that is closed for a child. Only an installed system can do that, and it stays so after an update.
            vm.run("echo a-word | iter people add kim Kim; iter people limit kim block gnome-text-editor")
            opens = lambda who: vm.run(f"runuser -u {who} -- /usr/bin/gnome-text-editor --version 2>&1", check=False)[0] == 0  # noqa: E731
            check(not opens("kim") and opens("ada"), "a child can't open a closed program, which others can", vm.run("getfacl -p /usr/bin/gnome-text-editor"))
            vm.run("iter install --yes --reinstall gnome-text-editor || pacman -S --noconfirm gnome-text-editor", timeout=300)
            check(not opens("kim") and opens("ada"), "also not after the program was updated", vm.run("getfacl -p /usr/bin/gnome-text-editor"))
            vm.run("iter people limit kim off")
            check(opens("kim"), "without limits it can again")
            # Starting a program as somebody begins a session of theirs, which ends a moment later.
            vm.run("loginctl terminate-user kim", check=False)
            vm.wait("! loginctl list-users --no-legend | grep -q kim", 20)
            vm.run("iter people remove kim --files")
            list_before = vm.run("cat /etc/pacman.d/mirrorlist")
            vm.run("iter check", timeout=300)
            check(vm.run("cat /etc/pacman.d/mirrorlist") == list_before, "looking for updates changes nothing")
            vm.run("iter update --yes", timeout=900)
            check("up to date" in vm.run("iter check", timeout=300), "after an update there is nothing left to do")
            sources = vm.run("iter programs --json | grep -o '\"source\": \"[a-z]*\"' | sort | uniq -c")
            check("arch" in sources and "flathub" in sources, "the Store has the programs of Arch and Flathub", sources)
            before = len(vm.run("iter snapshots").splitlines())
            vm.run("iter install --yes tree", timeout=300)
            check(vm.run("tree --version", check=False)[0] == 0, "iter installs a program")
            check(len(vm.run("iter snapshots").splitlines()) == before + 1, "and keeps the system from before", vm.run("iter snapshots"))
            check("iterum+2.conf" in entries(), "the changed system gets two tries", entries())
            check(any(e.startswith("iterum-0") for e in entries()), "the older one is in the start menu", entries())
            check("stays" in vm.run("iter remove --yes linux", check=False)[1], "the kernel can't be removed by accident")
            off(vm)
        with b.start(False) as vm:
            vm.wait_started()
            vm.wait("ls /boot/loader/entries/iterum.conf", 90)
            check(True, "a start that works makes it permanent")
            check(vm.run("iter started") == "system", "the newest system runs", vm.run("iter started"))
            # A broken update: the new start files are damaged.
            vm.run("iter hook before && head -c 3000000 /dev/urandom > /boot/initramfs-linux.img && iter hook after")
            off(vm)
        n, vm = start_until_it_works(b, check, out)
        with vm:
            check(n == 3, "after two failed starts the PC goes back by itself", f"start {n}")
            check("because the newer one failed" in vm.run("iter started"), "and knows why", vm.run("iter started"))
            check(vm.wait("pgrep -u ada -x iterum-shell", 60), "with a working desktop")
            check(vm.run("cat /home/ada/letter.txt") == "mine", "own files are still there")
            time.sleep(4)
            vm.screenshot(out / "went-back.png")
            vm.run("iter rollback", timeout=120)
            off(vm)
        with b.start(False) as vm:
            vm.wait_started()
            check(vm.run("iter started") == "system", "making it permanent works", vm.run("iter started"))
            check(vm.run("tree --version", check=False)[0] == 0, "with the program that was installed before")
            vm.wait("ls /boot/loader/entries/iterum.conf", 90)
            # Back to before that program, by number.
            number = next(line.split()[0] for line in vm.run("iter snapshots").splitlines()[::-1] if "change of programs" in line)
            vm.run(f"iter rollback {number}", timeout=120)
            off(vm)
        with b.start(False) as vm:
            vm.wait_started()
            check(vm.run("tree --version", check=False)[0] != 0, "going back further undoes the installation")
            check(vm.run("cat /home/ada/letter.txt") == "mine", "own files are still there")
            check(vm.run("systemctl --failed --plain --no-legend") == "", "no service failed", vm.run("systemctl --failed --plain --no-legend"))
            # SPEC 5.8: the user's own boot animation, really on the start screen.
            code, said = vm.run("iter boot-animation set accent=#22CC66 foreground=#333333", check=False)
            check(code != 0 and "disk password" in said, "a boot animation that hides the question for the password is refused", said)
            vm.run("iter boot-animation set accent=#22CC66 background=#204060", timeout=300)
            off(vm)
        with b.start(False) as vm:
            seen = 0
            end = time.monotonic() + 60
            while time.monotonic() < end and not seen:
                try:
                    im = vm.screenshot(out / "boot-animation.png").convert("RGB").resize((160, 100))
                    seen = near(im, (0x20, 0x40, 0x60), 6) > 12000
                except VMError:
                    pass  # the graphics aren't there yet
                time.sleep(0.2)
            check(seen, "it is there when the PC starts")
            vm.wait_started()
            check(vm.wait("pgrep -u ada -x iterum-shell", 60), "and the PC starts as before")
            check(vm.run("ls /var/lib/pacman/db.lck", check=False)[0] != 0, "a PC that went back can change programs again")
            # Starting over: as on the first day, with everybody's files.
            check("as it was installed" in vm.run("iter snapshots"), "the state of the first day is kept", vm.run("iter snapshots"))
            vm.run("useradd -m bob && echo bob:builder | chpasswd")
            vm.run("echo changed > /etc/somebody-changed-this; hostnamectl hostname workbench; mkdir -p /home/ada/.config/iterum; echo 'taskbar { height 60; }' > /home/ada/.config/iterum/mine.kdl; chown -R ada: /home/ada/.config")
            had = vm.run("tree --version >/dev/null 2>&1 || iter install --yes tree > /dev/null; tree --version", timeout=300)
            code, said = vm.run("echo no | iter start-over 2>&1", check=False)
            check(code != 0 and "Nothing was changed" in said, "starting over asks first", said)
            vm.run("iter start-over --yes --settings", timeout=200)
            off(vm)
        with b.start(False) as vm:
            vm.wait_started()
            check(had and vm.run("tree --version", check=False)[0] != 0 and vm.run("ls /etc/somebody-changed-this", check=False)[0] != 0, "programs and changes to the system are gone")
            check(vm.run("cat /home/ada/letter.txt") == "mine", "own files are still there")
            check(vm.run("hostnamectl hostname").strip() == "workbench" and vm.run("id -u bob", check=False)[0] == 0, "so are the people and the name of the PC")
            check(vm.run("ls -d /home/ada/.config/iterum-before-*/mine.kdl", check=False)[0] == 0, "the old settings are put aside, and not lost")
            check(vm.wait("pgrep -u ada -x iterum-shell", 60), "the desktop starts as on the first day")
            check("before starting over" in vm.run("iter snapshots"), "and what was before can come back", vm.run("iter snapshots"))
    except (Exception, subprocess.TimeoutExpired):
        traceback.print_exc()
        check(False, "ran to the end")
    finally:
        b.close()
    print(f"[updates] {check.count - len(check.failed)} of {check.count} passed")
    return not check.failed


if __name__ == "__main__":
    sys.exit(not main(Path(sys.argv[1]).resolve(), Path(sys.argv[2] if len(sys.argv) > 2 else "out").resolve()))
