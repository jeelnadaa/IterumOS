# SPDX-License-Identifier: GPL-3.0-or-later
"""A print service of its own and a printer in software, both real parts of CUPS.

`ippeveprinter` behaves like a printer of today: it needs no driver, takes pages, and keeps them as files.
"""
import shutil
import socket
import subprocess
import tempfile
import time
from pathlib import Path


class PrintService:
    def __init__(self):
        d = self.folder = Path(tempfile.mkdtemp(prefix="iterum-print-"))
        for name in ("root", "spool", "cache", "state", "log", "pages"):
            (d / name).mkdir()
        # The service gives up its rights for the work itself.
        subprocess.run(["chmod", "-R", "a+rwx", str(d)], check=True)
        (d / "cupsd.conf").write_text(f"LogLevel warn\nListen {d}/cups.sock\nBrowsing No\nWebInterface No\n<Location />\nOrder allow,deny\n</Location>\n<Policy default>\n<Limit All>\nOrder deny,allow\n</Limit>\n</Policy>\n")
        (d / "cups-files.conf").write_text(f"ServerRoot {d}/root\nRequestRoot {d}/spool\nCacheDir {d}/cache\nStateDir {d}/state\nAccessLog {d}/log/access\nErrorLog {d}/log/error\nPageLog {d}/log/page\nSystemGroup root\n")
        self.log = open(d / "log/printer", "w")
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            self.port = s.getsockname()[1]
        self.address = f"ipp://127.0.0.1:{self.port}/ipp/print"
        # Root's choice of a standard printer goes to the folder of the service, not to the home folder.
        self.env = {"CUPS_SERVER": f"{d}/cups.sock", "CUPS_SERVERROOT": f"{d}/root"}
        self.service = subprocess.Popen(["cupsd", "-f", "-c", str(d / "cupsd.conf"), "-s", str(d / "cups-files.conf")], stdout=self.log, stderr=self.log)
        self.printer = subprocess.Popen(["ippeveprinter", "-r", "off", "-p", str(self.port), "-d", str(d / "pages"), "-k", "-M", "Acme", "-m", "Laser 9", "Office"], stdout=self.log, stderr=self.log)
        end = time.monotonic() + 10
        while time.monotonic() < end:
            try:
                socket.create_connection(("127.0.0.1", self.port), 0.3).close()
                if (d / "cups.sock").exists():
                    return
            except OSError:
                pass
            time.sleep(0.1)
        raise RuntimeError("the print service didn't start: " + (d / "log/printer").read_text()[-600:])

    def pages(self):
        """What came out of the printer."""
        return [p for p in (self.folder / "pages").iterdir() if p.stat().st_size > 1000]

    def __enter__(self):
        return self

    def __exit__(self, *_):
        for p in (self.printer, self.service):
            p.terminate()
            try:
                p.wait(5)
            except subprocess.TimeoutExpired:
                p.kill()
        self.log.close()
        shutil.rmtree(self.folder, ignore_errors=True)
