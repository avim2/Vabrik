#!/usr/bin/env python3
"""Packs the game kit for Godot (gamekit\\) into out\\vabrik-game-kit-<n>.zip, and writes its checksum and size into updates\\gamekit.py, which fetches it.

  py -3 -X utf8 installer/gamekit.py           pack it
  py -3 -X utf8 installer/gamekit.py check     does the list name what would be packed now?

The same files give the same zip, whoever packs them (so nothing in it is packed smaller: that comes out differently from one Python to the next). It goes to the GitHub release that the address in updates\\gamekit.py names, never into the setup file.
A changed kit that is already out there needs a new number and address: a Vabrik from before still asks for the old one."""
import hashlib, io, os, re, sys, zipfile
HERE = os.path.dirname(os.path.abspath(__file__)); DESK = os.path.dirname(HERE); KIT = os.path.join(DESK, "gamekit"); LIST = os.path.join(DESK, "updates", "gamekit.py")
SKIP = {"blood_gen", ".godot", "__pycache__", ".toolchain"}
def files():
    for r, ds, fs in os.walk(KIT):
        ds[:] = sorted(d for d in ds if d not in SKIP)
        for f in sorted(fs):
            if not re.search(r"\.(dll|lib|exp|pyc|log|tmp)$|^~", f): yield os.path.relpath(os.path.join(r, f), KIT).replace("\\", "/")
def packed():
    b = io.BytesIO()
    with zipfile.ZipFile(b, "w") as z:
        for f in sorted(files()):
            d = open(os.path.join(KIT, f), "rb").read()
            # (git may have changed the ends of the lines: bash wants \n, cmd.exe \r\n)
            if not f.endswith(".gz"): d = d.replace(b"\r\n", b"\n").replace(b"\n", b"\r\n" if f.endswith(".cmd") else b"\n")
            i = zipfile.ZipInfo(f, (1980, 1, 1, 0, 0, 0)); i.create_system = 0; z.writestr(i, d)
    return b.getvalue()
def main():
    b = packed(); sha = hashlib.sha256(b).hexdigest(); t = open(LIST, encoding="utf-8").read(); m = re.search(r'(vabrik-game-kit-(\d+)\.zip",\s*")([0-9a-f]{64})(", )(\d+)', t)
    if sys.argv[1:] == ["check"]:
        ok = (m[3], int(m[5])) == (sha, len(b)); print("game kit: %s" % ("the list names this one" if ok else "CHANGED: pack it again")); return not ok
    out = os.path.join(HERE, "out", "vabrik-game-kit-%s.zip" % m[2]); os.makedirs(os.path.dirname(out), exist_ok=True); open(out, "wb").write(b)
    open(LIST, "w", encoding="utf-8", newline="\n").write(t[:m.start(3)] + sha + m[4] + str(len(b)) + t[m.end(5):]); print("%s: %d files, %d bytes, %s" % (out, len(list(files())), len(b), sha)); return 0
if __name__ == "__main__": sys.exit(main())
