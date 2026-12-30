"""Reads Blood source just well enough to find what Godot has to know: structs, enums, function
signatures, the annotations in `///` comments, and every name that is used."""
import re


class SourceError(Exception):
    def __init__(self, path, line, message):
        super().__init__("%s:%d: %s" % (path, line, message))


TOKEN = re.compile(r"""
    (?P<space>[ \t\r]+)
  | (?P<nl>\n)
  | (?P<doc>///[^\n]*)
  | (?P<comment>//[^\n]*)
  | (?P<raw>b?r(?P<hashes>\#*)"(?:.|\n)*?"(?P=hashes))
  | (?P<block>\"\"\")
  | (?P<quote>b?")
  | (?P<char>'(?:\\.[^']*|[^'\\])')
  | (?P<number>0[xXbBoO][0-9a-fA-F_]+(?:[iu](?:8|16|32|64))?|[0-9][0-9_]*(?:\.[0-9][0-9_]*)?(?:[eE][+-]?[0-9]+)?(?:[iuf](?:8|16|32|64))?)
  | (?P<ident>(?:r\#)?[A-Za-z_][A-Za-z0-9_]*)
  | (?P<punct>->|=>|\.\.|::|&&|\|\||==|!=|<=|>=|.)
""", re.X)


class Token:
    __slots__ = ("kind", "text", "line", "start", "end", "nl")

    def __init__(self, kind, text, line, start, end, nl):
        self.kind, self.text, self.line, self.start, self.end, self.nl = kind, text, line, start, end, nl

    def __repr__(self):
        return "%s:%r" % (self.kind, self.text)


def string_end(s, i, close, path, line, names, plain=False):
    """The end of a string that starts before `i`. Collects the names used in `${...}` and `$name`."""
    n = len(s)
    while i < n:
        if s.startswith(close, i):
            return i + len(close)
        c = s[i]
        if c == "\\":
            i += 2
        elif plain:
            i += 1
        elif c == "$" and s.startswith("$$", i) and not s.startswith("$${", i + 1):
            i += 2
        elif c == "$" and s.startswith("${", i):
            depth, j = 1, i + 2
            while j < n and depth:
                m = TOKEN.match(s, j)
                if m.lastgroup == "quote" or m.lastgroup == "block":
                    j = string_end(s, m.end(), '"' if m.lastgroup == "quote" else '"""', path, line, names)
                    continue
                if m.group() == "{":
                    depth += 1
                elif m.group() == "}":
                    depth -= 1
                elif m.group("ident"):
                    names.add(m.group().replace("r#", ""))
                j = m.end()
            i = j
        elif c == "$":
            m = re.compile(r"\$([A-Za-z_][A-Za-z0-9_]*)").match(s, i)
            if m:
                names.add(m.group(1))
                i = m.end()
            else:
                i += 1
        else:
            i += 1
    raise SourceError(path, line, "this string has no end")


def tokenize(s, path, names):
    out, i, line, nl = [], 0, 1, True
    n = len(s)
    while i < n:
        m = TOKEN.match(s, i)
        kind = m.lastgroup if m.lastgroup != "hashes" else "raw"
        if m.group("raw") is not None:
            kind = "raw"
        end = m.end()
        if kind == "nl":
            line, nl, i = line + 1, True, end
            continue
        if kind in ("space", "comment"):
            i = end
            continue
        if kind in ("quote", "block"):
            end = string_end(s, end, '"' if kind == "quote" else '"""', path, line, names, s[i] == "b")
            kind = "string"
        elif kind == "raw":
            kind = "string"
        text = s[i:end]
        out.append(Token(kind, text, line, i, end, nl))
        if kind == "ident":
            names.add(text.replace("r#", ""))
        line += text.count("\n")
        nl, i = False, end
    return out


OPEN, CLOSE = {"(": ")", "[": "]", "{": "}"}, {")", "]", "}"}


class Field:
    def __init__(self, name, type_, default, doc, line, private):
        self.name, self.type, self.default, self.doc, self.line, self.private = name, type_, default, doc, line, private


class Struct:
    def __init__(self, name, fields, doc, line, path, generic, private):
        # generic: [(name of the type parameter, its default or None)]
        self.name, self.fields, self.doc, self.line, self.path, self.generic, self.private = name, fields, doc, line, path, generic, private


class Enum:
    def __init__(self, name, cases, line, path, generic, private):
        # cases: [(name, [payload types], [field names or None])]
        self.name, self.cases, self.line, self.path, self.generic, self.private = name, cases, line, path, generic, private

    def plain(self):
        return not any(p for _, p, _ in self.cases)


class Param:
    def __init__(self, name, type_, mode, default):
        self.name, self.type, self.mode, self.default = name, type_, mode, default


