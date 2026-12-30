"""Fills in native/core.blood: the math types and what depends on their list."""
import os
import re

from .api import HERE, KINDS, MATH

RUNTIME = os.path.normpath(os.path.join(HERE, "..", "..", "native"))

F2, F3, F4 = ("x", "y"), ("x", "y", "z"), ("x", "y", "z", "w")


def _same(names, type_, default):
    return [(n, type_, default) for n in names]


V2, V3, V4 = "Vector2 {}", "Vector3 {}", "Vector4 {}"
FIELDS = {
    "Vector2": _same(F2, "f32", "0.0"), "Vector2i": _same(F2, "i32", "0"),
    "Vector3": _same(F3, "f32", "0.0"), "Vector3i": _same(F3, "i32", "0"),
    "Vector4": _same(F4, "f32", "0.0"), "Vector4i": _same(F4, "i32", "0"),
    "Rect2": [("position", "Vector2", V2), ("size", "Vector2", V2)],
    "Rect2i": [("position", "Vector2i", "Vector2i {}"), ("size", "Vector2i", "Vector2i {}")],
    "Transform2D": [("x", "Vector2", "Vector2 { x: 1.0 }"), ("y", "Vector2", "Vector2 { y: 1.0 }"), ("origin", "Vector2", V2)],
    "Plane": [("normal", "Vector3", V3), ("d", "f32", "0.0")],
    "Quaternion": _same(F3, "f32", "0.0") + [("w", "f32", "1.0")],
    "AABB": [("position", "Vector3", V3), ("size", "Vector3", V3)],
    "Basis": [("row0", "Vector3", "Vector3 { x: 1.0 }"), ("row1", "Vector3", "Vector3 { y: 1.0 }"), ("row2", "Vector3", "Vector3 { z: 1.0 }")],
    "Transform3D": [("basis", "Basis", "Basis {}"), ("origin", "Vector3", V3)],
    "Projection": [(n, "Vector4", "Vector4 { %s: 1.0 }" % n) for n in F4],
    "Color": _same("rgb", "f32", "0.0") + [("a", "f32", "1.0")],
}
DOCS = {
    "Basis": "/// A 3x3 matrix, stored in rows as the engine does. The axes are the columns: `b.x()`, `b.y()`, `b.z()`.",
    "Transform2D": "/// `x` and `y` are the axes (columns), as in GDScript.",
    "Projection": "/// A 4x4 matrix. The fields are its columns, as in GDScript.",
}
VECTORS = ("Vector2", "Vector3", "Vector4")
INT_VECTORS = ("Vector2i", "Vector3i", "Vector4i")


def flat(name):
    """The numbers that a value is made of, in the engine's order: ["position.x", ...]."""
    out = []
    for f, t, _ in FIELDS[name]:
        out += ["%s.%s" % (f, g) for g in flat(t)] if t in FIELDS else [f]
    return out


def is_int(name):
    t = FIELDS[name][0][1]
    return is_int(t) if t in FIELDS else t == "i32"


def value(name, numbers):
    """A Blood expression for a constant, from its numbers."""
    numbers = list(numbers)

    def make(t):
        parts = []
        for f, ft, _ in FIELDS[t]:
            parts.append("%s: %s" % (f, make(ft) if ft in FIELDS else number(numbers.pop(0), ft)))
        return "%s { %s }" % (t, ", ".join(parts))
    return make(name)


def number(text, type_):
    if type_ in ("f32", "f64"):
        x = text.strip()
        if x in ("inf", "+inf"):
            return "std.%s.INFINITY" % type_
        if x == "-inf":
            return "std.%s.NEG_INFINITY" % type_
        if x == "nan":
            return "std.%s.NAN" % type_
        if "e" in x.lower():
            x = "%.17f" % float(x)
        return x if "." in x else x + ".0"
    return str(int(float(text)))


def _types():
    out = []
    for n, fields in FIELDS.items():
        out.append("/// %s" % n if n not in DOCS else DOCS[n])
        derive = "Copy, Eq, Hash" if is_int(n) else "Copy, Eq"
        out.append("@repr(C) @derive(%s) pub struct %s { %s }" % (derive, n, ", ".join("%s: %s = %s" % f for f in fields)))
    return out


NATIVE = {}  # type -> names of its functions that are written here instead of calling the engine


def _fn(out, type_, name, params, ret, body):
    NATIVE.setdefault(type_, set()).add(name)
    out.append("pub fn %s.%s(%s)%s { %s }" % (type_, name, params, " -> " + ret if ret else "", body))


