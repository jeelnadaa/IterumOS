# SPDX-License-Identifier: GPL-3.0-or-later
"""Makes the list of the gallery from what lies in it:  python tools/gallery.py [--check] [FOLDER]

A look is a folder in gallery/looks with look.kdl and about.json, an add-on one in gallery/addons with addon.kdl and
addon.wasm. A picture.jpg is shown if there is one. --check only says whether the list is up to date.
"""
import hashlib
import json
import re
import sys
from pathlib import Path

KINDS = {"looks": ("look", ("look.kdl",)), "addons": ("addon", ("addon.kdl", "addon.wasm"))}
TOLD = ("title", "about", "author", "license", "version")


def entry(top, folder, kind, needs):
    if not re.fullmatch(r"[a-z0-9][a-z0-9-]{0,39}", folder.name):
        raise SystemExit(f"{folder}: a name has only small letters, digits and \"-\"")

    def listed(f):
        data = f.read_bytes()
        # On Windows git may have changed the ends of the lines. What is served has the usual ones.
        if f.suffix in (".kdl", ".json"):
            data = data.replace(b"\r\n", b"\n")
        return {"path": f.relative_to(top).as_posix(), "size": len(data), "sha256": hashlib.sha256(data).hexdigest()}

    if kind == "look":
        about = json.loads((folder / "about.json").read_text(encoding="utf-8"))
    else:
        text = (folder / "addon.kdl").read_text(encoding="utf-8")
        about = {k: (re.search(rf'^\s*{k} "(.*)"', text, re.M) or [None, ""])[1] for k in TOLD}
    missing = [k for k in TOLD if not about.get(k)]
    if missing:
        raise SystemExit(f"{folder}: {', '.join(missing)} is missing")
    picture = folder / "picture.jpg"
    return {"name": folder.name, "kind": kind, **{k: about[k] for k in TOLD}, "files": [listed(folder / f) for f in needs],
            **({"picture": listed(picture)} if picture.exists() else {})}


def make(top):
    items = [entry(top, f, kind, needs) for d, (kind, needs) in KINDS.items() for f in sorted((top / d).glob("*")) if f.is_dir()]
    names = [i["name"] for i in items]
    if len(set(names)) < len(names):
        raise SystemExit("Two have the same name.")
    return json.dumps({"items": items}, indent=1, ensure_ascii=False) + "\n"


def main():
    args = [a for a in sys.argv[1:] if a != "--check"]
    top = Path(args[0]) if args else Path(__file__).resolve().parents[1] / "gallery"
    to, text = top / "index.json", make(top)
    if "--check" in sys.argv:
        if not to.exists() or to.read_text(encoding="utf-8").replace("\r\n", "\n") != text:
            raise SystemExit("gallery/index.json is out of date. Make it again: python tools/gallery.py")
        return
    to.write_text(text, encoding="utf-8", newline="\n")
    print(f"{len(json.loads(text)['items'])} in the gallery")


if __name__ == "__main__":
    main()
