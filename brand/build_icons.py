# SPDX-License-Identifier: GPL-3.0-or-later
"""Makes the icon theme from the drawings of the approved designs, design/prototype/icons.js.

Run:  pip install skia-pathops==0.8.0.post2 fonttools==4.60.1
      python brand/build_icons.py                 (needs Node too)

* `Iterum` has every icon: programs as glass over a colour, folders, files, and small line drawings.
* `Iterum-cool`, `-warm`, `-cello`, `-piano` and `-horn` have flat ones in the colours of the
  wallpapers, for the IterumOS design. What they don't have comes from `Iterum`.

GTK colours small icons by itself, but only filled shapes. So their lines become shapes here.
All drawings are our own.
"""
import json
import re
import shutil
import subprocess
import xml.etree.ElementTree as ET
from pathlib import Path

import pathops
from fontTools.svgLib.path import parse_path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "brand/icons"
NOTE = "<!-- Made by brand/build_icons.py from design/prototype/icons.js. GPL-3.0-or-later -->"
SETS = {
    "cool": ["#2F6FB5", "#4A62C4", "#2B8A93", "#7A5CB8"], "warm": ["#C2553A", "#B0762A", "#8A5A86", "#3F7F86"],
    "cello": ["#C8452E", "#B67A1E", "#2F7F7C", "#A34D63"], "piano": ["#C93F68", "#3F63D8", "#2B8A86", "#8A55C4"],
    "horn": ["#B9661C", "#B0453A", "#2F8A5B", "#3A7F94"],
}
GREY = "#3A4347"

# Our programs, and usual ones that get the same drawing.
PROGRAMS = {
    "files": ["org.iterum.Files", "system-file-manager"], "web": ["firefox", "web-browser", "org.mozilla.firefox"],
    "terminal": ["org.iterum.Terminal", "utilities-terminal"], "settings": ["org.iterum.Settings", "preferences-system"],
    "tasks": ["org.iterum.TaskManager", "utilities-system-monitor"], "store": ["org.iterum.Store", "system-software-install"],
    "music": ["org.iterum.Music", "org.gnome.Decibels", "multimedia-audio-player", "io.bassi.Amberol"], "photos": ["org.iterum.Viewer", "org.gnome.Loupe", "multimedia-photo-viewer"],
    "guide": ["org.iterum.Guide", "help-browser"], "notes": ["org.iterum.Editor", "org.gnome.TextEditor", "accessories-text-editor"], "trash": ["user-trash", "user-trash-full"],
}
# Small icons: the drawing in the prototype, and the names programs ask for.
SMALL = {
    "settings": "emblem-system preferences-system preferences-other", "share": "emblem-shared send-to", "mic": "audio-input-microphone microphone-sensitivity-high microphone-sensitivity-medium microphone-sensitivity-low",
    "search": "system-search edit-find", "close": "window-close", "min": "list-remove window-minimize", "max": "window-maximize", "bell": "notification preferences-system-notifications",
    "back": "go-previous", "next": "go-next", "up": "go-up", "plus": "list-add tab-new", "more": "open-menu view-more", "home": "user-home go-home", "doc": "text-x-generic folder-documents document-open",
    "down": "folder-download document-save", "image": "image-x-generic folder-pictures preferences-desktop-wallpaper", "note": "audio-x-generic folder-music", "video": "video-x-generic folder-videos camera-video",
    "disk": "drive-harddisk drive-removable-media media-removable drive-harddisk-usb", "bin": "user-trash edit-delete user-trash-full", "grid": "view-grid view-app-grid", "list": "view-list", "cols": "view-column",
    "moon": "weather-clear-night", "sun": "display-brightness weather-clear", "bt": "bluetooth-active bluetooth", "plane": "airplane-mode", "tile": "view-dual", "cam": "applets-screenshooter camera-photo view-fullscreen",
    "power": "system-shutdown", "lock": "system-lock-screen changes-prevent network-wireless-encrypted", "user": "avatar-default user-info", "play": "media-playback-start", "pause": "media-playback-pause",
    "prev": "media-skip-backward", "skip": "media-skip-forward", "code": "iterum-code", "kuroko": "iterum-kuroko", "brush": "applications-graphics preferences-desktop-theme", "window": "window-new window focus-windows", "keyboard": "input-keyboard",
    "screen": "video-display computer video-single-display", "shield": "security-high", "chip": "utilities-system-monitor", "check": "object-select emblem-ok", "star": "starred", "cloud": "weather-overcast", "mail": "mail-unread",
}


