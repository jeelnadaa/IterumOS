# SPDX-License-Identifier: GPL-3.0-or-later
"""Uses the website like a visitor, and checks what it says against this repository.

Run:  python site/tests/test_site.py [NAME OF ONE TEST...]
Needs playwright with its Chromium. Tests run side by side, each with a browser of its own.
"""
import functools
import http.server
import json
import re
import subprocess
import sys
import threading
import time
import traceback
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from playwright.sync_api import sync_playwright

SITE = Path(__file__).resolve().parents[1]
PUBLIC, REPO = SITE / "public", SITE.parent
PAGES = ["/", "/install/", "/404.html"]
NUMBERS = json.loads(re.search(r"NUMBERS = (\{.+\});", (PUBLIC / "js/numbers.js").read_text(encoding="utf-8"), re.S)[1])
FIRST_TAKE = NUMBERS["commit"]  # The last commit that the page and the film tell about.


class Quiet(http.server.SimpleHTTPRequestHandler):
    extensions_map = {**http.server.SimpleHTTPRequestHandler.extensions_map, ".js": "text/javascript", ".webp": "image/webp", ".woff2": "font/woff2", ".mp3": "audio/mpeg"}

    def log_message(self, *_):
        pass

    def end_headers(self):  # The same rules as on Cloudflare, so that a blocked script shows here.
        policy = re.search(r"Content-Security-Policy: (.+)", (PUBLIC / "_headers").read_text(encoding="utf-8"))
        self.send_header("Content-Security-Policy", policy[1])
        super().end_headers()


class Server(http.server.ThreadingHTTPServer):
    request_queue_size = 128

    def handle_error(self, *_):  # A browser that closes while something loads isn't a fault.
        pass


server = Server(("127.0.0.1", 0), functools.partial(Quiet, directory=str(PUBLIC)))
threading.Thread(target=server.serve_forever, daemon=True).start()
HOME = f"http://127.0.0.1:{server.server_port}"


class Browser:
    def __init__(self, width=1280, height=800, **options):
        self.options = {"viewport": {"width": width, "height": height}, **options}

    def __enter__(self):
        self.play = sync_playwright().start()
        self.browser = self.play.chromium.launch(args=["--disable-gpu"])
        self.tab = self.browser.new_page(**self.options)
        self.tab.set_default_timeout(15000)
        self.faults, self.asked = [], []
        self.tab.on("pageerror", lambda e: self.faults.append(str(e)))
        self.tab.on("console", lambda m: self.faults.append(m.text) if m.type == "error" else None)
        self.tab.on("request", lambda r: self.asked.append(r.url))
        return self

    def __exit__(self, *_):
        self.browser.close()
        self.play.stop()

    def open(self, path="/", settle=1500):
        self.tab.goto(HOME + path)
        self.tab.wait_for_timeout(settle)
        return self.tab

    def ask(self, words, settle=250):
        self.tab.fill("#ask", words)
        self.tab.press("#ask", "Enter")
        self.tab.wait_for_timeout(settle)
        return self.tab.inner_text("#reply")


def files(check):
    """Everything the pages name exists, and Cloudflare takes every file."""
    missing = set()
    for page in PUBLIC.rglob("*.html"):
        text = page.read_text(encoding="utf-8")
        ids = set(re.findall(r'\bid="([^"]+)"', text))
        for link in re.findall(r'(?:href|src|poster)="([^"]+)"', text):
            if re.match(r"[a-z]+:", link):
                continue
            path, _, anchor = link.partition("#")
            target = page if not path else PUBLIC / path.strip("/")
            target = target / "index.html" if target.is_dir() else target
            if not target.is_file():
                missing.add(f"{page.name}: {link}")
            elif anchor and target.suffix == ".html" and anchor not in (ids if target == page else re.findall(r'\bid="([^"]+)"', target.read_text(encoding="utf-8"))):
                missing.add(f"{page.name}: {link}")
    check(not missing, "every link and file exists", missing)
    script = (PUBLIC / "js/sound.js").read_text(encoding="utf-8")
    names = re.findall(r'"(\w+)"', re.search(r"NAMES = \[(.+?)\]", script)[1])
    check(all((PUBLIC / f"sound/{n}.mp3").is_file() for n in names), "every instrument is there", names)
    shots = [f"{d}-{s}" for d in ("windows", "mac", "iterum") for s in ("work", "start", "quick", "settings", "lock")] + [f"set-{c}-{p}" for c in ("dark", "light") for p in ("bottom", "left", "top", "right")]
    check(all((PUBLIC / f"shots/{n}.webp").is_file() for n in shots), "every photograph is there")
    large = [p.name for p in PUBLIC.rglob("*") if p.is_file() and p.stat().st_size > 25 * 1024 * 1024]
    check(not large, "no file is over Cloudflare's 25 MiB", large)
    old = [p.name for p in SITE.rglob("*") if p.suffix in {".js", ".mjs", ".py", ".css", ".html", ".sh"} and not {"node_modules", ".wrangler"} & set(p.parts) and "SPDX-License-Identifier" not in p.read_text(encoding="utf-8")[:400]]
    check(not old, "every code file names its licence", old)


