// What a visitor would trip over on the page as it stands now, for check_page (page.rs). It runs in a world of its own beside the page's
// scripts, changes nothing but the place the page is scrolled to, and gives back facts: {kind, at, words, ...}. page.rs makes the
// sentences. A fault that is told and is none costs a model a wasted repair, so in doubt it says nothing.
(() => {
  const W = innerWidth, H = innerHeight, D = document, MOST = 1500, NEAR = 700, out = [];
  const css = new Map(), style = (e) => { let s = css.get(e); if (!s) css.set(e, (s = getComputedStyle(e))); return s; };
  const short = (s, n = 60) => { s = String(s ?? "").replace(/\s+/g, " ").trim(); return s.length > n ? s.slice(0, n - 1).trimEnd() + "\u2026" : s; };
  // how the one who wrote the page finds it again: tag, id or classes
  const name = (e) => e.tagName.toLowerCase() + (e.id ? "#" + e.id : e.classList.length ? "." + [...e.classList].slice(0, 2).join(".") : "");
  const at = (e) => { if (e.id || e === D.body) return name(e); const p = e.parentElement; return (p && p !== D.body && p !== D.documentElement ? name(p) + " > " : "") + name(e); };
  const words = (e) => short(e.innerText || e.value || e.getAttribute("aria-label") || e.alt || e.title || e.placeholder || "");
  const say = (kind, e, more) => out.push({ kind, at: e ? at(e) : "", words: e ? words(e) : "", ...more });
  const seen = (e) => { for (let x = e; x; x = x.parentElement) { const s = style(x); if (s.display === "none" || +s.opacity < 0.05) return false; } return style(e).visibility === "visible"; };
  const up = (e) => e.parentElement || (e.getRootNode() instanceof ShadowRoot ? e.getRootNode().host : null);

  // ---- the texts: every element with letters of its own, and the places where the letters stand
  const texts = []; let more = 0;
  // (what a drawing is made of has no texts of its own here)
  const every = [...D.body?.querySelectorAll("*") ?? []].filter((e) => !e.ownerSVGElement), all = every.slice(0, 20000);
  for (const e of [D.body, ...all]) {
    if (!e || /^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE|OPTION|TITLE)$/.test(e.tagName) || e.closest("svg")) continue;
    if (texts.length >= MOST) { more++; continue; }
    const own = [...e.childNodes].filter((n) => n.nodeType === 3 && n.data.trim());
    if (!own.length || !seen(e)) continue;
    const size = parseFloat(style(e).fontSize) || 16, rects = [];
    for (const n of own) {
      const r = D.createRange(); r.selectNodeContents(n);
      // (a line's box is higher than its letters: only as high as the letters are, also where the page is drawn smaller or larger)
      for (const b of r.getClientRects()) if (b.width > 1 && b.height > 1) { const h = b.height * 0.7, y = b.top + (b.height - h) / 2 + scrollY; rects.push({ l: b.left + scrollX, r: b.right + scrollX, t: y, b: y + h }); }
    }
    if (rects.length && size >= 2) texts.push({ e, size, rects, said: short(own.map((n) => n.data).join(" ")) });
  }
  const area = (r) => Math.max(0, r.r - r.l) * Math.max(0, r.b - r.t);
  const meet = (a, b) => ({ l: Math.max(a.l, b.l), r: Math.min(a.r, b.r), t: Math.max(a.t, b.t), b: Math.min(a.b, b.b) });

  // ---- what cuts an element off: the frames around it that hide what sticks out. null: somewhere around it one can scroll
  function frame(e) {
    let f = { l: -1e9, r: 1e9, t: -1e9, b: 1e9, by: null }, fixed = style(e).position === "fixed";
    for (let x = e; x && x !== D.body && x !== D.documentElement; x = up(x)) {
      const s = style(x), b = x.getBoundingClientRect(), ox = s.overflowX, oy = s.overflowY;
      if (/auto|scroll/.test(ox + oy) && (x.scrollWidth > x.clientWidth + 1 || x.scrollHeight > x.clientHeight + 1)) return null;
      // (the usual way to say something only to those who listen: one point large, or cut to nothing)
      if ((b.width <= 2 || b.height <= 2) && /hidden|clip/.test(ox + oy) || /rect\(0px,? 0px,? 0px,? 0px\)|inset\((50|100)%\)/.test(s.clip + s.clipPath)) return { gone: true };
      if (s.clip !== "auto" || s.clipPath !== "none") return null;
      if (!fixed && /hidden|clip/.test(ox)) { if (b.left + scrollX > f.l) { f.l = b.left + scrollX; f.by = x; } if (b.right + scrollX < f.r) { f.r = b.right + scrollX; f.by = x; } }
      if (!fixed && /hidden|clip/.test(oy)) { if (b.top + scrollY > f.t) { f.t = b.top + scrollY; f.by = x; } if (b.bottom + scrollY < f.b) { f.b = b.bottom + scrollY; f.by = x; } }
      if (s.position === "fixed") fixed = true;
    }
    return f;
  }
  const cut = new Set();
  for (const t of texts) {
    const f = frame(t.e); if (f?.gone) { t.gone = true; continue; } if (!f || !f.by) continue;
    if (f.r - f.l < 3 || f.b - f.t < 3) { t.gone = true; continue; } // (closed, or only for those who listen)
    const whole = t.rects.reduce((n, r) => n + area(r), 0), left = t.rects.reduce((n, r) => n + area(meet(r, f)), 0), part = left / whole;
    if (part < 0.03) { t.gone = true; continue; }
    if (part > 0.97) continue;
    const s = style(t.e), dots = [t.e, f.by].some((x) => style(x).textOverflow === "ellipsis" || (style(x).webkitLineClamp || "none") !== "none");
    if (dots) continue;
    const side = [["right", Math.max(...t.rects.map((r) => r.r)) - f.r], ["left", f.l - Math.min(...t.rects.map((r) => r.l))], ["bottom", Math.max(...t.rects.map((r) => r.b)) - f.b], ["top", f.t - Math.min(...t.rects.map((r) => r.t))]].sort((a, b) => b[1] - a[1])[0];
    if (side[1] < 2) continue;
    cut.add(t.e); say("cut", t.e, { words: t.said, side: side[0], by: Math.round(side[1]), frame: at(f.by) });
  }

  // ---- wider than the window
  const wide = Math.max(D.documentElement.scrollWidth, D.body?.scrollWidth ?? 0);
  const held = [D.documentElement, D.body].some((e) => e && /hidden|clip/.test(style(e).overflowX));
  const over = [], still = (e) => { for (let x = e; x; x = x.parentElement) if (style(x).position === "fixed") return true; return false; };
  for (const e of all) {
    const b = e.getBoundingClientRect(); if (b.width < 1 || b.height < 1 || b.right + scrollX <= W + 1 || !seen(e)) continue;
    const f = frame(e); if (!f || f.gone || f.r <= W + 1) continue;
    // (a closed menu waits out there, wholly outside, where nothing can be scrolled to it)
    if (b.left + scrollX >= W - 1 && (held || still(e))) continue;
    over.push([e, Math.round(b.right + scrollX - W)]);
  }
  for (const t of texts) if (!t.gone && Math.min(...t.rects.map((r) => r.l)) >= W - 1 && (held || still(t.e))) t.gone = true;
  if (over.length && (wide > W + 1 || held)) {
    // (the innermost ones are the cause; what is around them only follows)
    const own = over.filter(([e]) => !over.some(([x]) => x !== e && e.contains(x)));
    const worst = own.sort((a, b) => b[1] - a[1]).slice(0, 4);
    for (const [e, by] of worst) say(held ? "outside" : "wide", e, { by, width: Math.round(e.getBoundingClientRect().width) });
  }
  for (const t of texts) if (!t.gone && !cut.has(t.e)) {
    const l = Math.min(...t.rects.map((r) => r.l)), r = Math.max(...t.rects.map((r) => r.r)), y = Math.min(...t.rects.map((r) => r.t)), b = Math.max(...t.rects.map((r) => r.b));
    if (l < -2 && r > 4) say("left", t.e, { words: t.said, by: Math.round(-l) });
    else if (y < -2 && b > 4) say("above", t.e, { words: t.said, by: Math.round(-y) });
    if (r <= 0 || b <= 0) t.gone = true;
  }

  // ---- from here on only what can be seen now: a row that is scrolled out of its list lies under nothing
  for (const t of texts) {
    let f = { l: -1e9, r: 1e9, t: -1e9, b: 1e9 };
    for (let x = t.e; x && x !== D.body && x !== D.documentElement; x = up(x)) {
      const s = style(x); if (s.overflowX === "visible" && s.overflowY === "visible") { if (s.position === "fixed") break; continue; }
      const b = x.getBoundingClientRect(); f = meet(f, { l: b.left + scrollX, r: b.right + scrollX, t: b.top + scrollY, b: b.bottom + scrollY });
      if (s.position === "fixed") break;
    }
    const v = t.rects.map((r) => meet(r, f)).filter((r) => r.r - r.l > 2 && r.b - r.t > 2); if (v.length) t.rects = v; else t.gone = true;
  }
  // panes that lie on each other on purpose, one of them shown: branches of one parent with the same place and size
  function panes(a, b) {
    const way = (e) => { const l = []; for (let x = e; x; x = up(x)) l.unshift(x); return l; }, p = way(a), q = way(b); let i = 0; while (i < p.length && p[i] === q[i]) i++;
    if (!p[i] || !q[i]) return false;
    const box = (e) => { const r = e.getBoundingClientRect(); return { l: r.left, r: r.right, t: r.top, b: r.bottom }; }, x = box(p[i]), y = box(q[i]), both = area(meet(x, y));
    return both > 0.9 * Math.max(area(x), area(y));
  }

  // ---- letters over letters
  const rgb = (c) => { const m = /rgba?\(([^)]+)\)/.exec(c); if (!m) return null; const p = m[1].split(/[ ,/]+/).filter(Boolean).map(parseFloat); return [p[0], p[1], p[2], p[3] ?? 1]; };
  const shown = texts.filter((t) => !t.gone && !cut.has(t.e)), pairs = [];
  for (let i = 0; i < shown.length; i++) for (let k = i + 1; k < shown.length && pairs.length < 40; k++) {
    const a = shown[i], b = shown[k]; if (a.e.contains(b.e) || b.e.contains(a.e) || a.said === b.said) continue;
    if (style(a.e).position === "fixed" || style(b.e).position === "fixed") continue;
    let hit = 0; for (const r of a.rects) for (const q of b.rects) hit += area(meet(r, q)) > 0 ? area(meet(r, q)) / Math.min(area(r), area(q)) : 0;
    if (hit > 0.15 && !panes(a.e, b.e)) pairs.push([a, b]);
  }

  // ---- hidden under something, and too pale: asked at the place itself, with the place in the middle of the window
  const from = scrollY, lid = new Map(), pale = [], hiddenBy = new Map();
  const solid = (e) => { const s = style(e), c = rgb(s.backgroundColor); return /^(IMG|VIDEO|CANVAS|IFRAME|OBJECT|EMBED)$/.test(e.tagName) || s.backgroundImage !== "none" || (c && c[3] * +s.opacity > 0.5); };
  const kin = (a, b) => { for (let x = b; x; x = up(x)) if (x === a) return true; for (let x = a; x; x = up(x)) if (x === b) return true; return false; };
  const deep = (x, y) => { let l = D.elementsFromPoint(x, y); while (l[0]?.shadowRoot) { const n = l[0].shadowRoot.elementsFromPoint(x, y); if (!n.length || n[0] === l[0]) break; l = [...n, ...l.filter((e) => !n.includes(e))]; } return l; };
  const lum = (c) => { const f = c.slice(0, 3).map((v) => { v /= 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }); return 0.2126 * f[0] + 0.7152 * f[1] + 0.0722 * f[2]; };
  const mix = (a, b) => [0, 1, 2].map((i) => a[i] * a[3] + b[i] * (1 - a[3])).concat(1);
  for (const t of shown.slice(0, NEAR)) {
    const r = t.rects.reduce((a, b) => (area(b) > area(a) ? b : a)), mid = (r.t + r.b) / 2;
    if (mid - scrollY < H * 0.25 || mid - scrollY > H * 0.75) scrollTo({ top: Math.max(0, mid - H / 2), left: 0, behavior: "instant" });
    const y = mid - scrollY; if (y < 0 || y >= H) continue;
    const xs = [0.15, 0.5, 0.85].map((k) => r.l + (r.r - r.l) * k - scrollX).filter((x) => x >= 0 && x < W); if (!xs.length) continue;
    let under = 0, top = null, stack = null;
    for (const x of xs) {
      const l = deep(x, y), i = l.findIndex((e) => e === t.e || t.e.contains(e)); if (i < 0 && !l.length) continue;
      const lidded = (i < 0 ? l : l.slice(0, i)).find((e) => !kin(e, t.e) && solid(e) && seen(e));
      if (lidded) { under++; top = lidded; } else if (i >= 0) stack ??= l.slice(i);
    }
    if (under * 2 > xs.length) { t.gone = true; if (panes(top, t.e) || words(top) === t.said) continue; hiddenBy.set(top, [...(hiddenBy.get(top) ?? []), t]); continue; }
    // the colour under the letters, from the top down to the first that lets nothing through; a picture or a gradient under them: not judged
    const c = rgb(style(t.e).color); if (!c || !stack || t.e.closest(":disabled,[aria-disabled=true]") || style(t.e).textShadow !== "none" || (style(t.e).webkitTextFillColor || style(t.e).color) !== style(t.e).color) continue;
    let layers = [], known = true, op = 1; for (let x = t.e; x; x = up(x)) op *= +style(x).opacity;
    for (const e of stack) {
      const s = style(e); if (/^(IMG|VIDEO|CANVAS|IFRAME|OBJECT|EMBED|svg)$/i.test(e.tagName) || e.closest?.("svg") || s.backgroundImage !== "none" || s.mixBlendMode !== "normal" || s.filter !== "none") { known = false; break; }
      const b = rgb(s.backgroundColor); if (!b) { known = false; break; }
      if (b[3] > 0) { layers.push(b); if (b[3] >= 1) break; }
    }
    if (!known) continue;
    let base = [255, 255, 255, 1]; for (const b of layers.reverse()) base = mix(b, base);
    const ink = mix([c[0], c[1], c[2], c[3] * op], base), [a, b] = [lum(ink), lum(base)].sort((x, y) => y - x), ratio = (a + 0.05) / (b + 0.05);
    const need = t.size >= 24 || (t.size >= 18.66 && +style(t.e).fontWeight >= 700) ? 3 : 4.5;
    if (ratio < need - 0.05) pale.push([t, Math.floor(ratio * 10) / 10, need]);
  }
  for (const [e, l] of hiddenBy) say("under", e, { n: l.length, texts: l.slice(0, 3).map((t) => ({ at: at(t.e), words: t.said })) });
  for (const [a, b] of pairs) if (!a.gone && !b.gone) say("over", a.e, { words: a.said, with: { at: at(b.e), words: b.said } });
  // (one style, one fault: the same colour on the same ground is told once)
  const tone = new Map(); for (const [t, ratio, need] of pale) { const k = style(t.e).color + ratio; tone.set(k, [...(tone.get(k) ?? []), [t, ratio, need]]); }
  for (const l of tone.values()) say("pale", l[0][0].e, { words: l[0][0].said, ratio: l[0][1], need: l[0][2], n: l.length, color: style(l[0][0].e).color });

  // ---- what can be pressed
  const press = [...D.querySelectorAll("a[href],button,input:not([type=hidden]),select,textarea,summary,[role=button],[role=link],[role=tab],[onclick]")].filter((e) => { const b = e.getBoundingClientRect(); return b.width > 0 && b.height > 0 && seen(e); });
  for (const e of press) {
    const b = e.getBoundingClientRect(), tag = e.tagName, box = /^(checkbox|radio|range|color|file)$/.test(e.type ?? "");
    // (a link inside of a sentence is as high as its line)
    const inline = tag === "A" && style(e).display === "inline" && [...(e.parentElement?.childNodes ?? [])].some((n) => n.nodeType === 3 && n.data.trim().length > 1);
    // small is only what is tiny, or has another one so near that a finger takes the wrong one (WCAG 2.5.8)
    const x = (b.left + b.right) / 2, y = (b.top + b.bottom) / 2, away = b.right + scrollX <= 0 || b.bottom + scrollY <= 0;
    const near = () => press.some((o) => { if (o === e || o.contains(e) || e.contains(o)) return false; const c = o.getBoundingClientRect(); return Math.hypot(x - Math.max(c.left, Math.min(x, c.right)), y - Math.max(c.top, Math.min(y, c.bottom))) < 12; });
    if (!box && !inline && !away && !(e.labels?.length) && (Math.min(b.width, b.height) < 16 || (Math.min(b.width, b.height) < 23.5 && near()))) say("small", e, { width: Math.round(b.width), height: Math.round(b.height) });
    const told = (e.innerText || "").trim() || e.getAttribute("aria-label") || e.getAttribute("aria-labelledby") || e.title || e.querySelector("img[alt]:not([alt='']),svg title") || (/^(submit|button|reset)$/.test(e.type ?? "") && tag === "INPUT" && (e.value || e.type !== "button")) || (e.type === "image" && e.alt);
    if (/^(INPUT|SELECT|TEXTAREA)$/.test(tag) && !/^(submit|button|reset|image)$/.test(e.type ?? "")) { if (!e.labels?.length && !told) say("field", e, { hint: short(e.placeholder || "") }); }
    else if (!told) say("mute", e);
  }
  // (#50%-off is an address too, though it is no code for letters)
  const plain = (s) => { try { return decodeURIComponent(s); } catch { return s; } };
  const dead = [...D.querySelectorAll("a[href^='#']")].filter((a) => { const h = plain(a.getAttribute("href").slice(1)); return h && h !== "top" && !D.getElementById(h) && !D.getElementsByName(h).length && !/^[!/]/.test(h); });
  for (const a of dead.slice(0, 10)) say("nowhere", a, { to: a.getAttribute("href") });

  // ---- pictures
  for (const i of D.images) if (seen(i)) {
    if (i.complete && !i.naturalWidth && (i.getAttribute("src") || i.srcset)) say("picture", i, { to: short(i.getAttribute("src") || i.srcset, 120) });
    else if (i.complete && i.naturalWidth && style(i).objectFit === "fill") {
      const b = i.getBoundingClientRect(), k = b.width / b.height / (i.naturalWidth / i.naturalHeight);
      if (b.width > 24 && b.height > 24 && !/\.svg(\?|$)/i.test(i.currentSrc) && (k > 1.12 || k < 0.89)) say("bent", i, { width: Math.round(b.width), height: Math.round(b.height), own: i.naturalWidth + " x " + i.naturalHeight });
    }
    if (!i.hasAttribute("alt")) say("alt", i, { to: short(i.getAttribute("src"), 120) });
  }
  scrollTo({ top: from, left: 0, behavior: "instant" });
  const things = [...D.querySelectorAll("img,svg,canvas,video,iframe,input,button")].filter((e) => { const b = e.getBoundingClientRect(); return b.width > 4 && b.height > 4 && seen(e); }).length;
  const links = [...new Set([...D.querySelectorAll("a[href]")].filter((a) => a.protocol === "file:" && !a.getAttribute("href").startsWith("#")).map((a) => a.href.replace(/[?#].*$/, "")))].slice(0, 500);
  return { faults: out, texts: texts.length, presses: press.length, pictures: D.images.length, empty: !texts.length && !things, high: Math.max(D.documentElement.scrollHeight, D.body?.scrollHeight ?? 0), wide,
    title: D.title.trim(), lang: D.documentElement.lang, phone: !!D.querySelector("meta[name=viewport]"), quirks: D.compatMode !== "CSS1Compat", links, cut: every.length > all.length, all: texts.length + more, judged: Math.min(shown.length, NEAR) + texts.length - shown.length };
})()
