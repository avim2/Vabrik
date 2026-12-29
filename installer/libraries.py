# The licence texts of the libraries that are built into Vabrik and its phone app, in one page: installer\licences-libraries.txt
# (packed into the setup file, make.py; make_test.py checks that every library of Cargo.lock's build is named there). Works
# offline, from the sources cargo has here. Again after a library came or went:  py -3 installer/libraries.py
import json, os, re, subprocess, sys
DESK = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(DESK, "installer", "licences-libraries.txt")
WHAT = [("Cargo.toml", "x86_64-pc-windows-msvc"), ("cli/Cargo.toml", "x86_64-pc-windows-msvc"), ("Cargo.toml", "x86_64-unknown-linux-gnu"), ("cli/Cargo.toml", "x86_64-unknown-linux-gnu"), ("android/Cargo.toml", "aarch64-linux-android")]
TEXT = re.compile(r"(?i)^(un)?licen[cs]e|^copying|^notice|^copyright")

def crates():
    """name, version, licence, folder of every library that ends up in one of the programs"""
    got = {}; home = os.path.join(os.path.dirname(DESK), "runtime", "rust"); own = os.path.join(home, "cargo", "bin", "cargo.exe"); env = dict(os.environ)
    if os.path.isfile(own): env.update(RUSTUP_HOME=os.path.join(home, "rustup"), CARGO_HOME=os.path.join(home, "cargo"))
    for toml, target in WHAT:
        r = subprocess.run([own if os.path.isfile(own) else "cargo", "metadata", "--offline", "--format-version", "1", "--filter-platform", target, "--manifest-path", os.path.join(DESK, toml)], capture_output=True, env=env)
        if r.returncode: sys.exit("cargo metadata, %s: %s" % (toml, r.stderr.decode("utf-8", "replace")[-600:]))
        m = json.loads(r.stdout); used = {n["id"] for n in m["resolve"]["nodes"]}
        for p in m["packages"]:
            if p["id"] in used and p["source"]: got[p["name"], p["version"]] = (p["license"] or "see its text", os.path.dirname(p["manifest_path"]), ", ".join(p["authors"]), p["repository"] or "")
    return got

def texts(d, choice):
    """the licence files of a library, also of the C sources it carries. Where the owner of the rights leaves the choice, the MIT text is enough"""
    own = sorted(f for f in os.listdir(d) if TEXT.match(f) and os.path.isfile(os.path.join(d, f)))
    if ("OR" in choice.split() or "/" in choice) and "AND" not in choice.split(): own = [f for f in own if "mit" in f.lower()][:1] or own
    all_ = [os.path.join(d, f) for f in own]
    for a in sorted(os.listdir(d)):
        for dp, dn, fn in os.walk(os.path.join(d, a)) if os.path.isdir(os.path.join(d, a)) and a not in ("tests", "examples", "benches") else ():
            if dp[len(d):].count(os.sep) > 4: dn[:] = []; continue
            dn[:] = [x for x in dn if x not in ("tests", "examples", "bindings", "models", "samples")]
            all_ += [os.path.join(dp, f) for f in sorted(fn) if TEXT.match(f) and not f.endswith((".rs", ".py", ".html"))]
    return all_

def read(f): return re.sub(r"[ \t]+\n", "\n", open(f, encoding="utf-8", errors="replace").read().replace("\r", "").strip("\n\ufeff"))

def main():
    c = crates(); said, bare = {}, []
    for (n, v), (l, d, who, at) in sorted(c.items()):
        t = texts(d, l)
        for f in t:
            x = read(f)
            if len(x) > 60: said.setdefault(x, []).append("%s %s" % (n, v))
        if not [f for f in t if len(read(f)) > 60]: bare.append((n, v, l, who, at))
    # a library that names its licence and leaves the text out: the text comes from another one here
    whole = {k: next((x for x in said if re.search(p, x)), None) for k, p in (("Apache-2.0", r"Apache License\s+Version 2.0[\s\S]+END OF TERMS"), ("BSL-1.0", "Boost Software License"), ("Unlicense", "released into the public domain"), ("MIT", "Permission is hereby granted, free of charge"))}
    lines = ["The libraries that are built into Vabrik and its phone app, and their licences.", "Made by installer/libraries.py from the sources of the libraries. %d of them." % len(c), ""]
    lines += ["  %-34s %-12s %s" % (n, v, l) for (n, v), (l, *_) in sorted(c.items())]
    if bare:
        lines += ["", "These name a licence and bring no text of their own; the texts are further down.", ""]
        for n, v, l, who, at in bare:
            k = next((k for k in whole if k in l and whole[k]), None)
            # (BSD's text names its owner: only the text of a sister out of the same source will do)
            sis = None if k else next((read(f) for (m, w), (l2, d2, _, at2) in sorted(c.items()) if at and at2.rstrip("/") == at.rstrip("/") and l2 == l for f in texts(d2, l2) if len(read(f)) > 60), None)
            if sis:
                lines.append("  %-34s %s, with the text of its sister library, %s" % (n + " " + v, l, at)); said[sis].append("%s %s" % (n, v)); continue
            if not k: sys.exit("no licence text for %s %s (%s)" % (n, v, l))
            lines.append("  %-34s %s, by %s %s" % (n + " " + v, k, re.sub(r" *<[^>]*>", "", who) or "its authors", at))
            said[whole[k]].append("%s %s" % (n, v))
    for x, names in sorted(said.items(), key=lambda i: (-len(i[1]), i[1][0])):
        lines += ["", "=" * 100, "\n".join(re.findall(r".{1,150}(?:, |$)", ", ".join(dict.fromkeys(names)))), "=" * 100, "", x]
    open(OUT, "w", encoding="utf-8", newline="\n").write("\n".join(lines) + "\n")
    print("%d libraries, %d texts, %d KB" % (len(c), len(said), os.path.getsize(OUT) // 1024))
if __name__ == "__main__": main()
