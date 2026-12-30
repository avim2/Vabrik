"""The `bgd` command."""
import argparse
import difflib
import os
import re
import shutil
import subprocess
import sys
import time

from . import BLOOD_VERSION, VERSION
from . import api as api_module
from . import emit_api, generate, scan, tools
from .tools import HOME, WINDOWS, ToolError, say

TEMPLATE = os.path.join(HOME, "template")
ADDON = os.path.join(HOME, "addons", "blood")
EXTENSION = """[configuration]

entry_symbol = "bgd_entry"
compatibility_minimum = "4.7"
reloadable = true

[libraries]

windows.x86_64 = "res://bin/{name}.dll"
linux.x86_64 = "res://bin/lib{name}.so"
linux.arm64 = "res://bin/lib{name}.so"
macos = "res://bin/lib{name}.dylib"
"""
PACKAGE = """Package {{
    name: "{name}"
    ffi: Ffi {{ symbols: ["bgd_*", "blood_last_trap_*"], common: Link {{ c_sources: ["blood_gen/bgd_shim.c", "blood_gen/bgd_table.c"] }},
        windows: Link {{ libs: ["libvcruntime"] }} }}
}}
"""
IGNORE = """# Godot
.godot/

# Blood: made by `bgd build`
blood_gen/
bin/*.dll
bin/*.so
bin/*.dylib
bin/~*
bin/*.old*
"""


def project(path="."):
    """The folder with project.godot, from here upwards."""
    at = os.path.abspath(path)
    while not os.path.exists(os.path.join(at, "project.godot")):
        up = os.path.dirname(at)
        if up == at:
            raise ToolError("there is no Godot project here (no project.godot in this folder or above it)")
        at = up
    if not os.path.exists(os.path.join(at, "package.blood")):
        raise ToolError("%s does not use Blood yet; run `bgd init` there" % at)
    return at


def package_name(root):
    text = generate.read(os.path.join(root, "package.blood"))
    m = re.search(r'\bname:\s*"([^"]+)"', text)
    if not m:
        raise ToolError("package.blood has no `name`")
    return m.group(1)


def library(root):
    name = package_name(root)
    return os.path.join(root, "bin", name + ".dll" if WINDOWS else "lib%s.%s" % (name, "dylib" if sys.platform == "darwin" else "so"))


def gen(root, verbose=False):
    r = generate.generate(root, full=tools.settings(root).get("api", "full") == "full")
    # The editor plugin starts the same tool with this.
    generate.write(os.path.join(root, generate.GENERATED, "bgd_path.txt"), "%s\n%s\n" % (sys.executable, os.path.join(HOME, "tool", "bgd")))
    for w in r.warnings:
        say("warning: " + w)
    if verbose:
        say("%d classes, %d of Godot's functions, namespace %s" % (len(r.classes), r.functions, r.namespace))
        for s in r.skipped:
            say("  not visible to Godot: " + s)
    return r


def replace(new, target):
    """Puts the new library in place, also while a running game has the old one open."""
    for i in range(10):
        old = "%s.old%s" % (target, i or "")
        try:
            if os.path.exists(old):
                os.remove(old)
        except OSError:
            continue  # still in use
        if not os.path.exists(target):
            break
        try:
            os.remove(target)
            break
        except OSError:
            try:
                os.rename(target, old)
                break
            except OSError:
                time.sleep(0.2)
    os.replace(new, target)


def listed(root):
    """Tells Godot of the libraries before it looks for them itself: one that Godot 4.8 finds during its first look at a project makes it
    crash when it closes (its work is done by then, but the exit code says otherwise)."""
    path = os.path.join(root, ".godot", "extension_list.cfg")
    if os.path.exists(path):
        return
    found = []
    for at, inside, files in os.walk(root):
        inside[:] = [x for x in inside if not x.startswith(".") and not os.path.exists(os.path.join(at, x, ".gdignore"))]
        found += ["res://" + os.path.relpath(os.path.join(at, f), root).replace("\\", "/") for f in files if f.endswith(".gdextension")]
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(sorted(found)) + "\n")


