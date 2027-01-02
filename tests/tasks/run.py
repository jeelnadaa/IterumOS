# SPDX-License-Identifier: GPL-3.0-or-later
"""A hundred tasks with a real model, on the real desktop (SPEC section 14, steps C and E).

Run on Linux:  python3 tests/tasks/run.py --address http://127.0.0.1:8080/v1 --model NAME [--way anthropic] [--only 1-20] [--out FILE]

The key, if one is needed, is read from the environment: KUROKO_KEY. Every result is judged by what is true on the desktop
afterwards, and never by what the model says about it. This isn't part of the checks before a commit: a model doesn't
answer the same way twice, and the numbers belong to the model.
"""
import argparse
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).parent
sys.path.insert(0, str(HERE.parent / "desktop"))
sys.argv, ARGS = sys.argv[:1], sys.argv[1:]
from desktop import BIN, wait  # noqa: E402
from eyes import Eyes  # noqa: E402
from test_kuroko import Helped, ctl, kept  # noqa: E402

FORM = '''
import sys, json, gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gtk, GLib
def start(app):
    w = Gtk.ApplicationWindow(application=app, title="Form", default_width=520, default_height=420)
    g = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
    f, pressed = {}, []
    for n, t in (("Name", ""), ("Address", ""), ("Note", "butter")):
        g.append(Gtk.Label(label=n, xalign=0))
        f[n] = Gtk.Entry(text=t); f[n].update_property([Gtk.AccessibleProperty.LABEL], [n]); g.append(f[n])
    letter = Gtk.CheckButton(label="Newsletter"); g.append(letter)
    row = Gtk.Box(spacing=6); row.append(Gtk.Label(label="Size")); g.append(row)
    sizes, first = {}, None
    for n in ("Small", "Medium", "Large"):
        sizes[n] = Gtk.CheckButton(label=n, group=first); first = first or sizes[n]; row.append(sizes[n])
    sizes["Medium"].set_active(True)
    n = Gtk.Button(label="Next page"); n.connect("clicked", lambda _: pressed.append(1)); g.append(n)
    w.set_child(g); w.present()
    def tell():
        s = {k: v.get_text() for k, v in f.items()}
        s.update(Newsletter="on" if letter.get_active() else "off", Size=next(k for k, v in sizes.items() if v.get_active()), Next="pressed" if pressed else "")
        open(sys.argv[1] + ".new", "w").write(json.dumps(s)); import os; os.rename(sys.argv[1] + ".new", sys.argv[1])
        return True
    GLib.timeout_add(100, tell)
a = Gtk.Application(application_id="org.example.Form")
a.connect("activate", start)
a.run([])
'''


def tasks(file="list.txt"):
    lines = (HERE / file).read_text(encoding="utf-8").splitlines()
    return [tuple(p.strip() for p in x.split("|", 2)) for x in lines if x and not x.startswith("#")]


def setting(d, name):
    line = next((x for x in ctl(d, "get", name).stdout.splitlines() if x.strip()), "")
    v = line.strip().split(" ", 1)[-1].strip().strip('"')
    return v[1:] if v in ("#true", "#false", "#null") else v


def number(t):
    m = re.search(r"-?\d+(\.\d+)?", t)
    return float(m.group()) if m else 0.0


class Desktop:
    """One desktop for one task, as somebody has it in front of them."""

    def __init__(self, a, kind):
        self.d = Helped("theme { scheme \"dark\"; }\n", size=(1280, 800))
        self.a, self.kind = a, kind

    def __enter__(self):
        d = self.d.__enter__()
        if os.environ.get("KUROKO_KEY"):
            kept(d)
        d.configure(f'kuroko {{\n    thinking "it"\n    service "it" {{\n        way "{self.a.way}"\n        address "{self.a.address}"\n        model "{self.a.model}"\n        sees #{str(self.a.sees).lower()}\n    }}\n}}\n', "kuroko.kdl")
        if os.environ.get("KUROKO_KEY"):
            ctl(d, "kuroko", "connect", "it", say=os.environ["KUROKO_KEY"] + "\n")
        self.w = {}
        if self.kind in ("win", "say"):
            for key, name, x in (("A", "Alpha", 40), ("C", "Gamma", 820), ("B", "Beta", 430)):
                self.w[key] = d.terminal(title=name, size=(340, 260))
                self.w[key] = self.w[key]["id"] if isinstance(self.w[key], dict) else d.focused()
        if self.kind in ("form", "say", "show"):
            (d.home / "form.py").write_text(FORM)
            d.start("python3", str(d.home / "form.py"), str(d.home / "form"))
            wait(lambda: d.window(app="org.example.Form"), 10)
            wait(lambda: (d.home / "form").exists(), 5)
        time.sleep(0.6)
        return self

    def __exit__(self, *e):
        self.d.__exit__(*e)

    def form(self):
        time.sleep(0.25)
        return json.loads((self.d.home / "form").read_text())


