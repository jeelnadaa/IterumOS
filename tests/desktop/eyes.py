# SPDX-License-Identifier: GPL-3.0-or-later
"""Looks at programs in the test desktop the way a screen reader does.

`Eyes` starts this file as a helper inside the desktop's session and asks it
questions, one JSON line each. Elements come back as dictionaries.
"""
import json
import subprocess
import sys
import time


class Eyes:
    def __init__(self, desktop, process="iterum-shell"):
        self.d, self.process = desktop, process
        self.helper = subprocess.Popen([sys.executable, __file__], env=desktop.env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=desktop.log, text=True)
        desktop.programs.append(self.helper)

    def ask(self, **request):
        self.helper.stdin.write(json.dumps({"process": self.process, **request}) + "\n")
        self.helper.stdin.flush()
        return json.loads(self.helper.stdout.readline())

    def all(self, role=None, name=None, window=None):
        """Everything that is showing. `name` may be only a part of the name."""
        return self.ask(role=role, name=name, window=window)

    def names(self, role=None, window=None):
        return [e["name"] for e in self.all(role, window=window) if e["name"]]

    def one(self, role=None, name=None, window=None, timeout=4.0):
        end = time.monotonic() + timeout
        while True:
            hits = self.all(role, name, window)
            exact = [h for h in hits if h["name"] == name]
            if hits:
                return (exact or hits)[0]
            if time.monotonic() > end:
                near = sorted({f"{n['role']}: {n['name']}" for n in self.all(window=window) if n["name"]})
                raise AssertionError(f"no {role} called {name!r} in {window or 'any window'}. There are: {near[:60]}")
            time.sleep(0.04)

    def gone(self, role=None, name=None, window=None, timeout=4.0):
        end = time.monotonic() + timeout
        while self.all(role, name, window):
            if time.monotonic() > end:
                return False
            time.sleep(0.04)
        return True

    def press(self, role=None, name=None, window=None):
        """What a screen reader does to press a button."""
        end = time.monotonic() + 4
        # What is on the screen may be made anew between looking and pressing. A person's finger would follow.
        while not (lambda e: self.ask(press=e["path"], role=e["role"], name=e["name"]))(self.one(role, name, window)):
            if time.monotonic() > end:
                raise AssertionError(f"the {role} {name!r} goes away again and again")

    def click(self, role=None, name=None, window=None, panel=None, button=1, off=(0, 0)):
        """A real mouse click in the middle of it. `panel` is the part of the desktop it is in.
        Without it, it is in the window that has the focus. GTK leaves out the margins of some pages when it
        tells where things are; `off` adds them for things that are too small to be hit all the same."""
        e = self.one(role, name, window)
        # GTK leaves out the space between a menu's frame and its content.
        frame = 17 if panel and "menu" in panel else 0
        p = next(p for p in self.d.ask("panels")["panels"] if p["name"] == panel) if panel else self.d.window(self.d.focused())
        # The compositor draws the title bar, and the program doesn't know about it.
        frames = [] if panel else self.all("frame") + self.all("dialog")
        # Of several windows it is the one that is as wide.
        same = [f for f in frames if abs(f["width"] - p["width"]) <= 2] or frames
        title = 0 if panel else p["height"] - max(f["height"] for f in same)
        self.d.click(p["x"] + frame + off[0] + e["x"] + e["width"] / 2, p["y"] + title + frame + off[1] + e["y"] + e["height"] / 2, button)


def main():
    import gi
    gi.require_version("Atspi", "2.0")
    from gi.repository import Atspi
    S = Atspi.StateType

    def comm(node):
        try:
            with open(f"/proc/{node.get_process_id()}/comm") as f:
                return f.read().strip()
        except (OSError, Exception):
            return ""

    def roots(process):
        desktop = Atspi.get_desktop(0)
        for i in range(desktop.get_child_count()):
            app = desktop.get_child_at_index(i)
            if app and comm(app) == process[:15]:
                yield i, app

    def describe(node, path):
        states = node.get_state_set()
        try:
            box = Atspi.Component.get_extents(node, Atspi.CoordType.WINDOW)
            place = {"x": box.x, "y": box.y, "width": box.width, "height": box.height}
        except Exception:
            place = {"x": 0, "y": 0, "width": 0, "height": 0}
        text = ""
        try:
            text = Atspi.Text.get_text(node, 0, -1)
        except Exception:
            pass
        return {"role": node.get_role_name(), "name": node.get_name() or "", "path": path, "text": text, "description": node.get_description() or "", "focused": states.contains(S.FOCUSED),
                "selected": states.contains(S.SELECTED), "enabled": states.contains(S.SENSITIVE), "checked": states.contains(S.CHECKED) or states.contains(S.PRESSED), **place}

    for line in sys.stdin:
        q = json.loads(line)
        if "press" in q:
            node = Atspi.get_desktop(0)
            for i in q["press"]:
                node = node and node.get_child_at_index(i)
            # Something else may be in its place by now.
            same = bool(node) and node.get_role_name() == q["role"] and (node.get_name() or "") == q["name"]
            if same:
                Atspi.Action.do_action(node, 0)
            print(json.dumps(same), flush=True)
            continue
        found = []

        def walk(node, path, inside):
            try:
                node.clear_cache()
                if not node.get_state_set().contains(S.SHOWING) and len(path) > 1:
                    return
                name = node.get_name() or ""
                inside = inside or len(path) == 2 and q["window"] == name
                if (inside or not q["window"]) and (not q["role"] or node.get_role_name() == q["role"]) and (not q["name"] or q["name"].lower() in name.lower()) and len(path) > 1:
                    found.append(describe(node, path))
                for i in range(node.get_child_count()):
                    child = node.get_child_at_index(i)
                    if child:
                        walk(child, [*path, i], inside)
            except Exception:
                # It can disappear while we look at it.
                pass

        for i, app in roots(q["process"]):
            walk(app, [i], False)
        print(json.dumps(found), flush=True)


if __name__ == "__main__":
    main()
