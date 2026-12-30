"""Godot's API, read from the compact copy of `extension_api.json` that ships with the bindings."""
import gzip
import json
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))
API_DIR = os.path.normpath(os.path.join(HERE, "..", "..", "api"))

NIL, BOOL, INT, FLOAT, STRING, NAME, PATH, RID, OBJECT = 0, 1, 2, 3, 4, 21, 22, 23, 24
CALLABLE, SIGNAL, DICT, ARRAY, VARIANT, REF = 25, 26, 27, 28, 39, 40

# The number of each Variant type, which is also its "kind" in the C runtime.
KINDS = {n: i for i, n in enumerate(
    "Nil bool int float String Vector2 Vector2i Rect2 Rect2i Vector3 Vector3i Transform2D Vector4 Vector4i Plane "
    "Quaternion AABB Basis Transform3D Projection Color StringName NodePath RID Object Callable Signal Dictionary Array "
    "PackedByteArray PackedInt32Array PackedInt64Array PackedFloat32Array PackedFloat64Array PackedStringArray "
    "PackedVector2Array PackedVector3Array PackedColorArray PackedVector4Array".split())}

MATH = {"Vector2": "vector2", "Vector2i": "vector2i", "Rect2": "rect2", "Rect2i": "rect2i", "Vector3": "vector3", "Vector3i": "vector3i",
        "Transform2D": "transform2d", "Vector4": "vector4", "Vector4i": "vector4i", "Plane": "plane", "Quaternion": "quaternion",
        "AABB": "aabb", "Basis": "basis", "Transform3D": "transform3d", "Projection": "projection", "Color": "color"}
HANDLES = {"Array", "Dictionary", "Callable", "Signal"}
# Packed array: item type in Blood, name of the runtime's functions, name of the Variant case.
PACKED = {"PackedByteArray": ("u8", "bytes", "Bytes"), "PackedInt32Array": ("i32", "i32s", "Int32s"),
          "PackedInt64Array": ("i64", "i64s", "Int64s"), "PackedFloat32Array": ("f32", "f32s", "Float32s"),
          "PackedFloat64Array": ("f64", "f64s", "Float64s"), "PackedStringArray": ("str", "strs", "Strs"),
          "PackedVector2Array": ("Vector2", "vector2s", "Vector2s"), "PackedVector3Array": ("Vector3", "vector3s", "Vector3s"),
          "PackedColorArray": ("Color", "colors", "Colors"), "PackedVector4Array": ("Vector4", "vector4s", "Vector4s")}
TEXTS = {"String": "str", "StringName": "name", "NodePath": "path"}

# Words that Blood does not take as a name.
KEYWORDS = set("""as break catch const continue defer dyn else enum errdefer export extern fail fails false fn for from if impl in is
layer let linear loop match move mut needs namespace priv provide pub recur region requires return self service struct test trait true
try type unsafe use view where while assert bundle ensures scope yield async await""".split())
# Those of them that work as a name all the same (asked the compiler).
FINE = {"from", "type", "test", "use", "export", "scope", "view", "where", "needs", "fails", "layer", "service", "bundle", "requires", "ensures",
        "yield", "async", "await", "unsafe"}
KEYWORDS -= FINE
# Names that Blood's prelude or our runtime already uses for something else.
TAKEN = {"Arena", "Atomic", "Box", "Clone", "Copy", "Default", "Discard", "Eq", "Gen", "Hash", "Malformed", "Map", "Mutex", "NotFound", "Option",
         "Ord", "Ordering", "Portable", "Result", "Set", "Shareable", "Shared", "Show", "Storable", "Unsafe", "Vec", "GD", "Godot",
         "ToVariant", "PropertyInfo"}


def snake(name):
    """Node2D -> node_2d, HTTPRequest -> http_request: as Godot names files."""
    s = re.sub(r"([a-z])([A-Z0-9])", r"\1_\2", name)
    s = re.sub(r"([A-Z]+)([A-Z][a-z])", r"\1_\2", s)
    s = re.sub(r"([0-9])([A-Z][a-z])", r"\1_\2", s)
    return s.lower()