def _functions():
    out = []

    def each(t, form):
        return "%s { %s }" % (t, ", ".join("%s: %s" % (f[0], form.replace("#", f[0])) for f in FIELDS[t]))
    for t in VECTORS + INT_VECTORS + ("Color", "Quaternion"):
        real = not is_int(t)
        names = [f[0] for f in FIELDS[t]]
        scalar, to = ("f64", "to_f32") if real else ("i64", "to_i32")
        _fn(out, t, "new", ", ".join("%s: %s%s" % (n, scalar, " = 1.0" if t == "Color" and n == "a" else "") for n in names), t, each(t, "#.%s()" % to))
        for name, op in (("add", "+"), ("sub", "-"), ("mul", "*"), ("div", "/")) + ((("mod", "%"),) if not real else ()):
            if t == "Quaternion" and name in ("mul", "div"):
                continue
            _fn(out, t, name, "this: %s, other: %s" % (t, t), t, each(t, "this.# %s other.#" % op))
        _fn(out, t, "mulf" if real else "muli", "this: %s, by: %s" % (t, scalar), t, "let n = by.%s()\n    %s" % (to, each(t, "this.# * n")))
        _fn(out, t, "divf" if real else "divi", "this: %s, by: %s" % (t, scalar), t, "let n = by.%s()\n    %s" % (to, each(t, "this.# / n")))
        if t == "Color":
            _fn(out, t, "neg", "this: Color", t, each(t, "1.0 - this.#"))
        else:
            _fn(out, t, "neg", "this: %s" % t, t, each(t, "-this.#"))
    for t in VECTORS:
        names = [f[0] for f in FIELDS[t]]
        dot = " + ".join("this.%s * other.%s" % (n, n) for n in names)
        square = " + ".join("this.%s * this.%s" % (n, n) for n in names)
        _fn(out, t, "dot", "this: %s, other: %s" % (t, t), "f64", "(%s).to_f64()" % dot)
        _fn(out, t, "length_squared", "this: %s" % t, "f64", "(%s).to_f64()" % square)
        _fn(out, t, "length", "this: %s" % t, "f64", "std.f32.sqrt(%s).to_f64()" % square)
        _fn(out, t, "distance_to", "this: %s, to: %s" % (t, t), "f64", "to.sub(this).length()")
        if t != "Vector4":
            _fn(out, t, "distance_squared_to", "this: %s, to: %s" % (t, t), "f64", "to.sub(this).length_squared()")
        _fn(out, t, "normalized", "this: %s" % t, t, "let square = %s\n    if square == 0.0 { return this }\n    let n = std.f32.sqrt(square)\n    %s"
            % (square, each(t, "this.# / n")))
        _fn(out, t, "lerp", "this: %s, to: %s, weight: f64" % (t, t), t, "let n = weight.to_f32()\n    %s" % each(t, "this.# + (to.# - this.#) * n"))
    _fn(out, "Vector2", "cross", "this: Vector2, with: Vector2", "f64", "(this.x * with.y - this.y * with.x).to_f64()")
    _fn(out, "Vector3", "cross", "this: Vector3, with: Vector3", "Vector3",
        "Vector3 { x: this.y * with.z - this.z * with.y, y: this.z * with.x - this.x * with.z, z: this.x * with.y - this.y * with.x }")
    for t in ("Rect2", "Rect2i", "AABB"):
        v = FIELDS[t][0][1]
        _fn(out, t, "new", "position: %s, size: %s" % (v, v), t, "%s { position, size }" % t)
        _fn(out, t, "end", "this: %s" % t, v, "this.position.add(this.size)")
    _fn(out, "Plane", "new", "normal: Vector3, d: f64 = 0.0", "Plane", "Plane { normal, d: d.to_f32() }")
    _fn(out, "Transform2D", "new", "x: Vector2, y: Vector2, origin: Vector2", "Transform2D", "Transform2D { x, y, origin }")
    _fn(out, "Transform3D", "new", "basis: Basis, origin: Vector3", "Transform3D", "Transform3D { basis, origin }")
    _fn(out, "Projection", "new", "x: Vector4, y: Vector4, z: Vector4, w: Vector4", "Projection", "Projection { x, y, z, w }")
    _fn(out, "Basis", "new", "x: Vector3, y: Vector3, z: Vector3", "Basis",
        "Basis { row0: Vector3 { x: x.x, y: y.x, z: z.x }, row1: Vector3 { x: x.y, y: y.y, z: z.y }, row2: Vector3 { x: x.z, y: y.z, z: z.z } }")
    for c in F3:
        _fn(out, "Basis", c, "this: Basis", "Vector3", "Vector3 { x: this.row0.%s, y: this.row1.%s, z: this.row2.%s }" % (c, c, c))
    out.append("priv fn Color.bounds(this: Color) -> (f32, f32) {\n    let high = if this.r > this.g { this.r } else { this.g }\n"
               "    let low = if this.r < this.g { this.r } else { this.g }\n"
               "    (if this.b > high { this.b } else { high }, if this.b < low { this.b } else { low })\n}")
    _fn(out, "Color", "h", "this: Color", "f64",
        "let (high, low) = this.bounds()\n    let d = high - low\n    if d == 0.0 { return 0.0 }\n"
        "    let h = if this.r == high { (this.g - this.b) / d } else { if this.g == high { 2.0 + (this.b - this.r) / d } else { 4.0 + (this.r - this.g) / d } }\n"
        "    let turn = h / 6.0\n    (if turn < 0.0 { turn + 1.0 } else { turn }).to_f64()")
    _fn(out, "Color", "s", "this: Color", "f64", "let (high, low) = this.bounds()\n    if high == 0.0 { 0.0 } else { ((high - low) / high).to_f64() }")
    _fn(out, "Color", "v", "this: Color", "f64", "let (high, _) = this.bounds()\n    high.to_f64()")
    return out


