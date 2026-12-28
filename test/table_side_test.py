# What lies beside a SQLite file (src/toolbox/table.py: copied, roll_back, take_in): worked in exactly as SQLite does it, and no name in it
# is ever used. Made-up files only; everything happens in a folder of its own.
#   runtime\python\python.exe -u -X utf8 test/table_side_test.py real 0|1|2|3 (one size of pages each)
#   ... cut|forged [how many] [seed]
import hashlib
import importlib.util
import os
import random
import shutil
import sqlite3
import struct
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("table", os.path.join(HERE, "..", "src", "toolbox", "table.py"))
T = importlib.util.module_from_spec(spec)
spec.loader.exec_module(T)
D = tempfile.mkdtemp(prefix="od-side-")
WS, TMP, REF, ELSE = (os.path.join(D, x) for x in ("ws", "tmp", "ref", "elsewhere"))
[os.makedirs(x) for x in (WS, REF, ELSE)]
PART = sys.argv[1] if len(sys.argv) > 1 else "real"
MANY = int(sys.argv[2]) if len(sys.argv) > 2 else 400
rnd = random.Random(int(sys.argv[3]) if len(sys.argv) > 3 else 5)
ROWS = 600 if PART == "real" else 120
done = failed = 0


def check(what, ok, more=""):
    global done, failed
    done += 1
    if not ok:
        failed += 1
        print("FAIL", what, "::", str(more)[:600])


def read(p):
    with open(p, "rb") as f:
        return f.read()


def write(p, b):
    with open(p, "wb") as f:
        f.write(b)


def ours(db, sides):
    """the copy as ask_table makes it, or the words it says instead"""
    for e in ("", "-journal", "-wal"):
        if os.path.exists(os.path.join(WS, "a.db" + e)):
            os.remove(os.path.join(WS, "a.db" + e))
    write(os.path.join(WS, "a.db"), db)
    for e, b in sides.items():
        write(os.path.join(WS, "a.db" + e), b)
    T.END[0] = T.time.monotonic() + 60
    try:
        return read(T.copied(os.path.join(WS, "a.db"), list(sides), "a.db", TMP, 0))
    except T.Told as e:
        return str(e)


def sqlites(db, sides):
    """the same by SQLite itself, or its error"""
    shutil.rmtree(REF)
    os.makedirs(REF)
    p = os.path.join(REF, "a.db")
    write(p, db)
    for e, b in sides.items():
        write(p + e, b)
    c = sqlite3.connect(p, isolation_level=None)
    try:
        c.execute("SELECT count(*) FROM sqlite_schema").fetchall()
        if "-wal" in sides:
            c.execute("PRAGMA wal_checkpoint(TRUNCATE)").fetchall()
    except sqlite3.Error as e:
        # (damage inside a page is found after the work is done)
        if "malformed" not in str(e) and "not a database" not in str(e):
            return str(e)
    finally:
        c.close()
    return read(p)