def quiet(check):
    """No faults, and nobody else is asked for anything."""
    for page in PAGES:
        with Browser() as b:
            b.open(page)
            b.tab.evaluate("async () => { for (let y = 0; y < document.body.scrollHeight; y += 700) { scrollTo(0, y); await new Promise((r) => setTimeout(r, 40)); } }")
            b.tab.wait_for_timeout(300)
            check(not b.faults, f"{page} has no faults", b.faults)
            others = [u for u in b.asked if not u.startswith((HOME, "data:", "blob:"))]
            check(not others, f"{page} asks nobody else", others)


def sizes(check):
    """Nothing sticks out, from a small phone to a large screen."""
    with Browser() as b:
        for page in PAGES:
            for w in (320, 390, 600, 768, 1024, 1440, 1920):
                b.tab.set_viewport_size({"width": w, "height": 800})
                b.open(page, 350)
                wide = b.tab.evaluate("""() => { const w = document.documentElement.clientWidth; if (document.documentElement.scrollWidth <= w) { return [...document.querySelectorAll('p, h1, h2, h3, li, a, button, label, summary, input, textarea')].filter((e) => { const r = e.getBoundingClientRect(); return r.width && !e.closest('pre, .stage, .seats, .score, svg, .skip') && (r.right > w + 1 || r.left < -1) && getComputedStyle(e).clipPath === 'none'; }).slice(0, 3).map((e) => e.tagName + ': ' + e.textContent.slice(0, 40)); } return ['the page is ' + document.documentElement.scrollWidth + ' wide']; }""")
                check(not wide, f"{page} fits into {w}", wide)


def readable(check):
    """Text has enough contrast to its background: 4.5, or 3 for large letters."""
    js = """() => { const lum = (c) => { const v = c.map((x) => { x /= 255; return x <= .04045 ? x / 12.92 : ((x + .055) / 1.055) ** 2.4; }); return .2126 * v[0] + .7152 * v[1] + .0722 * v[2]; };
      const canvas = document.createElement('canvas').getContext('2d', { willReadFrequently: true }); const rgb = (c) => { canvas.clearRect(0, 0, 1, 1); canvas.fillStyle = c; canvas.fillRect(0, 0, 1, 1); return [...canvas.getImageData(0, 0, 1, 1).data]; };
      const bad = []; for (const e of document.querySelectorAll('body *')) { if (e.closest('svg, video, .screen, [aria-hidden=true], .disk') || ![...e.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim())) continue; const s = getComputedStyle(e), r = e.getBoundingClientRect(); if (!r.width || s.visibility === 'hidden' || s.clipPath !== 'none' || e.disabled) continue;
        const x = r.left + r.width / 2, y = r.top + r.height / 2, behind = (q) => { const z = q.getBoundingClientRect(); return x >= z.left && x <= z.right && y >= z.top && y <= z.bottom && rgb(getComputedStyle(q).backgroundColor)[3] > 250; };
        // A label can stand outside its button, and the header lies on the first section, so a parent only counts where it really is behind the text.
        let p = e, back; while (p && p !== document.body) { if (behind(p)) { back = rgb(getComputedStyle(p).backgroundColor); break; } p = p.parentElement; } if (!back) { const q = [...document.querySelectorAll('section')].find(behind) || document.body; back = rgb(getComputedStyle(q).backgroundColor); } if (!back) continue; const a = lum(rgb(s.color)), b = lum(back), k = (Math.max(a, b) + .05) / (Math.min(a, b) + .05), size = parseFloat(s.fontSize), large = size >= 24 || (size >= 18.6 && +s.fontWeight >= 700); if (k < (large ? 3 : 4.5)) bad.push(k.toFixed(2) + ' ' + e.tagName + ' ' + e.textContent.trim().slice(0, 40)); } return bad; }"""
    with Browser() as b:
        for page in PAGES:
            bad = b.open(page).evaluate(js)
            check(not bad, f"{page} can be read", bad)
        b.open("/")
        for take in range(2, 9):
            b.ask("", 700)
            bad = [x for x in b.tab.evaluate(js)]
            check(not bad, f"take {take} can be read", bad)