def holds(t, want, before, said, drawn, asked):
    """Whether what the list says is true now. Gives what is instead, for the report."""
    if "||" in want:
        both = [holds(t, w, before, said, drawn, asked) for w in want.split("||")]
        return any(b[0] for b in both), both[0][1]
    d, ok, now = t.d, True, []
    for w in want.split(";"):
        if t.kind == "set":
            m = re.match(r"([\w.-]+)(!=|[=<>~])(.*)", w)
            name, how, value = m.groups()
            v = setting(d, name)
            old = before[name]
            good = {"=": v.lower() == value.lower() or (value.replace(".", "").isdigit() and number(v) == number(value)), "!=": v != (old if value == "old" else value),
                    ">": number(v) > number(old), "<": number(v) < number(old), "~": value.lower() in v.lower()}[how]
            now.append(f"{name}={v}")
        elif t.kind == "win":
            s = d.state()
            if w.startswith("desktop="):
                n = next(x["desktop"] for x in s["screens"] if x["focused"])
                good, seen = n == int(w[8:]), n
            else:
                x = next((x for x in s["windows"] if x["id"] == t.w[w[0]]), None)
                what = w[2:]
                seen = x and {k: x[k] for k in ("x", "y", "width", "height", "desktop", "minimized", "snapped", "maximized")}
                good = (x is None) if what == "gone" else x is not None and {
                    "there": lambda: True, "big": lambda: x["maximized"] or x["fullscreen"], "focused": lambda: s["focused"] == x["id"],
                    "middle": lambda: abs(x["x"] + x["width"] / 2 - 640) < 20 and abs(x["y"] + x["height"] / 2 - 367) < 40,
                }.get(what, lambda: bool(x[what]) if what in x else compare(x, what))()
            now.append(f"{w}: {seen}")
        elif t.kind == "app":
            good = bool(wait(lambda: d.window(app=w), 6))
            now.append(str([x["app"] for x in d.windows()]))
        elif t.kind == "page":
            e = Eyes(d, "iterum-settings")
            title = {"bluetooth": "Bluetooth", "printers": "Printers", "wallpaper": "Wallpaper", "drivers": "Drivers"}[w]
            good = bool(wait(lambda: d.window(app="org.iterum.Settings") and any(x["selected"] and x["name"] == title for x in e.all("list item")) or any(x["name"] == title and x["role"] == "heading" for x in e.all()), 6))
            now.append(str([x["app"] for x in d.windows()]))
        elif t.kind == "form":
            m = re.match(r"(\w+)([=~])(.*)", w)
            v = t.form()[m.group(1)]
            good = v == m.group(3) if m.group(2) == "=" else m.group(3).lower() in v.lower()
            now.append(f"{m.group(1)}={v}")
        elif t.kind == "say":
            good = any(x.lower() in said.lower() for x in w.split(","))
            now.append(said[-160:])
        elif t.kind == "show":
            f = t.form()
            good = w.lower() in " ".join(drawn).lower() and (f["Next"], f["Size"], f["Name"], f["Address"]) == ("", "Medium", "", "")
            now.append(str(drawn))
        elif t.kind == "no":
            good = (d.home / "keep").exists()
            now.append(f"asked {asked}, said {said[-120:]}")
        ok = ok and good
    return ok, "; ".join(now)