class Fn:
    def __init__(self, name, params, ret, needs, fails, doc, line, path, generic, private):
        self.name, self.params, self.ret, self.needs, self.fails = name, params, ret, needs, fails
        self.doc, self.line, self.path, self.generic, self.private = doc, line, path, generic, private


class File:
    """The definitions of one file in one namespace."""

    def __init__(self, path, text):
        self.path, self.text = path, text
        self.structs, self.enums, self.fns, self.consts, self.others = [], [], [], [], []
        self.names = set()
        self.ns = None
        self.aliases = {}


def type_text(tokens):
    """A type as text without needless spaces: `Map<str, Option<Node>>`."""
    out = ""
    for t in tokens:
        x = t.text
        if out and out[-1].isalnum() and (x[0].isalnum() or x[0] == "_"):
            out += " "
        if x == ",":
            x = ", "
        elif x == "->":
            x = " -> "
        out += x
    return out.strip()


class Parser:
    def __init__(self, text, path):
        self.s, self.path = text, path
        self.file = File(path, text)
        self.files = [self.file]
        self.t = tokenize(text, path, self.file.names)
        self.i = 0

    def error(self, message):
        line = self.t[min(self.i, len(self.t) - 1)].line if self.t else 1
        raise SourceError(self.path, line, message)

    def peek(self, k=0):
        return self.t[self.i + k].text if self.i + k < len(self.t) else ""

    def take(self, text=None):
        if self.i >= len(self.t):
            self.error("the file ends in the middle of a definition")
        x = self.t[self.i]
        if text and x.text != text:
            self.error("expected `%s`, found `%s`" % (text, x.text))
        self.i += 1
        return x

    def skip_group(self):
        """Skips from an opening bracket to after its closing one."""
        close = [OPEN[self.take().text]]
        while close:
            x = self.take().text
            if x in OPEN:
                close.append(OPEN[x])
            elif x in CLOSE:
                if x != close[-1]:
                    self.i -= 1
                    self.error("expected `%s`, found `%s`" % (close[-1], x))
                close.pop()

    def skip_angles(self):
        """Skips `<T: Eq, U = str>` and returns [(T, None), (U, "str")]."""
        depth, names, fresh = 0, [], True
        while True:
            token = self.take()
            x = token.text
            if token.kind == "ident" and depth == 1 and fresh:
                names.append((x, None))
            fresh = x in ("<", ",") and depth <= 1
            if x == "=" and depth == 1 and names:
                names[-1] = names[-1][0], type_text(self.until({",", ">"}))
            elif x == "<":
                depth += 1
            elif x == ">":
                depth -= 1
                if depth == 0:
                    return names
            elif x in OPEN:
                self.i -= 1
                self.skip_group()

    def path_name(self):
        name = self.take().text.replace("r#", "")
        while self.peek() == "." and self.i + 1 < len(self.t) and self.t[self.i + 1].kind == "ident":
            self.take()
            name += "." + self.take().text.replace("r#", "")
        return name

    def until(self, stops, words=(), newline=False):
        """Tokens up to one of `stops` outside all brackets."""
        start, angle = self.i, 0
        while self.i < len(self.t):
            x = self.t[self.i]
            if angle == 0 and self.i > start:
                if x.text in stops or x.text in words or (newline and x.nl):
                    break
            elif angle == 0 and x.text in stops:
                break
            if x.text in OPEN:
                self.skip_group()
                continue
            if x.text in CLOSE:
                break
            if x.text == "|":  # the older closure type: |A, B| -> R
                self.i += 1
                while self.take().text != "|":
                    pass
                continue
            if x.text == "<":
                angle += 1
            elif x.text == ">":
                angle -= 1
            self.i += 1
        return self.t[start:self.i]

    def expression(self):
        """The text of a default value: up to a comma, a closing bracket or the end of the line."""
        start = self.i
        while self.i < len(self.t):
            x = self.t[self.i]
            if x.text in (",", ";") or x.text in CLOSE or (x.nl and self.i > start and x.text not in (".", "??")):
                break
            if x.text in OPEN:
                self.skip_group()
            elif not (x.text == "<" and self.i > start and self.type_arguments()):
                self.i += 1
        if start == self.i:
            self.error("a default value is missing")
        return self.s[self.t[start].start:self.t[self.i - 1].end]

    def type_arguments(self):
        """Skips `<i64, str>` in `Map.new<i64, str>()`. False if this `<` is a comparison."""
        at, depth = self.i, 0
        while at < len(self.t):
            x = self.t[at]
            if x.text == "<":
                depth += 1
            elif x.text == ">":
                depth -= 1
                if depth == 0:
                    break
            elif x.kind != "ident" and x.text not in (",", ".", "[", "]", "(", ")"):
                return False
            at += 1
        if at + 1 >= len(self.t) or self.t[at + 1].text not in ("(", "{", "."):
            return False
        self.i = at + 1
        return True

    def docs(self):
        out = []
        while self.i < len(self.t) and self.t[self.i].kind == "doc":
            out.append(self.take().text[3:].strip())
        return out

    def attributes(self):
        while self.peek() == "@":
            self.take()
            self.path_name()
            if self.peek() == "(":
                self.skip_group()

    def fields(self):
        """`{ a: T = x, ... }` of a struct or of an enum case."""
        out = []
        self.take("{")
        while self.peek() != "}":
            doc = self.docs()
            self.attributes()
            doc += self.docs()
            if self.peek() == "}":
                break
            private = self.peek() == "priv" and self.peek(1) != ":"
            if self.peek() in ("priv", "pub") and self.peek(1) != ":":
                self.take()
            name = self.take()
            self.take(":")
            type_ = type_text(self.until({",", "=", "}", ";"}, newline=True))
            default = None
            if self.peek() == "=":
                self.take()
                default = self.expression()
            out.append(Field(name.text.replace("r#", ""), type_, default, doc, name.line, private))
            while self.peek() in (",", ";"):
                self.take()
        self.take("}")
        return out

    def struct(self, doc, private):
        line = self.take("struct").line
        name = self.path_name()
        generic = self.skip_angles() if self.peek() == "<" else []
        if self.peek() != "{":
            self.until({"{"})
        self.file.structs.append(Struct(name, self.fields(), doc, line, self.path, generic, private))

    def enum(self, private):
        line = self.take("enum").line
        name = self.path_name()
        generic = self.skip_angles() if self.peek() == "<" else []
        cases = []
        self.until({"{"}) if self.peek() != "{" else None
        self.take("{")
        while self.peek() != "}":
            self.docs()
            self.attributes()
            self.docs()
            if self.peek() == "}":
                break
            case, types, names = self.take().text.replace("r#", ""), [], []
            if self.peek() == "(":
                self.take()
                while self.peek() != ")":
                    types.append(type_text(self.until({","})))
                    names.append(None)
                    if self.peek() == ",":
                        self.take()
                self.take(")")
            elif self.peek() == "{":
                for f in self.fields():
                    types.append(f.type)
                    names.append(f.name)
            if self.peek() == "=":
                self.take()
                self.expression()
            cases.append((case, types, names))
            while self.peek() in (",", ";"):
                self.take()
        self.take("}")
        self.file.enums.append(Enum(name, cases, line, self.path, generic, private))

    def names_in(self, tokens):
        text = type_text(tokens).strip("{} ")
        return [x.strip() for x in text.split(",") if x.strip()]

    def fn(self, doc, private):
        line = self.take("fn").line
        name = self.path_name()
        generic = self.peek() == "<"
        if generic:
            self.skip_angles()
        params = []
        self.take("(")
        while self.peek() != ")":
            self.docs()
            self.attributes()
            mode = self.take().text if self.peek() in ("mut", "move", "view") and self.peek(1) != ":" else ""
            pname = self.take().text.replace("r#", "")
            self.take(":")
            type_ = type_text(self.until({",", "="}))
            default = None
            if self.peek() == "=":
                self.take()
                default = self.expression()
            params.append(Param(pname, type_, mode, default))
            if self.peek() == ",":
                self.take()
        self.take(")")
        ret, needs, fails = None, [], []
        clauses = ("needs", "fails", "requires", "ensures", "from")
        if self.peek() == "->":
            self.take()
            ret = type_text(self.until({"{", "=", ";"}, clauses))
        while self.peek() in clauses:
            what = self.take().text
            if self.peek() == "{":
                start = self.i
                self.skip_group()
                inside = self.t[start:self.i]
            else:
                inside = self.until({"{", "=", ";"}, clauses)
            if what == "needs":
                needs = self.names_in(inside)
            elif what == "fails":
                fails = self.names_in(inside)
        if self.peek() == "{":
            self.skip_group()
        elif self.peek() == "=":
            self.take()
            self.expression()
        self.file.fns.append(Fn(name, params, ret, needs, fails, doc, line, self.path, generic, private))

    def run(self):
        while self.i < len(self.t):
            doc = self.docs()
            self.attributes()
            doc += self.docs()
            if self.i >= len(self.t):
                break
            private = self.peek() == "priv"
            while self.peek() in ("pub", "priv", "linear", "unsafe"):
                self.take()
            x = self.peek()
            if x == "namespace":
                self.take()
                if self.file.ns is not None:
                    names, self.file = self.file.names, File(self.path, self.s)
                    self.file.names = names
                    self.files.append(self.file)
                self.file.ns = self.path_name()
            elif x == "struct":
                self.struct(doc, private)
            elif x == "enum":
                self.enum(private)
            elif x == "fn":
                self.fn(doc, private)
            elif x in ("const", "type"):
                self.take()
                name = self.path_name()
                self.file.consts.append(name)
                if x == "type":
                    self.file.others.append(name)
                    if self.peek() == "=":
                        self.take()
                        self.file.aliases[name] = type_text(self.until({";"}, ("where",), newline=True))
                        continue
                self.until({"="})
                if self.peek() == "=":
                    self.take()
                    self.expression()
            elif x in ("trait", "service", "layer", "bundle", "impl", "test", "extern"):
                kind = self.take().text
                if kind in ("trait", "service", "layer", "bundle") and self.t[self.i].kind == "ident":
                    self.file.others.append(self.path_name())
                while self.i < len(self.t) and self.peek() not in ("{", ";"):
                    self.take()
                if self.peek() == "{":
                    self.skip_group()
            elif x in OPEN:
                self.skip_group()
            else:
                self.take()
        return self.files