def drawings():
    """The tables of icons.js, run instead of copied, so there is one place for each drawing."""
    code = (ROOT / "design/prototype/icons.js").read_text(encoding="utf-8") + "\nconsole.log(JSON.stringify({APP_ART, TINT, LINES, FOLDER: (typeof FOLDER==='undefined'?null:FOLDER)}));"
    return json.loads(subprocess.run(["node", "-e", code], capture_output=True, text=True, encoding="utf-8", check=True).stdout)


def num(v):
    return f"{v:.2f}".rstrip("0").rstrip(".")


def text_of(path):
    letter = {"MOVE": "M", "LINE": "L", "QUAD": "Q", "CUBIC": "C", "CLOSE": "Z"}
    return "".join(letter[pathops.PathVerb(verb).name] + " ".join(f"{num(x)} {num(y)}" for x, y in pts) for verb, pts in path)


def outline(svg, width=1.7):
    """All lines of a drawing as one filled shape."""
    whole = pathops.Path()
    for e in ET.fromstring(f"<g>{svg}</g>"):
        a, p = e.attrib, pathops.Path()
        g = lambda k, d=0.0: float(a.get(k, d))  # noqa: E731,B023
        if e.tag == "path":
            d = a["d"]
        elif e.tag == "circle":
            r, x, y = g("r"), g("cx"), g("cy")
            d = f"M{x - r} {y}a{r} {r} 0 1 0 {2 * r} 0a{r} {r} 0 1 0 {-2 * r} 0z"
        else:
            x, y, w, h, r = g("x"), g("y"), g("width"), g("height"), g("rx")
            d = f"M{x + r} {y}h{w - 2 * r}a{r} {r} 0 0 1 {r} {r}v{h - 2 * r}a{r} {r} 0 0 1 {-r} {r}h{-(w - 2 * r)}a{r} {r} 0 0 1 {-r} {-r}v{-(h - 2 * r)}a{r} {r} 0 0 1 {r} {-r}z"
        parse_path(d, p.getPen(glyphSet=None))
        if a.get("fill") == "currentColor":
            whole = pathops.op(whole, p, pathops.PathOp.UNION)
        if a.get("stroke") != "none":
            line = pathops.Path(p)
            line.stroke(g("stroke-width", width), pathops.LineCap.ROUND_CAP, pathops.LineJoin.ROUND_JOIN, 4)
            line.convertConicsToQuads(0.02)
            whole = pathops.op(whole, line, pathops.PathOp.UNION)
    return text_of(whole)


def small(*parts):
    """`parts` are shapes with how visible each is."""
    seen = lambda o: "" if o == 1 else f' opacity="{o}"'  # noqa: E731
    inside = "".join(f'<path d="{d}" fill="#222"{seen(o)}/>' for d, o in parts)
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="16" height="16">{NOTE}{inside}</svg>\n'


def program(art, a, b, flat=None, radius=15):
    if flat:
        back = f'<rect x="3" y="3" width="58" height="58" rx="13" fill="{flat}"/>'
        return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64">{NOTE}{back}{art}</svg>\n'
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64">{NOTE}<defs>'
            f'<linearGradient id="a" x1=".2" y1="0" x2=".8" y2="1"><stop stop-color="{a}"/><stop offset="1" stop-color="{b}"/></linearGradient>'
            '<linearGradient id="r" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#fff" stop-opacity=".75"/><stop offset=".45" stop-color="#fff" stop-opacity=".08"/><stop offset="1" stop-color="#fff" stop-opacity=".3"/></linearGradient></defs>'
            f'<rect x="3" y="3" width="58" height="58" rx="{radius}" fill="url(#a)"/><rect x="3.8" y="3.8" width="56.4" height="56.4" rx="{radius - 0.8}" fill="none" stroke="url(#r)" stroke-width="1.6"/>{art}</svg>\n')


def folder(back, front):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 -11 96 96" width="96" height="96">{NOTE}<path d="M4 14a8 8 0 0 1 8-8h22l9 9h41a8 8 0 0 1 8 8v8H4z" fill="{back}"/>'
            f'<rect x="4" y="21" width="88" height="49" rx="9" fill="{front}"/><rect x="4.7" y="21.7" width="86.6" height="47.6" rx="8.3" fill="none" stroke="#fff" stroke-opacity=".35"/></svg>\n')


