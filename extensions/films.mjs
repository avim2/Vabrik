// What a message to a model that makes videos asks for, and the script that the engine runs for it (pictures-rpc.mjs, src/pictures.rs).
// The model does not know the chat. What it can understand of one is read here: "8 seconds", "wide", "again", "the same, but at night",
// "seed 7", "an 8-second clip of ...". The rest goes to it word for word: sounds and speech too, since it makes the sound with the picture.
//
// The script is a shortened form of stable-diffusion.cpp's dgl-templates/ltx2/ltx-2-5-distilled-2-stage.dgl (MIT, see LICENCES): a draft in
// half the size, made twice as large and gone over again. Its text is fixed: only whole numbers and the places of the
// model's own files are written into it (the engine wants those there); the words and the picture go in as inputs. The film comes back as bytes, so the engine writes nothing.
import { realpathSync } from "node:fs";
import { pathToFileURL } from "node:url";
export const SHAPES = { wide: [1280, 704], tall: [704, 1280], square: [960, 960] };
const GRID = 64, MOST = 4;
const NUM = { half: 0.5, a: 1, an: 1, one: 1, two: 2, three: 3, four: 4, five: 5, six: 6, seven: 7, eight: 8, nine: 9, ten: 10, twelve: 12, fifteen: 15, twenty: 20, thirty: 30 };
const N = "(\\d{1,3}(?:[.,]\\d)?|" + Object.keys(NUM).filter((k) => !/^(a|an|half)$/.test(k)).join("|") + ")", S = "[- ]?(?:seconds?|secs?|s)\\b", ABOUT = "(?:(?:about|around|roughly|only|just) )?";
const FILM = "(?:videos?|clips?|films?|movies?|animations?)", FORM = "(wide|wider|widescreen|landscape|horizontal|tall|taller|portrait|vertical|upright|square)", X = "(\\d{3,4}) ?[x\u00d7] ?(\\d{3,4})(?: ?(?:px|pixels?))?";
const num = (w) => NUM[w.toLowerCase()] ?? parseFloat(w.replace(",", "."));
const shapeOf = (w) => (/^(wide|land|hori)/i.test(w) ? "wide" : /^sq/i.test(w) ? "square" : "tall");
/// a size that was asked for, in steps of `grid`: too large, both sides become smaller by the same factor, so the form stays
export const fit = (w, h, most, grid) => { const k = Math.min(1, most / Math.max(w, h)); return [w, h].map((n) => Math.round(Math.max(256, n * k) / grid) * grid); };
/// The engine writes its script into each clip it makes, and with it the places of the model's files. Nobody who is sent the clip needs that: the
/// block (EBML "Tags") becomes an empty one of the same length, and so does the line of the index that names it. Anything unexpected: the clip stays as it is.
export function bare(b) {
  const TAGS = 0x1254c367, out = Buffer.from(b), end = b.length, holes = [];
  const num_ = (at, keep) => { const n = Math.clz32(b[at] || 0) - 23; if (n > 8 || at + n > end) throw 0; let v = keep ? b[at] : b[at] & (0xff >> n); for (let i = 1; i < n; i++) v = v * 256 + b[at + i]; return [v, at + n, !keep && v === 2 ** (7 * n) - 1]; };
  const each = (at, to, f) => { while (at < to) { const [id, a] = num_(at, true), [size, from, open] = num_(a), till = open ? to : from + size; if (till > to || f(id, at, from, till) === false) return; at = till; } };
  try {
    each(0, end, (id, _, from, till) => { if (id !== 0x18538067) return; each(from, till, (id2, at, from2, till2) => {
      if (id2 === TAGS) holes.push([at, till2]);
      if (id2 === 0x114d9b74) each(from2, till2, (id3, at3, from3, till3) => { if (id3 === 0x4dbb) each(from3, till3, (id4, _4, f4, t4) => { if (id4 === 0x53ab && t4 - f4 === 4 && b.readUInt32BE(f4) === TAGS) holes.push([at3, till3]); }); });
    }); });
  } catch { return b; }
  for (const [at, till] of holes) { const n = till - at; if (n < 9) return b; out.fill(0, at, till); out[at] = 0xec; out[at + 1] = 1; out.writeUIntBE(n - 9, at + 3, 6); }
  return out;
}
/// the engine makes 8 pictures at a time, and one more
export const framesOf = (secs, fps) => Math.max(1, Math.round((secs * fps) / 8)) * 8 + 1;

