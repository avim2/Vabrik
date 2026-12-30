"""Finds the classes in the user's code and writes what connects them to Godot."""
import difflib
import re

from . import emit_api, emit_core
from .api import ARRAY, BOOL, DICT, FLOAT, HANDLES, INT, KEYWORDS, KINDS, MATH, NAME, OBJECT, PACKED, PATH, REF, RID, STRING, VARIANT, snake
from .emit_api import case_names, quote
from .scan import SourceError, Type, annotations, parse_type, tokenize, unquote

INTS = ("i64", "i32", "i16", "i8", "u64", "u32", "u16", "u8")
BY_ITEM = {v[0]: k for k, v in PACKED.items()}
TOOL, ABSTRACT, PLUGIN, EDITOR = 1, 2, 4, 8
M_RET, M_STATIC, M_VIRTUAL, M_CONST, M_WAITS = 1, 2, 4, 8, 16
USAGE_DEFAULT, USAGE_STORAGE, USAGE_CLASS_IS_ENUM = 6, 2, 1 << 16
SERVICES = "Godot, std.sys.Host"

# Methods that the engine calls through the class itself: {name: (parameters, result)}.
HOOKS = {"_init": ([], None), "_notification": (["int"], None), "_get": (["StringName"], "?Variant"), "_set": (["StringName", "Variant"], "bool"),
         "_get_property_list": ([], "?list"), "_property_can_revert": (["StringName"], "bool"), "_property_get_revert": (["StringName"], "?Variant"),
         "_to_string": ([], "String")}

HINTS = {"export_range": "RANGE", "export_enum": "ENUM", "export_flags": "FLAGS", "export_file": "FILE", "export_dir": "DIR", "export_global_file": "GLOBAL_FILE",
         "export_global_dir": "GLOBAL_DIR", "export_multiline": "MULTILINE_TEXT", "export_placeholder": "PLACEHOLDER_TEXT",
         "export_exp_easing": "EXP_EASING", "export_color_no_alpha": "COLOR_NO_ALPHA", "export_flags_2d_render": "LAYERS_2D_RENDER",
         "export_flags_2d_physics": "LAYERS_2D_PHYSICS", "export_flags_2d_navigation": "LAYERS_2D_NAVIGATION", "export_flags_3d_render": "LAYERS_3D_RENDER",
         "export_flags_3d_physics": "LAYERS_3D_PHYSICS", "export_flags_3d_navigation": "LAYERS_3D_NAVIGATION", "export_flags_avoidance": "LAYERS_AVOIDANCE"}
FIELD_ANNOTATIONS = set(HINTS) | {"export", "export_node_path", "export_array", "export_storage", "export_custom", "export_group", "export_subgroup", "property"}
CLASS_ANNOTATIONS = {"tool", "abstract", "icon", "signal"}
METHOD_ANNOTATIONS = {"rpc"}


# What means the same in every namespace: Blood's own types.
BLOOD_TYPES = set("""Option Result Vec Map Set Box Ordering Shared Mutex Atomic NotFound Malformed Arena str bool f16 f32 f64 u8 u16 u32 u64 u128
i8 i16 i32 i64 i128 usize isize buf simd ()""".split())
CORE_TYPES = {"RID", "PropertyInfo"} | set(MATH)


class Unknown(Exception):
    """A type that is not there."""


class Hidden(Exception):
    """A private type of another namespace."""


class Unseen(Exception):
    """A type that may refer to something, in a way that `hold` does not know."""


def waits(files):
    """Whether the project has methods that wait."""
    return any("Await" in x.needs for f in files for x in f.fns)


def dot(name):
    """A field name after a dot."""
    return "r#" + name if name in ("move", "mut") else name


class Conv:
    """How a Blood type travels to and from Godot."""

    def __init__(self, kind, take, push, cls="", hint=0, hint_string="", usage=USAGE_DEFAULT, godot=None):
        self.kind, self.take, self.push = kind, take, push
        self.cls, self.hint, self.hint_string, self.usage, self.godot = cls, hint, hint_string, usage, godot


class Method:
    def __init__(self, fn, name, id_):
        self.fn, self.name, self.id = fn, name, id_
        self.args, self.ret, self.flags, self.hook, self.rpc, self.static = [], None, 0, None, None, False
        self.over = None  # the method of a parent that this one replaces: (class index, id, form)
        self.fiber = "Await" in fn.needs  # it runs on a stack of its own, since it, or one that replaces it, waits

    def waits(self):
        return "Await" in self.fn.needs

    def hidden(self, c):
        """The name that Godot knows a replacing method by. The usual one belongs to the parent."""
        return "_%s_%s" % (c.name, self.name)


class Prop:
    def __init__(self, field, conv, setter, getter):
        self.field, self.conv, self.setter, self.getter = field, conv, setter, getter
        self.groups, self.set_id, self.get_id = [], None, None


class Class:
    def __init__(self, struct, index):
        self.struct, self.name, self.index = struct, struct.name, index
        self.parent, self.native, self.native_blood = None, None, None
        self.flags, self.icon, self.signals, self.methods, self.props, self.consts = 0, "", [], [], [], []
        self.members = {}  # what Godot knows it by: {name: (class, None or a method as in Method.over)}

    def chain(self):
        c = self
        while c:
            yield c
            c = c.parent

    def base_path(self):
        """`base.base`: the fields that lead to the engine's object."""
        return ".".join("base" for _ in self.chain())