def prompts(check):
    """The box changes the page, and undo brings back exactly what was there."""
    state = """() => JSON.stringify([document.documentElement.className.replace(/popping/, '').trim(), document.querySelector('.stage').getAttribute('style'), document.body.getAttribute('style'), document.querySelector('#take').textContent, document.querySelectorAll('.stage path.p').length, document.querySelector('[data-look][aria-pressed=true]').dataset.look, document.querySelector('#sound').getAttribute('aria-pressed')].map((x) => x || ''))"""
    with Browser() as b:
        b.open()
        norm = lambda s: s.replace("--zoom: 1;", "").replace("--zoom:1", "")  # noqa: E731
        for words in ("", "make the logo bigger", "smaller please", "modern startup look", "square corners", "sideways", "rewrite it in rust", "center the div", "like a mac", "like windows", "sheet music", "why is it beeping"):
            before = norm(b.tab.evaluate(state))
            said = b.ask(words, 350)
            during = norm(b.tab.evaluate(state))
            check(len(said) > 10 and (during != before or words == "like windows"), f"“{words or 'again'}” changes the page", said[:60])
            b.tab.click("#undo")
            b.tab.wait_for_timeout(250)
            check(norm(b.tab.evaluate(state)) == before, f"and undo takes “{words or 'again'}” back", f"{before} / {norm(b.tab.evaluate(state))}")
        check(b.tab.is_disabled("#undo"), "then nothing is left to undo")
        check("again" in b.ask("florble the wibble").lower() or b.tab.inner_text("#reply"), "words it doesn't know get an answer too")
        b.ask("<img src=x onerror=alert(1)>")
        check(b.tab.locator("#reply img").count() == 0 and not b.faults, "nothing that is typed becomes part of the page", b.faults)
        b.tab.keyboard.press("Escape")
        b.tab.keyboard.press("/")
        check(b.tab.evaluate("document.activeElement.id") == "ask", "/ leads to the box")


def three_ways(check):
    """Clicking, the file and the command always say the same."""
    with Browser() as b:
        t = b.open()
        shown = lambda: t.evaluate("[document.querySelector('[name=place]:checked').value, document.querySelector('[name=scheme]:checked').value, document.querySelector('#kdl').value.match(/\"(\\w+)\"/g).join(), document.querySelector('#ways-screen img:last-of-type').getAttribute('src')]")  # noqa: E731
        t.check("[name=place][value=top]", force=True)
        t.wait_for_timeout(600)
        check(shown() == ["top", "dark", '"top","dark"', "/shots/set-dark-top.webp"], "a click", shown())
        t.fill("#kdl", 'taskbar { position "left" }\ntheme { scheme "light" }')
        t.wait_for_timeout(1500)
        check(shown() == ["left", "light", '"left","light"', "/shots/set-light-left.webp"], "the file", shown())
        t.fill("#cmd", "iterumctl set taskbar.position right")
        t.press("#cmd", "Enter")
        t.wait_for_timeout(600)
        check(shown() == ["right", "light", '"right","light"', "/shots/set-light-right.webp"], "the command", shown())
        t.fill("#kdl", 'taskbar { position "botom" }\ntheme { scheme "light" }')
        t.wait_for_timeout(800)
        check("line 1" in t.inner_text("#ways-say") and "“bottom”" in t.inner_text("#ways-say"), "a mistake names the line and a better word", t.inner_text("#ways-say"))
        check(shown()[3] == "/shots/set-light-right.webp", "and the last working version stays")
        for want in ("/shots/set-light-left.webp", "/shots/set-dark-top.webp", "/shots/set-dark-bottom.webp"):
            t.click("#ways-undo")
            t.wait_for_timeout(1100)
            check(shown()[3] == want, f"undo goes back to {want}", shown())
        check(t.is_disabled("#ways-undo"), "until nothing is left")


