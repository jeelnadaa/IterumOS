# SPDX-License-Identifier: GPL-3.0-or-later
"""SPEC 4.1: installs IterumOS on virtual disks and starts it from them.

Run on Linux:  python3 tests/vm/test_install.py FILE.iso [OUTPUT FOLDER] [NAME OF ONE TEST]

Every test uses its own new disk image. Nothing touches a real disk.
"""
import json
import subprocess
import sys
import time
import traceback
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
sys.path.insert(0, str(Path(__file__).parents[1] / "desktop"))
from desktop import Checks  # noqa: E402
from vm import VM, near  # noqa: E402

PASSWORD = "correct-horse"
WHO = f"user=ada full-name=Ada password={PASSWORD} pc-name=testpc keyboard=us time-zone=Europe/Berlin theme=windows"
MIB = 1 << 20


class Bench:
    """A PC with one disk that can be started again and again."""

    def __init__(self, iso, name, out, size="60G", uefi=True, secure=False):
        self.iso, self.name, self.out, self.uefi, self.secure = iso, name, out, uefi, secure
        self.dir = Path(subprocess.run(["mktemp", "-d", "/var/tmp/iterum-install.XXXXXX"], capture_output=True, text=True, check=True).stdout.strip())
        self.disk = self.dir / "disk.img"
        subprocess.run(["truncate", "-s", size, self.disk], check=True)

    def start(self, from_usb):
        return VM(iso=self.iso if from_usb else None, disk=f"{self.disk},format=raw", uefi=self.uefi, secure=self.secure, memory=2560, firmware_vars=self.dir / "vars.fd" if self.uefi else None,
                  picture=self.out / f"failed-{self.name}.png")

    def close(self):
        subprocess.run(["rm", "-rf", self.dir], check=True)


def install(vm, check, words):
    """Runs the installer and returns what it said."""
    vm.wait_ready(120)
    began = time.monotonic()
    code, text = vm.run(f"iterum-install run {words} --yes --json", check=False, timeout=600)
    news = [json.loads(line) for line in text.splitlines() if line.startswith(("{", '"'))]
    check(code == 0 and news and news[-1] == "done", "installs", f"{time.monotonic() - began:.0f} s" if code == 0 else text[-600:])
    percent = [n["percent"] if isinstance(n["percent"], int) else 0 for n in news if isinstance(n, dict) and "percent" in n] + [n["stage"]["percent"] for n in news if isinstance(n, dict) and "stage" in n]
    check(len(percent) > 10 and max(percent) <= 100, "and shows how far it is", len(percent))
    if code:
        print(vm.run("tail -40 /var/log/iterum-install.log", check=False)[1])
        raise RuntimeError("not installed")
    return news