const re = (s) => new RegExp(s, "i"), whole_ = (s) => re("^(?:" + s + ")$");
// ---- a piece of a message that only says how long, which form, how large, which seed or how many
const LEN = whole_("(?:(?:for|with|to|lasting) )?" + ABOUT + N + S + "(?: long| in all)?"), MIN = whole_("(?:(?:for|to|lasting) )?" + ABOUT + "(half an?|an?|" + N.slice(1) + "[- ]?(?:minutes?|mins?)(?: long)?");
const MORE = whole_("(?:(?:by )?" + N + S + " |(?:a (?:bit|little)|much|even|slightly|way) )?(longer|shorter)(?: by " + N + S + ")?"), TWICE = whole_("(?:twice|(half)) (?:as long|the length)|double (?:the|its) length");
const SHAPE = whole_("(?:(?:in|as) )?(?:an? )?" + FORM + "(?: one| format| mode| version| " + FILM + ")?"), SIZE = whole_("(?:(?:in|at) )?" + X), SEED = whole_("(?:(?:with|and) )?seed[ :=]*(\\d{1,9})");
const COUNT = whole_("(two|three|four|[2-4]) (?:different )?(?:" + FILM + "|versions?|variants?|tries|takes)"), SHARP = whole_("(?:in )?(?:full )?(?:hd|uhd|4k|720p|1080p|(?:higher|high|hi)[- ]?res(?:olution)?)(?: quality)?");
function piece(s) {
  const p = s.trim().replace(/^(?:(?:and|but|only|just|please|make it) )+/i, "").replace(/ please$/i, "");
  let m;
  if ((m = p.match(LEN))) return { secs: num(m[1]) };
  if ((m = p.match(MIN))) return { secs: 60 * num(m[1].split(" ")[0]) };
  if ((m = p.match(MORE))) { const by = m[1] || m[3], up = /^l/i.test(m[2]); return by ? { by: up ? num(by) : -num(by) } : { times: up ? 2 : 0.5 }; }
  if ((m = p.match(TWICE))) return { times: m[1] ? 0.5 : 2 };
  if ((m = p.match(SHAPE))) return { form: shapeOf(m[1]) };
  if ((m = p.match(SIZE))) return { size: fit(+m[1], +m[2], 1920, GRID) };
  if ((m = p.match(SEED))) return { seed: +m[1] };
  if ((m = p.match(COUNT))) return { n: Math.min(MOST, num(m[1])) };
  if (SHARP.test(p)) return { most: true };
  const l = p.split(/ and | but /i).map((x, i, a) => (a.length > 1 ? piece(x) : null));
  return l.every(Boolean) ? Object.assign({}, ...l) : null;
}
/// where a message can be taken apart: not at the point or comma of a number. `more`: at "and" and "but" too
function pieces(t, more) {
  const sep = more ? /\s*(?:(?<!\d)[,;]|[,;](?!\d)|\.(?=\s|$)|\s[-\u2013\u2014]\s|[()])\s*|\s+(?:and|but)\s+/gi : /\s*(?:(?<!\d)[,;]|[,;](?!\d)|\.(?=\s|$)|\s[-\u2013\u2014]\s|[()])\s*/g, l = [];
  let at = 0, from = 0;
  for (const m of [...t.matchAll(sep), { index: t.length, 0: "" }]) { if (m.index > at) l.push({ sep: from, a: at, text: t.slice(at, m.index) }); from = m.index; at = m.index + m[0].length; }
  return l;
}
/// what is left of a change to the clip before, and what it says about length and form: "at night, 8 seconds", "tall and longer"
function change(t) {
  const got = {}, l = pieces(t, true).filter((p) => { const g = piece(p.text); if (g) Object.assign(got, { ...g, ...got }); return !g; });
  return { got, rest: l.map((p, i) => (i ? t.slice(p.sep, p.a) : "") + p.text).join("").trim() };
}

