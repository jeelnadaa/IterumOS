# SPDX-License-Identifier: GPL-3.0-or-later
"""SPEC 4, "Devices and everyday settings", Sound: `iterumctl sound` against a real sound system.

Run on Linux:  python3 tests/system/test_sound.py [FOLDER WITH iterumctl]
"""
import json
import subprocess
import sys
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
sys.path.insert(0, str(Path(__file__).parents[1] / "desktop"))
from desktop import Checks, wait  # noqa: E402
from sound_server import SoundServer  # noqa: E402

CTL = str(Path(sys.argv[1] if len(sys.argv) > 1 else "target/debug").absolute() / "iterumctl")


def main():
    check = Checks("sound")
    with SoundServer() as s:
        def ctl(*args, fails=False):
            r = subprocess.run([CTL, "sound", *args], env=s.env, capture_output=True, text=True, timeout=20)
            if not fails and r.returncode:
                raise AssertionError(f"iterumctl sound {' '.join(args)}: {r.stderr}")
            return r.stderr if fails else r.stdout

        def now():
            return json.loads(ctl("--json"))

        def standard(way):
            return next((d["name"] for d in now()["devices"] if d["way"] == way and d["standard"]), None)

        def user(name):
            return next((p for p in now()["streams"] if p["program"] == name), None)

        s.plug_in("speakers", "Built-in speakers")
        s.plug_in("headset", "Headset of Ada")
        s.plug_in("tv", "TV in the living room")
        s.plug_in("mic", "Built-in microphone", microphone=True)
        s.plug_in("headset-mic", "Headset of Ada microphone", microphone=True)
        check(wait(lambda: len(now()["devices"]) == 5, 5), "every speaker and microphone is listed, and nothing else", [(d["way"], d["label"]) for d in now()["devices"]])
        text = ctl()
        check("Built-in speakers" in text and "Headset of Ada microphone" in text, "also as a list to read", text)

        ctl("output", "speakers")
        ctl("input", "mic")
        s.program("Music")
        s.program("Recorder", record=True)
        check(wait(lambda: user("Music") and user("Recorder"), 5), "programs that play and record are listed", now()["streams"])
        check(user("Music")["device"] == "speakers" and user("Recorder")["device"] == "mic", "they use the standard devices")

        ctl("output", "headset of ada")
        check(wait(lambda: standard("output") == "headset" and user("Music")["device"] == "headset", 3), "choosing another output moves what plays", user("Music"))
        ctl("input", "ada mic")
        check(wait(lambda: standard("input") == "headset-mic" and user("Recorder")["device"] == "headset-mic", 3), "and another microphone what records", user("Recorder"))

        ctl("program", str(user("Music")["id"]), "device", "tv")
        check(wait(lambda: user("Music")["device"] == "tv" and user("Music")["own_device"], 3), "one program can have its own device", user("Music"))
        s.program("Call")
        check(wait(lambda: user("Call") and user("Call")["device"] == "headset", 5) and user("Music")["device"] == "tv", "while others use the standard one", now()["streams"])
        ctl("output", "speakers")
        check(wait(lambda: user("Call")["device"] == "speakers", 3) and user("Music")["device"] == "tv", "and it stays there when the standard one changes")
        ctl("program", str(user("Music")["id"]), "device", "standard")
        check(wait(lambda: user("Music")["device"] == "speakers" and not user("Music")["own_device"], 3), "it can follow the standard one again", user("Music"))
        check("can't" in ctl("program", str(user("Recorder")["id"]), "device", "tv", fails=True) or "no device" in ctl("program", str(user("Recorder")["id"]), "device", "tv", fails=True), "a recorder can't be sent to a speaker")

        ctl("volume", "speakers", "35")
        ctl("volume", "tv", "80%")
        volumes = {d["name"]: d["volume"] for d in now()["devices"]}
        check((volumes["speakers"], volumes["tv"]) == (35, 80), "each device has its own volume", volumes)
        ctl("balance", "tv", "50")
        tv = next(d for d in now()["devices"] if d["name"] == "tv")
        check(abs(tv["balance"] - 50) <= 1 and tv["volume"] == 80, "and balance", tv)
        ctl("program", str(user("Call")["id"]), "volume", "20")
        ctl("program", str(user("Call")["id"]), "mute", "on")
        check(user("Call")["volume"] == 20 and user("Call")["muted"] and not user("Music")["muted"], "and each program", user("Call"))
        ctl("mute", "ada mic", "toggle")
        check(next(d for d in now()["devices"] if d["name"] == "headset-mic")["muted"], "a microphone can be muted")

        # What comes out is what counts.
        ctl("volume", "headset", "100")
        t = threading.Thread(target=lambda: ctl("test", "headset"))
        t.start()
        left, right = s.loudness("headset", 1.4)
        t.join()
        check(left > 3000 and right > 3000 and max(s.loudness("tv")) == 0, "the test tone comes out of the chosen device only", (left, right))

        ctl("together", "headset", "tv")
        check(wait(lambda: standard("output") == "iterum-together", 5), "several can be joined", standard("output"))
        ctl("volume", "tv", "100")
        t = threading.Thread(target=lambda: ctl("test", "iterum-together"))
        t.start()
        heard = {}
        listen = [threading.Thread(target=lambda n=n: heard.update({n: max(s.loudness(n, 1.6))})) for n in ("headset", "tv", "speakers")]
        [x.start() for x in listen]
        [x.join() for x in [*listen, t]]
        check(heard["headset"] > 3000 and heard["tv"] > 3000 and heard["speakers"] == 0, "and all of them play the same sound", heard)
        check(not any("together" in p["program"].lower() for p in now()["streams"]), "without strange entries in the list of programs", [p["program"] for p in now()["streams"]])
        ctl("together", "off")
        check(wait(lambda: len([d for d in now()["devices"] if d["way"] == "output"]) == 3, 3), "and separated again")

        ctl("input", "mic")
        wait(lambda: standard("input") == "mic", 3)
        ctl("noise", "on")
        check(wait(lambda: standard("input") == "iterum-clean", 5), "a microphone without noise can be switched on", standard("input"))
        names = [d["label"] for d in now()["devices"]]
        check("Built-in microphone (without noise)" in names and len([n for n in names if "clean" in n.lower() or "echo" in n.lower()]) == 0, "and is listed under a name people understand", names)
        check(wait(lambda: user("Recorder")["device"] == "iterum-clean", 3), "what records uses it", user("Recorder"))
        check(not any("echo" in p["program"].lower() or "clean" in p["program"].lower() for p in now()["streams"]), "without strange entries in the list of programs", [p["program"] for p in now()["streams"]])
        ctl("noise", "on")
        ctl("noise", "off")
        check(wait(lambda: standard("input") == "mic" and not any(d["name"] == "iterum-clean" for d in now()["devices"]), 5), "and off again, back to the microphone it came from", standard("input"))

        ctl("output", "headset")
        wait(lambda: user("Music")["device"] == "headset", 3)
        s.unplug("headset")
        check(wait(lambda: standard("output") in ("speakers", "tv") and user("Music")["device"] == standard("output"), 5), "when the device is unplugged, sound goes to another one", (standard("output"), user("Music")))
        s.plug_in("headset", "Headset of Ada")
        check(wait(lambda: standard("output") == "headset" and user("Music")["device"] == "headset", 5), "and back when it is plugged in again", (standard("output"), user("Music")))

        check("no device" in ctl("output", "gramophone", fails=True), "an unknown name is refused in plain words", ctl("output", "gramophone", fails=True))
        check("could be" in ctl("output", "e", fails=True), "and an unclear one says what it could be", ctl("output", "e", fails=True))
        check("isn't a volume" in ctl("volume", "tv", "loud", fails=True), "and a wrong volume")
        ctl("volume", "tv", "900")
        check(next(d for d in now()["devices"] if d["name"] == "tv")["volume"] == 150, "nothing gets louder than 150 %")
    with SoundServer() as s:
        for p in s.programs[1:]:
            p.terminate()
        time.sleep(0.5)
        r = subprocess.run([CTL, "sound"], env=s.env, capture_output=True, text=True, timeout=20)
        check(r.returncode and "isn't running" in r.stderr, "without a sound system it says so", r.stderr)
    print(f"[sound] {check.count - len(check.failed)} of {check.count} passed")
    return not check.failed


if __name__ == "__main__":
    sys.exit(not main())
