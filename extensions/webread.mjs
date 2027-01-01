// The web for the Research page (research-rpc.mjs): searching the sources the owner switched on, reading one public page as
// plain text, choosing the passages that matter, and checking that a quote really is on the page.
//
// What it may do is fixed here, not left to the model: GET only, http and https on their normal ports, no cookies, no
// sign-ins, a size and a time limit, and only addresses on the public internet. Every address is checked at the moment of
// connecting (a name that leads to this PC or the home network is refused, also after a redirect). A page that refuses
// programs is reported as refused; nothing here tries to get around that.
import http from "node:http";
import https from "node:https";
import dns from "node:dns";
import net from "node:net";
import zlib from "node:zlib";

export const UA = "Vabrik-Research/1.0 (personal desktop app; reads pages its owner asked about)";
const MAX_BYTES = 4_000_000, TIMEOUT = 20_000, HOPS = 5;

// ---------------------------------------------------------------- only the public internet
// (one of them is put together: installer\make.py stops at a text that looks like an address in somebody's home)
const closed = new net.BlockList();
for (const [a, n] of [["0.0.0.0", 8], ["10.0.0.0", 8], ["100.64.0.0", 10], ["127.0.0.0", 8], ["169.254.0.0", 16], ["172.16.0.0", 12], ["192.0.0.0", 24], ["192.0.2.0", 24], ["192.88.99.0", 24],
  [[192, 168, 0, 0].join("."), 16], ["198.18.0.0", 15], ["198.51.100.0", 24], ["203.0.113.0", 24], ["224.0.0.0", 4], ["240.0.0.0", 4]]) closed.addSubnet(a, n, "ipv4");
// v6: what is not global unicast (2000::/3) is refused, and in it the ranges that wrap a v4 address or are for examples
const global6 = new net.BlockList();
global6.addSubnet("2000::", 3, "ipv6");
for (const [a, n] of [["2001::", 23], ["2001:db8::", 32], ["2002::", 16], ["3fff::", 20]]) closed.addSubnet(a, n, "ipv6");
export function isPublic(ip) {
  const f = net.isIP(ip);
  if (f === 4) return !closed.check(ip, "ipv4");
  if (f === 6) return global6.check(ip, "ipv6") && !closed.check(ip, "ipv6");
  return false;
}
const refuse = (m) => Object.assign(new Error(m), { refused: true });
const HOME = "that address is on this PC or a private network, which the research model may not open";
function lookup(host, opts, cb) {
  dns.lookup(host, { all: true }, (e, list) => {
    if (e) return cb(e);
    if (!list.length || list.some((a) => !isPublic(a.address))) return cb(refuse(HOME));
    if (opts?.all) cb(null, list); else cb(null, list[0].address, list[0].family);
  });
}
/// the address as it will be opened, or an error in plain words. `open` = a test's own server on this PC
export function checkUrl(raw, open) {
  let u; try { u = new URL(String(raw).trim()); } catch { throw refuse("that is not a web address"); }
  if (u.protocol !== "http:" && u.protocol !== "https:") throw refuse("only http and https pages can be opened");
  if (open && u.host === open) return u;
  if (u.username || u.password) throw refuse("an address with a user name in it is not opened");
  if (u.port && !["80", "443"].includes(u.port)) throw refuse("only the normal web ports are opened");
  const h = u.hostname.replace(/^\[|\]$/g, "");
  if (net.isIP(h) ? !isPublic(h) : !h.includes(".") || /(^|\.)(localhost|local|internal|lan|home|arpa|onion|test)$/i.test(h)) throw refuse(HOME);
  return u;
}

/// one GET, redirects followed (each checked): { status, type, url, body }
export async function get(raw, o = {}) {
  let u = checkUrl(raw, o.open);
  for (let hop = 0; ; hop++) {
    const r = await once(u, o);
    if (![301, 302, 303, 307, 308].includes(r.status) || !r.location) return r;
    if (hop >= HOPS) throw new Error("too many redirects");
    const from = u.host;
    u = checkUrl(new URL(r.location, u).href, o.open);
    // a key for a search service goes to that service only
    if (u.host !== from && o.headers) o = { ...o, headers: undefined };
  }
}
function once(u, o) {
  return new Promise((yes, no) => {
    const own = o.open && u.host === o.open;
    let over = false;
    const end = (f, v) => { if (over) return; over = true; clearTimeout(timer); o.signal?.removeEventListener("abort", stop); f(v); };
    const req = (u.protocol === "https:" ? https : http).request(u, { method: "GET", agent: false, ...(own ? {} : { lookup }),
      headers: { "user-agent": UA, accept: o.accept || "text/html,application/xhtml+xml,text/plain;q=0.8,*/*;q=0.1", "accept-language": "en,*;q=0.5", "accept-encoding": "gzip, br, deflate", ...o.headers } });
    const stop = () => { req.destroy(); end(no, new Error("stopped")); };
    const timer = setTimeout(() => { req.destroy(); end(no, new Error("the site did not answer in time")); }, o.timeout || TIMEOUT);
    if (o.signal?.aborted) return stop();
    o.signal?.addEventListener("abort", stop);
    req.on("error", (e) => end(no, e.refused ? e : new Error(e.code === "ENOTFOUND" ? "there is no such site" : "the site could not be reached (" + (e.code || e.message) + ")")));
    req.on("response", (res) => {
      const enc = String(res.headers["content-encoding"] || "").toLowerCase();
      const z = enc === "gzip" || enc === "x-gzip" ? zlib.createGunzip() : enc === "br" ? zlib.createBrotliDecompress() : enc === "deflate" ? zlib.createInflate() : null;
      const parts = []; let size = 0;
      const give = () => end(yes, { status: res.statusCode, type: String(res.headers["content-type"] || "").toLowerCase(), location: res.headers.location, retry: res.headers["retry-after"], url: u.href, body: Buffer.concat(parts) });
      const src = z ? res.pipe(z) : res;
      // (what was unpacked counts, so a small file that unpacks to a huge one stops here as well)
      src.on("data", (d) => { size += d.length; parts.push(d); if (size > (o.max || MAX_BYTES)) { req.destroy(); give(); } });
      src.on("end", give);
      src.on("error", () => (parts.length ? give() : end(no, new Error("the page could not be unpacked"))));
      res.on("error", () => end(no, new Error("the connection broke off")));
    });
    req.end();
  });
}
const why = (r) => r.status === 404 || r.status === 410 ? "the page does not exist (any more)" : [401, 403, 406, 429, 451, 503].includes(r.status) ? "the site does not let programs read this page (" + r.status + ")" : "the site answered with an error (" + r.status + ")";
/// the search services are asked one request at a time each. A "not so fast" is waited out once when it is a matter of seconds;
/// one of hours (a day's free share is used up) is remembered, and that service is left alone until then
const lines = new Map(), rest = new Map(), last = new Map();
async function paced(url, o) {
  const h = new URL(url).host, before = lines.get(h) || Promise.resolve();
  const mine = before.catch(() => {}).then(async () => {
    if (o?.signal?.aborted) throw new Error("stopped");
    if (rest.get(h) > Date.now()) throw new Error("its free share is used up for now");
    await new Promise((y) => setTimeout(y, Math.max(0, (last.get(h) || 0) + 350 - Date.now()))); // (no more than three a second)
    last.set(h, Date.now());
    let r = await get(url, o);
    if (r.status === 429 || r.status === 503) {
      const s = Math.max(1, Number(r.retry) || 2);
      if (s > 10) { rest.set(h, Date.now() + Math.min(s, 86400) * 1000); throw new Error("its free share is used up for now"); }
      await new Promise((y) => setTimeout(y, Math.min(8, s) * 1000));
      r = await get(url, o);
    }
    return r;
  });
  lines.set(h, mine);
  return mine;
}
export async function json(url, o) {
  const r = await paced(url, { ...o, accept: "application/json" });
  if (r.status === 429) throw new Error("too many requests for now");
  if (r.status === 401 || r.status === 403) throw new Error("it refused the request" + (o?.headers ? " (is the key right?)" : ""));
  if (r.status !== 200) throw new Error("it answered with an error (" + r.status + ")");
  try { return JSON.parse(r.body.toString("utf8")); } catch { throw new Error("its answer could not be read"); }
}

