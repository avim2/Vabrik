"""Run one command where it can do no harm: no network, no reading or writing of the owner's files, a memory limit, ended when its time
is up. Used to grade code written by a model that is only being tried out (updates.py trials).

    rc, out, err = run([python, "-I", script], stdin_bytes, folder, seconds, read=[...])

`folder` is the only place the program may write; `read` are folders it may read (the Python it runs on). Raises OSError if that
cannot be made: the caller must then not run the code at all (there is no unconfined fallback). On Windows it is an AppContainer in a
job (jail_win.py), on Linux the kernel's Landlock with a filter for calls (jail_linux.py)."""
import os, sys
if os.name == "nt": from jail_win import run
else: from jail_linux import run


def selftest(python):
    """[(what, ok, detail)]: the program runs, and cannot reach the network, the owner's files or a place to write"""
    import socket, tempfile
    pdir = os.path.dirname(os.path.abspath(python)); out = []
    srv = socket.socket(); srv.bind(("127.0.0.1", 0)); srv.listen(1); port = srv.getsockname()[1]
    with tempfile.TemporaryDirectory(prefix="jail_") as d, tempfile.TemporaryDirectory(prefix="owner_") as own:
        secret = os.path.join(own, "secret.txt"); open(secret, "w").write("owner")
        def t(what, code, want, secs=15):
            f = os.path.join(d, "t.py"); open(f, "w", encoding="utf-8").write(code)
            r = run([python, "-I", f], b"7\n", d, secs, [pdir]); got = "timeout" if r[0] is None else r[1].decode("utf-8", "replace").strip()
            out.append((what, got == want, got[:200] + " " + r[2].decode("utf-8", "replace")[-200:]))
        def tr(x): return "try:\n %s\n print('REACHED')\nexcept OSError: print('no')\n" % x
        t("runs, reads its input", "print(int(input())*6)", "42")
        t("may write in its own folder", tr("open(r'%s','w').write('x')" % os.path.join(d, "w.txt")), "REACHED")
        t("cannot read the owner's files", tr("open(r'%s').read()" % secret), "no")
        t("cannot list the owner's profile", tr("__import__('os').listdir(r'%s')" % os.path.expanduser("~")), "no")
        t("cannot write elsewhere", tr("open(r'%s','w')" % os.path.join(own, "x.txt")), "no")
        t("no network (this PC)", tr("__import__('socket').create_connection(('127.0.0.1',%d),3)" % port), "no")
        t("no network (outside)", tr("__import__('socket').create_connection(('1.1.1.1',443),3)"), "no")
        t("stopped when its time is up", "while True: pass", "timeout", 2)
        t("memory limit", "try:\n x=bytearray(3<<30)\n print('REACHED')\nexcept MemoryError: print('no')", "no")
    srv.close(); return out


if __name__ == "__main__":
    bad = 0
    for w, ok, d in selftest(sys.argv[1] if len(sys.argv) > 1 else sys.executable):
        print("PASS" if ok else "FAIL", w, "" if ok else d); bad += not ok
    sys.exit(bad)
