"""From a project's Blood files to the generated folder."""
import os
import re

from . import api as api_module
from . import emit_core, scan, tools
from .emit_api import Emitter
from .emit_glue import Glue, waits

GENERATED = "blood_gen"
RUNTIME_FILES = ("bgd_shim.c", "bgd_table.h", "bgd_godot.h", "bgd_await.h")
# Where Blood's runtime keeps its cache of free memory in a thread's data, by Blood's version; see native/bgd_await.h.
CACHES = {"0.0.25": "8, 16, 24, 320, 328"}
MARK = "// Written by `bgd gen` for %s. Changes here are lost.\n"


def sources(root):
    """The user's Blood files, in a fixed order."""
    out = []
    for folder, dirs, files in os.walk(root):
        dirs[:] = sorted(d for d in dirs if not d.startswith(".") and d != GENERATED
                         and not os.path.exists(os.path.join(folder, d, "project.godot")))
        out += [os.path.join(folder, f) for f in sorted(files) if f.endswith(".blood") and f not in ("package.blood", "workspace.blood")]
    return out


def read(path):
    with open(path, encoding="utf-8-sig") as f:
        return f.read()


def write(path, text):
    """Writes only what changed, so that builds stay fast."""
    try:
        with open(path, encoding="utf-8", newline="") as f:
            if f.read() == text:
                return False
    except OSError:
        pass
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)
    return True


class Result:
    pass


def generate(root, full=True, api=None):
    api = api or api_module.load()
    files = []
    for path in sources(root):
        shown = os.path.relpath(path, root).replace("\\", "/")
        text = read(path)
        files += scan.parse(text, shown)
    namespace = find_namespace(files)
    inside = [f for f in files if f.ns == namespace]
    names = set().union(*(f.names for f in files)) if files else set()
    types = [s.name for f in inside for s in f.structs] + [x.name for f in inside for x in f.enums] + [n for f in inside for n in f.others]
    emitter = Emitter(api, names, {t.split(".")[0] for t in types}, full)
    glue = Glue(api, inside, emitter, namespace, files)
    glue_text = glue.write()
    emitter.run()
    out = os.path.join(root, GENERATED)
    os.makedirs(out, exist_ok=True)
    head = MARK % ("Godot " + api.version_text())
    define = "#define BGD_AWAIT %s\n" % cache(root) if waits(inside) else ""
    r = Result()
    r.changed = [
        write(os.path.join(out, ".gdignore"), ""),
        write(os.path.join(out, "core.blood"), emit_core.core(namespace)),
        write(os.path.join(out, "api.blood"), head + "namespace %s\n%s" % (namespace, emitter.text())),
        write(os.path.join(out, "glue.blood"), head + "namespace %s\n%s" % (namespace, glue_text)),
        write(os.path.join(out, "bgd_table.c"), emitter.table()),
    ] + [write(os.path.join(out, f), (define if f == "bgd_shim.c" else "") + read(os.path.join(emit_core.RUNTIME, f))) for f in RUNTIME_FILES]
    r.classes = list(glue.classes.values())
    r.warnings, r.skipped, r.functions, r.files, r.namespace = glue.warnings, glue.skipped, emitter.count, len(files), namespace
    return r


def cache(root):
    m = re.match(r"blood (\d+\.\d+\.\d+)", tools.version_of([tools.blood(root), "--version"]))
    return CACHES.get(m.group(1) if m else "", "0")


def find_namespace(files):
    """The namespace that the classes are in. Godot's names are written into the same one."""
    found = {}
    for f in files:
        for s in f.structs:
            if s.fields and s.fields[0].name == "base":
                if f.ns is None:
                    raise scan.SourceError(f.path, s.line, "a file with classes for Godot needs a `namespace` line at its top")
                found.setdefault(f.ns, (f, s))
    if len(found) > 1:
        (a, _), (b, (f, s)) = list(found.items())[:2]
        raise scan.SourceError(f.path, s.line, "this class is in the namespace `%s`, and others are in `%s`; put all classes for Godot in one namespace" % (b, a))
    if found:
        return next(iter(found))
    names = [f.ns for f in files if f.ns]
    if not names:
        raise SystemExit("bgd: there is no Blood file with a `namespace` line in this project yet")
    return names[0]
