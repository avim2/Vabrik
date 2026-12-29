#!/usr/bin/env python3
"""The signed list of a release, which every Vabrik reads before it takes a new version (src\\renew.rs).

  py -3 -X utf8 installer/release.py keys                         once: two key pairs. The private halves go to state\\release, outside git; the public ones are release-key-1.txt and -2.txt here
  py -3 -X utf8 installer/release.py linux "What is new" "..."    the same for out\\Vabrik-update-linux: out\\release-linux.json (make_linux.py wrote its version and checksum beside it)
  py -3 -X utf8 installer/release.py list "What is new" "..."     out\\release.json for out\\Vabrik-update.exe, signed; needs the version in Cargo.toml to be the one in the file

Then the files go to a GitHub release with the tag v<version>. Whoever has a private key can give every Vabrik a program to run: it is never shown, copied or sent anywhere.
"""
import datetime, hashlib, json, os, re, subprocess, sys, tempfile
HERE = os.path.dirname(os.path.abspath(__file__)); DESK = os.path.dirname(HERE); LLM = os.path.dirname(DESK)
KEYS = os.environ.get("OD_RELEASE_KEYS") or os.path.join(LLM, "state", "release"); OUT = os.path.join(HERE, "out")
def die(s): print("STOP:", s); sys.exit(1)
def ps(*a):
    r = subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", os.path.join(HERE, "release.ps1"), *a], capture_output=True, text=True)
    if r.returncode or not re.fullmatch(r"[0-9a-f]{128}", r.stdout.strip()): die("Windows did not do it: " + (r.stderr.strip().splitlines() or ["no reason given"])[0])
    return r.stdout.strip()
def keys():
    if os.path.exists(os.path.join(HERE, "release-key-1.txt")): die("there are keys already. New ones would shut out every Vabrik that is out there.")
    os.makedirs(KEYS, exist_ok=True)
    for n in (1, 2):
        k = ps("-Make", "-Folder", KEYS, "-N", str(n), *(["-Spare"] if n == 2 else []))
        open(os.path.join(HERE, "release-key-%d.txt" % n), "w", newline="\n").write(k + "\n")
def signed(text, n=1):
    f = os.path.join(tempfile.mkdtemp(), "list"); open(f, "wb").write(text.encode())
    try: return json.dumps({"list": text, "signature": ps("-Sign", "-Folder", KEYS, "-N", str(n), "-File", f)}, ensure_ascii=False)
    finally: os.remove(f); os.rmdir(os.path.dirname(f))
def make(says, exe=None, version=None):
    v = version or re.search(r'(?m)^version = "([^"]+)"', open(os.path.join(DESK, "Cargo.toml"), encoding="utf-8").read()).group(1)
    exe = exe or os.path.join(OUT, "Vabrik-update.exe")
    if exe.endswith("-linux"):
        # (it does not run here: what Linux said about this very file stands beside it)
        j = json.load(open(exe + ".json", encoding="utf-8")); inside = j["version"] if j["sha256"] == hashlib.sha256(open(exe, "rb").read()).hexdigest() else "another one"
    else: inside = subprocess.run([exe, "--version"], capture_output=True, text=True, timeout=60).stdout.strip()
    if inside != v: die("the file is version %s, not %s" % (inside or "unknown", v))
    if not re.fullmatch(r"\d+\.\d+\.\d+", v): die("a version is three numbers: %s" % v)
    if not says or len(says) > 6 or any(len(s) > 160 for s in says): die("one to six lines of at most 160 letters say what is new")
    b = open(exe, "rb").read()
    return json.dumps({"program": "Vabrik", "version": v, "date": datetime.date.today().isoformat(), "says": says, "update": {"bytes": len(b), "sha256": hashlib.sha256(b).hexdigest()}}, ensure_ascii=False)
def main():
    a = sys.argv[1:]
    if a[:1] == ["keys"]: keys(); print("two keys made; the spare is %s: keep a copy away from this PC, then delete it here" % os.path.join(KEYS, "spare-key.txt"))
    elif a[:1] == ["list"]:
        t = make(a[1:]); open(os.path.join(OUT, "release.json"), "w", encoding="utf-8", newline="\n").write(signed(t)); print(t)
    elif a[:1] == ["linux"]:
        t = make(a[1:], os.path.join(OUT, "Vabrik-update-linux")); open(os.path.join(OUT, "release-linux.json"), "w", encoding="utf-8", newline="\n").write(signed(t)); print(t)
    else: sys.exit(__doc__)
if __name__ == "__main__": main()
