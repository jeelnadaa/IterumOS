# SPDX-License-Identifier: GPL-3.0-or-later
"""SPEC 2.9, sharing: a real Samba with our configuration, and somebody who tries to get in.

Run on Linux as root:  python3 tests/system/test_share.py FOLDER_WITH_PROGRAMS
"""
import json
import os
import pwd
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

BIN = Path(sys.argv[1])
PORT = "4450"
failed = []


def check(good, what, more=""):
    print(("ok   " if good else "FAIL ") + what + ("" if good else f"  ({more})"), flush=True)
    if not good:
        failed.append(what)


def main():
    folder = Path(tempfile.mkdtemp(prefix="iterum-share-", dir="/var/tmp"))
    folder.chmod(0o755)
    # Somebody who exists on every Linux, so that no account has to be made for this.
    who = "nobody"
    user = pwd.getpwnam(who)
    shared, closed = folder / "For all", folder / "Look only"
    for f in (shared, closed):
        f.mkdir()
        (f / "letter.txt").write_text("hello")
        for p in (f, f / "letter.txt"):
            os.chown(p, user.pw_uid, user.pw_gid)
    (folder / "secret.txt").write_text("not for others")
    (shared / "way-out").symlink_to(folder)
    root = folder / "root"
    (root / "etc/iterum").mkdir(parents=True)
    (root / "etc/iterum/shares.json").write_text(json.dumps({"folders": [
        {"name": "For all", "folder": str(shared), "write": True, "who": who},
        {"name": "Look", "folder": str(closed), "write": False, "who": who}]}))
    text = subprocess.run([BIN / "iter", "share", "config"], env={**os.environ, "ITERUM_ROOT": str(root)}, capture_output=True, text=True, check=True).stdout
    # Only where it listens and where it keeps its things is different from the real one.
    state = folder / "state"
    state.mkdir()
    own = "".join(f"{k} = {state}\n" for k in ("private dir", "lock directory", "state directory", "cache directory", "pid directory", "ncalrpc dir"))
    conf = folder / "smb.conf"
    conf.write_text(text.replace("smb ports = 445\n", f"smb ports = {PORT}\ninterfaces = lo\nbind interfaces only = yes\nlog level = 3\n{own}").replace("logging = systemd", f"log file = {folder}/log"))
    r = subprocess.run(["testparm", "-s", str(conf)], capture_output=True, text=True)
    check(r.returncode == 0 and "Unknown parameter" not in r.stderr and "Invalid" not in r.stderr, "Samba understands the whole file", r.stderr)
    subprocess.run(["smbpasswd", "-c", str(conf), "-s", "-a", who], input="for others\nfor others\n", text=True, check=True, capture_output=True)
    # When it ends, it ends everything that was started together with it. That would be this test, too.
    # It also ends when its input is a pipe that somebody closed.
    server = subprocess.Popen(["smbd", "--foreground", "--no-process-group", f"--configfile={conf}"], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, start_new_session=True)

    def go(share, command, password="for others", *more):
        args = ["smbclient", f"//127.0.0.1/{share}", "-p", PORT, "-U", f"{who}%{password}", *more, "-c", command]
        r = subprocess.run(args, capture_output=True, text=True, timeout=30, cwd=folder)
        return r.returncode, r.stdout + r.stderr
    try:
        for _ in range(50):
            if go("Look", "ls")[0] == 0:
                break
            time.sleep(0.2)
        code, said = go("Look", "ls")
        if server.poll() is not None or "CONNECTION_REFUSED" in said:
            # Without a server nobody gets in, and the checks below would say that all is well.
            log = (folder / "log").read_text()[-3000:] if (folder / "log").exists() else "no log"
            check(False, "the server runs", f"ended with {server.poll()}\n{said}\n{log}\n{server.stdout.read() if server.poll() is not None else ''}")
            return
        check(code == 0 and "letter.txt" in said, "with name and password the files are there", said)
        check("NT_STATUS" in go("Look", "ls", "wrong")[1], "not with a wrong password", go("Look", "ls", "wrong"))
        r = subprocess.run(["smbclient", "-L", "127.0.0.1", "-p", PORT, "-N"], capture_output=True, text=True, timeout=30)
        check("For all" not in r.stdout, "without a password not even the names of the folders", r.stdout + r.stderr)
        (folder / "new.txt").write_text("from outside")
        code, said = go("For all", "put new.txt")
        check((shared / "new.txt").exists() and (shared / "new.txt").read_text() == "from outside", "where others may change things, they can", said)
        code, said = go("Look", "put new.txt")
        check(not (closed / "new.txt").exists() and "NT_STATUS" in said, "and nowhere else", said)
        code, said = go("For all", "cd way-out; get secret.txt stolen.txt")
        check(not (folder / "stolen.txt").exists(), "a link doesn't lead out of the folder", said)
        check("NT_STATUS" in go("Look", "ls", "for others", "--option=client max protocol=NT1", "--option=client min protocol=NT1")[1] or go("Look", "ls", "for others", "-m", "NT1")[0] != 0, "the old, unsafe way is closed")
    finally:
        server.terminate()
        server.wait(10)
        shutil.rmtree(folder, ignore_errors=True)
        print("All passed." if not failed else f"{len(failed)} failed")
        sys.exit(bool(failed))


if __name__ == "__main__":
    main()