// ---- a message about the clip before
const LEAD = "(?:(?:please|now|ok|okay|and|then)[ ,]+|(?:so|hey|well), *|(?:can|could|would|will) (?:you|we) (?:please )?|(?:i want|i'd like|i would like) (?:you to |to see )?|let's )*";
const IT = "(?:it|that|this|the (?:last |same )?(?:one|scene|" + FILM + "))", SAME_ = "(?:the )?same(?: one| thing| scene| " + FILM + ")?(?: again)?";
const AGAIN = whole_("(?:(?:make|try|show|give|do|generate|create|run)(?: me)? )?(?:" + IT + " )?(?:again|once (?:more|again)|one more time|(?:(one|two|three|four|\\d) )?(?:another|more|others?)(?: ones?| " + FILM + "| tries| try| takes?| versions?)?|(?:an)?other one|a new try)|(?:retry|redo|repeat)(?: " + IT + ")?|" + SAME_);
const LIKE = re("^(?:(?:do|make|try|show|give)(?: me)? )?(?:(?:" + IT + " )?(?:again|once more|one more time)|" + SAME_ + "|another one)(?:\\s*[,:;-]+\\s*|\\s+(?=(?:but|only|just|now|with|without|in|at|as|on|and|for|under)\\b))(?:(?:and|but|only|just|now|this time)[ ,]+)*(.+)$");
const MAKE = re("^(?:(?:make|do|change|turn|let) " + IT + "(?: look| to be| be| to)?[ ,:]+|(?:make|change|turn|let) (?=(?:the|his|her|its|their) (?:\\S+ ?){2,10}$))(.+)$"), BUT = /^(?:but|(?:(?:and|now) )*(?:and|now)(?= (?:with|without|in|at|as|on|from|under|add) ))[ ,:]+(.+)$/i;
const LARGER = whole_("(?:upscale|enlarge)(?: " + IT + ")?|(?:(?:make|give|do) )?(?:" + IT + " )?(?:(?:in|to) )?(?:4k|uhd|(?:a )?(?:higher|high|hi)[- ]?res(?:olution)?|larger|bigger)");
const MOVE = whole_("animate(?: " + IT + "| the (?:picture|image|photo)| my (?:picture|photo))?|(?:make|bring|turn|let) (?:" + IT + "|the (?:picture|image|photo)|my (?:picture|photo)) (?:move|alive|to life|come alive|come to life|(?:in)?to an? " + FILM + "|an? " + FILM + ")");
const words = (t) => t.split(" ").length;
/// "add a dog", "without sound", "at night", "slower": short, and about nothing by itself
function brief(t) {
  const m = t.match(/^(add|remove|without|no|more|less|with|at|in|on|under|slower|faster|darker|brighter|warmer|colder|calmer|louder|quieter)\b ?(.*)$/i), k = m?.[1].toLowerCase();
  if (!m || /[.!?] /.test(t) || words(t) > (/^(add|remove|without)$/.test(k) ? 20 : /^(no|more|less)$/.test(k) ? 5 : 4) || (!m[2] && !/er$/.test(k))) return null;
  return k === "add" ? (/^(with|in|at|on) /i.test(m[2]) ? "" : "with ") + m[2] : k === "remove" || k === "no" ? "without " + m[2] : t;
}
// ---- a new one: "a tall 8-second clip of", "two clips where", "8 seconds of"
const BEFORE = "(?:" + N + S + "(?: long)?|(?:half an?|an?|" + N.slice(1) + "[- ]minute|" + X + "|" + FORM + "|short|little|different|(?:two|three|four|[2-4])(?= ))";
const START = re("^" + LEAD + "(?:(?:make|create|generate|show|film|shoot|do|give)(?: me)? )?(?:(?:an?|the|one)(?= ) )?((?:" + BEFORE + "[ ,]+)*)(?:" + FILM + "|versions|variants|tries|takes)(?: (?:that shows|that has|showing|about|of|with|where|in which|when|for)(?= |$)|[:,]|$) *");
const FIRST = re("^" + ABOUT + "(" + N + S + "|(?:half an?|an?|" + N.slice(1) + " minutes?)(?: of|:) "), EACH = new RegExp(BEFORE, "gi");
const END = [[re(" (?:(?:that |which )?last(?:s|ing) (?:for )?|for )" + ABOUT + N + S + "$"), (m) => ({ secs: num(m[1]) })], [re("[ ,]+" + N + S + " long$"), (m) => ({ secs: num(m[1]) })], [re(" for " + ABOUT + "(half an?|an?|" + N.slice(1) + " minutes?$"), (m) => ({ secs: 60 * num(m[1].split(" ")[0]) })],
  [re(" (?:in|as) (?:an? )?" + FORM + "(?: format| mode| " + FILM + ")$"), (m) => ({ form: shapeOf(m[1]) })], [/ in (portrait|landscape|widescreen)$/i, (m) => ({ form: shapeOf(m[1]) })], [re(" (?:(?:in|at) )?" + X + "$"), (m) => ({ size: fit(+m[1], +m[2], 1920, GRID) })], [/ (?:with )?seed[ :=]*(\d{1,9})$/i, (m) => ({ seed: +m[1] })]];