def broken(check):
    """The page falls apart and comes back whole."""
    for name, options in (("with movement", {}), ("with less motion", {"reduced_motion": "reduce"})):
        with Browser(**options) as b:
            t = b.open()
            t.evaluate("document.documentElement.style.scrollBehavior = 'auto'; document.querySelector('#back').scrollIntoView()")
            t.click("#break")
            t.wait_for_selector(".curtain")
            t.wait_for_timeout(200)
            check("Start 1: failed" in t.inner_text(".curtain"), f"{name}: it fails to start")
            t.wait_for_selector(".curtain", state="detached")
            t.wait_for_timeout(2200)
            check(t.evaluate("[...document.querySelectorAll('.back *')].every((e) => getComputedStyle(e).transform === 'none')"), f"{name}: everything is back in its place")
            check(t.evaluate("document.documentElement.style.overflow") == "" and t.is_enabled("#break") and not b.faults, f"{name}: and can be used", b.faults)


def calm(check):
    """People who want less motion or have no scripts get everything too."""
    with Browser(reduced_motion="reduce") as b:
        t = b.open()
        check(t.evaluate("document.getAnimations().filter((a) => a.playState === 'running').length") == 0, "nothing moves by itself")
        check(t.get_attribute("#motion", "aria-pressed") == "false", "and the switch says so")
    with Browser(java_script_enabled=False) as b:
        t = b.open()
        text = t.inner_text("body")
        check(all(w in text for w in ("The operating system made by", "IterumOS, early preview", "Tested on 1 computer".upper(), f"{NUMBERS['lines']:,}")), "without scripts the page is complete")
        check(not t.is_visible("#prompt"), "and the box that couldn't work isn't there")
    with Browser() as b:
        t = b.open()
        t.click("#motion")
        t.wait_for_timeout(1500)
        check(t.evaluate("document.getAnimations().filter((a) => a.playState === 'running').length") == 0, "movement can be switched off by hand")


def keyboard(check):
    """Everything can be reached and used without a mouse."""
    with Browser() as b:
        t = b.open()
        t.keyboard.press("Tab")
        check(t.evaluate("document.activeElement.className") == "skip", "the first stop skips to the content")
        seen = set()
        for _ in range(150):
            t.keyboard.press("Tab")
            seen.add(t.evaluate("(document.activeElement.id || document.activeElement.textContent || '').trim().slice(0, 24)"))
        for want in ("sound", "motion", "Compositor", "Like a Mac", "kdl", "cmd", "break", "play", "conduct", "Get the ISO", "ask"):
            check(want in seen, f"Tab reaches {want}")
        nameless = t.evaluate("[...document.querySelectorAll('button, a, input, textarea')].filter((e) => !(e.getAttribute('aria-label') || e.textContent.trim() || e.labels?.length)).map((e) => e.outerHTML.slice(0, 80))")
        check(not nameless, "everything has a name for a screen reader", nameless)
        t.click("#conduct")
        t.wait_for_timeout(400)
        for _ in range(3):
            t.keyboard.press("Space")
        check(t.evaluate("[...document.querySelectorAll('.score button')].findIndex((b) => b.classList.contains('on'))") == 2, "the space bar conducts", t.inner_text("#playing"))
        t.keyboard.press("Escape")
        check(t.get_attribute("#conduct", "aria-pressed") == "false", "and Escape ends it")


