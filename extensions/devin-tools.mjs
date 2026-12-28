// The way from Devin to Vabrik's tools (devin-rpc.mjs). Devin gives up on a tool server behind an address when an answer takes longer
// than two minutes, and a card may wait for the owner for much longer. So it starts this file as its tool server: what it
// writes goes on to the adapter's server on this PC, and the answer comes back whenever it is there.
import readline from "node:readline";

const { VABRIK_TOOLS: url = "", VABRIK_PASS: pass = "" } = process.env;
const back = (o) => process.stdout.write(JSON.stringify(o) + "\n");
readline.createInterface({ input: process.stdin }).on("line", async (ln) => {
  let m; try { m = JSON.parse(ln); } catch { return; }
  // (Node's own fetch would give up after five minutes)
  const { request } = await import("node:http");
  const r = request(url, { method: "POST", timeout: 0, headers: { "Content-Type": "application/json", Accept: "application/json", Authorization: "Bearer " + pass } }, (a) => {
    let t = ""; a.setEncoding("utf8"); a.on("data", (d) => { t += d; }); a.on("end", () => { if (t.trim()) try { back(JSON.parse(t)); } catch {} });
  });
  r.on("error", () => { if (m.id !== undefined && m.id !== null) back({ jsonrpc: "2.0", id: m.id, error: { code: -32603, message: "Vabrik is not there any more" } }); });
  r.end(JSON.stringify(m));
}).on("close", () => process.exit(0));