def sheet(ink, extra=""):
    lines = extra or f'<path d="M31 17h34M31 27h34M31 37h34M31 47h20" stroke="{ink}" stroke-width="3.6" stroke-linecap="round" opacity=".55"/>'
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 -11 96 96" width="96" height="96">{NOTE}<rect x="22" y="2" width="52" height="70" rx="7" fill="#fff" stroke="#0b1a1e" stroke-opacity=".2"/>{lines}</svg>\n'


def darker(c, share=0.78):
    return "#" + "".join(f"{round(int(c[i:i + 2], 16) * share):02X}" for i in (1, 3, 5))


FOLDERS = ["folder", "inode-directory", "folder-documents", "folder-download", "folder-pictures", "folder-music", "folder-videos", "folder-publicshare", "folder-templates", "user-desktop", "user-home", "folder-open"]
SHEETS = {
    "#4C67D6": ["text-x-generic", "text-plain", "x-office-document", "application-msword", "application-vnd.oasis.opendocument.text", "application-vnd.openxmlformats-officedocument.wordprocessingml.document", "application-rtf"],
    "#1D8F5E": ["x-office-spreadsheet", "text-csv", "application-vnd.oasis.opendocument.spreadsheet", "application-vnd.openxmlformats-officedocument.spreadsheetml.sheet"],
    "#C56A1B": ["x-office-presentation", "application-vnd.oasis.opendocument.presentation", "text-markdown"], "#D0342C": ["application-pdf"],
    "#8A62D9": ["text-x-script", "application-json", "text-x-source", "text-html", "application-xml", "text-x-python", "text-rust", "text-css"], "#6A7680": ["unknown", "application-octet-stream", "application-x-zerosize"],
}


def index(name, comment, folders, inherits):
    parts = "\n".join(f"[{d}]\nSize={size}\nMinSize=8\nMaxSize=512\nType=Scalable\nContext={context}\n" for d, (size, context) in folders.items())
    return f"[Icon Theme]\nName={name}\nComment={comment}\nInherits={inherits}\nDirectories={','.join(folders)}\n\n{parts}"


def write(theme, files, comment, inherits):
    base = OUT / theme
    shutil.rmtree(base, ignore_errors=True)
    known = {"apps/scalable": (64, "Applications"), "places/scalable": (96, "Places"), "mimetypes/scalable": (96, "MimeTypes"), "actions/symbolic": (16, "Actions")}
    for name, text in files.items():
        (base / name).parent.mkdir(parents=True, exist_ok=True)
        (base / name).write_text(text, encoding="utf-8", newline="\n")
    used = {k: v for k, v in known.items() if (base / k).is_dir()}
    (base / "index.theme").write_text(index(theme, comment, used, inherits), encoding="utf-8", newline="\n")
    return len(files)


