# which certificates of a site the updater accepts: a small web site on this PC with made-up certificates, and what "Windows" trusts named by files.
# The first case is the one of 26 Dec 2026: Windows keeps an expired certificate of the same name as a good one that the site sends along
import http.server, json, os, shutil, socket, ssl, subprocess, sys, tempfile, threading
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
bad = 0
def ck(n, ok, more=""):
    global bad; bad += not ok; print(("ok   " if ok else "FAIL ") + n, "" if ok else more)
D = tempfile.mkdtemp(prefix="updtest-trust-"); os.environ.update(UPD_TEST="1", UPD_STATE=os.path.join(D, "state"))
import updates as U
SSL = next((p for p in (os.path.join(U.LLM, r"runtime\git\usr\bin\openssl.exe"), r"C:\Program Files\Git\usr\bin\openssl.exe") if os.path.exists(p)), shutil.which("openssl"))
f = lambda n: os.path.join(D, n)
def o(*a): subprocess.run([SSL, *a], check=True, capture_output=True, cwd=D, stdin=subprocess.DEVNULL)
OLD, NOW = ("20200901000000Z", "20250915160000Z"), ("20250101000000Z", "20990101000000Z")
open(f("ca.cnf"), "w").write("basicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign,cRLSign\n"); open(f("site.cnf"), "w").write("subjectAltName=DNS:localhost\nextendedKeyUsage=serverAuth\n")
def key(n): o("ecparam", "-name", "prime256v1", "-genkey", "-noout", "-out", n + ".key"); o("req", "-new", "-key", n + ".key", "-subj", "/CN=Test " + n, "-out", n + ".csr")
def cert(out, n, by, when, ext="ca.cnf"):
    o("x509", "-req", "-in", n + ".csr", *(["-key", n + ".key"] if by is None else ["-CA", by + ".pem", "-CAkey", by.split("-")[0] + ".key"]), "-not_before", when[0], "-not_after", when[1], "-extfile", ext, "-out", out + ".pem"); o("x509", "-in", out + ".pem", "-outform", "DER", "-out", out + ".der")
for n in ("root", "mid", "site", "other"): key(n)
cert("root", "root", None, NOW); cert("other", "other", None, NOW); cert("mid", "mid", "root", NOW); cert("mid-old", "mid", "root", OLD); cert("site", "site", "mid", NOW, "site.cnf"); cert("site-old", "site", "mid", OLD, "site.cnf")
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self): b = b'{"here": true}'; self.send_response(200); self.send_header("Content-Length", str(len(b))); self.end_headers(); self.wfile.write(b)
    def log_message(self, *a): pass
class S(http.server.ThreadingHTTPServer): address_family = socket.AF_INET6      # ("localhost" is asked there first: no wait for the other)
def site(*chain):
    open(f("-".join(chain) + ".chain"), "w").write("".join(open(f(c + ".pem")).read() for c in chain)); c = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER); c.load_cert_chain(f("-".join(chain) + ".chain"), f("site.key"))
    s = S(("::1", 0), H); s.handle_error = lambda *a: None; s.socket = c.wrap_socket(s.socket, server_side=True); threading.Thread(target=s.serve_forever, daemon=True).start(); return s.server_port
def look(port, trusts, later=(), windows="no", host="localhost"):
    os.environ.update(UPD_CERTS="|".join(f(x + ".der") for x in trusts), UPD_CERTS_LATER="|".join(f(x + ".der") for x in later), UPD_WINDOWS=windows); U.A.site = None; U.A.asked = {}; U.gone = lambda *a: False; U.line = lambda: {"online": True, "metered": False}
    try: return U.js("https://%s:%d/x" % (host, port))
    except Exception as e: return type(e).__name__ + ": " + str(e)
good, late = site("site", "mid"), site("site-old", "mid"); YES = {"here": True}
def plain():
    c = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    for x in ("mid-old", "root"): c.load_verify_locations(cadata=open(f(x + ".der"), "rb").read())
    import urllib.request
    try: return urllib.request.urlopen("https://localhost:%d/x" % good, context=c, timeout=10).status
    except OSError as e: return str(e)
ck("the case is a real one: with the expired certificate among the trusted ones there is no way in", "expired" in str(plain()), plain())
r = look(good, ["mid-old", "root"]); ck("an expired certificate in Windows does not stand in the way", r == YES, r)
r = look(good, ["other"]); ck("a site that nobody here vouches for is refused, and the reason is said", r.startswith("NoTrust: this PC does not accept the certificate of localhost ("), r)
r = look(good, ["other"], windows="yes"); ck("also when Windows says yes and has no certificate for it", r.startswith("NoTrust"), r)
r = look(good, ["other"], ["root"], "yes"); ck("a certificate that Windows fetched while it looked is taken", r == YES, r)
r = look(good, ["other"], ["root"], "no"); ck("nothing is tried again when Windows says no", r.startswith("NoTrust"), r)
r = look(late, ["root"], windows="yes"); ck("a site whose own certificate has expired is refused", r.startswith("NoTrust") and "expired" in r, r)
r = look(good, ["root"], windows="yes", host="[::1]"); ck("one for another name is refused", r.startswith("NoTrust"), r)
look(good, ["other"]); n = []
try: U.fetch("https://localhost:%d/file" % good, f("got.bin"), "0" * 64, 14, "a file", True)
except Exception as e: n = [type(e).__name__, str(e)[:60]]
ck("a download says it too, and at once", n[:1] == ["NoTrust"] and not os.path.exists(f("got.bin")), n)
shutil.rmtree(D, ignore_errors=True); print("trust_test: " + ("%d FAILED" % bad if bad else "ALL PASS")); sys.exit(bool(bad))