def guide(check):
    """The planner follows the rules of the installer."""
    plan = (REPO / "core/install/src/plan.rs").read_text(encoding="utf-8")
    needed, leave = int(re.search(r"NEEDED: u64 = (\d+) \* GIB", plan)[1]), int(re.search(r"LEAVE_WINDOWS: u64 = (\d+) \* GIB", plan)[1])
    script = (PUBLIC / "install/guide.js").read_text(encoding="utf-8")
    check(f"NEEDED = {needed}, LEAVE = {leave}" in script, "the same limits", (needed, leave))
    check(f"{needed} GB of free disk space" in (PUBLIC / "index.html").read_text(encoding="utf-8"), "and the start page says so too")
    with Browser() as b:
        t = b.open("/install/", 500)
        put = lambda i, v: t.evaluate("([i, v]) => { const e = document.getElementById(i); e.value = v; e.dispatchEvent(new Event('input')); }", [i, v])  # noqa: E731
        put("size", 250)
        put("used", 220)
        check("doesn’t fit" in t.inner_text("#fits") and "10 GB can be freed" in t.inner_text("#fits") and t.is_disabled("#take"), "a full disk", t.inner_text("#fits"))
        put("used", 100)
        check("up to 130 GB" in t.inner_text("#fits") and t.inner_text("#o-take") == "65 GB", "half of what is free, as the installer does", t.inner_text("#fits"))
        put("take", 130)
        check("of which 20 GB are free" in t.inner_text("#fits"), "Windows always keeps its 20 GB", t.inner_text("#fits"))
        t.check(".done-box >> nth=0")
        check(t.is_checked(".done-box >> nth=0"), "a step can be ticked")
        pages = (REPO / "apps/installer/src/pages.rs").read_text(encoding="utf-8")
        text = t.inner_text("main")
        words = ["Install IterumOS", "Next to what is there", "Use the whole disk", "No files are lost", "Last look", "That didn’t work"]
        check(all(w in text and w.replace("’", "'") in pages for w in words), "it uses the words of the real installer", [w for w in words if w not in text or w.replace("’", "'") not in pages])


def facts(check):
    """The numbers on the page are the ones in this repository."""
    page = (PUBLIC / "index.html").read_text(encoding="utf-8")
    git = lambda *a: subprocess.run(["git", "-C", str(REPO), *a], capture_output=True, encoding="utf-8")  # noqa: E731
    if git("cat-file", "-e", FIRST_TAKE).returncode:
        check(False, f"needs the full history, with {FIRST_TAKE}: git fetch --unshallow")
        return
    names = git("ls-tree", "-r", "--name-only", FIRST_TAKE).stdout.split()
    blob = subprocess.run(["git", "-C", str(REPO), "cat-file", "--batch"], input="\n".join(f"{FIRST_TAKE}:{n}" for n in names if n.endswith(".rs")) + "\n", capture_output=True, encoding="utf-8").stdout
    lines = sum(1 for _ in blob.splitlines()) - 2 * sum(n.endswith(".rs") for n in names)
    check(f"{lines:,}" in page and lines == NUMBERS["lines"], "lines of Rust", f"{lines:,}")
    log = git("log", "--reverse", "--format=@%ct", "--numstat", FIRST_TAKE).stdout
    real = []
    for line in log.splitlines():
        if line.startswith("@"):
            real.append([int(line[1:]), 0])
        elif m := re.match(r"(\d+)\t(\d+)\t", line):
            real[-1][1] += int(m[1]) + int(m[2])
    shown = [(h, n) for h, n, _ in NUMBERS["commits"]]
    start = real[0][0]
    check(len(shown) == len(real) and all(abs((t - start) / 3600 - h) < 0.02 and n == m for (t, n), (h, m) in zip(real, shown)), "every commit, its hour and its lines", f"{len(shown)} on the page, {len(real)} in git")
    took = round((real[-1][0] - start) / 3600)
    check(f"all {len(real)} commits" in page and f"first {took} hours" in page and f"in {took} hours" in page, "how many commits, in how many hours", (len(real), took))
    counted = re.search(r"Of (\d+) options, \*\*(\d+) are the same here, (\d+) work in another way, (\d+) aren't needed, and (\d+) are missing", (REPO / "docs/hyprland.md").read_text(encoding="utf-8"))
    check(all(n in page for n in (f"Of {counted[1]} Hyprland options, {counted[2]} are the same", f"{counted[3]} work another way", f"{counted[4]} aren’t needed", f"{counted[5]} are missing")), "the Hyprland count", counted.groups())
    check("The owner found the first one looked generated" in (REPO / "DECISIONS.md").read_text(encoding="utf-8"), "decision 21 says what the page says it says")
    script = json.loads((SITE / "trailer/script.json").read_text(encoding="utf-8"))["voice"]
    text = re.sub(r"<[^>]+>|\s+", " ", page)
    plain = lambda s: re.sub(r"\W+", " ", s).lower()  # noqa: E731
    lost = [li["id"] for li in script if plain(li["text"]).strip() not in plain(text)]
    check(not lost, "the written version of the trailer follows the narrator", lost)


