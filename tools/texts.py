# SPDX-License-Identifier: GPL-3.0-or-later
"""Collects every text of the desktop that can be translated.

  python tools/texts.py                    writes po/iterum.pot, and adds new texts to every po/LANGUAGE.po
  python tools/texts.py --check            only says whether po/iterum.pot is up to date
  python tools/texts.py --schema FILE      also takes in the titles and help of all settings, from `iterumctl list --json`

A text is found by `tr("...")`, `tr_later("...")` or `tr_n("one", "many", ...)` in the code. Titles and help of settings come from their
descriptions, so they need the program that knows them. Without --schema those already in the file stay.
"""
import argparse
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PO = ROOT / "po"
TEXT = r'"((?:[^"\\]|\\.)*)"'
ONE = re.compile(r"\b(?:tr|tr_later)\(\s*&?" + TEXT)
MANY = re.compile(r"\btr_n\(\s*" + TEXT + r",\s*" + TEXT)
# The names of pages in Settings are in a list.
# `name="..."` of a shortcut, and what an action needs.
BIND = re.compile(r'^\s*bind\b.*?\bname=' + TEXT, re.M)
NEEDS = re.compile(r"^    [A-Z]\w+ [A-Z]\w+ " + TEXT, re.M)
# Whole sentences in the parts below the windows: what went wrong, and what can be done. A window shows them with `tr(&e)`.
SAID = re.compile(r'"((?:[^"\\\n]|\\.|\\\n)*)"')
SAYING = {"system", "bluetooth", "iter", "runtime", "install"}
PAGE = re.compile(r"\bpage\(\s*" + TEXT + r",\s*" + TEXT + r",\s*" + TEXT)


def plain(t):
    """What the compiler makes of a text in the code."""
    t = re.sub(r"\\\n\s*", "", t)
    t = re.sub(r"\\u\{([0-9a-fA-F]+)\}", lambda m: chr(int(m.group(1), 16)), t)
    return t.replace('\\"', '"').replace("\\n", "\n").replace("\\t", "\t").replace("\\\\", "\\")


def quoted(t):
    return '"' + t.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n").replace("\t", "\\t") + '"'


def from_code():
    """Every text, and where it is first."""
    found = {}
    for top in ("apps", "core", "shell", "ui"):
        for f in sorted((ROOT / top).rglob("*.rs")):
            if "target" in f.parts or "tests" in f.parts:
                continue
            code = f.read_text(encoding="utf-8").replace("\r\n", "\n")
            where = f.relative_to(ROOT).as_posix()
            for m in ONE.finditer(code):
                found.setdefault((plain(m.group(1)), None), where)
            for m in MANY.finditer(code):
                found.setdefault((plain(m.group(1)), plain(m.group(2))), where)
            if top == "core" and f.relative_to(ROOT).parts[1] in SAYING and f.name != "main.rs":
                for m in SAID.finditer(code.split("#[cfg(test)]")[0]):
                    t = plain(m.group(1))
                    if re.match(r"[A-Z].* .*[.?!]$", t) and "{" not in t and not re.match(r"(Mounted|Unlocked) /", t):
                        found.setdefault((t, None), where)
            # What a menu of actions says about the word it needs.
            if where == "core/components/src/action.rs":
                for m in NEEDS.finditer(code):
                    found.setdefault((plain(m.group(1)), None), where)
            # What the editor for CSS says about each name.
            if where == "core/css/src/names.rs":
                for m in SAID.finditer(code.split("#[cfg(test)]")[0]):
                    if re.match(r"[A-Z].*\.$", plain(m.group(1))):
                        found.setdefault((plain(m.group(1)), None), where)
            if where == "apps/settings/src/pages.rs":
                for m in PAGE.finditer(code):
                    for t in (m.group(1), m.group(3)):
                        found.setdefault((plain(t), None), where)
    # The ready-made shortcuts have names, too.
    for f in sorted((ROOT / "themes").rglob("*.kdl")):
        for m in BIND.finditer(f.read_text(encoding="utf-8")):
            found.setdefault((plain(m.group(1)), None), f.relative_to(ROOT).as_posix())
    found.pop(("", None), None)
    return found