def snake_type(name):
    """Vector2i -> vector2i, PackedVector2Array -> packed_vector2_array: for the built-in types."""
    return MATH.get(name) or re.sub(r"(?<=[a-z0-9])(?=[A-Z][a-z])", "_", name).lower()


def word(name):
    """A parameter or local that Blood accepts."""
    return name + "_" if name in KEYWORDS or name == "this" else name


def method_name(name):
    """The Blood name of an engine method. `new` is ours, and the language keeps `copy` for itself."""
    return name + "_" if name in ("new", "copy", "clone", "to_owned") else word(name)


class Api:
    def __init__(self, data):
        self.data = data
        self.version = data["header"]
        self.classes = {c["name"]: c for c in data["classes"]}
        self.builtins = {c["name"]: c for c in data["builtin_classes"]}
        self.enums = {e["name"]: e for e in data["global_enums"]}
        self.utilities = {u["name"]: u for u in data["utility_functions"]}
        self.singletons = [s["name"] for s in data["singletons"]]
        self.singleton_types = {s["type"]: s["name"] for s in data["singletons"]}
        self._methods = {}

    def version_text(self):
        v = self.version
        return "%d.%d.%d" % (v["version_major"], v["version_minor"], v["version_patch"])

    def ancestors(self, name):
        """The class itself first, Object last."""
        out = []
        while name:
            out.append(name)
            name = self.classes[name].get("inherits")
        return out

    def is_a(self, name, base):
        return name in self.classes and base in self.ancestors(name)

    def is_ref(self, name):
        return self.is_a(name, "RefCounted")

    def own_methods(self, name):
        return self.classes[name].get("methods", [])

    def members(self, name):
        """What an object of this class already has: {name: the class it comes from}. Godot keeps methods, properties,
        signals and constants in one list, so each name can be used once."""
        out = {}
        for c in self.ancestors(name):
            x = self.classes[c]
            for y in [m for m in x.get("methods", []) if not m["is_virtual"]] + x.get("properties", []) + x.get("signals", []) + x.get("constants", []):
                out.setdefault(y["name"], c)
            for e in x.get("enums", []):
                for y in e["values"]:
                    out.setdefault(y["name"], c)
        return out

    def virtuals(self, name):
        """All virtual methods that a class with this base may have: {name: method}."""
        out = {}
        for c in self.ancestors(name):
            for m in self.own_methods(c):
                if m["is_virtual"]:
                    out.setdefault(m["name"], m)
        return out

    def is_editor(self, name):
        return self.classes[name].get("api_type") == "editor"

    def enum(self, name):
        """The enum `Node.ProcessMode` or `Key`, or None."""
        if name in self.enums:
            return self.enums[name]
        if "." in name:
            owner, e = name.split(".", 1)
            holder = self.classes.get(owner) or self.builtins.get(owner)
            for x in (holder or {}).get("enums", []):
                if x["name"] == e:
                    return x
        return None


def compact(source, target):
    """Drops the documentation from Godot's own dump and packs it."""
    with open(source, encoding="utf-8") as f:
        data = json.load(f)

    def strip(x):
        if isinstance(x, dict):
            return {k: strip(v) for k, v in x.items() if k not in ("description", "brief_description", "hash_compatibility")}
        if isinstance(x, list):
            return [strip(v) for v in x]
        return x
    keep = ("header", "global_enums", "utility_functions", "builtin_classes", "classes", "singletons")
    if "single" not in data["header"].get("precision", "single"):
        raise SystemExit("bgd: only the normal (single precision) builds of Godot are supported")
    text = json.dumps(strip({k: data[k] for k in keep}), separators=(",", ":"), ensure_ascii=False)
    os.makedirs(os.path.dirname(target), exist_ok=True)
    with open(target, "wb") as raw:
        with gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0) as f:
            f.write(text.encode("utf-8"))


def load(path=None):
    if path is None:
        found = sorted(x for x in os.listdir(API_DIR) if x.endswith(".json.gz"))
        if not found:
            raise SystemExit("bgd: no Godot API in %s; run `bgd api`" % API_DIR)
        path = os.path.join(API_DIR, found[-1])
    with gzip.open(path, "rt", encoding="utf-8") as f:
        return Api(json.load(f))