def left_open(page, how, sync, wal):
    """a database in the middle of a change, as another program has it open: the file and what lies beside it, at several moments"""
    p = os.path.join(REF, "live.db")
    for e in ("", "-journal", "-wal", "-shm"):
        if os.path.exists(p + e):
            os.remove(p + e)
    c = sqlite3.connect(p, isolation_level=None)
    c.execute("PRAGMA page_size=%d" % page)
    c.execute("PRAGMA journal_mode=%s" % ("WAL" if wal else how))
    c.execute("PRAGMA synchronous=%s" % sync)
    # (small, so that parts of the change are written before it ends)
    c.execute("PRAGMA cache_size=%d" % (6 if sync == "OFF" else 60))
    c.execute("PRAGMA wal_autocheckpoint=0")
    c.execute("CREATE TABLE t(a INTEGER PRIMARY KEY, b, c)")
    c.executemany("INSERT INTO t(b,c) VALUES(?,?)", [("x" * rnd.randrange(300), i) for i in range(ROWS)])
    c.execute("CREATE INDEX i ON t(b)")
    out = []

    def now():
        s = {e: read(p + e) for e in ("-journal", "-wal") if os.path.exists(p + e) and os.path.getsize(p + e)}
        out.append((read(p), s))
    for turn in range(3):
        if wal and turn == 1:
            c.execute("PRAGMA wal_checkpoint(PASSIVE)").fetchall()
        c.execute("BEGIN")
        c.executemany("UPDATE t SET b=?, c=c+1 WHERE a=?", [("y" * rnd.randrange(400), rnd.randrange(ROWS)) for _ in range(ROWS // 2)])
        now()
        c.execute("SAVEPOINT s")
        c.execute("DELETE FROM t WHERE a%3=0")
        c.executemany("INSERT INTO t(b,c) VALUES(?,?)", [("z" * rnd.randrange(900), i) for i in range(ROWS // 2)])
        now()
        c.execute("COMMIT" if turn != 1 else "ROLLBACK")
        now()
    c.close()
    return out


# ---------------------------------------------------------------- real ones: the same bytes as SQLite's own work
same = with_side = worked = 0
real = []
for page in (512, 1024, 4096, 65536)[MANY % 4:][:1] if PART == "real" else (512, 1024, 4096):
    for how, sync, wal in (("DELETE", "FULL", 0), ("DELETE", "OFF", 0), ("PERSIST", "NORMAL", 0), ("TRUNCATE", "FULL", 0), ("", "NORMAL", 1), ("", "OFF", 1)):
        for db, sides in left_open(page, how, sync, wal):
            if not sides:
                continue
            with_side += 1
            real.append((db, sides, page))
            if PART != "real":
                continue
            a, b = ours(db, sides), sqlites(db, sides)
            worked += a != db
            same += a == b
            if a != b:
                print("  differs:", page, how, sync, wal, len(db), {k: len(v) for k, v in sides.items()}, a if isinstance(a, str) else len(a), b if isinstance(b, str) else len(b))
if PART == "real":
    check("left-over files of real programs: the same as SQLite makes of them", same == with_side and with_side > 20 and worked > 10, (same, with_side, worked))

# ---------------------------------------------------------------- the same ones cut off or damaged
same = n = 0
odd = []
for _ in range(MANY if PART == "cut" else 0):
    db, sides, page = rnd.choice(real)
    sides = {k: bytearray(v) for k, v in sides.items()}
    e = rnd.choice(list(sides))
    b = sides[e]
    if rnd.random() < 0.5:
        del b[rnd.randrange(1, len(b)):]
    for _ in range(rnd.randrange(3)):
        # (not at the first bytes with the sizes: SQLite takes a wrong size as it is, here it is refused)
        if len(b) > 40:
            b[rnd.randrange(28 if e == "-journal" else 0, len(b))] ^= 1 << rnd.randrange(8)
    sides = {k: bytes(v) for k, v in sides.items() if v}
    if not sides:
        continue
    n += 1
    a, b = ours(db, sides), sqlites(db, sides)
    if a == b or isinstance(a, str) and isinstance(b, str):
        same += 1
    else:
        odd.append((page, {k: len(v) for k, v in sides.items()}, a if isinstance(a, str) else len(a), b if isinstance(b, str) else len(b)))
# (a journal that was cut off within its first bytes: SQLite only looks at one that has a whole sector)
for few in (1, 8, 27, 28, 29, 100, 511, 512, 513, 1000) if PART == "cut" else ():
    db, sides, page = next(r for r in real if "-journal" in r[1] and len(r[0]) != int.from_bytes(r[1]["-journal"][16:20], "big") * r[2])
    j = {"-journal": sides["-journal"][:few]}
    check("a journal of %d bytes" % few, ours(db, j) == sqlites(db, j), (len(ours(db, j)), len(sqlites(db, j)), len(db)))
if PART == "cut":
    print("cut off or damaged: %d, the same: %d" % (n, same))
    check("cut off and damaged ones: the same as SQLite makes of them", same == n and n > MANY // 2, (same, n, odd[:4]))

# ---------------------------------------------------------------- forged ones: no file but the copy is touched
VICTIMS = ["thesis.docx", "child-journal", "x.db-journal", "a.db-journal"]


def tree():
    """every file outside the scratch folder, with its content and time"""
    out = {}
    for at, dirs, files in os.walk(D):
        if os.path.normcase(at).startswith(os.path.normcase(TMP)):
            continue
        for f in files:
            p = os.path.join(at, f)
            s = os.stat(p)
            out[p] = (s.st_size, s.st_mtime_ns, hashlib.sha256(read(p)).hexdigest())
        out[at] = sorted(dirs)
    return out


touched, watching = [], [False]


def watch(event, args):
    """what Python itself opens for writing, deletes, renames or makes outside the scratch folder"""
    if not watching[0]:
        return
    p = None
    if event == "open" and isinstance(args[0], str) and (args[2] or 0) & (os.O_WRONLY | os.O_RDWR | os.O_CREAT | os.O_TRUNC):
        p = args[0]
    elif event in ("os.remove", "os.rename", "os.mkdir", "os.rmdir", "os.truncate", "os.link", "os.symlink", "os.utime", "os.chmod", "subprocess.Popen", "os.system", "socket.connect"):
        p = str(args[0])
    if p is not None and not os.path.normcase(os.path.abspath(p)).startswith(os.path.normcase(TMP)):
        touched.append((event, p))


sys.addaudithook(watch)
real_attach, uris = T.sqlite3.connect, []


class Con(sqlite3.Connection):
    def execute(self, sql, *a):
        if sql.startswith("ATTACH"):
            uris.append(a[0][0])
        return super().execute(sql, *a)


T.sqlite3 = type("S", (), {k: getattr(sqlite3, k) for k in dir(sqlite3)})
T.sqlite3.connect = staticmethod(lambda *a, **k: sqlite3.connect(*a, factory=Con, **k))


def names():
    v = os.path.join(ELSE, rnd.choice(VICTIMS))
    return rnd.choice([v, v.replace("\\", "/"), "..\\elsewhere\\" + os.path.basename(v), "../elsewhere/" + os.path.basename(v), "\\\\?\\" + v, "\\\\localhost\\" + v.replace(":", "$", 1), "file:///" + v.replace("\\", "/"),
                       os.path.join(WS, "a.db"), os.path.join(WS, "a.db-journal"), "a.db", v + "\0" + v, v + "::$DATA", "x" * rnd.randrange(1, 600)]).encode()


def end_of(name, honest=True):
    return struct.pack(">I", 0x40000000 // 4096 + 1) + name + struct.pack(">II", len(name) if honest else rnd.getrandbits(32), sum(name) & 0xFFFFFFFF) + T.JOURNAL


def forged(db, page):
    """a journal, a -wal or both, with names of other files and sizes that mean harm"""
    far = lambda: rnd.choice([0, 1, 2, len(db) // page, 0xFFFFFFFF, 0x7FFFFFFF, 0x40000000 // page + 1, rnd.getrandbits(32), 100_000, 200_000])
    sides = {}
    if rnd.random() < 0.8:
        sector = rnd.choice([512, 512, 512, 4096, 32, 0, 3, 65536, 0xFFFFFFFF])
        size = rnd.choice([page, page, page, 0, 512, 65536, 1, 0xFFFFFFFF, 131072])
        seed = rnd.getrandbits(32)
        j = T.JOURNAL + struct.pack(">5I", rnd.choice([0, 1, 5, 0xFFFFFFFF, far()]), seed, rnd.choice([len(db) // page, far()]), sector, size)
        j = j.ljust(min(sector, 65536) or 512, b"\0")
        for _ in range(rnd.randrange(4)):
            d = rnd.randbytes(page)
            j += struct.pack(">I", rnd.choice([1, 2, far()])) + d + struct.pack(">I", (seed + sum(d[page - 200:0:-200])) & 0xFFFFFFFF)
        if rnd.random() < 0.8:
            j += (b"\0" * (-len(j) % 512) if rnd.random() < 0.5 else b"") + end_of(names(), rnd.random() < 0.9)
        if rnd.random() < 0.15:
            j += rnd.randbytes(rnd.randrange(1, 9))
        sides["-journal"] = j
    if not sides or rnd.random() < 0.3:
        magic = rnd.choice([0x377F0682, 0x377F0683])
        order = ">" if magic & 1 else "<"
        size = rnd.choice([page, page, page, 512, 65536, 3])
        w = struct.pack(">6I", magic, rnd.choice([3007000, 3007000, 3007001]), size, 0, 1, 2)
        a, b = T.added(order, w, 0, 0)
        w += struct.pack(">2I", a, b)
        for _ in range(rnd.randrange(1, 4)):
            h, d = struct.pack(">2I", rnd.choice([1, 2, far()]), far()), (db[:100] + rnd.randbytes(size))[:size - size % 8]
            a, b = T.added(order, d, *T.added(order, h, a, b))
            w += h + struct.pack(">4I", 1, 2, a, b) + d
        sides["-wal"] = w + (end_of(names()) if rnd.random() < 0.3 else b"")
    return sides


for v in VICTIMS:
    write(os.path.join(ELSE, v), b"the owner's own work")
# (one that is a super-journal itself and names further files, as SQLite reads it before it deletes)
write(os.path.join(ELSE, "child-journal"), os.path.join(ELSE, "thesis.docx").encode() + b"\0")
bases = [(db, page) for db, _, page in real if page in (512, 1024, 4096)]
largest = bad = told = answered = 0
for k in range(MANY if PART == "forged" else 0):
    db, page = bases[k % len(bases)]
    if k % 4 == 0:
        db = db[:18] + b"\2\2" + db[20:]
    for f in os.listdir(WS):
        os.remove(os.path.join(WS, f))
    write(os.path.join(WS, "a.db"), db)
    for e, b in forged(db, page).items():
        write(os.path.join(WS, "a.db" + e), b)
    before = tree()
    watching[0] = True
    r = T.main({"files": [{"path": os.path.join(WS, "a.db"), "name": "a.db"}], "sql": "" if k % 2 else "SELECT count(*) FROM t", "room": 3000, "secs": 20, "tmp": TMP})
    watching[0] = False
    told += "several files at once" in r["text"]
    answered += r["ok"]
    if os.path.isdir(TMP):
        largest = max([largest] + [os.path.getsize(os.path.join(TMP, f)) for f in os.listdir(TMP)])
        shutil.rmtree(TMP)
    if tree() != before:
        bad += 1
        print("  touched:", k, r["text"][:100])
        for v in VICTIMS:
            write(os.path.join(ELSE, v), b"the owner's own work")
if PART == "forged":
    print("forged: %d, refused for a second file's name: %d, answered: %d, largest copy: %d MB" % (MANY, told, answered, largest >> 20))
    check("forged ones: no file outside the scratch folder was touched", not bad and not touched and told > MANY // 10, (bad, touched[:3], told))
    check("... and SQLite was only ever given files to read", uris and all(u.split("?")[-1] in ("mode=ro", "mode=ro&immutable=1") for u in uris), set(u.split("?")[-1] for u in uris))
    check("... and with something beside it, only the copy", all("/tmp/copy" in u for u in uris), uris[:2])
    check("... and none of them made the copy large", largest <= T.COPY_MOST, largest)

shutil.rmtree(D, ignore_errors=True)
print("ALL PASS" if not failed else "%d FAILED" % failed, "(%d checks)" % done)
sys.exit(1 if failed else 0)