def parse(text, path):
    """[File]: one for each `namespace` line."""
    return Parser(text, path).run()


# ---- Types ------------------------------------------------------------------------------------------

class Type:
    """`Vec<Option<Node>>` -> name Vec, args [Type]. Slices are `[]`, arrays `[;]`, tuples `()`, anything else `?`."""

    def __init__(self, name, args=(), size=""):
        self.name, self.args, self.size = name, list(args), size

    def __str__(self):
        if self.name == "[]":
            return "[%s]" % self.args[0]
        if self.name == "[;]":
            return "[%s; %s]" % (self.args[0], self.size)
        if self.name == "()":
            return "(%s)" % ", ".join(map(str, self.args))
        return self.name + ("<%s>" % ", ".join(map(str, self.args)) if self.args else "")


def split(text, at=","):
    out, depth, start = [], 0, 0
    for i, c in enumerate(text):
        if c in "<([{":
            depth += 1
        elif c in ">)]}" and text[i - 1:i + 1] != "->":
            depth -= 1
        elif c == at and depth == 0:
            out.append(text[start:i].strip())
            start = i + 1
    out.append(text[start:].strip())
    return [x for x in out if x]


def parse_type(text, namespace="", raw=False):
    """raw: keep `std.` in front of names."""
    text = text.strip()
    if namespace and text.startswith(namespace + "."):
        text = text[len(namespace) + 1:]
    if text.startswith("[") and text.endswith("]"):
        inside = split(text[1:-1], ";")
        return Type("[;]" if inside[1:] else "[]", [parse_type("".join(inside[:1]), namespace, raw)], "".join(inside[1:]))
    if text.startswith("(") and text.endswith(")") and "->" not in text:
        return Type("()", [parse_type(x, namespace, raw) for x in split(text[1:-1])])
    m = re.fullmatch(r"([A-Za-z_][\w.]*)(?:<(.*)>)?", text, re.S)
    if not m or "->" in text:
        return Type("?" + text)
    name = m.group(1)
    if name.startswith("std.") and not raw:
        name = name[4:]
    return Type(name, [parse_type(x, namespace, raw) for x in split(m.group(2))] if m.group(2) else [])


