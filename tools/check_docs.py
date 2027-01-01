# SPDX-License-Identifier: GPL-3.0-or-later
"""Fails if the project documents disagree with each other or contain broken local links.

Run:  python tools/check_docs.py
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
STATUSES = {"Not started", "In progress", "Blocked", "Done"}
PHASE = re.compile(r"^### (Phase \d+: .+)$")
TASK = re.compile(r"^\| (\d+\.\d+) \| ([^|]+?) \| ([^|]*?) \|(?: ([^|]*?) \|)?$")


def read(name):
    return (ROOT / name).read_text(encoding="utf-8")


def tasks(text):
    """Returns {task id: (phase, title, third column)} and the list of phases."""
    phases, found, current = [], {}, None
    for line in text.splitlines():
        if m := PHASE.match(line):
            current = m[1]
            phases.append(current)
        elif line.startswith("## "):
            current = None
        elif current and (m := TASK.match(line)):
            if m[1] in found:
                raise ValueError(f"task {m[1]} is listed twice")
            found[m[1]] = (current, m[2], m[3])
    return phases, found


def anchors(text):
    heads = re.findall(r"^#+ (.+)$", text, re.M)
    return {re.sub(r"[^\w\- ]", "", h.lower()).replace(" ", "-") for h in heads}


def link_errors(name):
    text, errors = read(name), []
    base = (ROOT / name).parent
    links = re.findall(r"\]\(([^)\s]+)\)", text) + re.findall(r'(?:src|srcset)="([^"]+)"', text)
    for link in links:
        if re.match(r"[a-z]+:", link):
            continue
        path, _, anchor = link.partition("#")
        target = (base / path) if path else ROOT / name
        if not target.exists():
            errors.append(f"{name}: broken link {link}")
        elif anchor and target.suffix == ".md" and anchor not in anchors(target.read_text(encoding="utf-8")):
            errors.append(f"{name}: no heading for {link}")
    return errors


def check():
    errors = []
    spec_phases, spec = tasks(read("SPEC.md"))
    prog_phases, prog = tasks(read("PROGRESS.md"))
    if not spec:
        errors.append("SPEC.md: no tasks found")
    if spec_phases != prog_phases:
        errors.append(f"phases differ: SPEC {spec_phases} / PROGRESS {prog_phases}")
    for i in sorted(spec.keys() | prog.keys()):
        if spec.get(i, ())[:2] != prog.get(i, ())[:2]:
            errors.append(f"task {i} differs: SPEC {spec.get(i, ('', 'missing'))[1]} / PROGRESS {prog.get(i, ('', 'missing'))[1]}")
    for i, (_, _, status) in prog.items():
        if status not in STATUSES:
            errors.append(f"PROGRESS.md: task {i} has unknown status '{status}'")

    done = sum(status == "Done" for _, _, status in prog.values())
    claim = f"**{done} of {len(prog)} tasks done**"
    for name in ("README.md", "PROGRESS.md"):
        if claim not in read(name):
            errors.append(f"{name}: should say {claim}")
    for path in sorted(ROOT.rglob("*.md")):
        rel = path.relative_to(ROOT)
        if not any(part.startswith(".") or part in {"target", "node_modules"} for part in rel.parts):
            errors += link_errors(rel.as_posix())
    return errors


if __name__ == "__main__":
    problems = check()
    print("\n".join(problems) or "Documents agree.")
    sys.exit(bool(problems))
