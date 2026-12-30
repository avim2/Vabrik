"""Writes the part of Godot's API that a project uses as Blood code, and the C tables behind it."""
import re

from . import emit_core
from .api import (ARRAY, BOOL, CALLABLE, DICT, FLOAT, HANDLES, INT, KINDS, MATH, NAME, OBJECT, PACKED, PATH, REF, RID, SIGNAL, STRING, TAKEN,
                  TEXTS, VARIANT, method_name, snake, snake_type, word)

OPERATORS = {"+": "add", "-": "sub", "*": "mul", "/": "div", "%": "mod", "unary-": "neg", "<": "lt", "<=": "le", ">": "gt", ">=": "ge"}
OP_NUMBERS = {"<": 2, "<=": 3, ">": 4, ">=": 5, "+": 6, "-": 7, "*": 8, "/": 9, "unary-": 10, "%": 12}
CONSTRUCTORS = {("Basis", "x_axis y_axis z_axis"): None, ("Projection", "x_axis y_axis z_axis w_axis"): None, ("Transform2D", "x_axis y_axis origin"): None,
                ("Rect2", "x y width height"): "from_xywh", ("Rect2i", "x y width height"): "from_xywh", ("Color", "from alpha"): "with_alpha",
                ("Color", "code"): "from_code", ("Color", "r g b"): None, ("Quaternion", "arc_from arc_to"): "from_arc", ("Plane", "normal"): None,
                ("Plane", "point1 point2 point3"): "from_points", ("Plane", "a b c d"): "from_abcd", ("Transform3D", "x_axis y_axis z_axis origin"): "from_axes_origin",
                ("Array", "base type class_name script"): "to_typed", ("Dictionary", "base key_type key_class_name key_script value_type value_class_name value_script"): "to_typed"}
SINGLE_VALUE = {"print", "print_rich", "printerr", "printraw", "print_verbose", "push_error", "push_warning"}
UTILITY_NAMES = {"str": "to_text"}
CORE_BUILTINS = {"Array": {"size", "get", "push_back"}}
CORE_ENUMS = ["Variant.Type", "PropertyHint", "PropertyUsageFlags"]


def quote(text):
    return '"%s"' % text.replace("\\", "\\\\").replace('"', '\\"').replace("$", "$$").replace("\n", "\\n").replace("\t", "\\t")


def c_quote(text):
    return '"%s"' % text.replace("\\", "\\\\").replace('"', '\\"')


class Table:
    """Numbers the methods as they are used."""

    def __init__(self):
        self.rows, self.index = [], {}

    def add(self, row):
        if row not in self.index:
            self.index[row] = len(self.rows)
            self.rows.append(row)
        return self.index[row]


