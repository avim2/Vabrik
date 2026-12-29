"""What is different between Windows and Linux for the update helpers: how programs are called, which ones run, how they end."""
import os, re, signal, subprocess, sys
NT = os.name == "nt"
NOWIN = 0x08000000 if NT else 0          # (no console window; Linux knows no such thing)

def exe(name):
    """a program's file"""
    return name + ".exe" if NT else name
def path(*parts):
    """one path of parts that may have / in them"""
    return os.path.join(*[p.replace("/", os.sep) for p in parts])
def node(home):
    return os.path.join(home, "node.exe") if NT else os.path.join(home, "bin", "node")
def npm(home):
    return path(home, "node_modules/npm/bin/npm-cli.js" if NT else "lib/node_modules/npm/bin/npm-cli.js")
CLAUDE = "claude-code-win32-x64/claude.exe" if NT else "claude-code-linux-x64/claude"
CODEX = "@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin/codex.exe" if NT else "@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/bin/codex"

def processes():
    """Linux: (number, file, command line) of every program that can be seen"""
    for p in filter(str.isdigit, os.listdir("/proc")):
        try: f = os.readlink("/proc/%s/exe" % p)
        except OSError: f = ""
        try:
            with open("/proc/%s/cmdline" % p, "rb") as h: c = h.read().replace(b"\0", b" ").decode("utf-8", "replace").strip()
        except OSError: continue
        if f or c: yield int(p), f, c
def running():
    """the names of all programs that run, one per line and in quotes first, as tasklist has them"""
    if NT: return subprocess.run(["tasklist", "/FO", "CSV", "/NH"], capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=60, creationflags=NOWIN).stdout
    return "\n".join('"%s","%d"' % (os.path.basename(re.sub(r" \(deleted\)$", "", f) or c.split(" ")[0]), p) for p, f, c in processes())
def uses(folder, script, ps):
    """how many programs were started from this folder (`script`: have it in their command line); None when it cannot be told"""
    f = os.path.abspath(folder)
    if not NT: return sum(p != os.getpid() and (f + os.sep) in (c if script else e) for p, e, c in processes())
    f = f.lower().replace("'", "''"); q = "CommandLine" if script else "ExecutablePath"
    o = ps("@(Get-CimInstance Win32_Process | Where-Object { $_.ProcessId -ne $PID -and $_.%s -and $_.%s.ToLower().Contains('%s') }).Count" % (q, q, f)) or ""
    return int(o) if o.strip().isdigit() else None
def signer(file, ps):
    """Windows: whose signature a program carries, "Valid|<who>". Linux has no such signatures: what npm brings was compared with the checksum of the registry by npm itself"""
    return ps("$s = Get-AuthenticodeSignature -LiteralPath '%s'; $s.Status.ToString() + '|' + $s.SignerCertificate.Subject" % file.replace("'", "''")) if NT else None
def end_all():
    """this program and all it started"""
    if NT: subprocess.run(["taskkill", "/PID", str(os.getpid()), "/T", "/F"], capture_output=True, creationflags=NOWIN); return
    # (first all below it, wherever they put themselves, then its own group with it)
    up = {}
    for p, _f, _c in processes():
        try:
            with open("/proc/%d/stat" % p) as h: up.setdefault(int(h.read().rsplit(")", 1)[1].split()[1]), []).append(p)
        except (OSError, ValueError, IndexError): pass
    todo, all_ = [os.getpid()], []
    while todo:
        for p in up.get(todo.pop(), []): all_.append(p); todo.append(p)
    for p in all_:
        try: os.kill(p, signal.SIGKILL)
        except OSError: pass
    if os.getpgid(0) == os.getpid(): os.killpg(0, signal.SIGKILL)
    os.kill(os.getpid(), signal.SIGKILL)