def trailer(check):
    """The film plays everywhere, is loud enough, and can't cause a seizure."""
    import numpy as np
    film = PUBLIC / "trailer.mp4"
    about = json.loads(subprocess.run(["ffprobe", "-v", "error", "-show_streams", "-show_format", "-of", "json", str(film)], capture_output=True, text=True, check=True).stdout)
    v = next(s for s in about["streams"] if s["codec_type"] == "video")
    check((v["codec_name"], v["width"], v["height"], v["pix_fmt"]) == ("h264", 1920, 1080, "yuv420p"), "a kind of video every browser plays", v["codec_name"])
    check(abs(float(about["format"]["duration"]) - 121) < 0.2, "2 minutes", about["format"]["duration"])
    head = film.read_bytes()[:65536]
    check(b"moov" in head, "it starts before it is loaded completely")
    # A flash is a jump up and down in brightness on a quarter of the screen. More than three in one second are dangerous (WCAG 2.3.1).
    raw = subprocess.run(["ffmpeg", "-nostdin", "-loglevel", "error", "-i", str(film), "-vf", "fps=30,scale=32:18:flags=area,format=rgb24", "-f", "rawvideo", "-"], capture_output=True, check=True).stdout
    x = np.frombuffer(raw, np.uint8).reshape(-1, 18 * 32, 3) / 255
    light = np.where(x <= 0.04045, x / 12.92, ((x + 0.055) / 1.055) ** 2.4) @ [0.2126, 0.7152, 0.0722]
    last, way, jumps = light[0].copy(), np.zeros(light.shape[1]), np.zeros(light.shape)
    for i, now in enumerate(light):
        up, down = (now - last >= 0.1) & (last < 0.8), (last - now >= 0.1) & (now < 0.8)
        turned = (up & (way <= 0)) | (down & (way >= 0))
        jumps[i], way = turned, np.where(up, 1, np.where(down, -1, way))
        # Follow the extreme, so that a slow change isn't missed.
        last = np.where(up | down, now, np.where(way > 0, np.maximum(last, now), np.where(way < 0, np.minimum(last, now), last)))
    changed = jumps.mean(1) > 0.25
    second = np.convolve(changed, np.ones(30), "valid")
    check(second.max() <= 6, "never more than three flashes in a second", f"{second.max() / 2:.1f} at {second.argmax() / 30:.1f} s")
    loud = subprocess.run(["ffmpeg", "-nostdin", "-hide_banner", "-nostats", "-i", str(film), "-vn", "-af", "ebur128=peak=true:framelog=quiet", "-f", "null", "-"], capture_output=True, text=True).stderr
    level, peak = float(re.search(r"I:\s+(-[\d.]+) LUFS", loud)[1]), float(re.search(r"Peak:\s+(-?[\d.]+) dBFS", loud)[1])
    check(-16 < level < -12 and peak < 0, "as loud as other videos, and never distorted", f"{level} LUFS, peak {peak} dB")


TESTS = {f.__name__: f for f in (files, quiet, sizes, readable, prompts, three_ways, broken, calm, keyboard, guide, facts, trailer)}


def run(name):
    lines, began = [], time.monotonic()

    def check(ok, what, detail=""):
        lines.append((bool(ok), f"[{name}] {'ok  ' if ok else 'FAIL'} {what}" + (f"  ({detail})" if detail and not ok else "")))
    try:
        TESTS[name](check)
    except Exception:
        lines.append((False, f"[{name}] FAIL stopped\n{traceback.format_exc()}"))
    lines.append((True, f"[{name}] {sum(ok for ok, _ in lines)} of {len(lines)} passed, {time.monotonic() - began:.0f} s"))
    return lines


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    wanted = sys.argv[1:] or list(TESTS)
    with ThreadPoolExecutor(6) as pool:
        results = [r for lines in pool.map(run, wanted) for r in lines]
    print("\n".join(t for _, t in results))
    sys.exit(not all(ok for ok, _ in results))