def build(root, dev=False, verbose=False):
    started = time.time()
    tools.trim()
    gen(root, verbose)
    target = library(root)
    folder, file = os.path.split(target)
    os.makedirs(folder, exist_ok=True)
    stem, ext = os.path.splitext(file)
    new = os.path.join(folder, stem + ".new" + ext)
    code, out = tools.run_blood(root, ["build", package_name(root), "--emit", "cdylib", "-o", new] + (["--dev"] if dev else []), capture=True)
    for extra in (".lib", ".exp"):
        if os.path.exists(os.path.join(folder, stem + ".new" + extra)):
            os.remove(os.path.join(folder, stem + ".new" + extra))
    lines = [x for x in out.splitlines() if x.strip() and not x.startswith("ok: built")]
    if lines:
        say("\n".join(lines))
    if code or not os.path.exists(new):
        other = tools.other_blood(root)
        raise ToolError("the build failed" + (". " + other if other else ""))
    replace(new, target)
    listed(root)
    say("built %s in %.1f s" % (os.path.relpath(target, root).replace("\\", "/"), time.time() - started))


def imported(root):
    """Godot has to have seen the project once before a game can start without the editor."""
    listed(root)
    if not os.path.exists(os.path.join(root, ".godot", "uid_cache.bin")):
        subprocess.run([tools.godot(root), "--headless", "--path", root, "--import"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def write_new(path, text):
    if os.path.exists(path):
        return
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)
    say("  " + os.path.basename(path))


def identifier(name):
    s = re.sub(r"[^a-z0-9_]+", "_", api_module.snake(name.strip().replace(" ", "_"))).strip("_")
    s = re.sub(r"_+", "_", s)
    return s if s and s[0].isalpha() else "game_" + s if s else "game"


def add_blood(root, name):
    """What a Godot project needs to use Blood. Leaves files that exist alone."""
    write_new(os.path.join(root, "package.blood"), PACKAGE.format(name=name))
    write_new(os.path.join(root, "bin", name + ".gdextension"), EXTENSION.format(name=name))
    addon = os.path.join(root, "addons", "blood")
    if not os.path.exists(addon):
        shutil.copytree(ADDON, addon)
        say("  addons/blood")
    path = os.path.join(root, ".gitignore")
    old = generate.read(path) if os.path.exists(path) else ""
    if "blood_gen/" not in old:
        with open(path, "a", encoding="utf-8", newline="\n") as f:
            f.write(("\n" if old and not old.endswith("\n\n") else "") + (IGNORE if ".godot/" not in old else IGNORE.split("\n\n", 1)[1]))
        say("  .gitignore")
    path = os.path.join(root, "project.godot")
    text = generate.read(path)
    plugin = "res://addons/blood/plugin.cfg"
    if plugin not in text:
        m = re.search(r"^enabled=PackedStringArray\((.*)\)", text, re.M)
        if m:
            text = text[:m.start()] + "enabled=PackedStringArray(%s)" % ", ".join(x for x in (m.group(1), '"%s"' % plugin) if x) + text[m.end():]
        else:
            text = text.rstrip("\n") + '\n\n[editor_plugins]\n\nenabled=PackedStringArray("%s")\n' % plugin
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write(text)
        say("  project.godot: the Blood plugin is on")


FIRST = """namespace {name}

/// A first class. Add it to a scene like any other node.
pub struct Hello {{
    base: Node
    /// @export
    text: str = "Hello from Blood"
}}

pub fn Hello._ready(this: Hello) needs {{ Godot }} {{
    GD.print(this.text)
}}
"""


def cmd_new(a):
    root = os.path.abspath(a.path)
    if os.path.exists(root) and os.listdir(root):
        raise ToolError("%s exists and is not empty" % root)
    title = os.path.basename(root)
    name = identifier(title)
    say("Making %s" % root)
    shutil.copytree(TEMPLATE, root, dirs_exist_ok=True)
    for folder, _, files in os.walk(root):
        for f in files:
            path = os.path.join(folder, f)
            if f.endswith((".blood", ".godot", ".md", ".tscn")):
                text = generate.read(path).replace("{{name}}", name).replace("{{title}}", title)
                with open(path, "w", encoding="utf-8", newline="\n") as x:
                    x.write(text)
    add_blood(root, name)
    if not a.no_build:
        build(root)
    shown = '"%s"' % a.path if " " in a.path else a.path
    say("Done. Next: `bgd run %s`, or open it with `bgd edit %s`." % (shown, shown))


def cmd_init(a):
    root = os.path.abspath(a.path)
    if not os.path.exists(os.path.join(root, "project.godot")):
        raise ToolError("there is no project.godot in %s; `bgd new` makes a new project" % root)
    m = re.search(r'^config/name="([^"]*)"', generate.read(os.path.join(root, "project.godot")), re.M)
    name = identifier(m.group(1) if m else os.path.basename(root))
    say("Adding Blood to %s" % root)
    add_blood(root, name)
    if not generate.sources(root):
        write_new(os.path.join(root, "hello.blood"), FIRST.format(name=package_name(root)))
    if not a.no_build:
        build(root)


def cmd_gen(a):
    gen(project(a.path), True)


def cmd_check(a):
    root = project(a.path)
    gen(root, a.verbose)
    return tools.run_blood(root, ["check"])[0]


def cmd_build(a):
    build(project(a.path), a.dev, a.verbose)


def cmd_test(a):
    root = project(a.path)
    gen(root)
    return tools.run_blood(root, ["test"])[0]


def cmd_run(a):
    root = project(a.path)
    if not a.no_build:
        build(root)
    imported(root)
    return subprocess.run([tools.godot(root), "--path", root] + a.args).returncode


def cmd_edit(a):
    root = project(a.path)
    if not os.path.exists(library(root)):
        build(root)
    subprocess.Popen([tools.godot(root), "--path", root, "--editor"])


def cmd_clean(a):
    root = project(a.path)
    for path in (os.path.join(root, generate.GENERATED),):
        if os.path.isdir(path):
            shutil.rmtree(path)
            say("removed " + os.path.relpath(path, root))
    target = library(root)
    folder = os.path.dirname(target)
    for f in os.listdir(folder) if os.path.isdir(folder) else []:
        if f == os.path.basename(target) or f == "~" + os.path.basename(target) or f.startswith(os.path.basename(target) + ".old"):
            try:
                os.remove(os.path.join(folder, f))
                say("removed bin/" + f)
            except OSError:
                say("bin/%s is in use; close Godot first" % f)


def cmd_doctor(a):
    root = os.path.abspath(a.path) if os.path.exists(os.path.join(a.path, "project.godot")) else None
    bad = 0

    def show(name, f):
        nonlocal bad
        try:
            say("ok       %-9s %s" % (name, f()))
        except ToolError as e:
            bad += 1
            say("MISSING  %-9s %s" % (name, e))
    show("Python", lambda: "%s  (%s)" % (sys.version.split()[0], sys.executable))
    show("Blood", lambda: "%s  (%s)" % (tools.version_of([tools.blood(root), "--version"]), tools.blood(root)))
    other = tools.other_blood(root)
    if other:
        say("NOTE     " + other)
    show("Clang", lambda: "%s  (%s)" % (tools.version_of([tools.clang(), "--version"]), tools.clang()))
    if WINDOWS:
        show("MSVC", lambda: tools.windows_libraries()[0])
        show("SDK", lambda: "%s  (%s)" % tools.windows_libraries()[:0:-1])
    show("Godot", lambda: "%s  (%s)" % (tools.version_of([tools.godot(root), "--version"]), tools.godot(root)))
    show("API", lambda: "Godot %s" % api_module.load().version_text())
    if bad:
        raise ToolError("%d of these are missing" % bad)


def cmd_api(a):
    """Reads the API of another Godot version."""
    program = os.path.abspath(a.godot) if a.godot else tools.godot()
    folder = os.path.join(tools.LOCAL if os.path.isdir(tools.LOCAL) else HOME, "tmp", "api")
    os.makedirs(folder, exist_ok=True)
    subprocess.run([program, "--headless", "--dump-extension-api"], cwd=folder, stdout=subprocess.DEVNULL)
    dump = os.path.join(folder, "extension_api.json")
    if not os.path.exists(dump):
        raise ToolError("%s did not write its API" % program)
    new = os.path.join(folder, "new.json.gz")
    api_module.compact(dump, new)
    x = api_module.load(new)
    if (x.version["version_major"], x.version["version_minor"]) < (4, 7):
        raise ToolError("the bindings need Godot 4.7 or newer, and this is %s" % x.version_text())
    target = os.path.join(api_module.API_DIR, "godot-%d.%d.json.gz" % (x.version["version_major"], x.version["version_minor"]))
    os.replace(new, target)
    os.remove(dump)
    say("wrote %s (Godot %s)" % (target, x.version_text()))


def enum_case(e, blood, value):
    """Node.InternalMode 0 -> Node.InternalMode.DISABLED"""
    godot = e.godot_enum(blood)
    name = next((n for n, v in emit_api.case_names(godot, e.api.enum(godot)) if v == value), None)
    return "%s.%s" % (blood, name) if name else "%s { value: %d }" % (blood, value)


def constant_owner(x, cls, name):
    return next((c for c in x.ancestors(cls) if any(k["name"] == name for k in x.classes[c].get("constants", []))), None)


def cmd_doc(a):
    """Shows how something of Godot looks in Blood."""
    x = api_module.load()
    want, _, part = a.name.partition(".")
    everything = emit_api.Emitter(x, (), everything=True)
    blood = {everything.cls(n): n for n in x.classes}
    blood.update({everything.cls(n).split(".")[0]: n.split(".")[0] for n in x.enums})
    blood.update({n: n for n in x.builtins})
    blood.update({"GD": "GD", "GodotString": "String"})
    lower = {k.lower(): k for k in blood}
    if want.lower() not in lower:
        near = difflib.get_close_matches(want.lower(), lower, 3)
        raise ToolError("Godot has no `%s`%s" % (want, "; did you mean %s?" % ", ".join("`%s`" % lower[n] for n in near) if near else ""))
    name = blood[lower[want.lower()]]
    e = emit_api.Emitter(x, {name, "GD", "GodotString"} | {everything.cls(name), part} | {"new"}, full=True)
    out = e.out
    shown = lower[want.lower()]
    if name in x.classes:
        say("%s extends %s%s" % (shown, " > ".join(e.cls(c) for c in x.ancestors(name)[1:]) or "nothing", "  (a singleton: call its functions without an object)" if name in x.singletons else ""))
        e.need(name)
        e.class_(name)
        for y in x.classes[name].get("enums", []) if not part else []:
            say("enum %s.%s: %s" % (shown, y["name"], ", ".join(n for n, _ in emit_api.case_names(name + "." + y["name"], y))))
        for s in x.classes[name].get("signals", []) if not part else []:
            say("signal %s(%s)" % (s["name"], ", ".join("%s: %s" % (y["name"], e.type(y["type"])) for y in s.get("arguments", []))))
        for n, m in sorted(x.virtuals(name).items()):
            if m in x.own_methods(name) or part:
                r = m.get("return_value")
                line = "virtual fn YourClass.%s(%s)%s" % (n, ", ".join(["mut this: YourClass"] + ["%s: %s" % (y["name"], e.type(y["type"])) for y in m.get("arguments", [])]), " -> " + e.type(r["type"]) if r else "")
                if not part or part.lower() in n.lower():
                    say(line)
    elif name in x.enums or name == "Variant":
        for n in x.enums:
            if n.split(".")[0] == name:
                say("%s: %s" % (e.cls(n), ", ".join(k for k, _ in emit_api.case_names(n, x.enums[n]))))
    if name in x.builtins:
        from . import emit_core
        core = emit_core.core("x")
        out += re.findall(r"^pub fn %s\..*$" % shown, core, re.M)
        e.builtin(name)
    if name == "GD":
        for u in x.utilities.values():
            e.utility(u)
    own = {m["name"] for m in x.own_methods(name)} if name in x.classes else None
    for line in out:
        m = re.match(r"pub (?:fn|const) %s\.(\w+).*" % re.escape(shown), line)
        if not m or (part and part.lower() not in m.group(1).lower()):
            continue
        if own is not None and not part and m.group(1).rstrip("_") not in own and m.group(1) not in ("new", "at", "load", "cast", "of", "list", "free", "exists", "is_null", "null") and not line.startswith("pub const"):
            continue
        text = line.split("\n")[0][4:]
        if line.startswith("pub fn"):
            text = text.split(" needs { Godot }")[0] if " needs { Godot }" in text else re.match(r"(fn [^(]*\(.*?\)(?: -> [\w.<>]+)?) \{", text).group(1)
            text = re.sub(r"= ([\w.]+) \{ value: (-?\d+) \}", lambda g: "= " + enum_case(e, g.group(1), int(g.group(2))), text)
        elif own is not None and not part and constant_owner(x, name, m.group(1)) != name:
            continue
        say(text)
    if name in x.classes and not part and len(x.ancestors(name)) > 1:
        say("... and everything of %s" % ", ".join("`bgd doc %s`" % e.cls(c) for c in x.ancestors(name)[1:]))


def main():
    p = argparse.ArgumentParser(prog="bgd", description="Write Godot games in Blood.")
    p.add_argument("--version", action="version", version="bgd %s, for Blood %s" % (VERSION, BLOOD_VERSION))
    sub = p.add_subparsers(dest="command", required=True, metavar="COMMAND")

    def add(name, f, help_, path=True):
        s = sub.add_parser(name, help=help_, description=help_)
        s.set_defaults(run=f)
        if path:
            s.add_argument("path", nargs="?", default=".", help="the project's folder (default: this one)")
        return s
    s = sub.add_parser("new", help="make a new Godot project that uses Blood")
    s.set_defaults(run=cmd_new)
    s.add_argument("path")
    s.add_argument("--no-build", action="store_true")
    add("init", cmd_init, "add Blood to an existing Godot project").add_argument("--no-build", action="store_true")
    s = add("build", cmd_build, "build the project's Blood code for Godot")
    s.add_argument("--dev", action="store_true", help="build without optimizing")
    s.add_argument("-v", "--verbose", action="store_true")
    s = add("run", cmd_run, "build, then start the game")
    s.add_argument("--no-build", action="store_true")
    s.add_argument("args", nargs="*", help="arguments for Godot, after --")
    add("edit", cmd_edit, "open the project in the Godot editor")
    add("check", cmd_check, "look for mistakes without building").add_argument("-v", "--verbose", action="store_true")
    add("test", cmd_test, "run the `test` blocks of the project's Blood code")
    add("gen", cmd_gen, "write the generated code only")
    add("clean", cmd_clean, "remove what was generated and built")
    add("doctor", cmd_doctor, "show which tools were found")
    s = add("doc", cmd_doc, "show how a class of Godot looks in Blood: bgd doc Node2D, bgd doc Node.add_child", False)
    s.add_argument("name")
    add("api", cmd_api, "read the API of another Godot version (4.7 or newer)", False).add_argument("godot", nargs="?", help="that Godot program")
    a = p.parse_args()
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    try:
        sys.exit(a.run(a) or 0)
    except (ToolError, scan.SourceError) as e:
        sys.exit("error: %s" % e)
    except KeyboardInterrupt:
        sys.exit(130)