class Glue:
    def __init__(self, api, files, emitter, namespace, all_files=None):
        self.api, self.files, self.e, self.ns = api, files, emitter, namespace
        self.structs = {s.name: s for f in files for s in f.structs}
        self.enums = {x.name: x for f in files for x in f.enums}
        self.fns = {}
        for f in files:
            for x in f.fns:
                if "." in x.name:
                    owner, name = x.name.rsplit(".", 1)
                    self.fns.setdefault(owner, {})[name] = x
        self.out, self.warnings, self.skipped = [], [], []
        self.find_types(all_files or files)
        self.enum_fns, self.hold_fns = {}, {}
        self.classes = {}
        self.hint_numbers = {v["name"][len("PROPERTY_HINT_"):]: v["value"] for v in api.enums["PropertyHint"]["values"]}

    def error(self, at, message):
        raise SourceError(at.path, at.line, message)

    # ---- Finding classes ----

    def find(self):
        def base_of(s):
            if s.generic or not s.fields or s.fields[0].name != "base":
                return None
            return parse_type(s.fields[0].type, self.ns).name
        order, state = [], {}

        def visit(name):
            if name in state:
                if state[name] is None:
                    self.error(self.structs[name], "`%s` extends itself" % name)
                return state[name]
            s = self.structs[name]
            base = base_of(s)
            state[name] = None
            ok = False
            if base in self.structs:
                ok = visit(base)
            elif base:
                ok = self.e.godot_name(base) is not None
                if not ok and base in self.e.api.classes:
                    self.error(s, "`%s` has two meanings here; the engine's class is `%s`" % (base, self.e.cls(base)))
            state[name] = ok
            if ok:
                order.append(name)
            return ok
        for name in self.structs:
            visit(name)
        for i, name in enumerate(order):
            s = self.structs[name]
            c = Class(s, i)
            base = base_of(s)
            c.parent = self.classes.get(base)
            c.native = c.parent.native if c.parent else self.e.godot_name(base)
            c.native_blood = self.e.cls(c.native)
            self.classes[name] = c
            self.e.need(c.native)
            if name in self.api.classes:
                self.error(s, "Godot already has a class named `%s`" % name)
            if "." in name or not re.fullmatch(r"[A-Za-z]\w*", name):
                self.error(s, "a class that Godot can use needs a simple name, not `%s`" % name)
            if c.native in self.api.singletons:
                self.error(s, "`%s` is a singleton and cannot be extended" % c.native)
            if not self.api.classes[c.native]["is_instantiable"] and not self.api.virtuals(c.native):
                self.error(s, "Godot does not allow classes that extend `%s`" % c.native)

    # ---- Types ----

    def user_enum(self, name):
        """The names of the two functions that convert a plain enum."""
        if name not in self.enum_fns:
            f = name.replace(".", "_")
            self.enum_fns[name] = "bgd_to_" + f, "bgd_from_" + f
        return self.enum_fns[name]

    def conv(self, t, godot=None):
        """The conversion of a Blood type, or None if Godot has no such type.
        godot: the engine's type of this value, if the engine decides it."""
        n = t.name
        if n in ("Vec", "[]") and len(t.args) == 1:
            packed = BY_ITEM.get(str(t.args[0]))
            if not packed:
                return None
            return Conv(KINDS[packed], self.e.take(packed), lambda x: self.e.push(packed, x), godot=packed)
        if n == "Option" and len(t.args) == 1:
            c = self.conv(t.args[0])
            if not c or c.kind not in (OBJECT, REF):
                return None
            blood = str(t.args[0])
            return Conv(c.kind, "match (%s) { v => if v.id == 0 { Option<%s>.None } else { Option<%s>.Some(v) } }" % (c.take, blood, blood),
                        lambda x: "Godot.push_obj(if %s is .Some(v) { v.id } else { 0 })" % x, c.cls, c.hint, c.hint_string, c.usage, c.godot)
        if t.args:
            return None
        if n == "bool":
            return Conv(BOOL, "Godot.in_bool()", lambda x: "Godot.push_bool(%s)" % x, godot="bool")
        if n in INTS:
            pointer = godot and "*" in godot
            return Conv(INT, "Godot.in_i64()" + ("" if n == "i64" else ".to_%s()" % n), lambda x: "Godot.push_i64(%s%s)" % (x, "" if n == "i64" else ".to_i64()"),
                        godot=godot if pointer else "int")
        if n in ("f64", "f32"):
            return Conv(FLOAT, "Godot.in_f64()" + ("" if n == "f64" else ".to_f32()"), lambda x: "Godot.push_f64(%s%s)" % (x, "" if n == "f64" else ".to_f64()"), godot="float")
        if n == "str":
            g = godot if godot in ("StringName", "NodePath") else "String"
            return Conv(KINDS[g], "bgd_str()", lambda x: self.e.push(g, x), godot=g)
        if n == "Variant":
            return Conv(VARIANT, "bgd_var()", lambda x: "bgd_push_var(%s)" % x, godot="Variant")
        if n in MATH or n in HANDLES or n == "RID":
            return Conv(KINDS[n], self.e.take(n), lambda x: self.e.push(n, x), godot=n)
        if n.endswith(".Ref") and n[:-4] in self.classes:
            c = self.classes[n[:-4]]
            hint = self.object_hint(c.native)
            return Conv(REF if self.api.is_ref(c.native) else OBJECT, "%s { id: Godot.in_obj() }" % n, lambda x: "Godot.push_obj(%s.id)" % x, c.name, hint, c.name if hint else "", godot=c.native)
        if n in self.enums and self.enums[n].plain() and not self.enums[n].generic:
            to, from_ = self.user_enum(n)
            cases = ",".join("%s:%d" % (re.sub(r"(?<=[a-z0-9])(?=[A-Z])", " ", x[0]), i) for i, x in enumerate(self.enums[n].cases))
            return Conv(INT, "%s(Godot.in_i64())" % to, lambda x: "Godot.push_i64(%s(%s))" % (from_, x), "", self.hint_numbers["ENUM"], cases, godot="int")
        if n in self.structs:
            return None
        g = self.e.godot_name(n)
        if g:
            self.e.need(g)
            hint = self.object_hint(g)
            return Conv(REF if self.api.is_ref(g) else OBJECT, "%s { id: Godot.in_obj() }" % n, lambda x: "Godot.push_obj(%s.id)" % x, g, hint, g if hint else "", godot=g)
        g = self.e.godot_enum(n)
        if g:
            self.e.need_enum(g)
            x = self.api.enum(g)
            bits = x.get("is_bitfield")
            cases = ",".join("%s:%d" % (a.replace("_", " ").title(), v) for a, v in case_names(g, x))
            return Conv(INT, "%s { value: Godot.in_i64() }" % n, lambda x: "Godot.push_i64(%s.value)" % x, g, 0 if bits else self.hint_numbers["ENUM"],
                        "" if bits else cases, USAGE_DEFAULT | (0 if bits else USAGE_CLASS_IS_ENUM), godot="enum::" + g)
        return None

    def returned(self, v):
        """How a method gives the value to Godot. A plain Object may be a counted one, and only as a Variant does the
        caller of a typed method get a reference with it."""
        if v.godot != "Object" or v.kind != OBJECT:
            return v
        return Conv(VARIANT, v.take.replace("Godot.in_obj()", "bgd_obj()"), lambda x: v.push(x) + "\nGodot.to_var()", godot="Object")

    def object_hint(self, g):
        if self.api.is_a(g, "Resource"):
            return self.hint_numbers["RESOURCE_TYPE"]
        if self.api.is_a(g, "Node"):
            return self.hint_numbers["NODE_TYPE"]
        return 0

    # ---- Reading a class ----

    def read(self, c):
        s = c.struct
        if self.api.is_editor(c.native):
            c.flags |= EDITOR | TOOL
        if self.api.is_a(c.native, "EditorPlugin"):
            c.flags |= PLUGIN
        if c.parent:
            c.flags |= c.parent.flags & TOOL
        for f in s.fields[1:]:
            if f.default is None:
                raise SourceError(s.path, f.line, "`%s.%s` needs a default value: Godot makes the object without arguments" % (c.name, f.name))
        for name, args in annotations(s.doc):
            if name == "tool":
                c.flags |= TOOL
            elif name == "abstract":
                c.flags |= ABSTRACT
            elif name == "icon":
                c.icon = unquote(args[0]) if args else ""
            elif name == "signal":
                self.signal(c, args)
            elif name in FIELD_ANNOTATIONS | METHOD_ANNOTATIONS or name.startswith("export"):
                self.error(s, "`@%s` does not belong on a class" % name)
        c.members = dict(c.parent.members) if c.parent else {n: (x, None) for n, x in self.api.members(c.native).items()}
        self.constants(c)
        self.properties(c)
        self.class_methods(c)
        for p in c.props:
            for name in [p.field.name] + [n for n, i in ((p.setter, p.set_id), (p.getter, p.get_id)) if i is not None]:
                if name in c.members:
                    raise SourceError(s.path, p.field.line, "`%s.%s`: %s already has `%s`; give the field another name" % (c.name, p.field.name, self.whose(c, name), name))
            c.members[p.field.name] = (c.name, None)
            for name, i, args, ret in ((p.setter, p.set_id, [(p.field.type, None)], None), (p.getter, p.get_id, [], p.field.type)):
                if i is not None:
                    c.members[name] = (c.name, (c.index, i, self.form(args, ret)))
        for name, _ in c.signals:
            if name in c.members:
                self.error(s, "signal `%s`: %s already has `%s`; give the signal another name" % (name, self.whose(c, name), name))
            c.members[name] = (c.name, None)

    def whose(self, c, name):
        owner = c.members[name][0]
        return "Godot's %s" % owner if owner not in self.classes else "this class" if owner == c.name else "`%s`" % owner

    def form(self, params, ret):
        """Two methods with the same form can stand in for each other."""
        def shown(t):
            t = parse_type(t, self.ns)
            return str(Type("Vec", t.args) if t.name == "[]" else t)
        args = [shown(t) + (" = " + " ".join(x.text for x in tokenize(d, "", set())) if d is not None else "") for t, d in params]
        return "(%s)%s" % (", ".join(args), " -> " + shown(ret) if ret and ret != "()" else "")

    def constants(self, c):
        """The cases of the enums that belong to the class: Actor.IDLE."""
        for name, x in self.enums.items():
            if not name.startswith(c.name + ".") or not x.plain() or x.generic:
                continue
            short = name.split(".")[-1]
            for i, case in enumerate(x.cases):
                n = snake(case[0]).upper()
                if n in c.members:
                    n = snake(short).upper() + "_" + n
                if n in c.members:
                    self.skipped.append("%s.%s: %s already has `%s`" % (name, case[0], self.whose(c, n), n))
                    continue
                c.members[n] = (c.name, None)
                c.consts.append((short, n, i))

    def replaces(self, c, m, first, params, fn, rpc):
        """What to do with a name that is already there. Returns whether Godot can call the method."""
        owner, over = c.members[m.name]
        if over and not m.static:
            if self.form([(p.type, p.default) for p in params], fn.ret) != over[2]:
                self.error(fn, "`%s` replaces `%s.%s`, so it needs the same parameters and result: `%s`" % (fn.name, owner, m.name, over[2]))
            m.over = over
            return True
        text = "`%s`: %s already has `%s`, and that is what Godot calls; give it another name" % (fn.name, self.whose(c, m.name), m.name)
        if rpc is not None:
            self.error(fn, text)
        self.warnings.append("%s:%d: %s, or keep it for your Blood code alone" % (fn.path, fn.line, text))
        return False

    def signal(self, c, args):
        m = re.fullmatch(r"(\w+)\s*(?:\((.*)\))?", ", ".join(args).strip())
        if not m:
            self.error(c.struct, "write a signal as `@signal name(arg: type)`")
        out = []
        from .scan import split
        for a in split(m.group(2) or ""):
            n, colon, t = a.partition(":")
            v = self.conv(parse_type(t, self.ns)) if colon else None
            if not v:
                self.error(c.struct, "signal `%s`: Godot cannot carry `%s`; write each argument as `name: type`" % (m.group(1), a))
            out.append((n.strip(), t.strip(), v))
        c.signals.append((m.group(1), out))

    def properties(self, c):
        groups = []
        own = self.fns.get(c.name, {})
        for f in c.struct.fields[1:]:
            notes = annotations(f.doc)
            chosen = None
            for name, args in notes:
                if name == "export_group":
                    groups.append((0, args))
                elif name == "export_subgroup":
                    groups.append((1, args))
                elif name in FIELD_ANNOTATIONS:
                    chosen = (name, args)
                elif name in CLASS_ANNOTATIONS | METHOD_ANNOTATIONS or name.startswith("export"):
                    near = difflib.get_close_matches(name, FIELD_ANNOTATIONS, 1)
                    raise SourceError(c.struct.path, f.line, "`@%s` does not belong on a field%s" % (name, "; did you mean `@%s`?" % near[0] if near else ""))
            if not chosen:
                continue
            name, args = chosen
            text = [unquote(a) for a in args]
            v = self.conv(parse_type(f.type, self.ns), "NodePath" if name == "export_node_path" else None)
            if not v:
                raise SourceError(c.struct.path, f.line, "`%s.%s` cannot be exported: Godot has no type for `%s`" % (c.name, f.name, f.type))
            if name == "property":
                v.usage &= ~USAGE_DEFAULT
            elif name == "export_storage":
                v.usage = v.usage & ~USAGE_DEFAULT | USAGE_STORAGE
            elif name in HINTS:
                v.hint, v.hint_string = self.hint_numbers[HINTS[name]], ",".join(text)
            elif name == "export_node_path":
                v.hint, v.hint_string = self.hint_numbers["NODE_PATH_VALID_TYPES"], ",".join(text)
            elif name == "export_array":
                item = self.conv(parse_type(text[0], self.ns)) if text else None
                if v.kind != ARRAY or not item:
                    raise SourceError(c.struct.path, f.line, "`@export_array(Type)` belongs on a field of type `Array` and names a type that Godot has")
                v.hint = self.hint_numbers["TYPE_STRING"]
                v.hint_string = "%d%s:%s" % (OBJECT if item.kind == REF else item.kind, "/%d" % item.hint if item.hint else "", item.hint_string)
            elif name == "export_custom":
                if len(text) < 1 or not re.sub("^PropertyHint.", "", text[0]) in self.hint_numbers and not text[0].isdigit():
                    raise SourceError(c.struct.path, f.line, "write `@export_custom(PropertyHint.X, \"hint string\")`")
                h = re.sub("^PropertyHint.", "", text[0])
                v.hint, v.hint_string = int(h) if h.isdigit() else self.hint_numbers[h], text[1] if len(text) > 1 else ""
                if len(text) > 2:
                    v.usage = int(text[2])
            p = Prop(f, v, "set_" + f.name, "get_" + f.name)
            p.groups, groups = groups, []
            for own_name, n in (("setter", 2), ("getter", 1)):
                fn = own.get(getattr(p, own_name))
                if fn and (len(fn.params) != n or fn.private or fn.generic):
                    self.error(fn, "`%s` is the %s of the exported `%s`, so it needs the form `%s`" % (
                        fn.name, own_name, f.name, "pub fn %s(mut this: %s, value: %s)" % (fn.name, c.name, f.type) if n == 2 else "pub fn %s(this: %s) -> %s" % (fn.name, c.name, f.type)))
            c.props.append(p)

    def class_methods(self, c):
        virtuals = self.api.virtuals(c.native)
        for name, fn in self.fns.get(c.name, {}).items():
            notes = annotations(fn.doc)
            rpc = next((a for n, a in notes if n == "rpc"), None)
            for n, _ in notes:
                if n in FIELD_ANNOTATIONS | CLASS_ANNOTATIONS or n.startswith("export"):
                    self.error(fn, "`@%s` does not belong on a method" % n)
            if fn.private or fn.generic:
                if name in HOOKS or name in virtuals or rpc is not None:
                    self.error(fn, "Godot calls `%s`, so it must be `pub fn` without type parameters" % fn.name)
                continue
            m = Method(fn, name, len(c.methods))
            first = fn.params[0] if fn.params else None
            m.static = not (first and parse_type(first.type, self.ns).name == c.name)
            params = fn.params if m.static else fn.params[1:]
            spec = None
            if name in HOOKS:
                spec, m.hook = HOOKS[name], name
            elif name in virtuals:
                v = virtuals[name]
                r = v.get("return_value")
                spec = [a["type"] for a in v.get("arguments", [])], r["type"] if r else None
            if spec:
                m.flags |= M_VIRTUAL
                if m.static or first.mode == "move":
                    self.error(fn, "Godot calls `%s` on an object, so it starts with `mut this: %s`" % (fn.name, c.name))
                self.virtual(c, m, fn, params, spec, None if name in HOOKS else virtuals[name])
            else:
                if name.startswith("_") and not name.startswith("_on"):
                    near = difflib.get_close_matches(name, list(virtuals) + list(HOOKS), 1, 0.85)
                    if near:
                        self.warnings.append("%s:%d: Godot has no `%s` for %s; did you mean `%s`?" % (fn.path, fn.line, name, c.native, near[0]))
                why = self.plain_method(m, first, params, fn)
                if why:
                    if rpc is not None:
                        self.error(fn, "`%s` cannot be called by Godot: %s" % (fn.name, why))
                    self.skipped.append("%s: %s" % (fn.name, why))
                    continue
                if name in c.members and not self.replaces(c, m, first, params, fn, rpc):
                    continue
                c.members[name] = (c.name, None if m.static else m.over or (c.index, m.id, self.form([(p.type, p.default) for p in params], fn.ret)))
            if not m.static and first.mode != "mut":
                m.flags |= M_CONST
            if m.waits():
                if m.hook:
                    self.error(fn, "`%s` cannot wait: Godot needs it to be done right away" % fn.name)
                if m.static or first.mode != "mut":
                    self.error(fn, "`%s` waits, so it starts with `mut this: %s`" % (fn.name, c.name))
                if fn.ret and fn.ret != "()":
                    self.error(fn, "`%s` waits, so it cannot return a value: its caller goes on before it is done. Emit a signal when the value is there" % fn.name)
            if rpc is not None:
                m.rpc = self.rpc(c, fn, rpc)
            c.methods.append(m)
        n = len(c.methods)
        names = {m.name: m for m in c.methods}
        for p in c.props:
            for attr, which in (("set_id", p.setter), ("get_id", p.getter)):
                if which in names:
                    continue
                if which in self.fns.get(c.name, {}):
                    self.error(self.fns[c.name][which], "Godot cannot call `%s.%s`, which the exported `%s` uses" % (c.name, which, p.field.name))
                setattr(p, attr, n)
                n += 1

    def plain_method(self, m, first, params, fn):
        """Fills in a method that Godot may call by name. Returns why not, if it cannot."""
        if not m.static and first.mode == "move":
            return "it consumes the object"
        for p in params:
            v = self.conv(parse_type(p.type, self.ns))
            if not v or p.mode == "mut":
                return "Godot has no type for `%s: %s`" % (p.name, p.type)
            m.args.append((p, v))
        if fn.ret and fn.ret != "()":
            m.ret = self.conv(parse_type(fn.ret, self.ns))
            if not m.ret:
                return "Godot has no type for the result `%s`" % fn.ret
            m.ret = self.returned(m.ret)
        if len(params) > 32:
            return "it has more than 32 parameters"
        for need in fn.needs:
            if need not in ("Godot", "Await") and not need.startswith("std.sys."):
                return "it needs `%s`, which the engine cannot provide" % need
        if m.static:
            m.flags |= M_STATIC
        return None

    def expected(self, c, name, v, spec):
        """How the user should have written a virtual method."""
        names = [a["name"] for a in v.get("arguments", [])] if v else {"_notification": ["what"], "_set": ["name", "value"]}.get(name, ["name"])
        params = ", ".join(["mut this: %s" % c.name] + ["%s: %s" % (n, self.e.type(t)) for n, t in zip(names, spec[0])])
        ret = {None: "", "?Variant": " -> Option<Variant>", "?list": " -> Vec<PropertyInfo>"}.get(spec[1])
        return "pub fn %s.%s(%s)%s" % (c.name, name, params, " -> " + self.e.type(spec[1]) if ret is None else ret)

    def virtual(self, c, m, fn, params, spec, v):
        def wrong():
            self.error(fn, "Godot expects `%s`" % self.expected(c, m.name, v, spec))
        if len(params) != len(spec[0]) or bool(fn.ret and fn.ret != "()") != bool(spec[1]):
            wrong()
        for p, g in zip(params, spec[0]):
            x = self.conv(parse_type(p.type, self.ns), g)
            if not x or p.mode == "mut" or not self.fits(x, g, False):
                wrong()
            m.args.append((p, x))
        r = spec[1]
        if r == "?Variant":
            if str(parse_type(fn.ret, self.ns)) != "Option<Variant>":
                wrong()
        elif r == "?list":
            if str(parse_type(fn.ret, self.ns)) != "Vec<PropertyInfo>":
                wrong()
        elif r:
            m.ret = self.conv(parse_type(fn.ret, self.ns), r)
            if not m.ret or not self.fits(m.ret, r, True):
                wrong()
            m.ret.kind = self.e.kind(r)
        for need in fn.needs:
            if need not in ("Godot", "Await") and not need.startswith("std.sys."):
                self.error(fn, "`%s` needs `%s`, which the engine cannot provide" % (fn.name, need))

    def fits(self, x, godot, result):
        kind = self.e.kind(godot)
        same = {REF: OBJECT}
        if same.get(x.kind, x.kind) != same.get(kind, kind):
            return False
        if x.kind in (OBJECT, REF):
            return self.api.is_a(x.godot, godot) if result else self.api.is_a(godot, x.godot)
        return True

    def rpc(self, c, fn, args):
        if not self.api.is_a(c.native, "Node"):
            self.error(fn, "`@rpc` works only in classes that extend a Node")
        mode, local, transfer, channel = 2, False, 2, 0
        for a in args:
            a = unquote(a)
            if a in ("any_peer", "authority"):
                mode = 1 if a == "any_peer" else 2
            elif a in ("call_local", "call_remote"):
                local = a == "call_local"
            elif a in ("unreliable", "unreliable_ordered", "reliable"):
                transfer = ("unreliable", "unreliable_ordered", "reliable").index(a)
            elif a.isdigit():
                channel = int(a)
            else:
                self.error(fn, "`@rpc` does not know `%s`; it takes any_peer or authority, call_local or call_remote, reliable, unreliable or unreliable_ordered, and a channel number" % a)
        return mode, local, transfer, channel

    # ---- Holding what fields refer to ----

    def find_types(self, all_files):
        """Every struct, enum and type with a rule: {full name: (definition, its namespace)}."""
        self.types, self.spaces = {}, set()
        for f in all_files:
            prefix = f.ns + "." if f.ns else ""
            self.spaces.add((f.ns or "").split(".")[0])
            for x in f.structs + f.enums:
                self.types[prefix + x.name] = (x, f.ns or "")
            for name, text in f.aliases.items():
                self.types[prefix + name] = (text, f.ns or "")

    def known(self, name, ns):
        """What code in the namespace `ns` means by `name`: the full name of a type of the project, or the short one of Blood's
        and the engine's types."""
        while True:
            full = ns + "." + name if ns else name
            if full in self.types:
                return full
            if not ns:
                break
            ns = ns.rpartition(".")[0]
        if name.startswith("std.") and name[4:] in BLOOD_TYPES:
            return name[4:]
        return name[len(self.ns) + 1:] if name.startswith(self.ns + ".") else name

    def resolve(self, text, ns, env):
        """A type with full names, and with the arguments of the generic type it is in."""
        def walk(t):
            if t.name in env and not t.args:
                return env[t.name]
            args = [walk(x) for x in t.args]
            if t.name in ("[]", "[;]", "()"):
                return Type(t.name, args, t.size)
            name = self.known(t.name, ns)
            x, home = self.types.get(name, (None, ""))
            if not isinstance(x, (str, type(None))):
                inner = dict(zip([n for n, _ in x.generic], args))
                for n, default in x.generic[len(args):]:
                    if default:
                        inner[n] = self.resolve(default, home, inner)
                        args.append(inner[n])
            return Type(name, args)
        return walk(parse_type(text, raw=True))

    def owner(self, name):
        """The type of the project that a name like `Part.SoA` belongs to, which Blood derives and the scanner cannot see."""
        while "." in name:
            name = name.rpartition(".")[0]
            full = self.known(name, self.ns)
            if full in self.types:
                return full
        return None

    def harmless(self, t):
        """Whether a type that is none of the project's own certainly refers to nothing."""
        n = t.name
        if n in BLOOD_TYPES or n in CORE_TYPES or n in ("[]", "[;]") or n.startswith("std.") or self.e.godot_name(n) or self.e.godot_enum(n):
            return True
        first = n.split(".")[0]
        return "." in n and first not in self.spaces  # of a package, which cannot know the engine's types

    def parts(self, t):
        """[(what holds it, type)] of a struct or enum: field names, or (case, count, index, field names)."""
        x, ns = self.types[t.name]
        if isinstance(x, str):
            return [("", self.resolve(x, ns, {}))]
        env = dict(zip([n for n, _ in x.generic], t.args))
        if hasattr(x, "fields"):
            return [(f.name, self.resolve(f.type, ns, env)) for f in x.fields]
        return [((case, len(types), i, names), self.resolve(y, ns, env)) for case, types, names in x.cases for i, y in enumerate(types)]

    def refers(self, t, seen=None):
        """Whether a value of this type can refer to something that has to be kept."""
        seen = seen if seen is not None else set()
        n = t.name
        if n in HANDLES or n == "Variant":
            return True
        if n.endswith(".Ref") and n[:-4] in self.classes:
            return self.api.is_ref(self.classes[n[:-4]].native)
        if n in self.types:
            if str(t) in seen:
                return False
            seen.add(str(t))
            return any(self.refers(x, seen) for _, x in self.parts(t))
        if any(self.refers(x, seen) for x in t.args):
            return True
        g = self.e.godot_name(n)
        if g:
            return g == "Object" or self.api.is_ref(g)
        owner = self.owner(n)
        if owner:
            return self.refers(Type(owner, t.args), seen)
        if not self.harmless(t):
            raise Unknown(n.lstrip("?"))
        return False

    def has_function(self, t, seen=None):
        seen = seen if seen is not None else set()
        if str(t) in seen:
            return False
        seen.add(str(t))
        inside = t.args + ([x for _, x in self.parts(t)] if t.name in self.types else [])
        return "->" in t.name or any(self.has_function(x, seen) for x in inside)

    def hold(self, t, x, depth=0):
        """Statements that name every reference inside the value `x`."""
        n, v = t.name, "v%d" % depth
        if not self.refers(t):
            return []

        def each(items, kind):
            inside = self.hold(kind, v, depth + 1)
            return ["for %s in %s { %s }" % (v, items, "\n".join(inside))] if inside else []
        if n in HANDLES:
            return ["Godot.hold_slot(%s.handle)" % x]
        if n == "Variant":
            return ["bgd_hold_var(%s)" % x]
        if n in self.types and not isinstance(self.types[n][0], str):
            return ["%s(%s)" % (self.hold_fn(t), x)]
        if n == "Option":
            return ["if %s is .Some(%s) { %s }" % (x, v, "\n".join(self.hold(t.args[0], v, depth + 1)))]
        if n == "Result":
            out = []
            for case, kind in zip(("Ok", "Err"), t.args):
                inside = self.hold(kind, v, depth + 1)
                out += ["if %s is .%s(%s) { %s }" % (x, case, v, "\n".join(inside))] if inside else []
            return out
        if n in ("Vec", "[]", "[;]"):
            return each(x, t.args[0])
        if n == "Set":
            return each(x + ".items_view()", t.args[0])
        if n == "Map":
            return each(x + ".keys_view()", t.args[0]) + each(x + ".values_view()", t.args[1])
        if n == "Box":
            return self.hold(t.args[0], x + ".view()", depth)
        if n == "()":
            return [s for i, a in enumerate(t.args) for s in self.hold(a, "%s.%d" % (x, i), depth)]
        if t.args or n in self.types or not self.e.godot_name(n) and not n.endswith(".Ref"):
            raise Unseen(str(t))
        return ["Godot.hold_obj(%s.id)" % x]

    def visible(self, t):
        """Raises Hidden if the code in our namespace cannot name the type."""
        x, ns = self.types.get(t.name, ("", ""))
        if ns != self.ns and not isinstance(x, str) and x.private:
            raise Hidden(t.name)
        for a in t.args:
            self.visible(a)

    def hold_fn(self, t):
        """The function that holds what a struct or enum refers to."""
        key = str(t)
        if key in self.hold_fns:
            return self.hold_fns[key]
        f = self.hold_fns[key] = "bgd_hold_%d_%s" % (len(self.hold_fns), re.sub(r"\W+", "_", t.name))
        self.visible(t)
        x, _ = self.types[t.name]
        if hasattr(x, "fields"):
            body = [s for name, kind in self.parts(t) for s in self.hold(kind, "x." + dot(name))]
        else:
            cases = {}
            for (case, count, i, names), kind in self.parts(t):
                cases.setdefault(case, (count, names, {}))[2][i] = self.hold(kind, "p%d" % i)
            arms = []
            for case, (count, names, holds) in cases.items():
                inside = [s for i in range(count) for s in holds.get(i, [])]
                if not inside:
                    continue
                used = ["p%d" % i if holds.get(i) else "_" for i in range(count)]
                pattern = "(%s)" % ", ".join(used) if names[0] is None or count == 1 else " { %s }" % ", ".join("%s: %s" % ("r#" + n if n in KEYWORDS else n, y) for n, y in zip(names, used))
                arms.append(".%s%s => { %s }" % (case, pattern, "\n".join(inside)))
            if len(arms) < len(x.cases):
                arms.append("_ => {}")
            body = ["match x { %s }" % "\n".join(arms)]
        self.out.append("priv fn %s(x: %s) needs { Godot } { %s }" % (f, key, "\n    ".join(body)))
        return f

    def class_hold(self, c):
        """Holds the fields of a class and of the Blood classes it extends."""
        out = []
        for i, k in enumerate(c.chain()):
            at = "st" + ".base" * i
            for f in k.struct.fields[1:]:
                t = self.resolve(f.type, self.ns, {})
                if self.has_function(t):
                    raise SourceError(k.struct.path, f.line, "`%s.%s`: Blood cannot keep a function in an object that others hold; keep a `Callable`, "
                                      "or an enum that says what to do" % (k.name, f.name))
                try:
                    out += self.hold(t, "%s.%s" % (at, dot(f.name)))
                    continue
                except Hidden as x:
                    e = x
                    why = "`%s` is private in its namespace, so the bindings cannot look for Godot's objects in it; make it `pub`"
                except Unknown as x:
                    e = x
                    why = "there is no type `%s`"
                except Unseen as x:
                    e = x
                    why = ("the bindings cannot see what a `%s` refers to, so Godot would free it too early; "
                           "use Option, Result, Vec, Map, Set, Box, a tuple, or a struct or enum of your own")
                raise SourceError(k.struct.path, f.line, "`%s.%s`: %s" % (k.name, f.name, why % re.sub(r"(?<![\w.])%s\." % re.escape(self.ns), "", str(e))))
        return out

    # ---- Writing ----

    def info(self, name, v):
        kind = OBJECT if v.kind == REF else v.kind
        return "Godot.reg_info(%d, %s, %s, %d, %s, %d, 0)" % (kind, quote(name), quote(v.cls), v.hint, quote(v.hint_string), v.usage)

    def setup(self, c):
        o = []
        parent = str(c.parent.index) if c.parent else "~0"
        o.append("Godot.reg_class(%d, %s, %d, %s, %s, %s, %s)" % (c.index, parent, c.flags, quote(c.name), quote(c.parent.name if c.parent else c.native), quote(c.native), quote(c.icon)))
        for enum, name, value in c.consts:
            o.append("Godot.reg_const(%d, %s, %s, %d, false)" % (c.index, quote(enum), quote(name), value))
        for m in c.methods:
            if m.ret:
                o.append(self.info("", m.ret))
            for p, v in m.args:
                o.append(self.info(p.name, v))
            defaults = 0
            for i, (p, v) in enumerate(m.args):
                if p.default is not None and not m.over:
                    t = parse_type(p.type, self.ns)
                    o.append("let d%d_%d: %s = %s" % (m.id, i, "Vec<%s>" % t.args[0] if t.name == "[]" else p.type, p.default))
                    o += [v.push("d%d_%d" % (m.id, i)), "Godot.to_var()"]
                    defaults += 1
            o.append("Godot.reg_method(%d, %d, %d, %d, %s)" % (c.index, m.id, m.flags | (M_RET if m.ret else 0), defaults, quote(m.hidden(c) if m.over else m.name)))
        for p in c.props:
            for level, args in p.groups:
                a = [unquote(x) for x in args] + ["", ""]
                o.append("Godot.reg_group(%d, %d, %s, %s)" % (c.index, level, quote(a[0]), quote(a[1])))
            if p.set_id is not None:
                o += [self.info("value", p.conv), "Godot.reg_method(%d, %d, 0, 0, %s)" % (c.index, p.set_id, quote(p.setter))]
            if p.get_id is not None:
                o += [self.info("", self.returned(p.conv)), "Godot.reg_method(%d, %d, %d, 0, %s)" % (c.index, p.get_id, M_RET | M_CONST, quote(p.getter))]
            o += [self.info(p.field.name, p.conv), "Godot.reg_property(%d, %s, %s)" % (c.index, quote(p.setter), quote(p.getter))]
        for name, args in c.signals:
            o += [self.info(n, v) for n, _, v in args]
            o.append("Godot.reg_signal(%d, %s)" % (c.index, quote(name)))
        self.out.append("priv fn bgd_setup_%s() needs { Godot } { %s }" % (c.name, "\n    ".join(o)))

    def make(self, c, object):
        """The class with the default values of its fields."""
        return "%s { base: %s }" % (c.name, self.make(c.parent, object) if c.parent else "%s { id: %s }" % (c.native_blood, object))

    def create(self, c):
        o = ["let st = %s" % self.make(c, "object")]
        for i, k in enumerate(c.chain()):
            at = "st" + ".base" * i
            for f in k.struct.fields[1:]:
                t = parse_type(f.type, self.ns).name
                if t in ("Array", "Dictionary"):
                    o.append("if %s.%s.handle == 0 { %s.%s = %s.new() }" % (at, dot(f.name), at, dot(f.name), t))
        rpcs = {}
        for k in c.chain():
            for m in k.methods:
                if m.rpc:
                    rpcs.setdefault(m.name, m.rpc)  # the child's own rules come first
        if rpcs:
            o.append("if Godot.rpc_ready() { %s }" % "\n".join("Godot.reg_rpc(object, %s, %d, %s, %d, %d)" % (
                quote(n), r[0], str(r[1]).lower(), r[2], r[3]) for n, r in rpcs.items()))
        if self.class_hold(c):
            o += self.holding(c)
        o.append("bgd_box_%s(move st)" % c.name)
        self.out.append("priv fn bgd_create_%s(object: u64) -> u64 needs { Godot } { %s }" % (c.name, "\n    ".join(o)))

    def holding(self, c):
        return ["Godot.hold_begin()"] + self.class_hold(c) + ["Godot.hold_end()"]

    def arguments(self, m):
        o = []
        for i, (_, v) in enumerate(m.args):
            quick = emit_core.short(r"(.*)Godot\.in_#\(\)(.*)", lambda a, kind, b: "let a%d = %sGodot.arg_%s(%d)%s" % (i, a, kind, i, b), v.take)
            o += [quick] if quick else ["Godot.arg(%d, %d)" % (i, OBJECT if v.kind == REF else v.kind), "let a%d = %s" % (i, v.take)]
        return o

    def body(self, c, m):
        """The arm that runs one method."""
        o = self.arguments(m)
        args = ["%s" % ("move " if p.mode == "move" else "") + "a%d" % i for i, (p, _) in enumerate(m.args)]
        if not m.static:
            args.insert(0, "mut st" if m.fn.params[0].mode == "mut" else "st")
        call = "%s(%s)%s" % (m.fn.name, ", ".join(args), "?" if m.fn.fails else "")
        if m.hook in ("_get", "_property_get_revert"):
            run = ["if %s is .Some(r) { bgd_push_var(r)\n Godot.ret(39) }" % call]
        elif m.hook == "_get_property_list":
            run = ["for r in %s { Godot.reg_info(bgd_info_kind(r), r.name, r.class_name, r.hint.value.to_u32(), r.hint_string, r.usage.value.to_u32(), 0) }" % call]
        elif m.ret:
            quick = emit_core.short(r"Godot\.push_#\((.*)\)", lambda kind, x: "Godot.ret_%s(%s)" % (kind, x), m.ret.push("r"))
            run = ["let r = " + call] + ([quick] if quick else [self.result(m.ret, "r"), "Godot.ret(%d)" % m.ret.kind])
        elif m.fn.ret and m.fn.ret != "()":
            run = ["let _ = " + call]
        else:
            run = [call]
        if m.fn.fails:
            where = quote(m.fn.name)
            if len(m.fn.fails) == 1:
                arms = ['e => Godot.report(1, "${e}", %s)' % where] if self.shows(m.fn.fails[0]) else ["_ => Godot.report(1, %s, %s)" % (quote("failed with " + m.fn.fails[0]), where)]
            else:
                arms = ["%s { .. } => Godot.report(1, %s, %s)" % (f, quote("failed with " + f), where) for f in m.fn.fails]
            run = ["try { %s } catch { %s }" % ("\n".join(run), "\n".join(arms))]
        return "%d => { %s }" % (m.id, "\n        ".join(o + run))

    def result(self, v, x):
        return v.push(x).replace("Godot.push_obj(", "Godot.push_result(")

    def derives(self, name, trait):
        return any(re.search(r"@derive\([^)]*\b%s\b[^)]*\)\s*(?:pub\s+|priv\s+)?(?:struct|enum)\s+%s\b" % (trait, re.escape(name)), f.text) for f in self.files)

    def copies(self, t):
        """Whether the type is copied when it is passed on, so that `this.emit_x(this.field)` is allowed."""
        if t.name == "Option":
            return self.copies(t.args[0])
        if t.name in self.enums:
            return self.derives(t.name, "Copy")
        return t.name not in ("str", "Vec", "[]", "Variant")

    def shows(self, name):
        """Whether an error type can be printed. Only what the user derived is certain."""
        if self.derives(name, "Show"):
            return True
        for f in self.files:
            if re.search(r"impl\s+(?:std\.)?Show\s+for\s+%s\b" % re.escape(name), f.text):
                return True
        return name.startswith("std.sys.")

    def needs(self, c):
        out = {"Godot"}
        for k in c.chain():
            for m in k.methods:
                if not m.fiber:
                    out.update(m.fn.needs)
        return ", ".join(sorted(out))

    def run_fn(self, c):
        arms = [self.body(c, m) for m in c.methods if not m.static and not m.fiber]
        for p in c.props:
            x = "st." + dot(p.field.name)
            if p.set_id is not None:
                arms.append("%d => { Godot.arg(0, %d)\n        %s = %s }" % (p.set_id, OBJECT if p.conv.kind == REF else p.conv.kind, x, p.conv.take))
            if p.get_id is not None:
                arms.append("%d => { %s\n        Godot.ret(%d) }" % (p.get_id, self.result(self.returned(p.conv), x), self.returned(p.conv).kind))
        o = []
        if c.parent:
            # Godot knows a method by the class that had it first; here the child's own one takes over.
            own = "\n            ".join("%d => { bgd_run_%s(%d, %d, mut st)\n                return }" % (m.over[0] << 16 | m.over[1], c.name, c.index, m.id) for m in c.methods if m.over)
            o.append("if owner != %d { %sbgd_run_%s(owner, id, mut st.base)\n        return }" % (
                c.index, "match owner * 65536 + id { %s\n            _ => {} }\n        " % own if own else "", c.parent.name))
        o.append("match id { %s }" % "\n        ".join(arms + ["_ => {}"]))
        self.out.append("priv fn bgd_run_%s(owner: u32, id: u32, mut st: %s) needs { %s } { %s }" % (c.name, c.name, self.needs(c), "\n    ".join(o)))
        self.out.append("priv fn bgd_enter_%s(owner: u32, id: u32, mut st: %s) needs { %s } {\n    bgd_run_%s(owner, id, mut st)\n    %s }" % (
            c.name, c.name, self.needs(c), c.name, "\n    ".join(self.holding(c) if self.class_hold(c) else [])))
        waiting = [m for m in c.methods if m.fiber]
        if waiting:
            needs = ", ".join(sorted({"Godot"}.union(*(m.fn.needs for m in waiting))))
            self.out.append("priv fn bgd_wait_run_%s(id: u32, mut st: %s) needs { %s } { match id { %s } }" % (
                c.name, c.name, needs, "\n        ".join([self.body(c, m) for m in waiting] + ["_ => {}"])))
        static = [self.body(c, m) for m in c.methods if m.static]
        if static:
            self.out.append("priv fn bgd_static_%s(id: u32) needs { %s } { match id { %s } }" % (c.name, self.needs(c), "\n        ".join(static + ["_ => {}"])))
        return bool(static)

    def sugar(self, c):
        """emit_*, unlocked, handle, and the type that names an object of this class."""
        me, id_ = c.name, "this.%s.id" % c.base_path()
        ref, trait = me + ".Ref", "Is" + me
        own = self.fns.get(me, {})
        emit = self.e.method_index("Object", "emit_signal")

        def give_back(run, result):
            """Runs `run` while the object can be used by others, if its state is ours to give back."""
            end = "return result" if result else "return"
            keep = "let result = " + run if result else run
            return ["if Godot.part(id, %d) {\n        let fields = move this\n        match bgd_lend_%s(Godot.part_spare(%d), move fields) {\n            .Ok(state) => { %s }"
                    "\n            .Err(back) => { this = move back }\n        }\n    }" % (c.index, me, c.index, "\n                ".join(
                        ["Godot.part_open(id, %d, state)" % c.index, keep, "this = bgd_back_%s(Godot.part_close(id))" % me, end])), run]
        self.out.append("""
// ---- @ ----
priv const BGD_KEY_@: std.hot.BoxKey<std.Box<@>> = std.hot.box_key<std.Box<@>>()
priv fn bgd_box_@(move st: @) -> u64 {
    match std.hot.try_box_new_shared_with_key<std.Box<@>>(std.Box.new(move st), BGD_KEY_@) {
        .Ok(state) => state
        .Err(_) => 1 // no room
    }
}
/// Puts the fields where others can use them: into an empty box that was used before, or a new one.
priv fn bgd_lend_@(spare: u64, move st: @) -> Result<u64, @> {
    if spare != 0 {
        match std.hot.try_box_ticket<std.Box<@>>(spare, BGD_KEY_@) {
            .Claimed(ticket) => {
                let (lease, empty) = std.hot.box_open<std.Box<@>>(move ticket)
                empty.set(move st)
                std.hot.box_restore<std.Box<@>>(move lease, move empty)
                return .Ok(spare)
            }
            .Busy => {}
            .Invalid => {}
        }
    }
    match std.hot.try_box_new_shared_with_key<std.Box<@>>(std.Box.new(move st), BGD_KEY_@) {
        .Ok(state) => .Ok(state)
        .Err(st) => .Err(st.take())
    }
}
/// Takes the fields back, and keeps the empty box for the next time.
priv fn bgd_back_@(state: u64) -> @ needs { Godot } {
    match std.hot.try_box_ticket<std.Box<@>>(state, BGD_KEY_@) {
        .Claimed(ticket) => {
            let (lease, full) = std.hot.box_open<std.Box<@>>(move ticket)
            let st = full.take()
            std.hot.box_restore<std.Box<@>>(move lease, move full)
            if !Godot.part_keep(#, state) { std.hot.box_drop<std.Box<@>>(state) }
            move st
        }
        .Busy => bgd_lost_@(state)
        .Invalid => bgd_lost_@(state)
    }
}
priv fn bgd_lost_@(state: u64) -> @ {
    let st = std.hot.box_into_inner<std.Box<@>>(state) // stops with the reason
    st.take()
}""".replace("@", me).replace("#", str(c.index)))
        for name, args in (s for k in c.chain() for s in k.signals):
            if any("emit_" + name in self.fns.get(k.name, {}) for k in c.chain()):
                continue
            o = ["let id = " + id_, "Godot.push_name(%s)" % quote(name), "Godot.to_var()"]
            for n, _, v in args:
                o += [v.push(emit_api.word(n)), "Godot.to_var()"]
            o += give_back("Godot.vcall(%d, id, %d)" % (emit, len(args) + 1), False)
            self.out.append("/// Emits the signal. Other code may use this object while the signal runs.\npub fn %s.emit_%s(%s) needs { Godot } { %s }" % (
                me, name, ", ".join(["mut this: " + me] + ["%s%s: %s" % ("move " if self.copies(parse_type(t, self.ns)) else "", emit_api.word(a), t) for a, t, _ in args]), "\n    ".join(o)))
        if self.waits:
            self.waiting_sugar(c, own)
        if "unlocked" not in own:
            self.out.append("/// Runs `body` while other code may call this object.\npub fn %s.unlocked<R>(mut this: %s, body: () -> R) -> R needs { Godot } { %s }" % (me, me, "\n    ".join(
                ["let id = " + id_] + give_back("body()", True))))
        if "handle" not in own:
            self.out.append("/// This object, to give to others.\npub fn %s.handle(this: %s) -> %s { %s { id: %s } }" % (me, me, ref, ref, id_))
        self.out.append("pub trait %s { fn id_of(v: Self) -> u64; }" % trait)
        # The helpers use the emitter's list, so write them there and move them here.
        e, keep, everything = self.e, self.e.out, self.e.everything
        e.out, e.everything = self.out, True
        up = self.api.ancestors(c.native)
        e.handle(ref, me, ["Is" + k.name for k in c.chain()] + [e.trait(a) for a in up])
        proxies = set()
        call = e.method_index("Object", "call")
        for k in c.chain():
            for m in k.methods:
                if m.static or m.flags & M_VIRTUAL or m.name in proxies:
                    continue
                proxies.add(m.name)
                params = ["%s: %s%s" % (emit_api.word(p.name), p.type, " = " + p.default if p.default is not None else "") for p, _ in m.args]
                self.proxy(ref, m.name, params, [(emit_api.word(p.name), v) for p, v in m.args], m.fn.ret if m.ret else None, m.ret, call)
            for p in k.props:
                if p.set_id is not None and p.setter not in proxies:
                    proxies.add(p.setter)
                    self.proxy(ref, p.setter, ["value: " + p.field.type], [("value", p.conv)], None, None, call)
                if p.get_id is not None and p.getter not in proxies:
                    proxies.add(p.getter)
                    self.proxy(ref, p.getter, [], [], p.field.type, self.returned(p.conv), call)
        e.fn(ref, "base", [], ["this: " + ref], c.native_blood, ["%s { id: this.id }" % c.native_blood]) if "base" not in proxies else None
        signals = [s[0] for k in c.chain() for s in k.signals]
        e.signal_sugar(ref, signals, proxies, lambda n: True)
        e.helpers(ref, me, proxies | {"base"}, not c.flags & ABSTRACT, self.api.is_a(c.native, "Resource"), self.api.is_a(c.native, "Node"), self.api.is_ref(c.native))
        e.out, e.everything = keep, everything

    def waiting_sugar(self, c, own):
        """wait_for and its kin. The object's fields go back into their box while the method waits."""
        me = c.name
        if self.class_hold(c):
            self.out.append("priv fn bgd_holds_%s(st: %s) needs { Godot } { %s }" % (me, me, "\n    ".join(self.holding(c))))
        take, give = [], []
        for k in self.classes.values():
            if c not in k.chain():
                continue
            holds = "\n            bgd_holds_%s(st[0])" % k.name if self.class_hold(k) else ""
            at = "st[0]" + ".base" * list(k.chain()).index(c)
            for out, do in ((take, "let fields = whole.take()" if k is c else "let st = whole.view_of_mut()\n            let fields = std.mem.replace(mut %s, %s)" % (at, self.make(c, "0"))),
                            (give, "whole.set(move st)%s" % ("\n            let st = whole.view_of()" + holds if holds else "") if k is c else
                             "let fields = move st\n            let st = whole.view_of_mut()\n            let _ = std.mem.replace(mut %s, move fields)%s" % (at, holds))):
                out.append("""%d => match std.hot.try_box_ticket<std.Box<@>>(Godot.state(), BGD_KEY_@) {
        .Claimed(ticket) => {
            let (lease, whole) = std.hot.box_open<std.Box<@>>(move ticket)
            %s
            std.hot.box_restore<std.Box<@>>(move lease, move whole)%s
        }
        .Busy => %s
        .Invalid => %s
    }""".replace("@", k.name) % ((k.index, do) + (("\n            move fields", "bgd_lost_%s(0)" % me, "bgd_lost_%s(0)" % me) if out is take else ("", "{ let _ = bgd_lost_%s(0) }" % me, "{ let _ = bgd_lost_%s(0) }" % me))))
        self.out.append("""
priv fn bgd_take_@() -> @ needs { Godot, Await } { match Await.whole(#) {
    %s
    _ => bgd_lost_@(0)
} }
priv fn bgd_give_@(move st: @) needs { Godot, Await } { match Await.whole(#) {
    %s
    _ => { let _ = bgd_lost_@(0) }
} }
priv fn bgd_wait_@(mut this: @, source: u64, signal: str) needs { Godot, Await } {
    let mine = Await.begin(#, source, signal)
    assert mine
    let fields = move this
    bgd_give_@(move fields)
    let go_on = Await.stop()
    assert go_on
    this = bgd_take_@()
}""".replace("@", me).replace("#", str(c.index)) % ("\n    ".join(take), "\n    ".join(give)))

        def add(name, generics, params, ret, body, doc):
            if name not in own:
                self.out.append("/// %s\npub fn %s.%s%s(mut this: %s%s)%s needs { Godot, Await } { %s }" % (doc, me, name, generics, me, params, ret, "\n    ".join(body)))
        add("wait_for", "<T0: IsObject>", ", move source: T0, signal: str", " -> Vec<Variant>",
            ["bgd_wait_%s(mut this, IsObject.id_of(source), signal)" % me, "let came: Vec<Variant> = []",
             "for i in 0..Await.count() { Await.value(i)\n        came.push(bgd_var()) }", "came"],
            "Waits until `source` emits `signal`, and returns what comes with it. The game goes on meanwhile, and others can use this object.\n"
            "/// If this object or `source` is freed before, the method ends here.")
        add("wait_seconds", "", ", seconds: f64", "", ["bgd_wait_%s(mut this, bgd_timer(seconds), \"timeout\")" % me],
            "Waits like `get_tree().create_timer(seconds)`: also while the game is paused, and by the game's clock.")
        add("wait_frame", "", "", "", ["bgd_wait_%s(mut this, bgd_main_loop(), \"process_frame\")" % me], "Waits for the next frame, right before `_process`.")
        add("wait_physics_frame", "", "", "", ["bgd_wait_%s(mut this, bgd_main_loop(), \"physics_frame\")" % me], "Waits for the next physics frame, right before `_physics_process`.")

    def mark_fibers(self):
        """A method that a waiting one replaces needs a stack as well: Godot calls it, and the other one runs."""
        at = {(c.index, m.id): m for c in self.classes.values() for m in c.methods}
        for c in self.classes.values():
            for m in c.methods:
                if m.fiber:
                    if m.over:
                        at[m.over[:2]].fiber = True
                    m.flags |= M_WAITS
        for m in at.values():
            if m.fiber:
                m.flags |= M_WAITS

    def waiting_entry(self):
        """What the C runtime calls for methods that wait: (the export, its symbol, its address)."""
        arms = []
        for c in self.classes.values():
            for k in c.chain():
                for m in k.methods:
                    if not m.fiber:
                        continue
                    run, by = m, k  # the last class that replaces it counts
                    for x in ([] if m.over else c.chain()):
                        own = next((y for y in x.methods if y.over and y.over[:2] == (k.index, m.id)), None)
                        if own:
                            run, by = own, x
                            break
                    if run.fiber:
                        call = "bgd_wait_run_%s(%d, mut st)" % (by.name, run.id)
                    else:
                        call = "bgd_run_%s(%d, %d, mut st)" % (by.name, by.index, run.id)
                    arms.append("""(%d, %d, %d) => {
                    let st = bgd_take_%s()
                    %s
                    bgd_give_%s(move st)
                    1
                }""" % (c.index, k.index, m.id, by.name, call, by.name))
        if not arms:
            return "", "", "0"
        return """
@export("bgd_b_wait") pub fn bgd_b_wait(class: u32, owner: u32, id: u32) -> i32 {
    provide { Godot, Await } {
        provide { std.sys.Host } {
            match (class, owner, id) {
                %s
                _ => 4
            }
        }
    }
}""" % "\n                ".join(arms), '@c_symbol("bgd_b_wait") fn wait() -> std.ffi.CFn<fn(u32, u32, u32) -> i32>', "BgdSymbols.wait().raw()"

    def proxy(self, ref, name, params, args, ret_type, ret, call):
        o = ["Godot.push_name(%s)" % quote(name), "Godot.to_var()"]
        for n, v in args:
            o += [v.push(n), "Godot.to_var()"]
        o.append("Godot.vcall(%d, this.id, %d)" % (call, len(args) + 1))
        if ret:
            if ret.kind != VARIANT:
                o.append("let _ = Godot.in_cast(%d)" % (OBJECT if ret.kind == REF else ret.kind))
            o.append(ret.take)
        if ret_type and ret_type.startswith("["):
            ret_type = "Vec<%s>" % ret_type[1:-1]
        self.e.fn(ref, name, [], ["this: " + ref] + params, ret_type, o)

    def write(self):
        self.waits = waits(self.files)
        self.find()
        for c in self.classes.values():
            self.read(c)
        self.mark_fibers()
        statics = []
        for c in self.classes.values():
            self.sugar(c)
            self.setup(c)
            self.create(c)
            if self.run_fn(c):
                statics.append(c)
        for name, (to, from_) in self.enum_fns.items():
            cases = [x[0] for x in self.enums[name].cases]
            self.out.append("priv fn %s(n: i64) -> %s { match n { %s } }" % (to, name, "\n".join(
                ["%d => .%s" % (i, x) for i, x in enumerate(cases) if i] + ["_ => .%s" % cases[0]])))
            self.out.append("priv fn %s(v: %s) -> i64 { match v { %s } }" % (from_, name, "\n".join(".%s => %d" % (x, i) for i, x in enumerate(cases))))
        self.entry(statics)
        return "\n".join(self.out) + "\n"

    def waiting(self, cs, run):
        """While a method of a parent emits, only the parent's part of the object is there. A method that the child has replaced
        then has to wait like the child's others, and the parent's one must not run in its place. So it is called once more,
        by the name that only the child has."""
        send = {}
        for c in cs:
            later = {}
            for k in reversed(cs):  # the last child that replaces it counts
                if c in list(k.chain())[1:]:
                    for m in k.methods:
                        if m.over:
                            later.setdefault(m.over[0] << 16 | m.over[1], []).append((k.name, k.index << 16 | m.id))
                            send[k.index << 16 | m.id] = k, m
            if not later:
                continue
            self.out.append("priv fn bgd_later_%s(object: u64, owner: u32, id: u32) -> u32 needs { Godot } {\n    match owner * 65536 + id { %s\n        _ => {} }\n    ~0 }" % (
                c.name, "\n        ".join("%d => { %s }" % (n, "\n            ".join('if Godot.is_class(object, "%s") { return %d }' % x for x in names)) for n, names in later.items())))
            claimed = "let st = whole.view_of_mut()\n                        bgd_enter_%s(owner, id, mut st[0])\n" % c.name
            assert claimed in run
            run = run.replace(claimed, """let object = whole.view_of()[0].%s.id
                        let later = bgd_later_%s(object, owner, id)
                        if later != ~0 {
                            std.hot.box_restore<std.Box<%s>>(move lease, move whole)
                            bgd_send(object, later)
                            return 1
                        }
                        """ % (c.base_path(), c.name, c.name) + claimed)
        if send:
            arms = []
            for n, (k, m) in send.items():
                o = self.arguments(m) + ["Godot.push_name(%s)" % quote(m.hidden(k)), "Godot.to_var()"]
                for i, (_, v) in enumerate(m.args):
                    o += [v.push("a%d" % i), "Godot.to_var()"]
                arms.append("%d => { %s }" % (n, "\n        ".join(o + ["Godot.vcall(%d, object, %d)" % (self.e.method_index("Object", "call"), len(m.args) + 1)])))
            self.out.append("priv fn bgd_send(object: u64, method: u32) needs { Godot } { match method { %s\n    _ => {} } }" % "\n    ".join(arms))
        return run

    def entry(self, statics):
        cs = list(self.classes.values())
        wait_export, wait_symbol, wait_address = self.waiting_entry()
        if self.waits:
            loop, timer = self.e.method_index("Engine", "get_main_loop"), self.e.method_index("SceneTree", "create_timer")
            self.out.append("""
priv fn bgd_main_loop() -> u64 needs { Godot } { Godot.mcall(%d, Godot.single(%d), 0, %d)
    Godot.in_obj() }
priv fn bgd_timer(seconds: f64) -> u64 needs { Godot, Await } {
    let mark = Await.mark()
    let tree = bgd_main_loop()
    Godot.push_f64(seconds)
    Godot.push_bool(true)
    Godot.push_bool(false)
    Godot.push_bool(false)
    Godot.mcall(%d, tree, 4, %d)
    let timer = Godot.in_obj()
    Await.forget(mark) // the tree keeps it until its time has come
    timer
}""" % (loop, self.e.singletons.add("Engine"), OBJECT, timer, REF))
        normal = "\n            ".join("bgd_setup_%s()" % c.name for c in cs if not c.flags & EDITOR) or "{}"
        editor = "\n            ".join("bgd_setup_%s()" % c.name for c in cs if c.flags & EDITOR) or "{}"
        create = "\n            ".join("%d => bgd_create_%s(object)" % (c.index, c.name) for c in cs)
        drop = "\n        ".join("%d => std.hot.box_drop<std.Box<%s>>(state)" % (c.index, c.name) for c in cs)
        run = "\n                ".join(
            """%d => match std.hot.try_box_ticket<std.Box<%s>>(state, BGD_KEY_%s) {
                    .Claimed(ticket) => {
                        let (lease, whole) = std.hot.box_open<std.Box<%s>>(move ticket)
                        let st = whole.view_of_mut()
                        bgd_enter_%s(owner, id, mut st[0])
                        std.hot.box_restore<std.Box<%s>>(move lease, move whole)
                        1 }
                    .Busy => 2
                    .Invalid => 3
                }""" % (c.index, c.name, c.name, c.name, c.name, c.name) for c in cs)
        run = self.waiting(cs, run)
        static = "\n                    ".join("%d => bgd_static_%s(id)" % (c.index, c.name) for c in statics)
        self.out.append("""
// ---- What the C runtime calls ----

priv fn bgd_info_kind(p: PropertyInfo) -> u32 { if p.kind.value == 0 { 39 } else { p.kind.value.to_u32() } }

extern service BgdSymbols {
    @c_symbol("bgd_b_setup") fn setup() -> std.ffi.CFn<fn(u32) -> i32>
    @c_symbol("bgd_b_create") fn create() -> std.ffi.CFn<fn(u32, u64) -> u64>
    @c_symbol("bgd_b_drop") fn drop() -> std.ffi.CFn<fn(u32, u64) -> i32>
    @c_symbol("bgd_b_call") fn call() -> std.ffi.CFn<fn(u32, u32, u32, u64) -> i32>
    @WAIT@
    @c_symbol("blood_last_trap_code") fn trap_code() -> std.ffi.CFn<fn() -> i32>
    @c_symbol("blood_last_trap_msg") fn trap_msg() -> std.ffi.CFn<fn() -> u64>
}

@export("bgd_entry") pub fn bgd_entry(get_proc: u64, library: u64, init: u64) -> u8 {
    provide { Godot, BgdSymbols } {
        @WAIT_SETUP@Godot.init(get_proc, library, init, BgdSymbols.setup().raw(), BgdSymbols.create().raw(), BgdSymbols.drop().raw(), BgdSymbols.call().raw(),
            @WAIT_AT@, BgdSymbols.trap_code().raw(), BgdSymbols.trap_msg().raw())
    }
}

@export("bgd_b_setup") pub fn bgd_b_setup(level: u32) -> i32 {
    provide { Godot } {
        if level == 2 {
            %s
        } else {
            %s
        }
    }
    1
}

@export("bgd_b_create") pub fn bgd_b_create(class: u32, object: u64) -> u64 {
    provide { Godot } {
        match class {
            %s
            _ => 0
        }
    }
}

@export("bgd_b_drop") pub fn bgd_b_drop(class: u32, state: u64) -> i32 {
    match class {
        %s
        _ => {}
    }
    1
}

@export("bgd_b_call") pub fn bgd_b_call(class: u32, owner: u32, id: u32, state: u64) -> i32 {
    provide { Godot } {
        provide { std.sys.Host } {
            if state == 0 {
                match owner {
                    %s
                    _ => {}
                }
                return 1
            }
            match class {
                %s
                _ => 4
            }
        }
    }
}""".replace("@WAIT_SETUP@", "provide { Await } { Await.setup(get_proc, library) }\n        " if self.waits else "").replace("@WAIT@", wait_symbol).replace("@WAIT_AT@", wait_address) % (normal, editor, create, drop, static, run) + wait_export)