const ALIVE = "The scene comes to life with small, natural movements.";

/// { prompt, w, h, secs, n, seed, cut } for a clip, or { say } when there is nothing to make. `last`: the clip before it (or, with `still`, the
/// picture before it, which `pic` is then the size of). `pic`: the size of the picture that the clip begins with (`framed` says that it does)
export function planFilm(text, last, conf = {}, pic = null) {
  const shapes = { ...SHAPES, ...conf.shapes }, most = conf.most || 10, usual = conf.seconds || 5, area = conf.recipe ? Math.max(...Object.values(shapes).map((s) => s[0] * s[1])) : 1280 * 768;
  const t = String(text || "").replace(/\s+/g, " ").trim(), bare = t.replace(re("^" + LEAD), "").replace(/(?:[ ,]*\bplease)?[?.! ]*$/i, "");
  const none = { say: "There is no clip in this chat yet. Write what should happen in it, and what can be heard." };
  /// `of`: the clip whose length, form and seed hold where nothing else was said
  const make = (prompt, got, of) => {
    let cut = !!got.most, size = got.size || (got.form && shapes[got.form]);
    const asked = got.secs ?? (got.by ? (of?.secs || usual) + got.by : got.times ? (of?.secs || usual) * got.times : of?.secs ?? usual), secs = Math.min(most, Math.max(1, got.times ? Math.round(asked) : asked));
    if (asked > most) cut = true;
    // (as much work as the longest clip in the usual size is the most, whatever size was asked for)
    if (size && size[0] * size[1] > area) { const k = Math.sqrt(area / (size[0] * size[1])); size = size.map((x) => Math.max(256, Math.floor((x * k) / GRID) * GRID)); cut = true; }
    size ||= pic ? shapes[pic[0] > pic[1] * 1.2 ? "wide" : pic[1] > pic[0] * 1.2 ? "tall" : "square"] : of ? [of.w, of.h] : shapes.wide;
    return { prompt, w: size[0], h: size[1], secs, n: got.n || 1, seed: got.n > 1 && got.seed === of?.seed ? null : got.seed ?? null, ...(pic ? { framed: true } : of?.framed ? { framed: of.framed } : {}), ...(cut ? { cut } : {}) };
  };
  let m;
  // about the clip before
  if (!pic && LARGER.test(bare)) return { say: "This is as large as this model makes clips. Vabrik cannot make them larger yet." };
  if (pic && (MOVE.test(bare) || !bare)) return make(last?.still ? last.prompt.replace(/[ ,.;]+$/, "") + ". " + ALIVE : ALIVE, {}, null);
  if ((m = bare.match(AGAIN))) { const n = { n: Math.min(MOST, Math.max(1, num(m[1] || "1"))) }; if (last) return make(last.prompt, n, last); return pic ? make(ALIVE, n, null) : none; }
  const only = change(bare);
  if (!only.rest) return last && (!pic || last.still) ? make(last.prompt, { seed: last.seed, ...only.got }, last) : pic ? make(ALIVE, only.got, null) : Object.keys(only.got).length ? none : { say: "Write what should happen in the clip, and what can be heard." };
  // (with a new picture "it" is that picture, and only "again" and "the same" are about what was said before)
  const near = last && (!pic || last.still), what = last && (bare.match(LIKE)?.[1] || (near && (bare.match(MAKE)?.[1] || t.replace(/(?:[ ,]*\bplease)?[?.! ]*$/i, "").match(BUT)?.[1])));
  if (what?.length > 1 || (near && brief(only.rest))) {
    const { got, rest } = what?.length > 1 ? change(what) : only;
    return make(last.prompt.replace(/[ ,.;]+$/, "") + (rest ? ", " + (brief(rest) || rest) : ""), { seed: last.seed, ...got }, last);
  }
  // (a chat's small talk would cost minutes)
  if (!re("^" + LEAD + "(?:make|create|generate|show|film|shoot|give|do|try|animate)\\b").test(t) && /^(?:how|what|why|who|when|where|which|is|are|do|does|did|can|could|will|would|should)\b.*\?$/i.test(t) || /^(?:thanks|thank you|hi|hello|hey|great|nice|cool|wow|perfect|good|ok|okay|yes|no|stop|test)(?: (?:there|you|so much|a lot|one|job|work))?[.! ]*$/i.test(t))
    return { say: "This model only makes clips, it cannot answer. Write what should happen in one, and what can be heard" + (last ? ", or what should be different in the last one." : ".") };
  // a new one: its length, form and number come off where they are set apart from what happens in it ("after two seconds the door opens" stays)
  const got = {}, add = (g) => Object.assign(got, { ...g, ...got });
  let s = t.replace(/(?:[ ,]*\bplease)[?.! ]*$/i, "");
  s = s.replace(START, (_, l) => { for (const [w] of l.matchAll(EACH)) add(piece(w.replace(/-(?=min)/i, " ")) || (/^(two|three|four|[2-4])$/i.test(w) ? { n: num(w) } : {})); return ""; });
  s = s.replace(FIRST, (_, k) => { add(piece(k)); return ""; });
  const wish = s.match(re("^" + LEAD + "(?:(?:make|show|give|film)(?: me|(?= an? )) )?"))[0];
  if (wish) s = s.slice(wish.length);
  if (/^(?:can|could|would|will) (?:you|we) /i.test(t)) s = s.replace(/[ ?]+$/, "");
  for (let was = null; was !== s;) {
    was = s;
    const l = pieces(s), a = l.at(-1), b = l[0], end = a && piece(a.text), begin = l.length > 1 && !end && piece(b.text);
    if (end && !("times" in end) && !("by" in end)) { add(end); s = l.length > 1 ? s.slice(0, a.sep) : ""; continue; }
    if (begin && !("times" in begin) && !("by" in begin)) { add(begin); s = s.slice(l[1].a); continue; }
    const u = s.replace(/[.! ]+$/, "");
    for (const [r, f] of END) if ((m = u.match(r))) { add(f(m)); s = u.slice(0, m.index); break; }
  }
  s = s.trim().replace(/^[,;: ]+/, "").replace(/[ ,;(]+$/, "");
  if (!s && last && Object.keys(got).length) return make(last.prompt, { seed: last.seed, ...got }, last);
  if (!s && !pic) return { say: "Write what should happen in the clip, and what can be heard." };
  return make(s || ALIVE, got, null);
}
/// width and height of a PNG or JPEG by its first bytes; null: it is neither
export function sizeOf(b) {
  if (b.length > 24 && b.readUInt32BE(0) === 0x89504e47) return [b.readUInt32BE(16), b.readUInt32BE(20)];
  if (b.length < 4 || b.readUInt16BE(0) !== 0xffd8) return null;
  for (let i = 2; i + 9 < b.length && b[i] === 0xff;) {
    const k = b[i + 1];
    if (k >= 0xc0 && k <= 0xcf && ![0xc4, 0xc8, 0xcc].includes(k)) return [b.readUInt16BE(i + 7), b.readUInt16BE(i + 5)];
    i += k === 0xff ? 1 : 2 + b.readUInt16BE(i + 2);
  }
  return null;
}

export const whole = (n) => { if (!Number.isSafeInteger(n) || n < 0) throw new Error("not a whole number"); return n; };
/// where a file lies, as text of the script: under "models", and nothing in it that could end the text
export const at = (f) => { if (typeof f !== "string" || !/^models\/[^"\\\x00-\x1f\x7f]+$/i.test(f) || f.split("/").includes("..")) throw new Error("a file of this model has a name that the engine cannot take: " + String(f).slice(0, 80)); return '"' + f + '"'; };
/// the inputs of the script, by name: the words, and the first picture
export const inputsOf = (prompt, first) => ({ prompt: { type: "string", value: prompt.replaceAll("\0", "") }, ...(first ? { first: { type: "bytes", value: first } } : {}) });
export const SCRIPT = ({ w, h, frames, fps, seed, framed, still, files }) => `
fn pack_av(video, audio) {
    shape = tensor::shape(video)
    count = tensor::numel(audio)
    tail_channels = math::ceil_div(count, shape[0] * shape[1] * shape[2])
    tail_shape = [shape[0], shape[1], shape[2], tail_channels, 1]
    flat = tensor::reshape(audio, [count])
    padded = tensor::pad(flat, [0, math::product(tail_shape) - count])
    return tensor::concat([video, tensor::reshape(padded, tail_shape)], axis = 3)
}

fn unpack_audio(packed, channels, audio_shape) {
    tail = packed[:, :, :, channels:]
    flat = tensor::reshape(tail, [tensor::numel(tail)])
    return tensor::reshape(flat[:math::product(audio_shape)], audio_shape)
}
${framed ? `
fn encode_frame(input, video, vae, rng) {
    size = tensor::shape(video)
    width = size[0] * 32
    height = size[1] * 32
    shape = tensor::shape(input)
    crop_width = math::min(shape[1], math::floor(shape[2] * width / height))
    crop_height = math::min(shape[2], math::floor(shape[1] * height / width))
    start = [math::floor((shape[1] - crop_width) / 2), math::floor((shape[2] - crop_height) / 2)]
    cropped = tensor::crop(input, axes = [1, 2], start = start, size = [crop_width, crop_height])
    fitted = tensor::interpolate(cropped, size = [width, height], axes = [1, 2], mode = "lanczos", antialias = true)
    pixels = tensor::unsqueeze(image::to_f32(fitted, channels = 3), axis = 2)
    return vae_to_dit_latents(vae, vae_encode(vae, pixels, rng = rng))
}
` : ""}
fn stage(video, audio, sigmas, rng, sampler_rng, inputs) {
    shape = tensor::shape(video)
    audio_shape = tensor::shape(audio)
    predict = predictor(inputs.model, inputs.positive, audio_length = audio_shape[1], fps = inputs.fps)
${framed ? `    begun = tensor::replace_slice(video, encode_frame(inputs.first, video, inputs.vae, rng), axis = 2, start = 0)
    mask = tensor::index_fill(tensor::full([1, 1, shape[2], 1, 1], 1), axis = 2, indices = [0], value = 0)
    base = pack_av(begun, audio)
    start = add_noise(predict, base, tensor::randn_like(base, rng = rng), sigma = sigmas[0])
    extra = tensor::shape(base)[3] - shape[3]
    packed_mask = tensor::pad(tensor::broadcast_to(mask, shape), [0, 0, 0, 0, 0, 0, 0, extra], value = 1)
    latent = sample(start, sigmas, predict = predict, method = "euler_a", rng = sampler_rng, base = base, denoise_mask = packed_mask, mask_input = true)
` : `    base = pack_av(video, audio)
    start = add_noise(predict, base, tensor::randn_like(base, rng = rng), sigma = sigmas[0])
    latent = sample(start, sigmas, predict = predict, method = "euler_a", rng = sampler_rng)
`}    return {video = latent[:, :, :, :shape[3]], audio = unpack_audio(latent, shape[3], audio_shape)}
}

fn main(prompt${framed ? ", first" : ""}) {
    model = load_dit(${at(files.model)}, family = "ltxav", params_backend = "cpu")
    text = load_text_encoder(${at(files.text)}, family = "ltxav", params_backend = "cpu", projection_path = ${at(files.model)})
    vae = load_vae(${at(files.vae)}, family = "ltxav", params_backend = "cpu")
    audio_vae = load_audio_vae(${at(files.audio)}, family = "ltxav", params_backend = "cpu")
    video_shape = latent_shape(vae, width = ${whole(w / 2)}, height = ${whole(h / 2)}, frames = ${whole(frames)})
    audio_shape = audio_latent_shape(audio_vae, frames = ${whole(frames)}, fps = ${whole(fps)})
    positive = encode_prompt(text, prompt, width = ${whole(w / 2)}, height = ${whole(h / 2)})
    inputs = {model = model, positive = positive, vae = vae, fps = ${whole(fps)}${framed ? ", first = image::decode(first, channels = 3)" : ""}}
    sigmas = tensor::vector([1.0, 0.99375, 0.9875, 0.98125, 0.975, 0.909375, 0.725, 0.421875, 0.0])
    rng = make_rng("cuda", seed = ${whole(seed)})
    draft = stage(tensor::zeros(video_shape), tensor::zeros(audio_shape), sigmas, rng, sampler_rng = make_rng("cuda", seed = ${whole(seed + 10000)}), inputs = inputs)
    larger = load_latent_upscaler(${at(files.upscaler)}, family = "ltxav", params_backend = "cpu")
    upscaled = upscale_latent(larger, dit_to_vae_latents(vae, draft.video))
    fine = stage(vae_to_dit_latents(vae, upscaled), draft.audio, sigmas[-4:], rng, sampler_rng = make_rng("cuda", seed = ${whole(seed + 20000)}), inputs = inputs)
    pictures = vae_decode(vae, dit_to_vae_latents(vae, fine.video), tiling = tiling(tile_size_w = 640, tile_size_h = 384, target_overlap = 0.25))
    sound = audio_vae_decode(audio_vae, fine.audio)
    return {film = video::encode({frames = pictures, fps_num = ${whole(fps)}, fps_den = 1}, audio = sound, format = "webm")${still ? ", still = image::encode(tensor::reshape(pictures[:, :, :, 0:1], [3, " + whole(w) + ", " + whole(h) + "]))" : ""}}
}
`;
/// the trial clip of the setup (updates/films.py) is made with the same script: --job {prompt, w, h, secs, fps, seed, still, files}
if (process.argv[2] === "--job" && process.argv[1] && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) {
  const q = JSON.parse(process.argv[3]);
  process.stdout.write(JSON.stringify({ source: SCRIPT({ ...q, frames: framesOf(q.secs, q.fps), framed: false }), inputs: inputsOf(q.prompt) }));
}
