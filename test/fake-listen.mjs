// A stand-in model for the test of the tool listen (src\selftest_listen.rs), on 127.0.0.1. "CALL <tool> <json>" in the last thing
// the user said makes it call that tool with these arguments once; then it says what it was told. What it was sent is written
// down (the pictures only as their size) and given back at /log.
//   node fake-listen.mjs <port>
import http from "node:http";
const log = [];
const parts = (m) => (typeof m.content === "string" ? [{ type: "text", text: m.content }] : m.content || []);
const text = (m) => parts(m).map((c) => c.text || "").join("");
http.createServer((req, res) => {
  let body = ""; req.on("data", (d) => (body += d)); req.on("end", () => {
    const json = (o) => { res.writeHead(200, { "content-type": "application/json" }); res.end(JSON.stringify(o)); };
    if (req.url === "/log") return json(log);
    if (req.url === "/health") return json({ status: "ok" });
    if (req.url === "/v1/models") return json({ data: [{ id: "fake" }] });
    if (req.url !== "/v1/chat/completions") { res.writeHead(404); return res.end("no"); }
    const b = JSON.parse(body);
    log.push({ model: b.model, tools: (b.tools || []).map((t) => t.function), messages: b.messages.map((m) => ({ role: m.role, text: text(m), pictures: parts(m).filter((c) => c.type === "image_url").map((c) => c.image_url.url.slice(0, 40) + " " + c.image_url.url.length) })) });
    // (a picture a tool gave comes in a message of its own behind the tool's words: the question is the last one with a CALL)
    const at = b.messages.findLastIndex((m) => m.role === "user" && /\bCALL \S+ \{/.test(text(m)));
    const call = at < 0 ? null : /\bCALL (\S+) (\{.*?\})/.exec(text(b.messages[at]));
    const told = at < 0 ? null : b.messages.slice(at + 1).find((m) => m.role === "tool");
    res.writeHead(200, { "content-type": "text/event-stream" });
    const send = (d, fin = null) => res.write("data: " + JSON.stringify({ choices: [{ index: 0, delta: d, finish_reason: fin }] }) + "\n\n");
    if (call && !told) send({ tool_calls: [{ index: 0, id: "c" + log.length, type: "function", function: { name: call[1], arguments: call[2] } }] });
    else send({ content: told ? "I was told: " + text(told).slice(0, 60) : "Nothing to do." });
    send({}, call && !told ? "tool_calls" : "stop");
    res.write("data: " + JSON.stringify({ choices: [], usage: { prompt_tokens: 900, completion_tokens: 50, total_tokens: 950 } }) + "\n\n");
    res.end("data: [DONE]\n\n");
  });
}).listen(+process.argv[2], "127.0.0.1");