def _shows():
    forms = {"Rect2": "[P: ${v.position}, S: ${v.size}]", "Rect2i": "[P: ${v.position}, S: ${v.size}]", "AABB": "[P: ${v.position}, S: ${v.size}]",
             "Plane": "[N: ${v.normal}, D: ${v.d}]", "Transform2D": "[X: ${v.x}, Y: ${v.y}, O: ${v.origin}]",
             "Basis": "[X: ${v.x()}, Y: ${v.y()}, Z: ${v.z()}]",
             "Transform3D": "[X: ${v.basis.x()}, Y: ${v.basis.y()}, Z: ${v.basis.z()}, O: ${v.origin}]",
             "Projection": "[X: ${v.x}, Y: ${v.y}, Z: ${v.z}, W: ${v.w}]"}
    out = []
    for n, fields in FIELDS.items():
        form = forms.get(n) or "(%s)" % ", ".join("${v.%s}" % f[0] for f in fields)
        out.append('impl Show for %s { fn show(v: %s, mut s: str) { s.push("%s") } }' % (n, n, form))
        out.append("impl ToVariant for %s { fn to_variant(v: %s) -> Variant { .%s(v) } }" % (n, n, n))
    return out


_functions()  # fills NATIVE


PLAIN = {"bool": "bool", "i64": "i64", "f64": "f64", "u64": "rid"}
SHORT = "|".join(list(PLAIN.values()) + list(MATH.values()))


def short(pattern, form, text):
    """`text` with one crossing into the runtime instead of two, or None. pattern: what stands around the kind's name."""
    m = re.fullmatch(pattern.replace("#", "(%s)" % SHORT), text)
    return form(*m.groups()) if m else None


def core(namespace):
    with open(os.path.join(RUNTIME, "core.blood"), encoding="utf-8") as f:
        text = f.read()
    ops, cases, reads, pushes, takes = [], [], [], [], []
    for t, c in list(PLAIN.items()) + list(MATH.items()):
        ops += ['    fn get_%s(method: u32, object: u64) -> %s = "bgd_get_%s"' % (c, t, c), '    fn set_%s(method: u32, object: u64, v: %s) = "bgd_set_%s"' % (c, t, c),
                '    fn arg_%s(i: u32) -> %s = "bgd_arg_%s"' % (c, t, c), '    fn ret_%s(v: %s) = "bgd_ret_%s"' % (c, t, c)]
    for n, c in MATH.items():
        ops += ['    fn push_%s(v: %s) = "bgd_push_%s"' % (c, n, c), '    fn in_%s() -> %s = "bgd_in_%s"' % (c, n, c)]
        cases.append("    %s(%s)" % (n, n))
        reads.append("pub fn Variant.as_%s(this: Variant) -> Option<%s> { match this { .%s(v) => .Some(v), _ => .None } }" % (c, n, n))
        pushes.append("        .%s(x) => Godot.push_%s(x)" % (n, c))
        takes.append("        %d => .%s(Godot.in_%s())" % (KINDS[n], n, c))
    for name, lines in (("OPS", ops), ("TYPES", _types() + _functions() + _shows()), ("VARIANTS", cases), ("AS", reads), ("PUSH", pushes), ("TAKE", takes), ("SHOW", ["        .%s(x) => s.push(\"$x\")" % n for n in MATH])):
        text = text.replace("@MATH_%s@" % name, "\n".join(lines))
    return text.replace("@NS@", namespace)
