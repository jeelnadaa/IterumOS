# SPDX-License-Identifier: GPL-3.0-or-later
"""SPEC 4.3: Secure Boot with an own key, on a firmware that really checks it.

Run on Linux:  python3 tests/vm/test_secure_boot.py FILE.iso [OUTPUT FOLDER]
"""
import subprocess
import sys
import time
import traceback
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
sys.path.insert(0, str(Path(__file__).parents[1] / "desktop"))
from desktop import Checks  # noqa: E402
from test_install import WHO, Bench, install  # noqa: E402
from test_updates import off, start_until_it_works  # noqa: E402
from vm import VMError  # noqa: E402


def main(iso, out):
    out.mkdir(parents=True, exist_ok=True)
    check = Checks("secure_boot")
    b = Bench(iso, "secure", out, secure=True)
    var = "od -An -tu1 -j4 -N1 /sys/firmware/efi/efivars/{}-8be4df61-93ca-11d2-aa0d-00e098032b8c"
    try:
        with b.start(True) as vm:
            check(vm.run(var.format("SetupMode")).strip() == "1", "the firmware takes new keys")
            install(vm, check, f"where=whole-disk disk=/dev/vda encrypt=#false auto-login=#true {WHO}")
            off(vm)
        with b.start(False) as vm:
            vm.wait_started()
            check("Off. Turn it on with" in vm.run("iter secure-boot"), "at first it is off", vm.run("iter secure-boot"))
            said = vm.run("iter secure-boot on --yes", timeout=400)
            check("The firmware knows the key now" in said, "one command signs everything and hands over the key", said[-800:])
            entry = vm.run("cat /boot/loader/entries/iterum*.conf")
            check("/iterum-signed/iterum.efi" in entry and "linux " not in entry, "the start menu has only signed files", entry)
            vm.wait("systemctl is-system-running --wait; true", 60)
            off(vm)
        with b.start(False) as vm:
            vm.wait_started()
            check(vm.run(var.format("SecureBoot")).strip() == "1", "the PC starts with Secure Boot on")
            check("On. The PC starts only what is signed." in vm.run("iter secure-boot"), "and says so", vm.run("iter secure-boot"))
            check("wouldn't start" in vm.run("iter secure-boot off 2>&1", check=False)[1], "it can't be turned off in the wrong order")
            # Nobody is so fast that the network isn't even being looked for yet.
            vm.wait("systemctl is-system-running --wait; true", 60)
            vm.run("iter install --yes tree", timeout=300)
            old = vm.run("ls /boot/iterum-signed")
            check("iterum.efi" in old and "iterum-0" in old, "an older state is signed too", old)
            off(vm)
        with b.start(False) as vm:
            vm.wait_started()
            check(vm.run("tree --version", check=False)[0] == 0 and vm.run(var.format("SecureBoot")).strip() == "1", "after a change of programs it starts again")
            vm.wait("ls /boot/loader/entries/iterum.conf", 90)
            check(True, "a start that works makes it permanent")
            # A broken update, as in test_updates.
            vm.run("iter hook before && head -c 3000000 /dev/urandom > /boot/initramfs-linux.img && iter hook after", timeout=120)
            off(vm)
        n, vm = start_until_it_works(b, check, out)
        with vm:
            check(n == 3, "after two failed starts the PC goes back by itself", f"start {n}")
            check("because the newer one failed" in vm.run("iter started"), "and knows why", vm.run("iter started"))
            check(vm.run(var.format("SecureBoot")).strip() == "1", "still with Secure Boot on")
            vm.wait("systemctl is-system-running --wait; true", 60)
            vm.run("iter rollback", timeout=180)
            off(vm)
        with b.start(False) as vm:
            vm.wait_started()
            check(vm.run("iter started") == "system", "making it permanent works", vm.run("iter started"))
            # Somebody with the disk in their hands changes the start words.
            vm.run(r"perl -0pi -e 's/rootflags=subvol=\@ /rootflags=subvol=X /' /boot/iterum-signed/iterum.efi; sync")
            check("rootflags=subvol=X " in vm.run("strings /boot/iterum-signed/iterum.efi | grep rootflags"), "the file was changed")
            off(vm)
        with b.start(False) as vm:
            started = False
            try:
                vm.wait_ready(60)
                started = True
            except VMError:
                pass
            # When the start menu may not start it, the PC restarts, which ends the virtual machine. That is no crash.
            # It hangs up a moment before it has really ended.
            try:
                vm.wait_stopped(5)
                check(vm.process.returncode == 0, "it restarts instead", vm.process.returncode)
            except subprocess.TimeoutExpired:
                vm.screenshot(out / "refused.png")
            how = vm.run("iter started") if started else ""
            check(not started or "snapshot" in how, "a changed file isn't started", how)
    except Exception:
        traceback.print_exc()
        check(False, "ran to the end")
    finally:
        b.close()
    print(f"[{check.name}] {check.count - len(check.failed)} of {check.count} passed", flush=True)
    print(f"Failed: {check.failed}" if check.failed else "All passed.")
    return not check.failed


if __name__ == "__main__":
    sys.exit(not main(Path(sys.argv[1]).resolve(), Path(sys.argv[2] if len(sys.argv) > 2 else "out").resolve()))