def desktop(vm, check, log_in=True):
    """Waits for the login screen, logs in, and waits for the desktop."""
    if log_in:
        check(vm.wait("pgrep -u greeter -x iterum-lock", 60), "the login screen comes", f"{time.monotonic() - vm.started:.0f} s after power on")
        # The field has a bright ring when it takes keys.
        ring = lambda: near(vm.screenshot().crop((vm.size[0] // 2, vm.size[1] // 2, *vm.size)), (116, 184, 255), 12)  # noqa: E731
        end = time.monotonic() + 40
        while ring() < 400 and time.monotonic() < end:
            time.sleep(0.4)
        check(ring() >= 400, "with a field for the password", ring())
        time.sleep(0.5)
        vm.type(PASSWORD)
        vm.keys("ret")
    check(vm.wait("pgrep -u ada -x iterum-shell", 40), "the desktop starts", f"{time.monotonic() - vm.started:.0f} s after power on")


def usual(vm, check):
    """What has to be right on every installed system."""
    run = lambda c: vm.run(c, check=False)[1]  # noqa: E731
    vm.wait("systemctl is-system-running --wait; true", 60)
    check(run("systemctl --failed --plain --no-legend") == "", "no service failed", run("systemctl --failed --plain --no-legend"))
    check(run("cat /etc/hostname") == "testpc", "the name of the PC")
    check("wheel" in run("id ada") and vm.run("id live", check=False)[0] != 0, "the user is there, and the live user isn't", run("id ada"))
    check(run("readlink /etc/localtime").endswith("Europe/Berlin"), "the time zone")
    check(run("findmnt -no FSTYPE,OPTIONS / ").startswith("btrfs") and "subvol=/@" in run("findmnt -no OPTIONS /"), "the system is on btrfs, ready for snapshots", run("findmnt -no FSTYPE,OPTIONS /"))
    check(run("swapon --show=NAME --noheadings").startswith("/dev/zram"), "compressed memory is on")
    check(run("sudo -l -U ada | tail -1").strip().endswith("ALL"), "the user can become administrator")
    check("root:!" in run("grep ^root: /etc/shadow"), "nobody can log in as root")
    # The stick switches services on while it starts. An installed system has to have them for good.
    off = run("for u in $(sed -n 's/^enable //p' /usr/lib/systemd/system-preset/00-iterum.preset); do systemctl is-enabled $u > /dev/null 2>&1 || echo $u; done")
    check(off == "", "every service that should run is switched on", off)
    check("On. Nothing from outside" in run("iter firewall") and "policy drop" in run("nft list table inet iterum"), "the firewall is on", run("iter firewall"))
    check("sudo-rs" in run("readlink -f $(command -v sudo)"), "sudo is the Rust version", run("readlink -f $(command -v sudo)"))
    check(run(f"runuser -u ada -- sh -c 'echo {PASSWORD} | sudo -S -k id -u'").endswith("0"), "and takes the user's password", run(f"runuser -u ada -- sh -c 'echo {PASSWORD} | sudo -S -k id -u'"))
    check("wrong" not in run("runuser -u ada -- sh -c 'echo wrong | sudo -S -k id -u'") and not run("runuser -u ada -- sh -c 'echo nonsense | sudo -S -k id -u'").endswith("0"), "but no other")
    check("apparmor" in run("cat /sys/kernel/security/lsm") and int(run("wc -l < /sys/kernel/security/apparmor/profiles") or 0) > 20, "AppArmor limits what programs may touch", run("cat /sys/kernel/security/lsm"))
    check("full" in run("cat /sys/kernel/debug/sched/preempt 2>/dev/null || (mount -t debugfs none /sys/kernel/debug; cat /sys/kernel/debug/sched/preempt)").replace("(full)", "full") and "preempt=full" in run("cat /proc/cmdline"), "the kernel lets go of long work at once")
    check(run("systemctl is-active earlyoom") == "active", "something watches the memory")
    limits = [run(f"systemctl {who} show -p DefaultTimeoutStopUSec --value") for who in ("", "--user -M ada@")]
    check(limits == ["15s", "15s"], "nothing can hold up switching off for long", limits)
    # Programs in a sandbox see files through a folder that fusermount3 mounts. AppArmor refuses it two rights.
    user = "systemctl --user -M ada@"
    run(f"{user} start xdg-document-portal")
    check("fuse.portal" in run("findmnt -n -t fuse.portal"), "files can be handed to programs in a sandbox", run("findmnt -n -t fuse.portal"))
    # Somebody is looking into it while it ends. Without help the folder stays then, and is dead.
    run("runuser -u ada -- sh -c 'cd /run/user/1000/doc && exec sleep 30' > /dev/null 2>&1 &")
    # Any program may ask for it again at once, and then there is a new folder. The old one has to be gone, which its
    # number in the kernel tells.
    there = lambda: run("findmnt --kernel=listmount -n -r -o UNIQ-ID,TARGET | grep '/doc$' | cut -d' ' -f1").split()  # noqa: E731
    old, end = there(), time.monotonic() + 5
    run(f"{user} stop xdg-document-portal")
    while set(old) & set(there()) and time.monotonic() < end:
        time.sleep(0.2)
    left = 5 - (end - time.monotonic())
    check(old and not set(old) & set(there()), "and the folder for it goes away again", f"{old}, {left:.1f} s later {there()}, {run(f'{user} is-active xdg-document-portal')}")
    run(f"{user} start xdg-document-portal")
    check("fuse.portal" in run("findmnt -n -t fuse.portal") and vm.run("ls /run/user/1000/doc", user="ada", check=False)[0] == 0, "and comes back with the next start", run("findmnt -n -t fuse.portal"))
    denied = run("journalctl -b -k --no-pager -o cat | grep 'apparmor=\"DENIED\"' | grep -oE '(profile|name|requested_mask)=\"[^\"]*\"' | paste -d' ' - - - | sort | uniq -c")
    check(not denied, "AppArmor stops nothing that belongs to a usual start", denied)
    check(run("test -e /etc/sudoers.d/live; echo $?") == "1", "the live system's open door is gone")
    check(run("pacman -Q mkinitcpio-archiso; echo $?").endswith("1"), "and its tools too")
    check(run("grep -c iterum /home/ada/.config/iterum/keyboard.kdl; echo ok").endswith("ok") and "us" in run("cat /home/ada/.config/iterum/keyboard.kdl"), "the keyboard layout is set for the desktop")
    # Its own kernel update must work later, not only the first one.
    check(vm.run("mkinitcpio -P", check=False, timeout=120)[0] == 0, "the start files can be made again")


def whole_disk(check, iso, out):
    """The whole disk, encrypted, on a new PC."""
    b = Bench(iso, "whole-disk", out)
    try:
        with b.start(True) as vm:
            vm.wait_ready(120)
            # The disk is an empty file with holes. The first thing written to it would take up space.
            def written():
                vm.run("sync")
                return b.disk.stat().st_blocks

            before = written()
            text = vm.run(f"iterum-install plan where=whole-disk disk=/dev/vda {WHO}")
            check("Erase the whole disk" in text and "No files are lost" in text, "the plan says what happens", text)
            code, text = vm.run(f"iterum-install run where=whole-disk disk=/dev/vda {WHO}", check=False)
            check(code != 0 and "--yes" in text, "without --yes it only shows the plan")
            answers = "\\n".join(["2", "", "Ada", "", PASSWORD, PASSWORD, "", "yes", "", "", "Europe/Berlin", "no"])
            code, text = vm.run(f"printf '{answers}\\n' | iterum-install", check=False, timeout=60)
            check(code != 0 and "Nothing was changed" in text and "Erase the whole disk" in text, "asked step by step, it can be stopped at the end", text[-300:])
            check(written() == before == 0, "until then nothing on the disk changed", (before, written()))
            live = vm.run("lsblk -no PATH,MOUNTPOINTS | grep archiso/bootmnt | cut -d' ' -f1")
            code, text = vm.run(f"iterum-install run where=whole-disk disk={live} {WHO} --yes", check=False)
            check(code != 0, "it refuses the disk it runs from", text)
            news = install(vm, check, f"where=whole-disk disk=/dev/vda {WHO}")
            key = next((n["recovery-key"] for n in news if isinstance(n, dict) and "recovery-key" in n), "")
            check(len(key) > 60, "it gives a recovery key")
            check(PASSWORD not in vm.run("cat /var/log/iterum-install.log") and key[:20] not in vm.run("cat /var/log/iterum-install.log"), "neither the password nor the key is in the log")
            check(vm.run(f"printf '%s' '{key}' | cryptsetup open --test-passphrase --key-file - /dev/vda2; echo $?", timeout=60).endswith("0"), "the recovery key opens the disk")
            vm.run("systemctl poweroff", check=False)
            vm.wait_stopped()
        with b.start(False) as vm:
            unlock(vm, out / "install-disk-password.png")
            check(not vm.agent_ready and vm.process.poll() is None, "it waits for the password of the disk")
            vm.type(PASSWORD)
            vm.keys("ret")
            vm.wait_started(90)
            desktop(vm, check)
            usual(vm, check)
            check("crypt" in vm.run("lsblk -no TYPE"), "the disk is encrypted")
            check("IterumOS" in vm.run("bootctl list --no-pager"), "the start menu knows it", vm.run("bootctl list --no-pager")[:200])
            time.sleep(2)
            vm.screenshot(out / "installed.png")
            vm.run("echo precious > /home/ada/novel.txt; iter snapshot before > /dev/null; sync")
            vm.run("systemctl poweroff", check=False)
            vm.wait_stopped()

        # SPEC 12: the stick helps a system that lost what it starts from.
        with b.start(True) as vm:
            vm.wait_ready(120)
            vm.run("mount /dev/vda1 /mnt && rm -rf /mnt/* && umount /mnt")
            code, text = vm.run("printf 'wrong password\\n' | iterum-install repair start", check=False, timeout=60)
            check(code != 0 and "isn't the password" in text, "repairing asks for the password of the disk", text[-300:])
            code, text = vm.run(f"printf '{PASSWORD}\\n' | iterum-install repair states", check=False, timeout=60)
            check(code == 0 and "before" in text, "it finds the system and its earlier states", text[-400:])
            code, text = vm.run(f"printf '{PASSWORD}\\n' | iterum-install repair start", check=False, timeout=240)
            check(code == 0 and "Done." in text, "and makes everything new that the PC starts from", text[-600:])
            check("crypt" not in vm.run("lsblk -no TYPE /dev/vda"), "afterwards the disk is closed again")
            vm.run("systemctl poweroff", check=False)
            vm.wait_stopped()
        with b.start(False) as vm:
            unlock(vm, out / "repaired-disk-password.png")
            vm.type(PASSWORD)
            vm.keys("ret")
            vm.wait_started(90)
            desktop(vm, check)
            check(vm.run("cat /home/ada/novel.txt") == "precious", "the repaired system starts, with every file")
    finally:
        b.close()


def unlock(vm, picture, most=90):
    """Waits until the start screen takes letters. How long that is depends on how busy this PC is.

    A letter shows up as a dot in the field, and goes away again when it is deleted.
    """
    end = time.monotonic() + most
    time.sleep(4)
    while time.monotonic() < end:
        # The picture around the field moves a little, so what counts is that the letter made it brighter.
        before = light(vm.screenshot())
        for _ in range(6):
            vm.keys("x")
        time.sleep(0.7)
        after = light(vm.screenshot(picture))
        for _ in range(8):
            vm.keys("backspace")
        time.sleep(0.7)
        again = light(vm.screenshot())
        if after != before and abs(again - before) < abs(after - before) / 2:
            return
        time.sleep(1)
    raise RuntimeError("the start screen never took a password")


def light(im):
    """How much light there is in the middle, where the field is."""
    w, h = im.size
    return sum(im.convert("L").crop((w // 4, h // 2, w * 3 // 4, h)).get_flattened_data())


FAKE_WINDOWS = r"""
set -e
sfdisk -q /dev/vda <<E
label: gpt
start=1MiB, size=100MiB, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B, name="EFI system partition"
size=16MiB, type=E3C9E316-0B5C-4DB8-817D-F92DF00215AE, name="Microsoft reserved partition"
size=SIZE, type=EBD0A0A2-B9E5-4433-87C0-68B6B72699C7, name="Basic data partition"
size=600MiB, type=DE94BBA4-06D1-4D40-A16A-BFD50179D6AC
MORE
E
udevadm settle
mkfs.fat -F32 -n SYSTEM /dev/vda1 > /dev/null
mkntfs -Q -L Windows /dev/vda3 > /dev/null
mkntfs -Q -L WinRE /dev/vda4 > /dev/null
mkdir -p /tmp/w /tmp/e
mount /dev/vda1 /tmp/e; mkdir -p /tmp/e/EFI/Microsoft/Boot /tmp/e/EFI/Boot
cp /usr/lib/systemd/boot/efi/systemd-bootx64.efi /tmp/e/EFI/Microsoft/Boot/bootmgfw.efi
umount /tmp/e
mount -t ntfs3 /dev/vda3 /tmp/w || mount /dev/vda3 /tmp/w
mkdir -p /tmp/w/Windows/System32/config /tmp/w/Users/ada/Documents
for i in $(seq 1 40); do head -c 5000000 /dev/urandom > /tmp/w/Users/ada/Documents/file$i.bin; done
echo "my novel" > /tmp/w/Users/ada/Documents/novel.txt
(cd /tmp/w && find . -type f | sort | xargs sha256sum) > /tmp/sums
umount /tmp/w
"""


def fake_windows(vm, size, more=""):
    """A disk like one a PC with Windows has: the same partitions, an NTFS with files, but no real Windows."""
    vm.wait_ready(120)
    vm.run(FAKE_WINDOWS.replace("SIZE", size).replace("MORE", more), timeout=120)
    return vm.run("cat /tmp/sums")


def files_are_whole(vm, check, sums):
    vm.run("mkdir -p /tmp/w && mount -o ro /dev/vda3 /tmp/w")
    now = vm.run("cd /tmp/w && find . -type f | sort | xargs sha256sum", timeout=120)
    check(now == sums and len(sums.splitlines()) == 41, "every file of Windows is still exactly the same", len(now.splitlines()))
    vm.run("umount /tmp/w")


def next_to_windows(check, iso, out):
    """Dual boot: Windows gets smaller, and everything in it stays."""
    b = Bench(iso, "next-to", out, "100G")
    try:
        with b.start(True) as vm:
            sums = fake_windows(vm, "98GiB")
            others = [vm.run(f"sha256sum < /dev/vda{n}", timeout=60) for n in (2, 4)]
            table = vm.run("sfdisk -d /dev/vda")
            text = vm.run(f"iterum-install plan where=next-to disk=/dev/vda size=40GB {WHO}")
            check("Make Windows smaller" in text and "No files are lost" in text, "the plan keeps Windows", text)
            install(vm, check, f"where=next-to disk=/dev/vda size=40GB encrypt=#false auto-login=#true {WHO}")
            check([vm.run(f"sha256sum < /dev/vda{n}", timeout=60) for n in (2, 4)] == others, "the other partitions weren't touched")
            now = vm.run("sfdisk -d /dev/vda")
            check(all(line in now for line in table.splitlines() if line.startswith(("/dev/vda1", "/dev/vda2", "/dev/vda4"))), "and are where they were", now)
            files_are_whole(vm, check, sums)
            check(vm.run("ntfsresize --info --force --no-progress-bar /dev/vda3 > /dev/null; echo $?").endswith("0"), "Windows' file system is sound")
            vm.run("systemctl poweroff", check=False)
            vm.wait_stopped()
        with b.start(False) as vm:
            time.sleep(4)
            vm.screenshot(out / "install-start-menu.png")
            # Before the start partition is mounted, bootctl can't read the names of the entries.
            vm.wait_started()
            menu = vm.run("bootctl list --no-pager; ls /efi/EFI")
            check("Windows Boot Manager" in menu and "IterumOS" in menu, "the start menu offers both", menu[:500])
            desktop(vm, check, log_in=False)
            usual(vm, check)
            files_are_whole(vm, check, sums)
            check("LOCAL" in vm.run("cat /etc/adjtime"), "the clock is kept the way Windows wants it")
    finally:
        b.close()


def one_partition(check, iso, out):
    """Only the chosen partition is erased."""
    b = Bench(iso, "partition", out, "100G")
    try:
        with b.start(True) as vm:
            sums = fake_windows(vm, "50GiB", 'size=40GiB, type=EBD0A0A2-B9E5-4433-87C0-68B6B72699C7, name="Games"')
            vm.run("mkntfs -Q -L Games /dev/vda5")
            others = [vm.run(f"sha256sum < /dev/vda{n}", timeout=60) for n in (2, 4)]
            for wrong, why in ((1, "needs this partition"), (2, "too small"), (9, "no partition")):
                code, text = vm.run(f"iterum-install run where=partition disk=/dev/vda partition={wrong} {WHO} --yes", check=False)
                check(code != 0 and why in text, f"partition {wrong} is refused", text)
            text = vm.run(f"iterum-install plan where=partition disk=/dev/vda partition=5 {WHO}")
            check("Lost for good: Games" in text, "the plan names what is lost", text)
            install(vm, check, f"where=partition disk=/dev/vda partition=5 encrypt=#false {WHO}")
            check([vm.run(f"sha256sum < /dev/vda{n}", timeout=60) for n in (2, 4)] == others, "the other partitions weren't touched")
            files_are_whole(vm, check, sums)
            vm.run("systemctl poweroff", check=False)
            vm.wait_stopped()
        with b.start(False) as vm:
            vm.wait_ready(90)
            desktop(vm, check)
            usual(vm, check)
    finally:
        b.close()


def old_pc(check, iso, out):
    """A PC from before UEFI."""
    b = Bench(iso, "bios", out, uefi=False)
    try:
        with b.start(True) as vm:
            vm.wait_ready(120)
            install(vm, check, f"where=whole-disk disk=/dev/vda encrypt=#false {WHO}")
            vm.run("systemctl poweroff", check=False)
            vm.wait_stopped()
        with b.start(False) as vm:
            vm.wait_ready(90)
            check(vm.run("test -e /sys/firmware/efi; echo $?") == "1", "it started the old way")
            desktop(vm, check)
            usual(vm, check)
    finally:
        b.close()


def with_the_window(check, iso, out):
    """The same with the window, using only the keyboard."""
    from desktop import wait
    from desktop_vm import VMDesktop
    b = Bench(iso, "window", out)
    panels_of = lambda d: [p["name"] for p in d.ask("panels")["panels"]]  # noqa: E731
    try:
        with b.start(True) as vm:
            d = VMDesktop(vm)
            panels = lambda: [p["name"] for p in d.ask("panels")["panels"]]  # noqa: E731
            has_keys = lambda name: any(p["name"] == name and p["keyboard"] for p in d.ask("panels")["panels"])  # noqa: E731
            wait(lambda: has_keys("iterum-menu-welcome"), 60)
            time.sleep(1)
            d.keys("Return")
            check(wait(lambda: has_keys("iterum-menu-install"), 15), "the USB stick offers to install", panels())
            time.sleep(1)
            d.keys("Tab", "Return")
            check(wait(lambda: d.window(app="org.iterum.Installer"), 15), "which opens the installer")
            time.sleep(2)
            vm.screenshot(out / "installer-1.png")
            d.keys("alt+n")
            time.sleep(2)
            vm.screenshot(out / "installer-2.png")
            d.keys("alt+n")
            time.sleep(1)
            d.xdo("type", "Ada")
            d.keys("Tab", "Tab", "Tab")
            d.xdo("type", PASSWORD)
            d.keys("Tab")
            d.xdo("type", PASSWORD)
            time.sleep(0.5)
            vm.screenshot(out / "installer-3.png")
            d.keys("alt+n")
            time.sleep(1)
            vm.screenshot(out / "installer-4.png")
            check(vm.run("sfdisk -d /dev/vda", check=False)[0] != 0, "until the last page the disk is still empty")
            d.keys("alt+i")
            started = wait(lambda: vm.run("test -e /var/log/iterum-install.log", check=False)[0] == 0, 15)
            check(started, "it starts to install")
            if not started:
                raise RuntimeError("nothing was installed, so there is nothing more to test")
            time.sleep(12)
            vm.screenshot(out / "installer-5.png")
            check(wait(lambda: vm.run("pgrep -x iterum-install", check=False)[0] != 0, 400, 1), "and finishes")
            time.sleep(2)
            vm.screenshot(out / "installer-6.png")
            # The key comes first, so that a screen reader reads it. "I wrote it down" is next.
            d.keys("Tab", "space")
            time.sleep(0.5)
            d.keys("alt+r")
            try:
                vm.wait_stopped(60)
                check(True, "it restarts once the recovery key is confirmed")
            except subprocess.TimeoutExpired:
                check(False, "it restarts once the recovery key is confirmed")
        with b.start(False) as vm:
            unlock(vm, out / "installer-disk-password.png")
            vm.type(PASSWORD)
            vm.keys("ret")
            vm.wait_started(90)
            desktop(vm, check)
            check(vm.run("test -d /home/ada; echo $?") == "0", "the name to log in was made from the full name")
            # The usual style isn't written into a file. That it was chosen is.
            d = VMDesktop(vm, "ada")
            time.sleep(6)
            check(vm.run("cat /home/ada/.local/state/iterum/welcomed", check=False)[0] == 0 and "iterum-taskbar" in panels_of(d) and "iterum-menu-welcome" not in panels_of(d), "and the chosen style came along, so nobody is asked again", panels_of(d))
            vm.screenshot(out / "installer-7.png")
    finally:
        b.close()


TESTS = [with_the_window, whole_disk, next_to_windows, one_partition, old_pc]


def main(iso, out, names):
    out.mkdir(parents=True, exist_ok=True)

    def one(test):
        check = Checks(test.__name__)
        try:
            test(check, iso, out)
        except Exception:
            traceback.print_exc()
            check(False, "ran to the end")
        print(f"[{check.name}] {check.count - len(check.failed)} of {check.count} passed", flush=True)
        return check.failed
    with ThreadPoolExecutor(2) as pool:
        failed = [f for r in pool.map(one, [t for t in TESTS if not names or t.__name__ in names]) for f in r]
    print(f"Failed: {failed}" if failed else "All passed.")
    return not failed


if __name__ == "__main__":
    sys.exit(not main(Path(sys.argv[1]).resolve(), Path(sys.argv[2] if len(sys.argv) > 2 else "out").resolve(), sys.argv[3:]))
