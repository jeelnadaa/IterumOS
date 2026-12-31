# SPDX-License-Identifier: GPL-3.0-or-later
"""SPEC section 10: nothing from outside gets in, unless a door is open for it.

The rules of `iter firewall` are given to a real kernel, in a network of their own: a "PC" and a
"stranger" joined by a virtual cable. The network of this machine isn't touched.

Run on Linux as root:  python3 tests/system/test_firewall.py FOLDER_WITH_PROGRAMS
"""
import os
import socket
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

failed = []


def check(ok, what, more=""):
    print(f"{'ok  ' if ok else 'FAIL'} {what}" + (f"  ({more})" if more and not ok else ""), flush=True)
    if not ok:
        failed.append(what)


def run(*command, text=None):
    return subprocess.run(command, input=text, capture_output=True, text=True)


def must(*command):
    r = run(*command)
    assert r.returncode == 0, f"{command}: {r.stderr}"


def listen(kind, port, family):
    s = socket.socket(family, kind)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind(("::" if family == socket.AF_INET6 else "0.0.0.0", port))
    got = []
    if kind == socket.SOCK_STREAM:
        s.listen()

        def serve():
            while True:
                c, _ = s.accept()
                c.sendall(b"hello")
                c.close()
    else:
        def serve():
            while True:
                data, who = s.recvfrom(100)
                got.append(data)
                s.sendto(b"hello", who)
    threading.Thread(target=serve, daemon=True).start()


ASK = """import socket, sys
kind, host, port = sys.argv[1:]
f = socket.AF_INET6 if ":" in host else socket.AF_INET
s = socket.socket(f, socket.SOCK_STREAM if kind == "tcp" else socket.SOCK_DGRAM)
s.settimeout(1)
s.connect((host, int(port)))
if kind == "udp": s.send(b"x")
print(s.recv(10).decode())
"""


def stranger(kind, port, host="10.77.0.1"):
    return run("ip", "netns", "exec", "stranger", sys.executable, "-c", ASK, kind, host, str(port)).stdout.strip() == "hello"


def inside(iter_):
    must("ip", "link", "set", "lo", "up")
    # A name for the second network needs a place that only exists here.
    os.makedirs("/run/netns", exist_ok=True)
    must("mount", "-t", "tmpfs", "tmpfs", "/run/netns")
    must("ip", "netns", "add", "stranger")
    must("ip", "link", "add", "pc", "type", "veth", "peer", "name", "out", "netns", "stranger")
    for prefix, name, n in (([], "pc", 1), (["ip", "netns", "exec", "stranger"], "out", 2)):
        must(*prefix, "ip", "addr", "add", f"10.77.0.{n}/24", "dev", name)
        must(*prefix, "ip", "addr", "add", f"fd77::{n}/64", "dev", name, "nodad")
        must(*prefix, "ip", "link", "set", name, "up")
    root = Path(tempfile.mkdtemp(prefix="iterum-firewall-"))
    for port in (2222, 8080):
        listen(socket.SOCK_STREAM, port, socket.AF_INET)
        listen(socket.SOCK_DGRAM, port, socket.AF_INET)
    listen(socket.SOCK_STREAM, 2223, socket.AF_INET6)

    def load(*doors):
        """What `iter firewall load` gives to the kernel, with these doors in the file."""
        (root / "etc/iterum").mkdir(parents=True, exist_ok=True)
        (root / "etc/iterum/firewall").write_text("".join(f"{d}\n" for d in doors))
        must("mount", "--bind", str(root / "etc/iterum"), "/etc/iterum")
        r = run(iter_, "firewall", "load")
        run("umount", "/etc/iterum")
        assert r.returncode == 0, r.stderr

    os.makedirs("/etc/iterum", exist_ok=True)
    check(stranger("tcp", 2222) and stranger("udp", 2222), "without a firewall a stranger gets in")
    load()
    check(not stranger("tcp", 2222) and not stranger("udp", 2222), "with it nobody does")
    check(not stranger("tcp", 2223, "fd77::1"), "over IPv6 neither")
    check(run("ip", "netns", "exec", "stranger", "ping", "-c1", "-W1", "10.77.0.1").returncode == 0 or not Path("/usr/bin/ping").exists(), "but the PC answers that it is there")
    with socket.create_connection(("127.0.0.1", 2222), 1) as s:
        check(s.recv(9) == b"hello", "programs on the PC still reach each other")
    server = subprocess.Popen(["ip", "netns", "exec", "stranger", sys.executable, "-c", "import socket; s=socket.create_server(('10.77.0.2',9000)); print('up',flush=True); c,_=s.accept(); c.sendall(b'page'); c.close()"], stdout=subprocess.PIPE, text=True)
    server.stdout.readline()
    with socket.create_connection(("10.77.0.2", 9000), 2) as s:
        check(s.recv(9) == b"page", "and what the PC asks for is answered")
    server.wait(5)
    load("2222/tcp")
    check(stranger("tcp", 2222), "an open door lets in")
    check(not stranger("udp", 2222) and not stranger("tcp", 8080), "but only that one")
    load("8000-8100")
    check(stranger("tcp", 8080) and stranger("udp", 8080) and not stranger("tcp", 2222), "several ports at once, and the old one is closed again")
    load("nonsense } accept", "2222/tcp")
    check(stranger("tcp", 2222) and not stranger("tcp", 8080), "a damaged line opens nothing")
    print(f"Failed: {failed}" if failed else "All passed.")
    return bool(failed)


if __name__ == "__main__":
    if len(sys.argv) > 2:
        sys.exit(inside(sys.argv[2]))
    sys.exit(subprocess.run(["unshare", "--net", "--mount", "--propagation", "private", sys.executable, __file__, "--inside", str(Path(sys.argv[1]).resolve() / "iter")]).returncode)