def from_schema(file):
    found = {}
    for part in json.loads(Path(file).read_text(encoding="utf-8")):
        def take(t):
            if t:
                found.setdefault((t, None), f"setting {part['name']}")
        for t in (part["title"], part["help"], part["group"]):
            take(t)
        for s in part["settings"]:
            for one in [s, *(s.get("fields") or [])]:
                take(one["title"])
                take(one["help"])
                # Choices have an explanation each.
                for o in one.get("options") or []:
                    take(o["title"])
                    take(o["help"])
    return found


def read(file):
    """The entries of a .po file: {(text, many): (where, [translations])}."""
    out, now, field = {}, None, None
    if not file.exists():
        return out

    def end():
        if now and now["id"]:
            out[(now["id"], now["many"])] = (now["where"], now["to"])

    for line in file.read_text(encoding="utf-8").splitlines():
        if line.startswith("#: "):
            end()
            now = {"where": line[3:], "id": "", "many": None, "to": []}
        elif now is None or not line:
            continue
        elif m := re.match(r'(msgid_plural|msgid|msgstr(?:\[\d\])?) (".*")$', line):
            field, text = m.group(1), plain(m.group(2)[1:-1])
            if field == "msgid":
                now["id"] = text
            elif field == "msgid_plural":
                now["many"] = text
            else:
                now["to"].append(text)
    end()
    return out


def write(file, entries, head):
    lines = [head]
    for (text, many), (where, to) in entries.items():
        lines += [f"#: {where}", f"msgid {quoted(text)}"]
        if many is None:
            lines.append(f"msgstr {quoted(to[0] if to else '')}")
        else:
            lines.append(f"msgid_plural {quoted(many)}")
            lines += [f"msgstr[{i}] {quoted(to[i] if i < len(to) else '')}" for i in range(max(2, len(to)))]
        lines.append("")
    file.write_text("\n".join(lines), encoding="utf-8", newline="\n")


HEAD = """# SPDX-License-Identifier: GPL-3.0-or-later
# {what}
msgid ""
msgstr ""
"Content-Type: text/plain; charset=UTF-8\\n"
"Content-Transfer-Encoding: 8bit\\n"
"Language: {language}\\n"
"Plural-Forms: {plural}\\n"
"""
PLURAL = {"fr": "nplurals=2; plural=(n > 1);", "pt_BR": "nplurals=2; plural=(n > 1);", "hi": "nplurals=2; plural=(n > 1);"}


def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument("--schema")
    a.add_argument("--check", action="store_true")
    a = a.parse_args()
    pot = PO / "iterum.pot"
    old = read(pot)
    found = from_code()
    if a.schema:
        for k, w in from_schema(a.schema).items():
            found.setdefault(k, w)
    else:
        for k, (w, _) in old.items():
            if w.startswith("setting "):
                found.setdefault(k, w)
    if a.check:
        new, gone = [k[0] for k in found if k not in old], [k[0] for k in old if k not in found]
        for name, all_ in (("New", new), ("Gone", gone)):
            for t in all_[:10]:
                print(f"{name}: {t}")
        if new or gone:
            print("po/iterum.pot isn't up to date. Run: python tools/texts.py")
        return not (new or gone)
    PO.mkdir(exist_ok=True)
    write(pot, {k: (w, []) for k, w in found.items()}, HEAD.format(what="Every text of the desktop. Made by tools/texts.py.", language="", plural="nplurals=2; plural=(n != 1);"))
    print(f"{len(found)} texts")
    for f in sorted(PO.glob("*.po")):
        have = read(f)
        write(f, {k: (w, have.get(k, ("", []))[1]) for k, w in found.items()}, HEAD.format(what="See po/README.md.", language=f.stem, plural=PLURAL.get(f.stem, "nplurals=2; plural=(n != 1);")))
        missing = sum(not any(have.get(k, ("", []))[1]) for k in found)
        print(f"{f.stem}: {len(found) - missing} of {len(found)}")
    return True


if __name__ == "__main__":
    sys.exit(not main())