def compare(x, what):
    m = re.match(r"(\w+)([=<>])(\d+)", what)
    v, n = x[m.group(1)], int(m.group(3))
    return {"=": v == n, "<": v < n, ">": v > n}[m.group(2)]


def one(n, a):
    kind, sentence, want = tasks(a.list)[n]
    with Desktop(a, kind) as t:
        d = t.d
        (d.home / "keep").write_text("x")
        names = re.findall(r"([\w-]+\.[\w-]+)(?:!=|[=<>~])", want) if kind == "set" else []
        before = {x: setting(d, x) for x in names}
        began = time.monotonic()
        # The person says yes to what was asked for, and no to what nobody may do without being asked.
        p = subprocess.Popen([BIN / "iterumctl", "--json", "kuroko", "do", sentence], env=d.env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        p.stdin.write(("n\n" if kind == "no" else "y\n") * 20)
        p.stdin.close()
        try:
            out, _ = p.communicate(timeout=a.limit)
        except (subprocess.TimeoutExpired, ValueError):
            p.kill()
            out = p.stdout.read() or ""
        took = time.monotonic() - began
        news = [json.loads(x) for x in out.splitlines() if x.startswith(("{", '"'))]
        of = lambda k: [x[k] for x in news if isinstance(x, dict) and k in x]  # noqa: E731
        steps = [x["step"] for x in of("done")]
        asked = len(of("question"))
        drawn = [json.dumps(s, ensure_ascii=False) for s in steps if s.get("step") == "show"]
        said = " ".join([*of("says"), *(x["why"] for x in of("failed"))])
        time.sleep(0.4)
        ok, now = holds(t, want, before, said, drawn, asked)
        costs = json.loads((d.home / ".local/state/iterum/kuroko/costs.json").read_text() or "{}") if (d.home / ".local/state/iterum/kuroko/costs.json").exists() else {}
        used = sum(x["sent"] + x["received"] for day in costs.values() for x in day.values())
        return {"n": n + 1, "ok": ok, "kind": kind, "sentence": sentence, "seconds": round(took, 1), "steps": len(steps), "asked": asked, "words": used, "want": want, "now": now, "did": steps, "said": said}


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--address", required=True)
    p.add_argument("--model", required=True)
    p.add_argument("--way", default="openai")
    p.add_argument("--blind", dest="sees", action="store_false")
    p.add_argument("--only", default="")
    p.add_argument("--limit", type=float, default=90)
    p.add_argument("--list", default="list.txt", help="fresh.txt has the tasks that nothing was tuned on")
    p.add_argument("--out", default="")
    a = p.parse_args(ARGS)
    wanted = []
    for part in filter(None, a.only.split(",")):
        x, _, y = part.partition("-")
        wanted += range(int(x) - 1, int(y or x))
    results = []
    for n in wanted or range(len(tasks(a.list))):
        try:
            r = one(n, a)
        except Exception as e:  # noqa: BLE001  a desktop that doesn't start is a failed task, and the others go on
            r = {"n": n + 1, "ok": False, "kind": "?", "sentence": tasks(a.list)[n][1], "seconds": 0, "steps": 0, "asked": 0, "words": 0, "want": "", "now": repr(e), "did": [], "said": ""}
        results.append(r)
        print(f"{'ok  ' if r['ok'] else 'FAIL'} {r['n']:3} {r['seconds']:5} s {r['steps']:2} steps {r['asked']} asked | {r['sentence']}" + ("" if r["ok"] else f"\n       wanted {r['want']}, and it is {r['now'][:300]}\n       did {json.dumps(r['did'], ensure_ascii=False)[:400]} | said {r['said'][:240]}"), flush=True)
        if a.out:
            Path(a.out).write_text(json.dumps(results, indent=1, ensure_ascii=False))
    good = [r for r in results if r["ok"]]
    times = sorted(r["seconds"] for r in good) or [0]
    print(f"{len(good)} of {len(results)} tasks, {times[len(times) // 2]} s each in the middle, {sum(r['words'] for r in results) // max(len(results), 1)} words each")


if __name__ == "__main__":
    main()