class Emitter:
    def __init__(self, api, names, user_types=(), full=True, everything=False):
        """names: every identifier in the user's code. everything: all classes, own methods only (for the tests)."""
        self.api, self.names, self.full, self.everything = api, set(names), full, everything
        self.user_types = set(user_types)
        self.methods, self.builtins, self.utilities, self.singletons = Table(), Table(), Table(), Table()
        self.done, self.queue, self.enums, self.enum_queue = {}, [], {}, []
        self.out = []
        self.count = 0
        for n in self.user_types & (set(MATH) | HANDLES | {"Variant", "RID", "GD", "Godot", "Await", "ToVariant", "PropertyInfo"}):
            raise SystemExit("bgd: your type `%s` has the name of a type that the bindings need; give it another name" % n)

    # ---- Names ----

    def cls(self, name):
        """The Blood name of a Godot class or global enum."""
        head, dot, rest = name.partition(".")
        if head in TAKEN or head in self.user_types:
            head = "Godot" + head
        return head + dot + rest

    def godot_name(self, blood):
        """The Godot name behind a Blood name, or None."""
        if blood in self.api.classes and self.cls(blood) == blood:
            return blood
        if blood.startswith("Godot") and blood[5:] in self.api.classes and self.cls(blood[5:]) == blood:
            return blood[5:]
        return None

    def godot_enum(self, blood):
        for n in (blood, blood[5:] if blood.startswith("Godot") else blood):
            if self.api.enum(n) and self.cls(n) == blood:
                return n
        return None

    def mentioned(self, name):
        return self.everything or self.cls(name) in self.names

    def wanted(self, owner, name):
        """Whether to write the function `name` of the type `owner`."""
        return self.everything or name in self.names or (self.full and self.cls(owner) in self.names)

    # ---- Needing things ----

    def need(self, name):
        if name not in self.done:
            for a in reversed(self.api.ancestors(name)):
                if a not in self.done:
                    self.done[a] = True
                    self.queue.append(a)

    def need_enum(self, name):
        if name not in self.enums:
            self.enums[name] = True
            self.enum_queue.append(name)

    # ---- Types ----

    def base_type(self, t):
        """(what, detail) of a Godot type name."""
        if t.startswith("enum::") or t.startswith("bitfield::"):
            return "enum", t.split("::")[1]
        if t.startswith("typedarray::"):
            return "handle", "Array"
        if t.startswith("typeddictionary::"):
            return "handle", "Dictionary"
        if "*" in t:
            return "pointer", t
        if t in MATH:
            return "math", t
        if t in PACKED:
            return "packed", t
        if t in HANDLES:
            return "handle", t
        if t in TEXTS:
            return "text", t
        if t in ("bool", "int", "float", "Variant", "RID"):
            return t, t
        if t in self.api.classes:
            return "object", t
        raise SystemExit("bgd: unknown Godot type %r" % t)

    def push(self, t, x, generic=True):
        """The statement that pushes the Blood value `x` as a Godot `t`."""
        what, d = self.base_type(t)
        if what == "enum":
            return "Godot.push_i64(%s.value)" % x
        if what == "pointer":
            return "Godot.push_i64(%s.to_i64())" % x
        if what == "math":
            return "Godot.push_%s(%s)" % (MATH[d], x)
        if what == "packed":
            return "%s(%s)" % ("bgd_push_strs" if d == "PackedStringArray" else "Godot.push_" + PACKED[d][1], x)
        if what == "handle":
            return "Godot.push_slot(%s.handle, %d)" % (x, KINDS[d])
        if what == "text":
            return "Godot.push_%s(%s)" % (TEXTS[d], x)
        if what == "object":
            return "Godot.push_obj(%s)" % ("%s.id_of(%s)" % (self.trait(d), x) if generic else x + ".id")
        return {"bool": "Godot.push_bool(%s)", "int": "Godot.push_i64(%s)", "float": "Godot.push_f64(%s)", "RID": "Godot.push_rid(%s.id)",
                "Variant": "bgd_push_var(%s.to_variant())" if generic else "bgd_push_var(%s)"}[what] % x

    def trait(self, cls):
        return "Is" + self.cls(cls)

    def kind(self, t):
        what, d = self.base_type(t)
        if what in ("enum", "int", "pointer"):
            return INT
        if what == "object":
            return REF if self.api.is_ref(d) else OBJECT
        return {"bool": BOOL, "float": FLOAT, "Variant": VARIANT, "RID": RID}.get(what) or KINDS[d]

    def type(self, t):
        """The Blood type of a Godot value that comes in."""
        what, d = self.base_type(t)
        if what == "enum":
            self.need_enum(d)
            return self.cls(d)
        if what == "object":
            self.need(d)
            return self.cls(d)
        if what == "packed":
            return "Vec<%s>" % PACKED[d][0]
        return {"bool": "bool", "int": "i64", "float": "f64", "text": "str", "pointer": "u64"}.get(what, d)

    def take(self, t):
        """The expression that reads the value that came in."""
        what, d = self.base_type(t)
        if what == "enum":
            return "%s { value: Godot.in_i64() }" % self.cls(d)
        if what == "pointer":
            return "Godot.in_i64().to_u64()"
        if what == "math":
            return "Godot.in_%s()" % MATH[d]
        if what == "packed":
            return "bgd_%s()" % PACKED[d][1]
        if what == "handle":
            return "%s { handle: Godot.in_slot(%d) }" % (d, KINDS[d])
        if what == "text":
            return "bgd_str()"
        if what == "object":
            return "%s { id: Godot.in_obj() }" % self.cls(d)
        return {"bool": "Godot.in_bool()", "int": "Godot.in_i64()", "float": "Godot.in_f64()", "RID": "RID { id: Godot.in_rid() }",
                "Variant": "bgd_var()"}[what]

    def default(self, t, text):
        """A Blood expression for a default value that Godot wrote as `text`."""
        what, d = self.base_type(t)
        if what == "enum":
            return "%s { value: %s }" % (self.cls(d), text)
        if what in ("bool", "int"):
            return text
        if what == "float":
            return emit_core.number(text, "f64")
        if what == "math":
            return emit_core.value(d, text[text.index("(") + 1:-1].split(","))
        if what == "packed":
            return "[]"
        if what in ("handle", "RID"):
            return d + " {}"
        if what == "text":
            m = re.search(r'"(.*)"', text, re.S)
            return quote(m.group(1) if m else "")
        if what == "object":
            return self.cls(d) + " {}"
        if what == "Variant":
            if text == "null":
                return "Variant.Nil"
            if re.fullmatch(r"-?\d+", text):
                return "Variant.Int(%s)" % text
            if text in ("true", "false"):
                return "Variant.Bool(%s)" % text
        raise SystemExit("bgd: unknown default value %r for %s" % (text, t))

    # ---- Functions ----

    def arguments(self, m, used=()):
        """(type parameters, parameters, push statements) of a method."""
        generics, params, pushes, seen = [], [], [], set(used)
        for a in m.get("arguments", []):
            name = word(a["name"])
            while name in seen:
                name += "_"
            seen.add(name)
            what, d = self.base_type(a["type"])
            optional = "default_value" in a
            if what in ("object", "Variant") and not optional:
                g = "T%d" % len(generics)
                if what == "object":
                    self.need(d)
                generics.append("%s: %s" % (g, self.trait(d) if what == "object" else "ToVariant"))
                type_ = g
            elif what == "packed":
                type_ = "[%s]" % PACKED[d][0]
            else:
                type_ = self.type(a["type"])
            params.append("%s: %s%s" % (name, type_, " = " + self.default(a["type"], a["default_value"]) if optional else ""))
            pushes.append(self.push(a["type"], name, not optional))
        return generics, params, pushes

    def fn(self, owner, name, generics, params, ret, body):
        self.count += 1
        self.out.append("pub fn %s.%s%s(%s)%s needs { Godot } { %s }" % (
            owner, word(name), "<%s>" % ", ".join(generics) if generics else "", ", ".join(params), " -> " + ret if ret else "", "\n    ".join(body)))

    def result(self, m):
        """(Godot type or None) of what a method returns."""
        r = m.get("return_value")
        return r["type"] if r else m.get("return_type")

    def usable(self, m):
        types = [a["type"] for a in m.get("arguments", [])] + [self.result(m) or "int"]
        return not m.get("is_virtual") and "hash" in m and not any("*" in t for t in types)

    def method_index(self, cls, name):
        m = next(m for m in self.api.own_methods(cls) if m["name"] == name)
        return self.methods.add((cls, name, m["hash"]))

    def method(self, cls, origin, m):
        """One engine method, as a function of `cls`, which may inherit it from `origin`."""
        owner = self.cls(cls)
        index = self.methods.add((origin, m["name"], m["hash"]))
        name = method_name(m["name"])
        generics, params, pushes = self.arguments(m, ("this",))
        if m["is_static"]:
            target = "~0"
        elif cls in self.api.singletons:
            target = "Godot.single(%d)" % self.singletons.add(cls)
        else:
            target = "this.id"
            params.insert(0, "this: %s" % owner)
        n, ret = len(pushes), self.result(m)
        if m["is_vararg"]:
            params.append("args: [Variant] = []")
            body = [x for p in pushes for x in (p, "Godot.to_var()")]
            body += ["for a in args { bgd_push_var(a) }", "Godot.vcall(%d, %s, %d + args.len().to_u32())" % (index, target, n)]
            if ret and ret != "Variant":
                body.append("let _ = Godot.in_cast(%d)" % min(self.kind(ret), VARIANT))
        else:
            call = "%d, %s" % (index, target)
            quick = None
            if n == 0 and ret:
                quick = emit_core.short(r"(.*)Godot\.in_#\(\)(.*)", lambda a, kind, b: "%sGodot.get_%s(%s)%s" % (a, kind, call, b), self.take(ret))
            elif n == 1 and not ret:
                quick = emit_core.short(r"Godot\.push_#\((.*)\)", lambda kind, x: "Godot.set_%s(%s, %s)" % (kind, call, x), pushes[0])
            if quick:
                return self.fn(owner, name, generics, params, self.type(ret) if ret else None, [quick])
            body = pushes + ["Godot.mcall(%s, %d, %d)" % (call, n, self.kind(ret) if ret else 0)]
        if ret:
            body.append(self.take(ret))
        self.fn(owner, name, generics, params, self.type(ret) if ret else None, body)

    def handle(self, blood, godot, chain, extras=True):
        """The struct that names an object, its trait, and what it can be used as.
        chain: the traits of its ancestors, itself first."""
        self.out.append("@derive(Copy, Eq, Hash, Show) pub struct %s { priv id: u64 = 0 }" % blood)
        for trait in chain:
            self.out.append("impl %s for %s { fn id_of(v: %s) -> u64 { v.id } }" % (trait, blood, blood))
        self.out.append("impl ToVariant for %s { fn to_variant(v: %s) -> Variant { .Object(Object { id: v.id }) } }" % (blood, blood))

    def helpers(self, blood, godot, taken, new, resource, node, counted):
        """The functions that every class has besides its Godot methods."""
        def add(name, generics, params, ret, body):
            if name not in taken and (self.everything or name in self.names or blood in self.names or blood.split(".")[0] in self.names):
                self.fn(blood, name, generics, params, ret, body)
        this, q = "this: %s" % blood, quote(godot)
        add("null", [], [], blood, ["%s {}" % blood])
        add("is_null", [], [this], "bool", ["this.id == 0"])
        add("exists", [], [this], "bool", ["Godot.alive(this.id)"])
        if new:
            add("new", [], [], blood, ["%s { id: Godot.make(%s) }" % (blood, q)])
        trait = "Is" + blood.replace(".Ref", "")
        add("of", ["T: %s" % trait], ["object: T"], blood, ["%s { id: %s.id_of(object) }" % (blood, trait)])
        add("cast", ["T: IsObject"], ["object: T"], "Option<%s>" % blood,
            ["let id = bgd_cast(IsObject.id_of(object), %s)" % q, "if id == 0 { .None } else { .Some(%s { id }) }" % blood])
        add("list", [], ["items: Array"], "Vec<%s>" % blood, ["let out: Vec<%s> = []" % blood, "for id in bgd_ids(items, %s) { out.push(%s { id }) }" % (q, blood), "out"])
        if node:
            add("at", ["T: IsNode"], ["from: T", "path: str"], blood, ["%s { id: bgd_at(IsNode.id_of(from), path, %s) }" % (blood, q)])
        if resource:
            add("load", [], ["path: str"], blood, ["%s { id: bgd_load(path, %s) }" % (blood, q)])
        if not counted:
            add("free", [], [this], None, ["Godot.free_object(this.id)"])

    def signal_sugar(self, blood, godot_signals, taken, wanted):
        for s in godot_signals:
            name = "connect_" + s
            if name in taken or not wanted(name):
                continue
            self.fn(blood, name, ["T: IsObject"], ["this: %s" % blood, "target: T", "method: str", "flags: i64 = 0"], None,
                    ["bgd_connect(this.id, %s, IsObject.id_of(target), method, flags)" % quote(s)])

    def class_(self, name):
        c, blood = self.api.classes[name], self.cls(name)
        up = self.api.ancestors(name)
        single = name in self.api.singletons
        self.out.append("\n// ---- %s ----" % name)
        self.out.append("pub trait %s { fn id_of(v: Self) -> u64; }" % self.trait(name))
        self.handle(blood, name, [self.trait(a) for a in up])
        taken = {m["name"] for a in up for m in self.api.own_methods(a)}
        if single:
            if self.wanted(name, "singleton"):
                self.fn(blood, "singleton", [], [], blood, ["%s { id: Godot.single(%d) }" % (blood, self.singletons.add(name))])
        else:
            self.helpers(blood, name, taken | ({"load"} if not self.api.is_a(name, "Resource") else set()), c["is_instantiable"],
                         self.api.is_a(name, "Resource"), self.api.is_a(name, "Node"), self.api.is_ref(name))
        for origin in up[:1] if self.everything else up:
            for m in self.api.own_methods(origin):
                if self.usable(m) and self.wanted(name, method_name(m["name"])):
                    self.method(name, origin, m)
            if not single:
                self.signal_sugar(blood, [s["name"] for s in self.api.classes[origin].get("signals", [])], taken, lambda n: self.wanted(name, n))
            for k in self.api.classes[origin].get("constants", []):
                if self.wanted(name, k["name"]):
                    self.out.append("pub const %s.%s: i64 = %d" % (blood, k["name"], k["value"]))
        for e in c.get("enums", []):
            if self.mentioned(name) and (self.everything or e["name"] in self.names):
                self.need_enum("%s.%s" % (name, e["name"]))

    def enum(self, name):
        e, blood = self.api.enum(name), self.cls(name)
        self.out.append("@derive(Copy, Eq, Hash, Show) pub struct %s { value: i64 = 0 }" % blood)
        self.out.append("impl ToVariant for %s { fn to_variant(v: %s) -> Variant { .Int(v.value) } }" % (blood, blood))
        if e.get("is_bitfield"):
            self.out.append("pub fn %s.or(this: %s, other: %s) -> %s { %s { value: this.value | other.value } }" % ((blood,) * 5))
            self.out.append("pub fn %s.has(this: %s, other: %s) -> bool { this.value & other.value == other.value }" % ((blood,) * 3))
        if self.everything or name.split(".")[-1] in self.names or blood in self.names:
            for short, v in case_names(name, e):
                self.out.append("pub const %s.%s: %s = %s { value: %d }" % (blood, short, blood, blood, v))

    # ---- Built-in types ----

    def builtin(self, name):
        b = self.api.builtins[name]
        blood = "GodotString" if name == "String" else name
        kind = KINDS[name]
        have = set(emit_core.NATIVE.get(name, ()))
        in_core = {"Array": {"new", "of", "to_vec"}, "Dictionary": {"new"}, "Callable": {"new"}, "Signal": {"new"}, "RID": {"is_null"}}.get(name, set())

        def wanted(n):
            return n not in have and n not in in_core and (
                self.everything or n in self.names or (self.full and blood in self.names) or n in CORE_BUILTINS.get(name, ()))
        what = "str" if name in TEXTS else "[%s]" % PACKED[name][0] if name in PACKED else name
        for m in b.get("methods", []):
            if not wanted(m["name"]) or not (m["is_const"] or m["is_static"] or name in HANDLES):
                continue  # what changes a packed array is done with Vec
            generics, params, pushes = self.arguments(m, ("this",))
            index = self.builtins.add((kind, m["name"], m["hash"], int(m["is_static"])))
            if m["is_vararg"]:
                params.append("args: [Variant] = []")
                pushes = [x for p in pushes for x in (p, "Godot.to_var()")] + ["for a in args { bgd_push_var(a) }"]
            n = str(len(m.get("arguments", [])) + (0 if m["is_static"] else 1)) + (" + args.len().to_u32()" if m["is_vararg"] else "")
            if not m["is_static"]:
                params.insert(0, "this: %s" % what)
                pushes.insert(0, self.push(name, "this") if m["is_const"] or name not in HANDLES else "Godot.push_target(this.handle, %d)" % kind)
            ret = self.result(m)
            body = pushes + ["Godot.bcall(%d, %s, %d)" % (index, n, self.kind(ret) if ret else 0)]
            if ret:
                body.append(self.take(ret))
            self.fn(blood, m["name"], generics, params, self.type(ret) if ret else None, body)
            have.add(m["name"])
        if name in ("bool", "int", "float", "Nil", "Object"):
            return
        for k in b.get("constructors", []):
            args = k.get("arguments", [])
            if k["index"] < 2 or name in TEXTS or name in ("Callable", "Signal"):
                continue
            key = (name, " ".join(a["name"] for a in args))
            if key in CONSTRUCTORS:
                fname = CONSTRUCTORS[key]
            elif len(args) == 1 and args[0]["name"] == "from":
                fname = "from_" + snake_type(args[0]["type"])
            elif name in emit_core.FIELDS and [a["name"] for a in args] == [f[0] for f in emit_core.FIELDS[name]]:
                fname = None  # `new` in the core
            else:
                fname = "from_" + "_".join(a["name"] for a in args)
            if not fname or fname in have or not wanted(fname):
                continue
            generics, params, pushes = self.arguments({"arguments": args})
            self.fn(blood, fname, generics, params, what if name not in PACKED else "Vec<%s>" % PACKED[name][0],
                    pushes + ["Godot.construct(%d, %d, %d)" % (kind, k["index"], len(args)), self.take(name)])
        if name in TEXTS:
            if name == "String" and wanted("sprintf"):
                self.fn(blood, "sprintf", [], ["this: str", "values: [Variant]"], "str",
                        ["let list = Array.of(values)", "Godot.push_str(this)", "Godot.push_slot(list.handle, 28)", "Godot.oper(12, 4, 28, 4)", "bgd_str()"])
            return
        for o in b.get("operators", []):
            if o["name"] not in OPERATORS or (o["name"] in "<=>=" and name not in emit_core.VECTORS + emit_core.INT_VECTORS):
                continue
            right = o.get("right_type")
            fname = OPERATORS[o["name"]]
            if right and right != name:
                fname += {"float": "f", "int": "i"}.get(right) or "_" + snake_type(right)
            if right == "Variant" or not wanted(fname):
                continue
            ret = o["return_type"]
            body = [self.push(name, "this")]
            params = ["this: %s" % what]
            if right:
                params.append("other: %s" % ("[%s]" % PACKED[right][0] if right in PACKED else self.type(right)))
                body.append(self.push(right, "other", False))
            body += ["Godot.oper(%d, %d, %d, %d)" % (OP_NUMBERS[o["name"]], kind, self.kind(right) if right else 0, self.kind(ret)), self.take(ret)]
            self.fn(blood, fname, [], params, self.type(ret), body)
        for k in b.get("constants", []):
            if wanted(k["name"]):
                if k["type"] == "int":
                    self.out.append("pub const %s.%s: i64 = %s" % (blood, k["name"], k["value"]))
                else:
                    text = k["value"]
                    self.out.append("pub const %s.%s: %s = %s" % (blood, k["name"], k["type"], emit_core.value(k["type"], text[text.index("(") + 1:-1].split(","))))
        for e in b.get("enums", []):
            if self.everything or (blood in self.names and e["name"] in self.names):
                self.need_enum("%s.%s" % (name, e["name"]))

    def utility(self, u):
        name = UTILITY_NAMES.get(u["name"], u["name"])
        if not (self.wanted("GD", name) or (self.full and "GD" in self.names)):
            return
        if name == "is_instance_valid":
            self.fn("GD", name, ["T0: IsObject"], ["instance: T0"], "bool", ["Godot.alive(IsObject.id_of(instance))"])
            return
        index = self.utilities.add((u["name"], u["hash"]))
        ret = self.result(u)
        kind = self.kind(ret) if ret else 0
        if u["is_vararg"]:
            if u["name"] in SINGLE_VALUE:
                generics, params, body = ["T0: ToVariant"], ["value: T0"], ["bgd_push_var(value.to_variant())", "Godot.ucall(%d, 1, %d)" % (index, kind)]
            else:
                generics, params, body = [], ["args: [Variant]"], ["for a in args { bgd_push_var(a) }", "Godot.ucall(%d, args.len().to_u32(), %d)" % (index, kind)]
        else:
            generics, params, body = self.arguments(u)
            body = body + ["Godot.ucall(%d, %d, %d)" % (index, len(body), kind)]
        if ret:
            body.append(self.take(ret))
        self.fn("GD", name, generics, params, self.type(ret) if ret else None, body)

    # ---- All of it ----

    def run(self):
        for e in CORE_ENUMS:
            self.need_enum(e)
        for e in self.api.enums:
            if self.mentioned(e) or e.split(".")[-1] in self.names:
                self.need_enum(e)
        self.need("Object")
        for c in self.api.classes:
            if self.mentioned(c):
                self.need(c)
        for name in self.api.builtins:
            if name != "StringName":
                self.builtin(name)
        for u in self.api.utilities.values():
            self.utility(u)
        while self.queue or self.enum_queue:
            while self.queue:
                self.class_(self.queue.pop(0))
            while self.enum_queue:
                self.enum(self.enum_queue.pop(0))
        self.shared()

    def shared(self):
        """What the helpers call."""
        node, loader = "Node" in self.done, any(self.api.is_a(c, "Resource") for c in self.done)
        self.out.append('''
priv fn bgd_connect(id: u64, signal: str, target: u64, method: str, flags: i64) needs { Godot } {
    Godot.push_obj(target)
    Godot.push_name(method)
    Godot.construct(25, 2, 2)
    let call = Godot.in_slot(25)
    Godot.push_name(signal)
    Godot.push_slot(call, 25)
    Godot.push_i64(flags)
    Godot.mcall(%d, id, 3, 2)
}

priv fn bgd_ids(items: Array, class_name: str) -> Vec<u64> needs { Godot } {
    let out: Vec<u64> = []
    for i in 0..items.size() {
        if items.get(i) is .Object(v) && Godot.is_class(v.id, class_name) { out.push(v.id) }
    }
    out
}''' % self.method_index("Object", "connect"))
        if node:
            self.out.append('''
priv fn bgd_at(from: u64, path: str, class_name: str) -> u64 needs { Godot } {
    Godot.push_path(path)
    Godot.mcall(%d, from, 1, 24)
    let id = Godot.in_obj()
    if id == 0 { Godot.report(1, "there is no node at \\"$path\\"", "${class_name}.at") }
    if id == 0 || Godot.is_class(id, class_name) { return id }
    Godot.report(1, "the node at \\"$path\\" is not a $class_name", "${class_name}.at")
    0
}''' % self.method_index("Node", "get_node_or_null"))
        if loader:
            self.out.append('''
priv fn bgd_load(path: str, class_name: str) -> u64 needs { Godot } {
    Godot.push_str(path)
    Godot.push_str("")
    Godot.push_i64(1)
    Godot.mcall(%d, Godot.single(%d), 3, 40)
    let id = Godot.in_obj()
    if id == 0 || Godot.is_class(id, class_name) { return id }
    Godot.report(1, "$path is not a $class_name", "${class_name}.load")
    0
}''' % (self.method_index("ResourceLoader", "load"), self.singletons.add("ResourceLoader")))

    def text(self):
        return "\n".join(self.out) + "\n"

    def table(self):
        """bgd_table.c"""
        o = ["/* Written by bgd. The parts of Godot's API that this project uses. */", '#include "bgd_table.h"', ""]

        def rows(decl, items, count=None):
            o.append("%s[] = {" % decl)
            o.extend("\t%s," % x for x in items or ["{ 0 }"])
            o.append("};")
            if count:
                o.append("const uint32_t %s = %d;" % (count, len(items)))
        rows("const bgd_method_def bgd_methods", ["{ %s, %s, %d }" % (c_quote(c), c_quote(m), h) for c, m, h in self.methods.rows], "bgd_method_count")
        rows("const bgd_builtin_def bgd_builtins", ["{ %d, %s, %d, %d }" % (k, c_quote(m), h, s) for k, m, h, s in self.builtins.rows], "bgd_builtin_count")
        rows("const bgd_utility_def bgd_utilities", ["{ %s, %d }" % (c_quote(m), h) for m, h in self.utilities.rows], "bgd_utility_count")
        o.append("const char *const bgd_singletons[] = { %s };" % ", ".join([c_quote(s) for s in self.singletons.rows] or ["0"]))
        for name, t, n in (("method", "void *", self.methods), ("builtin", "void *", self.builtins), ("utility", "void *", self.utilities), ("singleton", "uint64_t ", self.singletons)):
            o.append("%sbgd_%s_cache[%d];" % (t, name, len(n.rows) + 1))

        def object_hash(cls, name):
            return next(m["hash"] for m in self.api.own_methods(cls) if m["name"] == name)
        packed = {m["name"]: m["hash"] for m in self.api.builtins["PackedByteArray"]["methods"]}
        for name, h in (("PACKED_SIZE", packed["size"]), ("PACKED_RESIZE", packed["resize"]), ("NOTIFICATION", object_hash("Object", "notification")),
                        ("IS_CLASS", object_hash("Object", "is_class")), ("CALL_DEFERRED", object_hash("Object", "call_deferred")),
                        ("RPC_CONFIG", object_hash("Node", "rpc_config")), ("CONNECT", object_hash("Object", "connect")),
                        ("DISCONNECT", object_hash("Object", "disconnect")), ("IS_CONNECTED", object_hash("Object", "is_connected")),
                        ("CALLABLE_CALL_DEFERRED", next(m["hash"] for m in self.api.builtins["Callable"]["methods"] if m["name"] == "call_deferred"))):
            o.append("const int64_t BGD_HASH_%s = %d;" % (name, h))
        return "\n".join(o) + "\n"


def case_names(name, e):
    """[(short name, value)]: PROCESS_MODE_INHERIT of Node.ProcessMode is INHERIT."""
    names = [v["name"] for v in e["values"]]
    if name.startswith("Variant."):
        prefix = "TYPE_" if name.endswith("Type") else "OP_"
    else:
        want = snake(name.split(".")[-1]).upper().split("_")
        prefix = ""
        parts = [n.split("_") for n in names]
        # The longest run of words that all values start with, leaving at least one word.
        k = 0
        while len(names) > 1 and all(len(p) > k + 1 and p[k] == parts[0][k] for p in parts):
            k += 1
        if k:
            prefix = "_".join(parts[0][:k]) + "_"
        elif all(n.startswith(want[0] + "_") for n in names):
            prefix = want[0] + "_"
        if name == "Key":
            prefix = "KEY_"
    out, seen = [], set()
    for v in e["values"]:
        n = v["name"]
        short = n[len(prefix):] if prefix and n.startswith(prefix) else n
        if not re.match(r"[A-Z_a-z]", short) or short in seen:
            short = n
        seen.add(short)
        out.append((short, v["value"]))
    return out