// ---------------------------------------------------------------- HTML to text
const NAMED = { amp: "&", lt: "<", gt: ">", quot: "\"", apos: "'", nbsp: " ", ndash: "–", mdash: "—", hellip: "…", lsquo: "‘", rsquo: "’", ldquo: "“", rdquo: "”", bull: "•", middot: "·", deg: "°", times: "×", euro: "€", pound: "£", copy: "©", reg: "®", trade: "™",
  plusmn: "±", frac12: "½", frac14: "¼", sup2: "²", sup3: "³", micro: "µ", rarr: "→", larr: "←", le: "≤", ge: "≥", ne: "≠", minus: "−", eacute: "é", egrave: "è", agrave: "à", ouml: "ö", uuml: "ü", auml: "ä", szlig: "ß", ccedil: "ç", ntilde: "ñ", oacute: "ó", iacute: "í", aacute: "á", uacute: "ú", shy: "", zwnj: "", zwj: "" };
export const decode = (s) => String(s).replace(/&(#x[0-9a-f]{1,6}|#\d{1,7}|[a-z][a-z0-9]{1,20});/gi, (all, e) => {
  if (e[0] !== "#") return NAMED[e] ?? NAMED[e.toLowerCase()] ?? all;
  const n = /^#x/i.test(e) ? parseInt(e.slice(2), 16) : parseInt(e.slice(1), 10);
  try { return n > 31 || n === 10 ? String.fromCodePoint(n) : " "; } catch { return ""; }
});
const strip = (s) => decode(String(s || "").replace(/<[^>]{0,2000}>/g, "")).replace(/\s+/g, " ").trim();
const VOID = new Set(["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"]);
const RAW = new Set(["script", "style", "noscript", "template", "svg", "math", "textarea", "iframe", "object", "video", "audio", "canvas", "select"]);
const BLOCK = new Set(["p", "div", "section", "article", "main", "ul", "ol", "li", "table", "tr", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "pre", "dl", "dt", "dd", "figure", "figcaption", "br", "hr", "header", "footer", "aside", "nav", "form", "details", "summary", "address", "tbody", "thead", "caption"]);
const ASIDE = new Set(["nav", "footer", "aside", "form", "button", "dialog", "menu"]);
const EXTRA = /^(cookies?|consent|gdpr|newsletter|share|sharing|social|breadcrumbs?|related|advert(isement)?s?|ads?|promo|navbar|sidebar|skip-?link|sr-only|visually-hidden|mw-editsection|noprint|navbox|reflist|references|mw-references-wrap)([-_]|$)/i;
const attr = (a, k) => { const m = new RegExp("(?:^|\\s)" + k + "\\s*=\\s*(?:\"([^\"]*)\"|'([^']*)'|([^\\s\"'>]+))", "i").exec(a); return m ? decode(m[1] ?? m[2] ?? m[3] ?? "") : ""; };
/// what a reader sees: { title, date, blocks: [text], links: [{ text, url }] }. Menus, footers, banners and hidden text are left out
/// where a tag ends: a quote counts only as the start of a value, as in a browser, so a stray one does not swallow the page
function tagEnd(s, i) {
  for (let val = false; i < s.length; i++) {
    const c = s[i];
    if (c === ">") return i;
    if (val && (c === "\"" || c === "'")) { i = s.indexOf(c, i + 1); if (i < 0) return -1; val = false; }
    else if (c === "=") val = true;
    else if (c !== " " && c !== "\n" && c !== "\t" && c !== "\r") val = false;
  }
  return -1;
}
export function readHtml(html, base) {
  html = String(html).slice(0, MAX_BYTES);
  // a wiki (Wikipedia and most others run the same program): the article alone, without menus, languages and categories
  const wiki = html.search(/<div[^>]{0,200}\sid="mw-content-text"/); let edited = "";
  if (wiki > 0) {
    edited = /"dateModified"\s*:\s*"([^"]{4,40})"/.exec(html)?.[1] || "";
    const e = html.slice(wiki).search(/<div[^>]{0,200}\s(?:class="printfooter"|id="catlinks")/), h = html.search(/<\/head/i);
    html = html.slice(0, h > 0 && h < wiki ? h : 0) + html.slice(wiki, e > 0 ? wiki + e : undefined);
  }
  const NAME = /<(\/?)([a-zA-Z][\w:-]{0,30})/y;
  const st = []; // open elements: { name, skip, main }
  let title = "", date = "", all = [], cur = "", pre = 0, link = null, links = [], m;
  const top = () => st[st.length - 1] || { skip: false, main: false, cell: false, facts: 0 };
  // (code keeps its lines and their indentation: in some languages it means something)
  const code = (s) => s.replace(/\r/g, "").replace(/\u00a0/g, " ").replace(/[ \t]+$/gm, "").replace(/\n{3,}/g, "\n\n").replace(/^\n+|\s+$/g, "");
  const flush = () => { const t = pre ? code(cur) : cur.replace(/[ \t\f\v\r\u00a0]+/g, " ").replace(/ *\n */g, "\n").replace(/\n{2,}/g, "\n").trim(); if (t && !/^([-#|•·\s]*)$/.test(t)) all.push({ t, main: top().main, facts: top().facts }); cur = ""; };
  let boxes = 0;
  const words_ = (s) => { if (top().skip) return; const t = decode(s); cur += pre ? t : t.replace(/\s+/g, " "); if (link) link.text += t; };
  // one pass over the page: every character is looked at a fixed number of times, however broken the page is
  for (let i = 0, lt; i < html.length;) {
    if (html[i] !== "<") { lt = html.indexOf("<", i); if (lt < 0) lt = html.length; words_(html.slice(i, lt)); i = lt; continue; }
    if (html.startsWith("<!--", i)) { const e = html.indexOf("-->", i + 4); if (e < 0) break; i = e + 3; continue; }
    if (html[i + 1] === "!" || html[i + 1] === "?") { const e = html.indexOf(">", i); if (e < 0) break; i = e + 1; continue; }
    NAME.lastIndex = i; m = NAME.exec(html);
    if (!m) { words_("<"); i++; continue; }
    const end = tagEnd(html, i + m[0].length); if (end < 0) break;
    const name = m[2].toLowerCase(), a = html.slice(i + m[0].length, Math.min(end, i + 20000));
    i = end + 1;
    if (m[1]) {
      let at = st.length - 1;
      while (at >= 0 && at > st.length - 60 && st[at].name !== name) at--;
      if (BLOCK.has(name) && !top().skip) { if (name === "tr" || name === "li" || !(name === "p" && top().cell)) flush(); }
      if ((name === "td" || name === "th") && !top().skip) cur += " | ";
      if (name === "pre" && pre) pre--;
      if (name === "a" && link) { const t = link.text.replace(/\s+/g, " ").trim(); if (t.length > 2 && links.length < 1500) links.push({ text: t.slice(0, 120), url: link.url, main: top().main }); link = null; }
      if (at >= 0 && st[at]?.name === name) st.length = at;
      continue;
    }
    if (name === "title" && !title) { const e = html.slice(i, i + 2000); title = strip(e.split(/<\/title/i)[0]); i += Math.max(0, e.search(/<\/title/i)); continue; }
    if (name === "meta") {
      const k = (attr(a, "property") || attr(a, "name")).toLowerCase(), v = attr(a, "content");
      if (k === "og:title" && v) title = v.trim();
      if (!date && /^(article:published_time|date|dc\.date|citation_publication_date|citation_date|article:modified_time)$/.test(k)) date = v;
      continue;
    }
    if (name === "time" && !date) date = attr(a, "datetime");
    if (RAW.has(name) && !a.endsWith("/")) {
      const e = html.slice(i).search(new RegExp("</" + name + "[\\s>]", "i"));
      if (name === "script" && !date && /ld\+json/i.test(a) && e > 0) date = /"datePublished"\s*:\s*"([^"]{4,40})"/.exec(html.slice(i, i + e))?.[1] || "";
      if (e < 0) break;
      i = html.indexOf(">", i + e) + 1 || html.length;
      continue;
    }
    const up = top();
    if (BLOCK.has(name) && !up.skip) {
      if (name !== "p" || !up.cell) flush();
      if (/^h[1-6]$/.test(name)) cur += "# "; else if (name === "li") cur += "- ";
    }
    if (VOID.has(name) || a.endsWith("/")) continue;
    if (name === "pre") pre++;
    const main = up.main || name === "main" || name === "article" || attr(a, "role") === "main";
    const words = main && (name === "main" || name === "article") || name === "body" || name === "html" ? [] : (attr(a, "class") + " " + attr(a, "id")).split(/\s+/);
    const skip = up.skip || (ASIDE.has(name) && !(name === "form" && !up.main)) || (name === "header" && !up.main) || /(^|\s)hidden(\s|=|$)/i.test(a.replace(/"[^"]*"|'[^']*'/g, '""')) || attr(a, "aria-hidden") === "true" || /display\s*:\s*none|visibility\s*:\s*hidden|font-size\s*:\s*0(?![.\d])|opacity\s*:\s*0(?![.\d])/i.test(attr(a, "style")) || words.some((w) => EXTRA.test(w)) || (name === "sup" && words.includes("reference"));
    if (name === "a" && !skip) { let url = ""; try { const h = new URL(attr(a, "href"), base); h.hash = ""; if (/^https?:$/.test(h.protocol)) url = h.href; } catch {} link = url && url !== base ? { text: "", url } : null; }
    st.push({ name, skip, main, cell: up.cell || name === "td" || name === "li", facts: up.facts || (name === "table" && words.includes("infobox") ? ++boxes : 0) });
  }
  flush();
  const len = (v) => v.reduce((n, x) => n + x.t.length, 0);
  const mains = all.filter((x) => x.main), use = len(mains) > 600 ? mains : all;
  // a wiki's box of facts is one block, "Date | July 19, 2026; Attendance | 80,663": a line alone would say nothing
  for (let i = 0; i < use.length; i++) if (use[i].facts) {
    let k = i + 1; while (k < use.length && use[k].facts === use[i].facts) k++;
    const line = (x) => x.t.replace(/\n/g, ", ").replace(/^#+ /, "").replace(/(\s*\|\s*)+$/, "").replace(/^(\s*\|\s*)+/, "");
    use.splice(i, k - i, { ...use[i], t: use.slice(i, k).map(line).filter(Boolean).join("; ").slice(0, 2500) });
  }
  const blocks = []; const seen = new Set();
  for (const { t } of use) { const k = t.length > 40 ? t : ""; if (k && seen.has(k)) continue; seen.add(k); blocks.push(t.replace(/(\s*\|\s*)+$/, "").replace(/^(\s*\|\s*)+/, "")); }
  if (wiki > 0) {
    const end = blocks.findIndex((b, i) => i > 3 && /^# (References|External links|Further reading|Notes|Notes and references|Citations|Bibliography)$/.test(b));
    if (end > 0) blocks.length = end;
    title = title.replace(/ [-\u2013\u2014] Wikipedia$/, ""); date = edited || date;
  }
  return { title, date: day(date), blocks: blocks.filter(Boolean), links: (use === mains ? links.filter((l) => l.main) : links).map(({ text, url }) => ({ text, url })) };
}
const day = (s) => { const m = /(\d{4})[-/](\d{2})(?:[-/](\d{2}))?/.exec(String(s || "")); return m ? m[1] + "-" + m[2] + (m[3] ? "-" + m[3] : "") : ""; };
const site = (u) => { try { return new URL(u).hostname.replace(/^www\./, ""); } catch { return ""; } };
/// a page's letters: by the mark at its start, by what the site or the page says, as UTF-8 if it is that, else as Windows writes western ones
export function charset(r) {
  const b = r.body, as = (h, o) => new TextDecoder(h, o).decode(b, { stream: true }); // (a page that was cut off may end within a letter)
  const mark = b[0] === 0xfe && b[1] === 0xff ? "utf-16be" : b[0] === 0xff && b[1] === 0xfe ? "utf-16le" : b[0] === 0xef && b[1] === 0xbb && b[2] === 0xbf ? "utf-8" : "";
  // (a page that can say so in plain letters is not UTF-16)
  const h = mark || /charset=["']?([\w-]+)/i.exec(r.type)?.[1] || /<meta[^>]{0,200}charset=["']?([\w-]+)/i.exec(b.subarray(0, 4096).toString("latin1"))?.[1]?.replace(/^utf-?16.*/i, "utf-8");
  if (h) try { return as(h); } catch {}
  try { return as("utf-8", { fatal: true }); } catch { return as("windows-1252"); }
}

// ---------------------------------------------------------------- one page
/// { url, site, title, date, blocks, links } or an error in plain words
export async function openPage(raw, o = {}) {
  let u = checkUrl(raw, o.open);
  u.hash = "";
  const st = stackQuestion(u.href);
  if (st) return openStack(u.href, st, o);
  // a paper on arXiv: its page as text instead of the PDF
  if (/(^|\.)arxiv\.org$/.test(u.hostname) && /^\/pdf\//.test(u.pathname)) u = new URL("https://arxiv.org/abs/" + u.pathname.slice(5).replace(/\.pdf$/, ""));
  const r = await get(u.href, o);
  if (r.status !== 200) throw new Error(why(r));
  const isPdf = r.type.includes("application/pdf") || r.body.subarray(0, 5).toString("latin1") === "%PDF-";
  if (isPdf) throw new Error("it is a PDF, which cannot be read here yet");
  const plain = /^text\/(plain|markdown|csv)|application\/json/.test(r.type);
  if (!plain && r.type && !/html|xml/.test(r.type)) throw new Error("it is not a page with text (" + r.type.split(";")[0] + ")");
  const t = charset(r);
  const p = plain ? { title: "", date: "", blocks: t.split(/\n\s*\n/).map((s) => s.trim()).filter(Boolean), links: [] } : readHtml(t, r.url);
  if (p.blocks.join(" ").length < 200) throw new Error(/captcha|verify (that )?you are|enable javascript|unusual traffic|access denied/i.test(t.slice(0, 200000)) ? "the site does not let programs read this page" : "there is almost no text on the page");
  return { url: r.url, site: site(r.url), ...p, title: p.title || site(r.url) };
}

/// a question on Stack Exchange: { site, id }. Its pages turn programs away, its own API gives the same words
export function stackQuestion(url) {
  const m = /^https?:\/\/(?:www\.)?(stackoverflow|superuser|serverfault|askubuntu|stackapps|mathoverflow|[a-z0-9-]+(?:\.meta)?(?=\.stackexchange))\.(?:com|net|stackexchange\.com)\/(?:questions|q)\/(\d+)/i.exec(url);
  return m && { site: m[1].toLowerCase() === "mathoverflow" ? "mathoverflow.net" : m[1].toLowerCase(), id: m[2] };
}
const stackApi = async (path, o) => {
  const base = o.bases?.answers || "https://api.stackexchange.com", j = await json(base + "/2.3/" + path, o);
  if (j.backoff > 0) rest.set(new URL(base).host, Date.now() + j.backoff * 1000); // (they ask for a pause: it is kept)
  return j;
};
async function openStack(url, st, o) {
  const s = "site=" + st.site + "&filter=withbody", text = (h) => readHtml("<main>" + h + "</main>", url).blocks;
  let w = o.have;
  if (!w) { const r = (await stackApi("questions/" + st.id + "?" + s, o)).items?.[0]; if (!r) throw new Error("the page does not exist (any more)"); w = { title: strip(r.title), blocks: text(r.body) }; }
  const a = ((await stackApi("questions/" + st.id + "/answers?order=desc&sort=votes&pagesize=5&" + s, o)).items || []).filter((x) => x.score > -1);
  const top = a.find((x) => x.is_accepted) || a[0], when = top && (top.last_edit_date || top.creation_date);
  return { url, site: site(url), title: w.title, date: when ? new Date(when * 1000).toISOString().slice(0, 10) : "", links: [], part: a.length ? "" : "no answers yet",
    blocks: ["# The question", ...w.blocks, ...a.flatMap((x) => ["# Answer with " + x.score + " votes" + (x.is_accepted ? ", accepted by who asked" : ""), ...text(x.body)])] };
}

// ---------------------------------------------------------------- the passages that matter
const STOP = new Set("a an and are as at be been but by can did do does for from had has have how i if in into is it its me more most my no not of on or our per some such than that the their them then there these they this to us use used using was we were what when where which who why will with would you your about information find get page pages website article details official".split(" "));
export const terms = (s) => (String(s).toLowerCase().normalize("NFKD").replace(/[\u0300-\u036f]/g, "").match(/[\p{L}\p{N}]+(?:\.\d+)*/gu) || []).filter((w) => w.length > 1 && !STOP.has(w) || /^\d$/.test(w)).map((w) => (w.length > 4 ? w.replace(/(ies|es|s|ing|ed)$/, "") : w));
/// the parts of a page that fit the question best, word for word and in the page's order, up to `max` characters; `shown`
/// (a set) keeps what was given out before, which is not given again
export function passages(page, goal, max = 6000, shown = new Set()) {
  const chunks = []; let c = null, head = "";
  for (const b of page.blocks) {
    // (one line: a piece of code may begin with "# a comment")
    if (/^# [^\n]*$/.test(b)) { head = b; c = null; continue; }
    // a very long block is cut at sentence ends, code at the end of a line
    for (const part of b.length > 1400 ? b.match(b.includes("\n") ? /[\s\S]{1,1100}(?=\n|$)|[\s\S]{1,1100}/g : /[\s\S]{1,1100}(?:[.!?](?=\s)|$)|[\s\S]{1,1100}/g).map((x) => x.replace(/^\n/, "")) : [b]) {
      if (!c || c.len + part.length > 1100) { c = { head, t: [], len: 0, i: chunks.length }; chunks.push(c); }
      c.t.push(part); c.len += part.length;
    }
  }
  const want = [...new Set(terms(goal))], n = chunks.length || 1;
  const bags = chunks.map((x) => { const m = new Map(); for (const w of terms(x.head + " " + x.head + " " + x.t.join(" "))) m.set(w, (m.get(w) || 0) + 1); return m; });
  const avg = chunks.reduce((s, x) => s + x.len, 0) / n || 1;
  for (const x of chunks) {
    x.s = x.i === 0 ? 0.6 : 0;
    for (const w of want) {
      const tf = bags[x.i].get(w); if (!tf) continue;
      const df = bags.reduce((k, b) => k + (b.has(w) ? 1 : 0), 0);
      x.s += Math.log(1 + (n - df + 0.5) / (df + 0.5)) * (tf * 2.2) / (tf + 1.2 * (0.35 + 0.65 * x.len / avg));
    }
  }
  const pick = []; let size = 0;
  for (const x of [...chunks].sort((a, b) => b.s - a.s || a.i - b.i)) {
    if (shown.has(x.i)) continue;
    if (size + x.len > max && pick.length) continue;
    if (x.s <= 0 && pick.length) break;
    pick.push(x); size += x.len;
  }
  let last = -1, h = null; const outp = [];
  for (const x of pick.sort((a, b) => a.i - b.i)) {
    if (last >= 0 && x.i !== last + 1) outp.push("[...]");
    if (x.head && x.head !== h) outp.push(x.head);
    h = x.head; last = x.i; outp.push(...x.t); shown.add(x.i);
  }
  return { text: outp.join("\n"), best: Math.max(0, ...chunks.map((x) => x.s)), whole: shown.size >= chunks.length };
}

// ---------------------------------------------------------------- is the quote really there?
const norm = (s) => String(s).normalize("NFKC").toLowerCase().replace(/[‘’‚‛′`]/g, "'").replace(/[“”„‟″]/g, "\"").replace(/[‐‑‒–—―−]/g, "-");
const WORD = /[\p{L}\p{N}]+(?:[.,:'-][\p{L}\p{N}]+)*%?/gu;
const wordsAt = (s) => { const v = []; for (const m of s.matchAll(WORD)) v.push({ w: norm(m[0]).replace(/[^\p{L}\p{N}.%]/gu, ""), a: m.index, b: m.index + m[0].length }); return v; };
/// the page's own words for a quote: { text, exact } or null. A quote that is off by a word or two is put right from the
/// page; anything further off is not on the page
export function findQuote(text, quote) {
  const parts = String(quote).split(/\s*(?:\[?\.\.\.\]?|\[?…\]?)\s*/).filter((p) => terms(p).length > 1 || /\d/.test(p));
  if (!parts.length) return null;
  const T = wordsAt(text), got = [];
  let exact = true;
  for (const p of parts) {
    const Q = wordsAt(p).map((x) => x.w); if (!Q.length) return null;
    let hit = null;
    for (let i = 0; i + Q.length <= T.length && !hit; i++) { let k = 0; while (k < Q.length && T[i + k].w === Q[k]) k++; if (k === Q.length) hit = [i, i + k - 1]; }
    if (!hit) {
      if (Q.length < 6) return null;
      // the window of the page that shares the most words, in order
      exact = false;
      const set = new Set(Q); let best = 0;
      for (let i = 0; i < T.length; i++) {
        if (!set.has(T[i].w) || (i && set.has(T[i - 1].w) && best)) continue;
        const W = T.slice(i, i + Q.length + 3).map((x) => x.w), s = lcs(Q, W);
        if (s.n > best) { best = s.n; hit = [i + s.a, i + s.b]; }
      }
      if (!hit || best / Q.length < 0.85) return null;
      // a number that differs is a different statement
      const have = new Set(T.slice(hit[0], hit[1] + 1).map((x) => x.w));
      if (Q.some((w) => /\d/.test(w) && !have.has(w))) return null;
    }
    const end = T[hit[1]].b;
    got.push(text.slice(T[hit[0]].a, end) + (/^[.!?)"”’\]]{1,3}(?=\s|$)/.exec(text.slice(end, end + 4))?.[0] || ""));
  }
  return { text: got.join(" … ").replace(/\s+/g, " "), exact };
}
function lcs(a, b) {
  const d = Array.from({ length: a.length + 1 }, () => new Uint16Array(b.length + 1));
  for (let i = 1; i <= a.length; i++) for (let j = 1; j <= b.length; j++) d[i][j] = a[i - 1] === b[j - 1] ? d[i - 1][j - 1] + 1 : Math.max(d[i - 1][j], d[i][j - 1]);
  let i = a.length, j = b.length, lo = b.length, hi = 0;
  while (i && j) { if (a[i - 1] === b[j - 1] && d[i][j] === d[i - 1][j - 1] + 1) { lo = Math.min(lo, j - 1); hi = Math.max(hi, j - 1); i--; j--; } else if (d[i - 1][j] >= d[i][j - 1]) i--; else j--; }
  return { n: d[a.length][b.length], a: lo, b: hi };
}
/// the numbers of a sentence that its source does not have (years, amounts, percentages; "1,200", "1.200" and "1200" are the same). "-5" and "5" are
/// two numbers, but "it fell by 5" and "5 below zero" may stand for "-5"
export function strayNumbers(sentence, text) {
  const nums = (s) => (norm(s).match(/(?:(?<![\p{L}\p{N}.,%)\]])-)?\d+(?:[.,]\d+)*/gu) || []).map((x) => x.replace(/[.,](?=\d{3}(\D|$))/g, "").replace(/[.,]0+$/, ""));
  const have = new Set(nums(text)), down = /minus|negativ|below|under|down|f[ae]ll|drop|lower|less|los[est]|declin|decreas|reduc|shr[aiu]nk|cut|unter|gefallen|gesunken|sank|weniger|r[u\u00fc]ckgang|verl(?:or|ust)/.test(norm(sentence));
  return [...new Set(nums(sentence))].filter((x) => !have.has(x) && !(down && have.has("-" + x)));
}
/// a sentence about one year on a quote about another: "opened in 1920", with "opened in 1931" for proof (the year may come from the
/// question, so it is no stray number)
export function otherYear(sentence, quote, title = "") {
  const y = (s) => (String(s).match(/\b(1[0-9]|20)\d\d\b/g) || []), has = y(quote), says = y(sentence);
  return has.length > 0 && says.length > 0 && !says.some((x) => has.includes(x) || y(title).includes(x));
}
const ENGLISH = new Set("the of and to in is was are were for on that it with as by be at from this which not has have or an".split(" "));
const english = (s) => (String(s).toLowerCase().match(/[a-z]+/g) || []).filter((w) => ENGLISH.has(w)).length > 1;
const root = (w) => w.replace(/(ing|ed|es|s|ly|ion|er|e)$/, "").slice(0, 6);
/// a sentence that shares almost no word with its quote says something the quote does not. Measured on 71 sentences of a small
/// model (Dec 2026): 7 were below 0.28, and 5 of those did say more than their quote. Only between English and English: a
/// sentence in another language than its page shares no words with it and is left alone.
export function saysLittle(sentence, quote, known = "") { return overlap(sentence, quote, known) < 0.28; }
/// does a text touch what is asked, beyond what the page is about anyway? ("Cooked rice" says nothing yet on how long it keeps)
export function onTopic(text, question, title) {
  const t = new Set(terms(title).map(root)), own = terms(question).map(root).filter((x) => !t.has(x)), have = new Set(terms(text).map(root));
  return !own.length || own.some((x) => have.has(x));
}
/// the share of a sentence's words that its quote has; words of the question and the page's title count neither way
export function overlap(sentence, quote, known = "") {
  if (!english(sentence) || !english(quote)) return 1;
  const have = new Set(terms(quote).map(root)), given = new Set(terms(known).map(root)), w = [...new Set(terms(sentence).map(root))].filter((x) => have.has(x) || !given.has(x));
  return w.length > 1 ? w.filter((x) => have.has(x)).length / w.length : 1;
}

// ---------------------------------------------------------------- the offline library (Kiwix files, served on this PC by kiwix-serve)
/// the page's address on the real site, so that a link in an answer leads somewhere: by the file's name
export function realUrl(book, p) {
  const name = book.replace(/_\d{4}-\d{2}[a-z]?$/, ""), m = /^([a-z]+(?:\.[a-z.]+)?)_([a-z]{2,3})_([\w.~-]+)/.exec(name);
  if (!m) return "";
  const [, what, lang, rest] = m;
  if (/^(wikipedia|wikivoyage|wiktionary|wikibooks|wikiquote|wikisource|wikiversity)$/.test(what)) return "https://" + lang + "." + what + ".org/wiki/" + p;
  if (what === "devdocs") return "https://devdocs.io/" + rest + "/" + p;
  if (what === "ifixit") return "https://www.ifixit.com/" + p;
  if (what.includes(".")) return "https://" + (/^[a-z0-9-]+(\.[a-z0-9-]+)+\//i.test(p) ? p : what + "/" + p);
  return "";
}
const ownPage = async (base, p, o) => { const r = await get(base + p, { ...o, open: new URL(base).host, timeout: 30_000 }); if (r.status !== 200) throw new Error("the offline library answered with an error (" + r.status + ")"); return r; };
/// (o.book: only in that file)
async function findOffline(s, o) {
  const base = o.library, v = [], only = o.book ? "&content=" + encodeURIComponent(o.book) : "";
  let w = keywords(s);
  // the library wants every word on the page: with too many words there is nothing, so the last ones go first
  for (let k = 0; k < 4 && w.length && v.length < 3; k++, w = w.slice(0, Math.max(1, Math.ceil(w.length * 0.6)))) {
    const x = (await ownPage(base, "/search?format=xml&pageLength=8&pattern=" + encodeURIComponent(w.join(" ")) + only, o).catch((e) => { if (/\(400\)/.test(e.message)) return null; throw e; }))?.body.toString("utf8") || "";
    for (const m of x.matchAll(/<item>([\s\S]*?)<\/item>/g)) {
      const g = (t) => strip(decode(new RegExp("<" + t + ">([\\s\\S]*?)</" + t + ">").exec(m[1])?.[1] || "").replace(/<\/?b>/g, ""));
      const at = /^\/content\/([^/]+)\/(.+)$/.exec(g("link")); if (!at || v.some((r) => r.offline === g("link"))) continue;
      v.push({ title: g("title"), url: realUrl(at[1], at[2]) || "https://library.kiwix.org/content/" + at[1] + "/" + at[2], offline: g("link"), snippet: g("description").replace(/^\.+|\.+$/g, "").slice(0, 420), date: day(/_(\d{4}-\d{2})[a-z]?$/.exec(at[1])?.[1]), book: strip(/<book>\s*<title>([\s\S]*?)<\/title>/.exec(m[1])?.[1]) });
    }
    if (w.length === 1) break;
  }
  return v.slice(0, 8);
}
export const offline = findOffline;
/// the pages of one file whose title has this word
export async function offlineTitles(word, o) {
  const j = JSON.parse((await ownPage(o.library, "/suggest?count=5&content=" + encodeURIComponent(o.book) + "&term=" + encodeURIComponent(word), o)).body.toString("utf8"));
  return j.filter((x) => x.kind === "path" && x.path).map((x) => ({ title: decode(x.value), offline: "/content/" + o.book + "/" + x.path.split("/").map(encodeURIComponent).join("/"), url: realUrl(o.book, x.path) }));
}
/// a page of the offline library: `at` is the place a search of it gave, never an address from the model
export async function openOffline(at, real, o) {
  const r = await ownPage(o.library, at, o), p = readHtml(charset(r), real);
  return { url: real, site: site(real), ...p, title: p.title || real, date: day(/_(\d{4}-\d{2})[a-z]?\//.exec(at)?.[1]), part: "offline copy" };
}

// ---------------------------------------------------------------- searching
const q = encodeURIComponent;
export const keywords = (s) => [...new Set((s.match(/[\p{L}\p{N}][\p{L}\p{N}.+#_'-]*/gu) || []).filter((x) => terms(x).length))];
/// a small model takes the year it was trained in for this one: when the question is about now and names no year, the searches ask
/// for this year
export function thisYear(query, question, year = new Date().getFullYear()) {
  if (/\b(19|20)\d\d\b/.test(question) || !/\b(now|nowadays|currently?|today|newest|latest|best|recent(ly)?|this (year|month|week)|up to date)\b/i.test(question)) return query;
  return query.replace(/\b20[12]\d\b/g, (y) => (+y < year && +y > year - 5 ? String(year) : y));
}
/// Stack Exchange has a site for most everyday matters: the first one whose words are in the question, else Stack Overflow
const SISTERS = [
  ["cooking", /\b(cook(ed|ing)?|fridge|freez(e|er|ing)|recipes?|bak(e|ing)|oven|boil(ed|ing)?|leftovers?|meat|chicken|rice|dough|sauce|spices?)\b/i],
  ["3dprinting", /\b(3d[ -]?print\w*|filament|pla|petg|slicer)\b/i],
  ["mechanics", /\b(car|cars|engine oil|brakes?|gearbox|transmission|tyres?|tires?|motorcycle|diesel)\b/i],
  ["bicycles", /\b(bikes?|bicycles?|derailleur)\b/i],
  ["diy", /\b(drywall|plumbing|toilet|faucet|drill|insulation|roof|heat pump|furnace|thermostat|breaker|wall|paint(ing)?|tiles?|deck|water heater)\b/i],
  ["gardening", /\b(gardens?|soil|lawn|tomato(es)?|plants?|fertili[sz]er|compost|prun(e|ing))\b/i],
  ["pets", /\b(dogs?|cats?|puppy|kitten|aquarium|hamster)\b/i],
  ["money", /\b(mortgage|tax(es)?|401k|ira|credit (card|score)|loans?|interest rates?|savings account|invest(ing|ment)?)\b/i],
  ["travel", /\b(visas?|passport|airports?|flights?|layover|airline|customs)\b/i],
  ["askubuntu", /\bubuntu\b/i], ["android", /\bandroid (phone|tablet|settings?)\b/i], ["apple", /\b(macbook|macos|iphone|ipad|imac)\b/i],
  ["electronics", /\b(resistors?|capacitors?|transistors?|mosfet|voltage|solder(ing)?|circuits?|pcb)\b/i],
  ["superuser", /\b(windows|laptop|router|wi-?fi|vpn|wireguard|printer|usb|bios|driver|ssd|hard drive|monitor|graphics card|ethernet)\b/i],
  ["unix", /\b(linux|debian|arch|systemd|bash|ssh)\b/i],
  ["astronomy", /\b(planets?|exoplanets?|telescopes?|galax(y|ies)|black holes?|moon|comets?)\b/i],
  ["physics", /\b(quantum|relativity|thermodynamics?|photons?|gravity|aurora|northern lights)\b/i],
  ["english", /\b(grammar|synonym|idiom|etymology|pronounc\w+)\b/i],
];
export const sister = (s) => SISTERS.find((x) => x[1].test(s))?.[0] || "stackoverflow";
const PAPERS = {
  async all(s, o) {
    const j = await json((o.bases?.papers || "https://api.openalex.org") + "/works?per-page=5&select=title,doi,publication_date,abstract_inverted_index,best_oa_location,cited_by_count&search=" + q(s.slice(0, 300)), o);
    return (j.results || []).map((r) => {
      const w = []; for (const [k, at] of Object.entries(r.abstract_inverted_index || {})) for (const i of at) if (i < 400) w[i] = k;
      const full = strip(w.join(" "));
      return { title: strip(r.title), url: r.best_oa_location?.landing_page_url || r.doi || "", snippet: full.slice(0, 420), full, date: day(r.publication_date) };
    });
  },
  async health(s, o) {
    const j = await json((o.bases?.papers || "https://www.ebi.ac.uk") + "/europepmc/webservices/rest/search?format=json&resultType=core&pageSize=5&query=" + q(keywords(s).join(" ").slice(0, 300)), o);
    // (its page is a program that a reader sees as empty, so the summary is what is read; `only` says so)
    return (j.resultList?.result || []).filter((r) => r.abstractText?.length > 200 && r.id && r.source).map((r) => { const full = strip(String(r.abstractText).replace(/<\/h4>/g, ": ").replace(/<h4>/g, " ")); return { title: strip(r.title), url: "https://europepmc.org/article/" + q(r.source) + "/" + q(r.id), snippet: full.slice(0, 420), full, only: true, date: day(r.firstPublicationDate) }; });
  },
};
/// each source: { id, name, what, needs a key?, find(query, options) -> [{ title, url, snippet, date }] }
export const SOURCES = {
  library: { name: "Offline library", own: true, find: findOffline },
  brave: { name: "Brave Search", key: true, async find(s, o) {
    const j = await json((o.bases?.brave || "https://api.search.brave.com") + "/res/v1/web/search?count=8&q=" + q(s.slice(0, 390)), { ...o, headers: { "x-subscription-token": o.keys.brave } });
    return (j.web?.results || []).map((r) => ({ title: strip(r.title), url: r.url, snippet: strip([r.description, ...(r.extra_snippets || []).slice(0, 1)].join(" ")), date: day(r.page_age) }));
  } },
  wikipedia: { name: "Wikipedia", async find(s, o) {
    const j = await json((o.bases?.wikipedia || "https://en.wikipedia.org") + "/w/api.php?action=query&list=search&srlimit=5&format=json&formatversion=2&srsearch=" + q(s.slice(0, 290)), o);
    return (j.query?.search || []).map((r) => ({ title: r.title, url: "https://en.wikipedia.org/wiki/" + q(r.title.replace(/ /g, "_")).replace(/%2C/g, ",").replace(/%3A/g, ":"), snippet: strip(r.snippet), date: "" }));
  } },
  // health and life sciences come from Europe PMC (free, no account, with the papers' summaries), everything else from OpenAlex,
  // which gives a PC without a key about a hundred searches a day
  papers: { name: "Research papers", async find(s, o) {
    const [a, b] = await Promise.allSettled([PAPERS.health(s, o), PAPERS.all(s, o)]);
    if (a.status === "rejected" && b.status === "rejected") throw a.reason;
    const x = a.value || [], y = b.value || [], out = [], seen = new Set();
    for (let i = 0; i < 5; i++) for (const r of [x[i], y[i]]) { const t = r?.title.toLowerCase(); if (r && !seen.has(t)) { seen.add(t); out.push(r); } }
    return out.slice(0, 7);
  } },
  answers: { name: "Questions and answers", async find(s, o) {
    const w = keywords(s).join(" ").slice(0, 200); if (!w) return [];
    const j = await stackApi("search/advanced?order=desc&sort=relevance&pagesize=4&site=" + sister(s + " " + (o.question || "")) + "&filter=withbody&q=" + q(w), o);
    return (j.items || []).filter((r) => r.is_answered).map((r) => ({ title: strip(r.title), url: r.link, snippet: strip(r.body).slice(0, 300), have: { title: strip(r.title), blocks: readHtml("<main>" + r.body + "</main>", r.link).blocks }, date: r.creation_date ? new Date(r.creation_date * 1000).toISOString().slice(0, 10) : "" }));
  } },
  hackernews: { name: "Hacker News", async find(s, o) {
    const j = await json((o.bases?.hackernews || "https://hn.algolia.com") + "/api/v1/search?tags=story&hitsPerPage=5&query=" + q(s.slice(0, 200)), o);
    return (j.hits || []).filter((r) => r.url && r.points > 4).map((r) => ({ title: strip(r.title), url: r.url, snippet: strip(r.story_text).slice(0, 300) || "Linked on Hacker News (" + r.points + " points).", date: day(r.created_at) }));
  } },
};
const memo = new Map(); // what a source said, so that the same words are not sent to it twice
const SOON = 1200; // (milliseconds)
/// several wordings that are asked at once share one of these (`o.together`): what one of them finds is enough for all
export const together = () => { let enough; const ripe = new Promise((y) => (enough = y)); return { ripe, enough }; };
/// ask every source that is on, at the same time, and put the results in one list: [{ title, url, snippet, date, from }].
/// Once one of them has found something the slower ones get a moment longer and no more: a medical database takes three to
/// eight seconds, and every search used to wait for it. What comes later is not lost: `o.late` gets it
export async function search(query, o = {}) {
  const on = (o.sources || ["wikipedia"]).filter((k) => SOURCES[k] && (!SOURCES[k].key || o.keys?.[k]) && (!SOURCES[k].own || o.library));
  const want = new Set(terms(query)), brave = on.includes("brave");
  // the web search's own order counts; the others give their best first, and what shares no word with the query is left out
  const mix = (lists) => {
    const seen = new Set(), results = [];
    for (let i = 0; i < 8; i++) for (const { k, v } of lists) {
      const r = v[i]; if (!r?.url || !r.title) continue;
      try { checkUrl(r.url, o.open); } catch { continue; }
      const key = r.url.replace(/^https?:\/\/(www\.)?/, "").replace(/\/$/, ""); if (seen.has(key)) continue;
      const have = new Set(terms(r.title + " " + r.snippet)); const share = [...want].filter((x) => have.has(x)).length / (want.size || 1);
      if (k !== "brave" && share < 0.34) continue;
      seen.add(key); results.push({ ...r, snippet: r.snippet.slice(0, 420), from: SOURCES[k].name, share });
    }
    if (!brave) results.sort((a, b) => b.share - a.share);
    return results.slice(0, brave ? 10 : 8);
  };
  const lists = [], g = o.together || together(); let timer;
  const all = Promise.all(on.map(async (k, i) => {
    const once = k + " " + query.toLowerCase().trim(); let v = memo.get(once), error;
    if (!v) try { v = await SOURCES[k].find(query, { ...o, timeout: 7_000 }); memo.set(once, v); if (memo.size > 300) memo.delete(memo.keys().next().value); } catch (e) { if (o.signal?.aborted) throw e; v = []; error = SOURCES[k].name + ": " + (e.message || e); }
    lists[i] = { k, v, error };
    if (!timer && mix([lists[i]]).length) { timer = setTimeout(g.enough, SOON); timer.unref(); }
  }));
  await Promise.race([all, g.ripe]);
  const now = lists.filter(Boolean), slow = on.filter((k) => !now.some((l) => l.k === k));
  if (slow.length) all.then(() => o.late?.(mix(lists.filter((l) => slow.includes(l.k))))).catch(() => {});
  return { results: mix(now), errors: now.map((l) => l.error).filter(Boolean), asked: now.map((l) => SOURCES[l.k].name) };
}
/// how a research chat says that it has no answer: the model that asked is told what that means (lookup.ts)
export const NOTHING = ["found no answer I can back up", "I could not find a page that answers this"];
