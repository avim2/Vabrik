// What stands on a page, for a model that cannot see it: things with numbers, and the words between them. It runs in a world of its own
// beside the page's scripts: they cannot see or change it. It reads; the pressing and writing is done by the browser itself (run.rs).
(() => {
  if (globalThis.V) return;
  const V = (globalThis.V = { doc: Math.random().toString(36).slice(2), els: new Map(), nums: new WeakMap(), next: 1 });
  // (when the page last changed: a step is over when it stands still)
  V.t = performance.now();
  new MutationObserver(() => { V.t = performance.now(); }).observe(document, { subtree: true, childList: true, characterData: true });
  V.still = () => [document.readyState, Math.round(performance.now() - V.t), location.href];
  const MOST = 3000;
  const flat = (s) => (s || "").replace(/[\s\u00a0\u200b]+/g, " ").trim();
  const short = (s, n) => { s = flat(s); return s.length > n ? s.slice(0, n - 1) + "\u2026" : s; };
  const attr = (e, a) => (e.getAttribute && e.getAttribute(a)) || "";
  const shown = (e) => {
    const r = e.getBoundingClientRect();
    if (r.width < 1 || r.height < 1) return null;
    const s = e.ownerDocument.defaultView.getComputedStyle(e);
    return s.visibility === "hidden" || s.visibility === "collapse" ? null : { r, s };
  };
  const PRESS = new Set(["button", "submit", "reset", "image"]);
  const ROLE = { button: "button", link: "link", checkbox: "tick", switch: "tick", radio: "choice", menuitemcheckbox: "tick", menuitemradio: "choice", textbox: "box", searchbox: "box", combobox: "list", listbox: "",
    option: "item", menuitem: "menu", tab: "tab", slider: "slider", spinbutton: "box", treeitem: "tree" };
  const kind = (e, s) => {
    const t = e.tagName, y = (e.type || "").toLowerCase();
    if (t === "INPUT") {
      if (y === "hidden") return "";
      if (PRESS.has(y)) return "button";
      if (y === "checkbox") return attr(e, "role") === "radio" ? "choice" : "tick";
      if (y === "radio") return "choice";
      if (y === "range") return "slider";
      if (y === "file") return "file";
      return "box";
    }
    // (a box to tick that is drawn by its label, with the real one hidden)
    if (t === "LABEL") { const c = e.control, y2 = c ? (c.type || "").toLowerCase() : ""; return c && ["checkbox", "radio", "file"].includes(y2) && !shown(c) ? { checkbox: "tick", radio: "choice", file: "file" }[y2] : ""; }
    if (t === "TEXTAREA") return "box";
    if (t === "SELECT") return "list";
    if (e.isContentEditable && !(e.parentElement && e.parentElement.isContentEditable)) return "box";
    const r = attr(e, "role").toLowerCase().split(" ")[0];
    if (r in ROLE) return ROLE[r];
    if (t === "BUTTON" || t === "SUMMARY") return "button";
    if (t === "A" && e.hasAttribute("href")) return "link";
    // (a page that made a button out of a plain box: the hand says so)
    if (s.cursor === "pointer" && !["LABEL", "BODY", "HTML"].includes(t)) {
      const p = e.parentElement;
      if (e.hasAttribute("onclick") || e.hasAttribute("tabindex") || !p || p.ownerDocument.defaultView.getComputedStyle(p).cursor !== "pointer") return flat(e.innerText || attr(e, "aria-label") || attr(e, "title")) ? "button" : "";
    }
    return "";
  };
  const byId = (e, ids) => ids.split(/\s+/).map((i) => { const x = e.getRootNode().getElementById && e.getRootNode().getElementById(i); return x ? x.innerText || x.textContent : ""; }).join(" ");
  // a label's own words, without those of the list or box inside it
  const bare = (l) => { if (!l.querySelector("select,textarea,input,button")) return l.innerText; const c = l.cloneNode(true); c.querySelectorAll("select,textarea,input,button,script,style").forEach((x) => x.remove()); return c.textContent; };
  // the words right before a box that has no label of its own
  const near = (e) => { let p = e; for (let i = 0; i < 3 && p && p !== document.body; i++, p = p.parentElement) for (let s = p.previousSibling; s; s = s.previousSibling) { if (["SCRIPT", "STYLE"].includes(s.nodeName)) continue; const t = flat(s.textContent); if (t) return t.length <= 60 ? t : ""; } return ""; };
  const name = (e, k) => {
    let n = attr(e, "aria-labelledby") ? byId(e, attr(e, "aria-labelledby")) : "";
    n = flat(n) || flat(attr(e, "aria-label"));
    if (!n && (k === "button" && e.tagName === "INPUT")) n = flat(e.value) || flat(e.alt) || (e.type === "submit" ? "Submit" : "");
    if (!n && e.labels && e.labels.length) n = flat([...e.labels].map(bare).join(" "));
    if (!n && !["box", "list", "slider", "file"].includes(k)) n = flat(e.innerText) || flat([...e.querySelectorAll("img[alt],svg title")].map((i) => i.alt || i.textContent).join(" "));
    n = n || flat(attr(e, "placeholder")) || flat(attr(e, "title")) || (["box", "list", "slider", "file"].includes(k) ? near(e) : "") || flat(attr(e, "name")) || flat(attr(e, "data-testid")).replace(/[-_]/g, " ");
    return short(n, 110).replace(/"/g, "'");
  };
  // what only the person fills in: known by its kind, by anything the page calls it, and by what it was once ("Show password" makes a plain box of it)
  const once = new WeakSet();
  const theirs = (e) => {
    const a = attr(e, "autocomplete").toLowerCase();
    if (e.type === "password" || /current-password|new-password/.test(a)) once.add(e);
    if (once.has(e)) return "a password";
    const own = [...(e.labels || [])].map(bare).concat(attr(e, "aria-label"), attr(e, "aria-labelledby") ? byId(e, attr(e, "aria-labelledby")) : "").filter((t) => flat(t));
    const l = [a, attr(e, "name"), e.id, attr(e, "placeholder"), attr(e, "title"), attr(e, "data-testid"), ...own, own.length ? "" : near(e)]
      .map((t) => flat(short(t, 200).replace(/([a-z])([A-Z0-9])/g, "$1 $2").replace(/[_\-.:*\[\]\/]+/g, " ")).toLowerCase());
    const any = (r) => l.some((t) => r.test(t));
    if (any(/\b(otp|totp|2 ?fa|mfa|one time (pass ?\w*|code|pin)|(verification|security|authentication|authenticator|auth|sms|login|sign in) code)\b/)) return "a one-time code";
    if (e.maxLength === 1) { const n = (e.form || e.getRootNode()).querySelectorAll("input[maxlength='1']").length; if (n >= 4 && n <= 10) return "a one-time code"; }
    if (any(/\bcc (number|num|csc|cvc|cvv|exp\w*|name)\b|\bcard ?(number|num|no|nr)\b|\b(cvv|cvc|cvn)\b|\biban\b|\b(bank )?account ?(number|num|no|nr)\b|\brouting ?(number|num|no)\b|\bsort code\b|\b(swift|bic)( code)?$|\b(kontonummer|kartennummer)\b/)) return "card or bank details";
    if (any(/\b(pass ?words?|pass ?codes?|pass ?phrases?|passwd|pwd|passwort|kennwort|mot de passe|contrase\u00f1a|senha|wachtwoord)\b/) || any(/^((enter|your|new|current|confirm|repeat|the) )*pin( ?(code|number|no))?$/)) return "a password";
    const c = e.ownerDocument.defaultView.getComputedStyle(e).webkitTextSecurity;
    return c && c !== "none" ? "a password" : "";
  };
  const number = (e) => { let n = V.nums.get(e); if (!n) { n = V.next++; V.nums.set(e, n); V.els.set(n, new WeakRef(e)); } return n; };
  V.el = (n) => { const w = V.els.get(n), e = w && w.deref(); return e && e.isConnected ? e : null; };
  // where a frame of the same site stands in the page
  const shift = (e) => { let x = 0, y = 0, w = e.ownerDocument.defaultView; while (w && w !== window) { const f = w.frameElement; if (!f) break; const r = f.getBoundingClientRect(); x += r.left + f.clientLeft; y += r.top + f.clientTop; w = f.ownerDocument.defaultView; } return [x, y]; };
  const front = () => {
    const l = [...document.querySelectorAll("dialog[open],[aria-modal=true],[role=alertdialog]")].filter((e) => shown(e) && (e.tagName !== "DIALOG" || e.matches(":modal")));
    return l.pop() || null;
  };
  const one = (e, k) => {
    const o = { n: number(e), k, t: name(e, k) };
    const pw = k === "box" ? theirs(e) : "";
    if (pw) o.pw = pw;
    else if (k === "box") o.v = short(e.isContentEditable ? e.innerText : e.value, 200);
    else if (k === "list") o.v = short(e.tagName === "SELECT" ? [...e.selectedOptions].map((x) => x.text).join(", ") : e.value !== undefined ? e.value : attr(e, "aria-valuetext") || e.innerText, 80);
    else if (k === "slider") o.v = String(e.value !== undefined ? e.value : attr(e, "aria-valuenow"));
    // (a switch does something at once; a box to tick waits for the rest of its form)
    if (k === "tick" && (e.tagName !== "INPUT" && e.tagName !== "LABEL" || attr(e, "role") === "switch")) o.sw = true;
    if (k === "tick" || k === "choice") o.on = (e.tagName === "LABEL" ? e.control : e).checked === true || attr(e, "aria-checked") === "true";
    if (k === "tab" || k === "item") { if (attr(e, "aria-selected") === "true") o.on = true; }
    if (e.disabled === true || attr(e, "aria-disabled") === "true") o.off = true;
    if (k === "link" && e.host && e.host !== location.host) o.to = e.host;
    return o;
  };
  V.look = () => {
    const out = [], frames = [], modal = front();
    let human = false;
    let line = "", at = null, dead = false;
    const vh = innerHeight, vw = innerWidth;
    const where = (r, dy) => { const y = (r.top + r.bottom) / 2 + dy; return y < 0 ? 0 : y > vh ? 2 : 1; };
    const flush = () => { const t = flat(line).replace(/^\| | \|$/g, ""); if (t && at !== null) out.push({ k: "text", t: short(t, 600), w: at }); line = ""; at = null; };
    // `quiet`: the words of a label, which its box says already
    const walk = (nodes, dy, quiet) => {
      for (const n of nodes) {
        if (out.length >= MOST) { dead = true; return; }
        if (n.nodeType === 3) { if (quiet) continue; if (n.data.trim()) { line += n.data; } else if (line && !line.endsWith(" ")) line += " "; continue; }
        if (n.nodeType !== 1 || ["SCRIPT", "STYLE", "NOSCRIPT", "TEMPLATE", "HEAD"].includes(n.tagName)) continue;
        if (attr(n, "aria-hidden") === "true" && !n.matches("input,select,textarea")) continue;
        const s = n.ownerDocument.defaultView.getComputedStyle(n);
        if (s.display === "none") continue;
        if (s.display === "contents" || n.tagName === "SLOT") { walk(n.tagName === "SLOT" && n.assignedNodes().length ? n.assignedNodes() : (n.shadowRoot || n).childNodes, dy, quiet); continue; }
        const inline = s.display.startsWith("inline") && s.display !== "inline-block" && s.display !== "inline-flex";
        const r = n.getBoundingClientRect();
        if (n.tagName === "BR") { line += " "; continue; }
        if (n.tagName === "IFRAME" || n.tagName === "FRAME") {
          if (/captcha|turnstile|challenges\.cloudflare|arkoselabs|geo\.captcha-delivery/i.test(n.src || "") && r.height > 30) human = true;
          if (r.width < 8 || r.height < 8 || s.visibility === "hidden") continue;
          let d = null; try { d = n.contentDocument; } catch {}
          if (d && d.body && n.src.indexOf("http") !== 0 || d && d.body && d.body.childNodes.length) { flush(); walk([d.body], dy + r.top, false); flush(); }
          else { let h = ""; try { h = new URL(n.src).host; } catch {} if (h && !frames.includes(h)) frames.push(h); }
          continue;
        }
        const hidden = s.visibility === "hidden" || s.visibility === "collapse", gone = r.width < 1 || r.height < 1;
        const k = hidden ? "" : kind(n, s);
        if (k && (!gone || k === "file") && r.right > 0 && r.bottom + scrollY > 0 && r.left < vw + scrollX + 3000) {
          const o = one(n, k), w = where(r, dy);
          const beside = [...(n.parentNode ? n.parentNode.childNodes : [])].some((x) => x.nodeType === 3 && x.data.trim().length > 1);
          if (k === "link" && inline && beside && o.t) { if (at === null) at = w; line += " " + o.t + " [" + o.n + (o.to ? " to " + o.to : "") + "] "; o.in = true; o.w = w; out.push(o); continue; }
          flush(); o.w = w; out.push(o);
          // (what a made-up button holds inside it is told as well, when it is more than its name)
          if (k === "button" && n.tagName !== "BUTTON" && n.tagName !== "INPUT" && n.querySelector("a[href],button,input,select,textarea")) walk((n.shadowRoot || n).childNodes, dy, false);
          continue;
        }
        if (n.tagName === "IMG") { if (!hidden && !gone && flat(n.alt)) { if (at === null) at = where(r, dy); line += " (picture: " + short(n.alt, 90) + ") "; } continue; }
        const cell = n.tagName === "TD" || n.tagName === "TH", kids = n.shadowRoot ? [...n.shadowRoot.childNodes] : n.childNodes;
        if (hidden && !n.childElementCount) continue;
        if (!inline && !cell) flush();
        if (cell && flat(line)) line += " | ";
        const h = /^H([1-6])$/.exec(n.tagName);
        if (at === null && !gone) at = where(r, dy);
        const was = out.length;
        walk(kids, dy, quiet || (n.tagName === "LABEL" && !!n.control && !!shown(n.control)));
        if (h && flat(line)) line = "# " + flat(line);
        if (!inline && !cell) flush();
        if (inline && out.length === was && line && !/\s$/.test(line) && s.display !== "inline") line += " ";
      }
    };
    walk(modal ? [modal] : document.body ? [document.body] : [], 0, false);
    flush();
    return { doc: V.doc, title: short(document.title, 120), url: location.href, ready: document.readyState, modal: modal ? short(attr(modal, "aria-label") || (attr(modal, "aria-labelledby") ? byId(modal, attr(modal, "aria-labelledby")) : ""), 90) || "a window of the page" : "", things: out, frames, human, more: dead,
      above: scrollY > 4, below: document.documentElement.scrollHeight - innerHeight - scrollY > 4 };
  };
  // the thing as it is now, in sight, and where to press it
  V.at = (n) => {
    const e = V.el(n);
    if (!e) return null;
    const k = kind(e, e.ownerDocument.defaultView.getComputedStyle(e)) || "button", o = one(e, k);
    let r = e.getBoundingClientRect();
    const [dx, dy] = shift(e);
    if (r.top + dy < 60 || r.bottom + dy > innerHeight - 40 || r.left + dx < 0 || r.right + dx > innerWidth) { e.scrollIntoView({ block: "center", inline: "nearest", behavior: "instant" }); r = e.getBoundingClientRect(); }
    const [x0, y0] = shift(e), rs = [...e.getClientRects()].filter((q) => q.width > 1 && q.height > 1), q = rs[0] || r;
    const x = Math.min(Math.max(q.left + q.width / 2, 1), 1e5), y = q.top + q.height / 2;
    const top = (d, a, b) => { let t = d.elementFromPoint(a, b); while (t && t.shadowRoot) { const i = t.shadowRoot.elementFromPoint(a, b); if (!i || i === t) break; t = i; } return t; };
    const hit = top(e.ownerDocument, x, y);
    const within = (a, b) => { for (let p = b; p; p = p.parentNode || p.host) if (p === a) return true; return false; };
    if (hit && !within(e, hit) && !within(hit, e) && !(e.labels && [...e.labels].some((l) => within(l, hit)))) o.under = short(hit.innerText || attr(hit, "aria-label") || hit.tagName.toLowerCase(), 60);
    o.u = location.href; o.doc = V.doc; o.x = x + x0; o.y = y + y0; o.gone = r.width < 1 || r.height < 1;
    return o;
  };
  const deep = () => { let a = document.activeElement; for (;;) { if (a && a.shadowRoot && a.shadowRoot.activeElement) a = a.shadowRoot.activeElement; else if (a && a.tagName === "IFRAME") { let d = null; try { d = a.contentDocument; } catch {} if (!d) return a; a = d.activeElement; } else return a; } };
  // the cursor goes into it: over all that stands there, or behind it
  V.into = (n, end) => {
    const e = V.el(n);
    if (!e) return false;
    e.focus({ preventScroll: false });
    if (e.isContentEditable) { const d = e.ownerDocument, g = d.createRange(); g.selectNodeContents(e); if (end) g.collapse(false); const s = d.defaultView.getSelection(); s.removeAllRanges(); s.addRange(g); }
    else if (e.select) { try { if (end) e.setSelectionRange(e.value.length, e.value.length); else e.select(); } catch { if (!end) e.select(); } }
    const a = deep();
    return a === e || (a && e.contains(a));
  };
  V.now = (n) => { const e = V.el(n); return e && !theirs(e) ? (e.isContentEditable ? e.innerText : e.value !== undefined ? String(e.value) : attr(e, "aria-valuetext")) : null; };
  // dates, times and colours are not typed: they are set, as their own little window would
  V.set = (n, v) => { const e = V.el(n); if (!e) return null; const p = Object.getOwnPropertyDescriptor(e.ownerDocument.defaultView.HTMLInputElement.prototype, "value"); p.set.call(e, v); for (const t of ["input", "change"]) e.dispatchEvent(new Event(t, { bubbles: true })); return e.value; };
  V.type = (n) => { const e = V.el(n); return e ? (e.type || "").toLowerCase() : ""; };
  // `at`: which one, as the look before it said (-1: that look); it must still be that one
  V.pick = (n, what, at, was) => {
    const e = V.el(n);
    if (!e || e.tagName !== "SELECT") return null;
    const w = flat(what).toLowerCase(), l = [...e.options], f = (t) => l.filter((o) => t(flat(o.text).toLowerCase()));
    let m = f((t) => t === w); if (!m.length) m = f((t) => t.startsWith(w)); if (!m.length) m = f((t) => t.includes(w));
    if (at >= 0) m = l[at] && short(l[at].text, 60) === was ? [l[at]] : [];
    if (m.length !== 1) return { no: l.slice(0, 40).map((o) => short(o.text, 60)), many: m.length > 1 };
    if (m[0].disabled) return { grey: short(m[0].text, 60) };
    if (at < 0) return { is: short(m[0].text, 60), at: m[0].index };
    if (e.multiple) m[0].selected = true; else e.value = m[0].value, e.selectedIndex = m[0].index;
    for (const t of ["input", "change"]) e.dispatchEvent(new Event(t, { bubbles: true }));
    return { is: short(m[0].text, 60) };
  };
  // where the cursor is, and what Enter would do there
  V.here = () => {
    const e = deep();
    if (!e || e === document.body) return { u: location.href, doc: V.doc, k: "", t: "", n: 0 };
    // (into a part that another site has put there nobody can see from here)
    if (["IFRAME", "FRAME", "OBJECT", "EMBED"].includes(e.tagName)) return { u: location.href, doc: V.doc, k: "", t: "", n: 0, far: true };
    const k = kind(e, e.ownerDocument.defaultView.getComputedStyle(e)), f = e.form;
    const b = f && [...f.elements].find((x) => (x.type === "submit" || x.type === "image") && !x.disabled);
    // (a form with one box looks for something when its address says so; one with more boxes is filled in)
    const single = f && [...f.elements].filter((x) => x.tagName === "TEXTAREA" || x.tagName === "INPUT" && !["hidden", "submit", "image", "button", "reset"].includes(x.type)).length === 1;
    const all = (attr(e, "type") + " " + attr(e, "role") + " " + attr(e, "name") + " " + attr(e, "aria-label") + " " + attr(e, "placeholder") + " " + (f ? attr(f, "role") + " " + (single ? attr(f, "action") : "") : "")).toLowerCase();
    return { n: 0, t: "", pw: "", ...(k ? one(e, k) : {}), k, u: location.href, doc: V.doc, many: e.tagName === "TEXTAREA" || e.isContentEditable, submit: b ? name(b, "button") : "", b: b ? number(b) : 0, bare: !!b && !name(b, "button"), search: /search|\bq\b|query|find/.test(all) };
  };
  V.scroll = (down, times, n) => {
    let e = n ? V.el(n) : null;
    const can = (x) => { const s = getComputedStyle(x); return x.scrollHeight > x.clientHeight + 4 && /auto|scroll|overlay/.test(s.overflowY); };
    while (e && !can(e)) e = e.parentElement;
    if (!e) { const m = front(); e = m && [m, ...m.querySelectorAll("*")].find(can); }
    // (an app whose page itself does not scroll: the largest part that does)
    if (!e && document.documentElement.scrollHeight <= innerHeight + 4) e = [...document.querySelectorAll("*")].filter(can).sort((a, b) => b.clientHeight * b.clientWidth - a.clientHeight * a.clientWidth)[0];
    const t = e || document.scrollingElement || document.documentElement, was = t.scrollTop;
    t.scrollBy({ top: (down ? 1 : -1) * times * (e ? e.clientHeight : innerHeight) * 0.8, behavior: "instant" });
    return Math.abs(t.scrollTop - was) > 1;
  };
  V.has = (t) => { const w = flat(t).toLowerCase(); return flat(document.body ? document.body.innerText : "").toLowerCase().includes(w) || document.title.toLowerCase().includes(w); };
  // the words around a "Yes" or an "OK"; `n`: ... and those beside this button, out of the smallest part of the page that says more than it
  V.asks = (n) => {
    const m = front(), l = m ? [short(m.innerText, 1500)] : [], e = n ? V.el(n) : null;
    for (let p = e && e.parentElement, i = 0; p && i < 6 && p !== document.body; p = p.parentElement, i++) { const t = flat(p.innerText); if (t.length > 60) { if (t.length < 1500) l.push(t); break; } }
    return l;
  };
})()
