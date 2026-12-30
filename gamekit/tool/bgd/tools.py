"""Finds Blood, Godot, Clang and the Windows libraries, and runs them."""
import glob
import json
import os
import re
import shutil
import subprocess
import sys
import time

from . import BLOOD_VERSION
from .api import HERE

HOME = os.path.normpath(os.path.join(HERE, "..", ".."))
LOCAL = os.path.join(HOME, ".toolchain")
WINDOWS = os.name == "nt"


class ToolError(Exception):
    pass


def settings(root):
    """bgd.json of a project: {"api": "full" or "used", "blood": path, "godot": path}. All optional."""
    path = os.path.join(root, "bgd.json")
    if not os.path.exists(path):
        return {}
    try:
        with open(path, encoding="utf-8") as f:
            data = json.load(f)
    except ValueError as e:
        raise ToolError("%s: %s" % (path, e))
    if not isinstance(data, dict):
        raise ToolError("%s: expected { ... }" % path)
    for k, v in data.items():
        if k not in ("api", "blood", "godot") or (k == "api" and v not in ("full", "used")) or not isinstance(v, str):
            raise ToolError('%s: `%s` is not a setting; there are "api" ("full" or "used"), "blood" and "godot"' % (path, k))
    return data


def newest(pattern):
    """The match with the highest version number in its name."""
    found = glob.glob(pattern)
    return max(found, key=lambda p: [int(x) for x in re.findall(r"\d+", os.path.relpath(p, LOCAL))]) if found else None


def find(name, root, variable, patterns, hint):
    chosen = settings(root).get(name) if root else None
    for source, path in (("bgd.json", chosen and os.path.join(root, chosen)), ("the variable " + variable, os.environ.get(variable))):
        if path:
            if os.path.isfile(path):
                return os.path.abspath(path)
            raise ToolError("%s names %s, which is not there" % (source, path))
    for p in patterns:
        path = newest(os.path.join(LOCAL, p))
        if path:
            return path
    path = shutil.which(name)
    if path:
        return path
    raise ToolError("%s was not found. %s, or set %s to its full path" % (name.capitalize(), hint, variable))


def blood(root=None):
    return find("blood", root, "BLOOD", ["blood-*/bin/blood.exe", "blood-*/bin/blood"], "Get the game kit in Vabrik again: it brings version %s" % BLOOD_VERSION)


def godot(root=None):
    return find("godot", root, "GODOT", ["godot-*/*_console.exe", "godot-*/Godot*"], "Get the game kit in Vabrik again: it brings Godot")


def clang():
    path = newest(os.path.join(LOCAL, "clang-*", "bin", "clang.exe")) or shutil.which("clang")
    if not path and WINDOWS:
        path = next((p for p in (r"C:\Program Files\LLVM\bin\clang.exe",) if os.path.exists(p)), None)
    if not path:
        raise ToolError("Clang was not found; Blood needs it to build. Get the game kit in Vabrik again: it brings Clang")
    return path


def windows_libraries():
    """(version folder of MSVC, folder of the Windows SDK, its version)."""
    installer = os.path.join(os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)"), "Microsoft Visual Studio", "Installer", "vswhere.exe")
    vc = None
    if os.path.exists(installer):
        r = subprocess.run([installer, "-latest", "-products", "*", "-requires", "Microsoft.VisualStudio.Component.VC.Tools.x86.x64", "-property", "installationPath"],
                           capture_output=True, text=True)
        for line in r.stdout.splitlines():
            found = glob.glob(os.path.join(glob.escape(line.strip()), "VC", "Tools", "MSVC", "*"))
            if found:
                vc = max(found, key=lambda p: [int(x) for x in re.findall(r"\d+", os.path.basename(p))])
    if not vc:
        raise ToolError("The C++ build tools of Visual Studio were not found. Install \"Desktop development with C++\" from https://visualstudio.microsoft.com/downloads/ (the Build Tools are enough)")
    import winreg
    kits = None
    for view in (winreg.KEY_WOW64_32KEY, winreg.KEY_WOW64_64KEY):
        try:
            with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows Kits\Installed Roots", 0, winreg.KEY_READ | view) as k:
                kits = winreg.QueryValueEx(k, "KitsRoot10")[0].rstrip("\\")
                break
        except OSError:
            pass
    versions = [p.split(os.sep)[-4] for p in glob.glob(os.path.join(glob.escape(kits), "Lib", "10.*", "um", "x64", "kernel32.lib"))
                if os.path.isdir(os.path.join(p, "..", "..", "..", "ucrt", "x64"))] if kits else []
    if not versions:
        raise ToolError("The Windows SDK was not found. Add it in the Visual Studio Installer (Windows 10 or 11 SDK)")
    return vc, kits, max(versions, key=lambda v: [int(x) for x in v.split(".")])


