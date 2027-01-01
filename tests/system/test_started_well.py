# SPDX-License-Identifier: GPL-3.0-or-later
"""SPEC 4.2: what decides after an update whether the system is good, or the PC goes back to the one before.

A wrong "no" restarts the PC while somebody works. A wrong "yes" keeps a broken system.

Run on Linux:  python3 tests/system/test_started_well.py
"""
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[2] / "packages/files/bin/iterum-started-well"
HOLD = 1.0
failed = []


def check(ok, what, more=""):
    print(f"{'ok  ' if ok else 'FAIL'} {what}" + (f"  ({more})" if more and not ok else ""), flush=True)
    if not ok:
        failed.append(what)


def judge(happens, most=8 * HOLD):
    """Seconds until the script says yes, or None. `happens` comes and goes with sockets meanwhile."""
    with tempfile.TemporaryDirectory() as t:
        begun, over = time.monotonic(), threading.Event()
        story = threading.Thread(target=happens, args=(Path(t), over), daemon=True)
        story.start()
        try:
            r = subprocess.run(["sh", SCRIPT, t, str(HOLD)], timeout=most, capture_output=True, text=True)
            return time.monotonic() - begun if r.returncode == 0 else None
        except subprocess.TimeoutExpired:
            return None
        finally:
            over.set()
            story.join()


def come(folder, who):
    (folder / who).mkdir(exist_ok=True)
    s = socket.socket(socket.AF_UNIX)
    s.bind(str(folder / who / "iterum.wayland-1.sock"))
    s.listen()
    return s


def go(folder, who, s):
    s.close()
    (folder / who / "iterum.wayland-1.sock").unlink()


def stays(folder, over):
    s = come(folder, "960")
    over.wait()
    s.close()


def nobody(folder, over):
    over.wait()


def logs_in(gap_at):
    """The login screen ends, and the desktop is there a little later."""
    def happens(folder, over):
        s = come(folder, "960")
        time.sleep(gap_at)
        go(folder, "960", s)
        time.sleep(0.6)
        s = come(folder, "1000")
        over.wait()
        s.close()
    return happens


def ends_again_and_again(folder, over):
    while not over.is_set():
        s = come(folder, "1000")
        time.sleep(0.4 * HOLD)
        go(folder, "1000", s)
        # The next one is there so soon that a look now and then would always find one.
        time.sleep(0.01)


def one_stays_others_dont(folder, over):
    s = come(folder, "1000")
    ends_again_and_again_as(folder, "1001", over)
    s.close()


def ends_again_and_again_as(folder, who, over):
    while not over.is_set():
        s = come(folder, who)
        time.sleep(0.3)
        go(folder, who, s)


t = judge(stays)
check(t and HOLD <= t < HOLD + 1, "one that stays is good after that time", t)
check(judge(nobody, 3 * HOLD) is None, "without one it goes on waiting")
for at in (0.3, 0.7, 0.9, 0.95, 1.0, 1.05):
    t = judge(logs_in(at * HOLD))
    # Logged in after the time was over, the login screen was good already.
    check(t and (t >= at * HOLD + 0.6 + HOLD or at >= 0.95), f"logging in after {at} of the time is no failure", t)
check(judge(ends_again_and_again) is None, "one that ends again and again is never good")
t = judge(one_stays_others_dont)
check(t and t < 3 * HOLD, "somebody else's doesn't matter", t)
print(f"Failed: {failed}" if failed else "All passed.")
sys.exit(bool(failed))