def main():
    d = drawings()
    files = {}
    for key, names in PROGRAMS.items():
        a, b, art = d["APP_ART"][key]
        for n in names:
            files[f"{'places' if key == 'trash' else 'apps'}/scalable/{n}.svg"] = program(art, a, b)
    for n in FOLDERS:
        files[f"places/scalable/{n}.svg"] = folder("#3B7FD9", "#66ADFF")
    for ink, names in SHEETS.items():
        for n in names:
            files[f"mimetypes/scalable/{n}.svg"] = sheet(ink)
    files["mimetypes/scalable/image-x-generic.svg"] = sheet("", '<rect x="29" y="20" width="38" height="32" rx="5" fill="#89C8FF"/><circle cx="57" cy="29" r="4" fill="#fff"/><path d="M29 45c8-10 14-9 20-3 5-5 9-6 18 1v4a5 5 0 0 1-5 5H34a5 5 0 0 1-5-5z" fill="#2C6C8F"/>')
    files["mimetypes/scalable/audio-x-generic.svg"] = sheet("", '<path d="M42 50V28l18-4v22" fill="none" stroke="#C21F5B" stroke-width="4" stroke-linejoin="round"/><circle cx="37.5" cy="50" r="5" fill="#C21F5B"/><circle cx="55.500" cy="46" r="5" fill="#F2B01E"/>')
    files["mimetypes/scalable/video-x-generic.svg"] = sheet("", '<path d="M40 25v24l20-12z" fill="#6D3BD1" stroke="#6D3BD1" stroke-width="3" stroke-linejoin="round"/>')
    files["mimetypes/scalable/package-x-generic.svg"] = sheet("", '<path d="M48 8v8M48 20v8M48 32v8" stroke="#B0762A" stroke-width="5" stroke-linecap="round"/><rect x="41" y="44" width="14" height="14" rx="4" fill="#B0762A"/>')
    for n in ("application-zip", "application-x-tar", "application-x-compressed-tar", "application-x-7z-compressed", "application-vnd.rar"):
        files[f"mimetypes/scalable/{n}.svg"] = files["mimetypes/scalable/package-x-generic.svg"]

    lines = {k: outline(v) for k, v in d["LINES"].items()}
    put = lambda name, *parts: files.__setitem__(f"actions/symbolic/{name}-symbolic.svg", small(*parts))  # noqa: E731
    for key, names in SMALL.items():
        for n in names.split():
            put(n, (lines[key], 1))
    # States that the prototype shows only once.
    arcs = ['<path d="M9.4 16.4a4 4 0 0 1 5.2 0"/><circle cx="12" cy="19.3" r=".6"/>', '<path d="M6.2 13a8.5 8.5 0 0 1 11.6 0"/>', '<path d="M3 9.5a13 13 0 0 1 18 0"/>']
    arcs = [outline(a) for a in arcs]
    for n, on in (("weak", 1), ("ok", 2), ("good", 3), ("excellent", 3), ("none", 0), ("acquiring", 0)):
        put(f"network-wireless{'' if n == 'acquiring' else '-signal'}-{n}", *((a, 1 if i < on else 0.32) for i, a in enumerate(arcs)))
    put("network-wireless", *((a, 1) for a in arcs))
    cross = '<path d="M16 9.500l5 5M21 9.500l-5 5"/>'
    slash = outline('<path d="M4.500 4.500l15 15"/>')
    for n in ("network-wireless-disabled", "network-wireless-offline"):
        put(n, *((a, 0.32) for a in arcs), (slash, 1))
    put("network-wired", (outline('<rect x="3.500" y="5" width="17" height="11.500" rx="2.500"/><path d="M12 16.500v3.500M8 20h8"/>'), 1))
    put("network-offline", (outline('<rect x="3.500" y="5" width="17" height="11.500" rx="2.500"/><path d="M12 16.500v3.500M8 20h8"/>'), 0.4), (slash, 1))
    speaker = '<path d="M4 9.500v5h3.500L12 18.500v-13L7.500 9.500z"/>'
    near, far = '<path d="M15.500 9a4.500 4.500 0 0 1 0 6"/>', '<path d="M18 6.500a8 8 0 0 1 0 11"/>'
    for n, extra in (("high", near + far), ("overamplified", near + far), ("medium", near), ("low", ""), ("muted", cross)):
        put(f"audio-volume-{n}", (outline(speaker + extra), 1))
    put("audio-speakers", (lines["sound"], 1))
    head = '<path d="M4.500 16v-3.500a7.500 7.500 0 0 1 15 0V16"/><rect x="3.500" y="14" width="4" height="6" rx="1.800"/><rect x="16.500" y="14" width="4" height="6" rx="1.800"/>'
    put("audio-headphones", (outline(head), 1))
    put("audio-headset", (outline(head + '<path d="M18.500 20c0 1.200-1.500 2-4 2"/>'), 1))
    for n in ("microphone-sensitivity-muted", "microphone-disabled"):
        put(n, (lines["mic"], 0.45), (slash, 1))
    for n in ("bluetooth-disabled",):
        put(n, (lines["bt"], 0.45), (slash, 1))
    put("notification-disabled", (lines["bell"], 0.45), (slash, 1))
    shell = '<rect x="3" y="8" width="16" height="9" rx="2.500"/><path d="M21.500 11v3"/>'
    bolt = '<path d="M12 9.500l-2.500 3.500h3l-2.500 3.500" stroke-width="1.500"/>'
    for level in range(0, 101, 10):
        full = f'<rect x="5" y="10" width="{max(0.8, 12 * level / 100):.1f}" height="5" rx="{min(1, 6 * level / 100):.1f}" fill="currentColor" stroke="none"/>' if level else ""
        put(f"battery-level-{level}", (outline(shell + full), 1))
        put(f"battery-level-{level}-charging", (outline(shell + bolt), 1))
    put("battery", (lines["battery"], 1))
    put("camera-web", (outline('<circle cx="12" cy="10.500" r="6.500"/><circle cx="12" cy="10.500" r="2.300"/><path d="M8 20.500h8"/>'), 1))
    put("edit-undo", (outline('<path d="M8.500 5.500L4.500 9.500l4 4M5 9.500h9a5 5 0 0 1 0 10h-3"/>'), 1))
    put("edit-redo", (outline('<path d="M15.500 5.500l4 4-4 4M19 9.500h-9a5 5 0 0 0 0 10h3"/>'), 1))
    put("go-down", (outline('<path d="M12 5v14M6 13l6 6 6-6"/>'), 1))
    put("pan-down", (outline('<path d="M6.500 9.500L12 15l5.500-5.500"/>'), 1))
    put("pan-up", (outline('<path d="M6.500 14.500L12 9l5.500 5.500"/>'), 1))
    put("pan-end", (outline('<path d="M9.500 6.500L15 12l-5.500 5.500"/>'), 1))
    put("system-reboot", (outline('<path d="M19 12a7 7 0 1 1-2.100-5M17.500 3.500V7.500h-4"/>'), 1))
    put("system-log-out", (outline('<path d="M10 4.500H6a1.500 1.500 0 0 0-1.500 1.500v12A1.500 1.500 0 0 0 6 19.500h4M14.500 8l4 4-4 4M18 12H9.500"/>'), 1))
    put("preferences-system-time", (outline('<circle cx="12" cy="12" r="8"/><path d="M12 7.500V12l3 2"/>'), 1))
    put("input-mouse", (outline('<rect x="7" y="3.500" width="10" height="17" rx="5"/><path d="M12 7v3"/>'), 1))
    put("input-touchpad", (outline('<rect x="3.500" y="5" width="17" height="14" rx="3"/><path d="M3.500 14.500h17M12 14.500V19"/>'), 1))
    put("view-conceal", (outline('<path d="M4 12c4-6.500 12-6.500 16 0-4 6.500-12 6.500-16 0"/><circle cx="12" cy="12" r="2.600"/>'), 0.45), (slash, 1))
    put("view-reveal", (outline('<path d="M4 12c4-6.500 12-6.500 16 0-4 6.500-12 6.500-16 0"/><circle cx="12" cy="12" r="2.600"/>'), 1))
    put("media-eject", (outline('<path d="M6 14l6-7.500L18 14zM6 18.500h12"/>'), 1))
    put("folder", (outline('<path d="M3.500 7.500a2 2 0 0 1 2-2h4l2 2.500h7a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/>'), 1))
    put("system-file-manager", (outline('<path d="M3.500 7.500a2 2 0 0 1 2-2h4l2 2.500h7a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/>'), 1))
    put("utilities-terminal", (outline('<rect x="3.500" y="5" width="17" height="14" rx="3"/><path d="M7.500 9.500L10 12l-2.500 2.500M12.500 14.500h4"/>'), 1))
    put("view-paged", (outline('<rect x="3.500" y="6" width="7.500" height="12" rx="2"/><rect x="13" y="6" width="7.500" height="12" rx="2"/>'), 1))
    put("video-joined-displays", (outline('<rect x="2.500" y="6.500" width="9" height="9" rx="2"/><rect x="12.500" y="6.500" width="9" height="9" rx="2"/><path d="M5 19h14"/>'), 1))
    put("view-mirror", (outline('<rect x="3" y="4.500" width="12" height="9" rx="2"/><path d="M18 9h1a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-9a2 2 0 0 1-2-2v-1"/>'), 1))
    put("network-workgroup", (outline('<circle cx="12" cy="12" r="8"/><path d="M4 12h16M12 4c-5.500 5-5.500 11 0 16 5.500-5 5.500-11 0-16"/>'), 1))
    n = write("Iterum", files, "The icons of the approved designs", "Papirus-Dark,Papirus,hicolor")
    for name, colours in SETS.items():
        flat = {}
        for key, names in PROGRAMS.items():
            tint = d["TINT"].get(key, 1)
            for x in names:
                flat[f"{'places' if key == 'trash' else 'apps'}/scalable/{x}.svg"] = program(re.sub(r"#1c7ea8", colours[2], d["APP_ART"][key][2]), "", "", flat=GREY if tint == 5 else colours[tint - 1])
        for x in FOLDERS:
            flat[f"places/scalable/{x}.svg"] = folder(darker(colours[2]), colours[2])
        n += write(f"Iterum-{name}", flat, "Flat, in the colours of a wallpaper", "Iterum,Papirus-Dark,Papirus,hicolor")
    print(f"{n} icons in {OUT}")


if __name__ == "__main__":
    main()