def environment():
    """The environment in which Blood builds."""
    env = dict(os.environ)
    clang_dir = os.path.dirname(clang())
    env["PATH"] = clang_dir + os.pathsep + env.get("PATH", "")
    if WINDOWS:
        vc, kits, version = windows_libraries()
        lib, inc = os.path.join(kits, "Lib", version), os.path.join(kits, "Include", version)
        env["LIB"] = ";".join([os.path.join(vc, "lib", "x64"), os.path.join(lib, "ucrt", "x64"), os.path.join(lib, "um", "x64")])
        env["INCLUDE"] = ";".join([os.path.join(vc, "include")] + [os.path.join(inc, x) for x in ("ucrt", "shared", "um")])
        env["VCToolsInstallDir"] = vc + "\\"
        env["WindowsSdkDir"], env["WindowsSDKVersion"] = kits + "\\", version + "\\"
    if os.path.isdir(LOCAL):
        # A toolchain of our own keeps its caches with it, instead of in the user's profile.
        env.pop("BLOOD_CACHE_DIR", None)
        for name, folder in (("LOCALAPPDATA", "localappdata"), ("TMP", "tmp"), ("TEMP", "tmp")) if WINDOWS else (("XDG_CACHE_HOME", "cache"),):
            env[name] = os.path.join(LOCAL, folder)
            os.makedirs(env[name], exist_ok=True)
    return env


def trim(most=2 << 30, idle=1800):
    """Blood keeps what it built, and never throws anything away. Looked at once a day; more than `most` goes, unless something builds."""
    folder, mark = os.path.join(LOCAL, "localappdata", "blood", "cache"), os.path.join(LOCAL, "tmp", "trimmed")
    try:
        if not os.path.isdir(folder) or os.path.exists(mark) and time.time() - os.path.getmtime(mark) < 86400:
            return
        size = last = 0
        for at, _, files in os.walk(folder):
            for f in files:
                s = os.stat(os.path.join(at, f))
                size, last = size + s.st_size, max(last, s.st_mtime)
        if size > most and time.time() - last < idle:
            return
        with open(mark, "w"):
            pass
        if size > most:
            old = "%s.old%d" % (folder, os.getpid())
            os.rename(folder, old)
            shutil.rmtree(old, ignore_errors=True)
    except OSError:
        pass  # another build is at it


def run_blood(root, args, capture=False):
    r = subprocess.run([blood(root)] + args, cwd=root, env=environment(), text=True, encoding="utf-8", errors="replace",
                       stdout=subprocess.PIPE if capture else None, stderr=subprocess.STDOUT if capture else None)
    return r.returncode, r.stdout or ""


def version_of(command):
    try:
        r = subprocess.run(command, capture_output=True, text=True, timeout=30)
        return next((x.strip() for x in (r.stdout + r.stderr).splitlines() if x.strip()), "?")
    except (OSError, subprocess.TimeoutExpired) as e:
        return "does not start: %s" % e


def other_blood(root=None):
    """What to say if the Blood that was found is not the version that the bindings are made for."""
    try:
        text = version_of([blood(root), "--version"])
    except ToolError:
        return None
    if re.search(r"(?<![\d.])%s(?![\d.]*\d)" % re.escape(BLOOD_VERSION), text):
        return None
    return "These bindings are made for Blood %s, and this is `%s`. Blood still changes from version to version, so get that one if something fails" % (BLOOD_VERSION, text)


def say(text=""):
    print(text)
    sys.stdout.flush()