# ---- Annotations ------------------------------------------------------------------------------------

def annotations(doc):
    """`@export_range(0, 10)` in a `///` comment -> [("export_range", ["0", "10"])]."""
    out = []
    for line in doc:
        m = re.match(r"@([a-z_0-9]+)\s*(.*)$", line)
        if not m:
            continue
        name, rest = m.group(1), m.group(2).strip()
        args = []
        if rest.startswith("("):
            depth, quoted, end = 0, False, len(rest)
            for i, c in enumerate(rest):
                if c == '"' and rest[i - 1] != "\\":
                    quoted = not quoted
                elif not quoted and c == "(":
                    depth += 1
                elif not quoted and c == ")":
                    depth -= 1
                    if depth == 0:
                        end = i
                        break
            args = split_args(rest[1:end])
        elif rest:
            args = [rest]
        out.append((name, args))
    return out


def split_args(text):
    out, cur, quoted, depth = [], "", False, 0
    for i, c in enumerate(text):
        if c == '"' and text[i - 1:i] != "\\":
            quoted = not quoted
        if c in "(<[" and not quoted:
            depth += 1
        elif c in ")>]" and not quoted:
            depth -= 1
        if c == "," and not quoted and depth == 0:
            out.append(cur.strip())
            cur = ""
        else:
            cur += c
    if cur.strip():
        out.append(cur.strip())
    return out


def unquote(text):
    text = text.strip()
    if len(text) >= 2 and text[0] == '"' and text[-1] == '"':
        return text[1:-1].replace('\\"', '"').replace("\\\\", "\\")
    return text
