// One request for Vabrik on Linux (src/os/linux_net.rs), which has no https of its own there. Standard input: a line of JSON (secure, host, port,
// path, verb, headers, quiet, bytes), then the body. Standard output: a line with the head of the answer or with an error, then the body
// piece by piece, each behind its length. No redirect is followed, no cookie kept, and the certificate is always checked.
import http from "node:http";
import https from "node:https";

const say = (v) => process.stdout.write(JSON.stringify(v) + "\n");
const over = (word) => { say({ error: word }); process.exitCode = 1; setTimeout(() => process.exit(1), 50); };
const why = (e) => {
  const c = String(e?.code ?? "");
  if (c === "ENOTFOUND" || c === "EAI_AGAIN") return "name";
  if (/CERT|SELF_SIGNED|UNABLE_TO|ERR_TLS|HOSTNAME/.test(c)) return "certificate";
  if (c === "ETIMEDOUT" || c === "time") return "time";
  return c.slice(0, 40) || "error";
};
let head = null, got = Buffer.alloc(0), req = null, left = 0;
process.stdin.on("data", (b) => {
  if (!head) {
    got = Buffer.concat([got, b]);
    const i = got.indexOf(10);
    if (i < 0) return;
    head = JSON.parse(got.subarray(0, i).toString("utf8"));
    b = got.subarray(i + 1);
    got = null;
    left = head.bytes;
    begin();
  }
  if (left > 0 && b.length) {
    const part = b.subarray(0, left);
    left -= part.length;
    if (!req.write(part)) { process.stdin.pause(); req.once("drain", () => process.stdin.resume()); }
    if (left === 0) req.end();
  }
});
// (Vabrik is gone, or does not wait any more)
process.stdin.on("end", () => process.exit(0));
process.stdout.on("error", () => process.exit(0));

function begin() {
  const h = {};
  let length = false;
  for (const [k, v] of head.headers) { if (k === "X-Vabrik-Length") length = true; else h[k] = v; }
  h["User-Agent"] = "Vabrik";
  if (head.bytes || head.verb === "POST") h["Content-Length"] = head.bytes;
  let begun = false;
  const m = head.secure ? https : http;
  // (a proxy of the owner's own is for the network; Node knows it by NODE_USE_ENV_PROXY)
  req = m.request({ host: head.host, port: head.port, path: head.path || "/", method: head.verb, headers: h, minVersion: "TLSv1.2" }, (res) => {
    begun = true;
    say({ status: res.statusCode, type: res.headers["content-type"], wait: res.headers["retry-after"], to: res.headers.location, session: res.headers["mcp-session-id"], asks: res.headers["www-authenticate"] });
    const piece = (b) => {
      const n = Buffer.alloc(4);
      n.writeUInt32BE(b.length);
      process.stdout.write(n);
      return b.length ? process.stdout.write(b) : true;
    };
    if (length && res.headers["content-length"]) piece(Buffer.from(String(res.headers["content-length"])));
    res.on("data", (b) => { if (b.length && !piece(b)) { res.pause(); process.stdout.once("drain", () => res.resume()); } });
    res.on("end", () => { piece(Buffer.alloc(0)); process.stdout.write("", () => process.exit(0)); });
    res.on("error", () => process.exit(1));
  });
  req.setTimeout(head.quiet, () => req.destroy(Object.assign(new Error("time"), { code: "time" })));
  // (the first word may take long, a connection may not)
  const soon = setTimeout(() => req.destroy(Object.assign(new Error("time"), { code: "time" })), 15000);
  req.on("socket", (s) => s.once(head.secure ? "secureConnect" : "connect", () => clearTimeout(soon)));
  req.on("error", (e) => { clearTimeout(soon); if (begun) process.exit(1); over(why(e)); });
  if (!left) req.end();
}
