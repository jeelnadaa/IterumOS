# SPDX-License-Identifier: GPL-3.0-or-later
"""Wi-Fi with two radios the kernel makes up (`mac80211_hwsim`): SPEC 2.9 "Network".

One opens a hotspot, the other joins it. Everything above the radio is real: NetworkManager, wpa_supplicant, the
password, the addresses it gives out, and our firewall in between.

Run on Linux:  python3 tests/vm/test_wifi.py FILE.iso [OUTPUT FOLDER]
"""
import json
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from desktop_vm import VMDesktop, start  # noqa: E402
from desktop import Checks, wait  # noqa: E402


def main(iso, out):
    out.mkdir(parents=True, exist_ok=True)
    check = Checks("wifi")
    with start(iso) as vm:
        d = VMDesktop(vm)
        time.sleep(3)
        d.keys("Return")
        time.sleep(1)
        d.keys("Return")

        def net(words, give=""):
            """From inside the desktop, like a person: the system gives other rights to somebody who isn't at the PC."""
            vm.run("rm -f /tmp/said /tmp/code")
            line = f"printf '%s\\n' '{give}' | iterumctl network {words} > /tmp/said 2>&1; echo $? > /tmp/code"
            vm.run(f"cat > /tmp/ask <<'END'\n{line}\nEND")
            d.do("run", run="sh /tmp/ask")
            vm.wait("test -s /tmp/code", 60)
            return int(vm.run("cat /tmp/code")), vm.run("cat /tmp/said")

        now = lambda: json.loads(net("--json")[1])  # noqa: E731
        check(now()["wifi"] is None, "without a radio there is no Wi-Fi", now())
        said = net("hotspot on")
        check(said[0] != 0 and "no Wi-Fi" in said[1], "and no hotspot, which it says", said)
        vm.run("modprobe mac80211_hwsim radios=2")
        check(wait(lambda: now()["wifi"] is True, 15), "a radio shows up", now())
        code, said = net("hotspot on")
        name, _, password = said.strip().partition(", password ")
        check(code == 0 and len(password) == 12, "the hotspot opens", (code, said))
        check(wait(lambda: name in net("wifi")[1], 30, 1), "the other radio sees it", net("wifi"))
        code, said = net(f"join '{name}'", "wrong password")
        check(code != 0 and "password" in said, "a wrong password is refused, and said", (code, said))
        check(name not in vm.run("nmcli -t -f NAME connection show").splitlines(), "and isn't remembered", vm.run("nmcli -t -f NAME connection show"))
        code, said = net(f"join '{name}'", password)
        check(code == 0, "the right one gets in", (code, said))
        address = lambda: vm.run("ip -4 -brief address show | grep '^wl'", check=False)[1]  # noqa: E731
        check(wait(lambda: address().count("10.42.0.") == 2, 15), "and an address through the firewall", address())
        code, said = net("share")
        check(code == 0 and len(said.splitlines()) > 12, "a code for a phone", said)
        d.do("quick-settings")
        time.sleep(2)
        vm.screenshot(out / "quick.png")
        d.keys("Escape")
        code, said = net("hotspot off")
        check(code == 0 and wait(lambda: address().count("10.42.0.1/") == 0, 10), "it closes again", (code, said, address()))
        check(password in net("hotspot on")[1], "and has the same password the next time")
        bad = [line for line in d.output().splitlines() if "panicked" in line or "Can't draw" in line]
        check(not bad, "without errors", bad[:3])
    print(f"[{check.name}] {check.count - len(check.failed)} of {check.count} passed", flush=True)
    print(f"Failed: {check.failed}" if check.failed else "All passed.")
    return not check.failed


if __name__ == "__main__":
    sys.exit(not main(Path(sys.argv[1]).resolve(), Path(sys.argv[2] if len(sys.argv) > 2 else "out").resolve()))
