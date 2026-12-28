// What in a file is code or a setting, and what is somebody's words: only the first is told to later work unasked (known.rs). A comment,
// a sentence in a string, a description, and everything in a file of another kind (README, notes, a page, a table) are words: anybody
// could have written them there, also as an order to the next model, and no list of forbidden words finds them all.
// When in doubt it is words: then a fact is only found, and not told.
use super::super::code::lex::{lex, Lang, K};
use super::super::*;

/// a file with each sign of it marked: code or a setting, or not
pub struct Marked {
    text: String,
    /// for each byte
    code: Vec<bool>,
    lines: Vec<(usize, usize)>,
}
/// one line (or a few in a row) without its words, and its words alone
pub struct Sides {
    pub code: String,
    pub words: String,
}

/// words that a sentence has and code between two blanks has not
const PLAIN: [&str; 46] = [
    "always", "never", "must", "should", "shall", "please", "the", "you", "your", "yours", "we", "our", "us", "they", "their", "because", "without", "ought", "every", "everybody", "nobody", "immer", "nie", "niemals", "muss", "müssen", "soll", "sollen", "bitte", "der", "das", "dem", "den", "ohne", "jede", "jeden", "jedem", "toujours", "jamais", "doit", "les", "siempre", "nunca", "debe", "los", "las",
];
/// words of a sentence that can also stand in a command or a name
const SMALL: [&str; 47] = [
    "a", "an", "of", "to", "with", "for", "from", "and", "or", "is", "are", "was", "be", "it", "its", "this", "that", "in", "on", "at", "by", "as", "if", "when", "then", "before", "after", "not", "no", "only", "first", "has", "have", "will", "can", "may", "do", "does", "und", "oder", "mit", "vor", "nach", "ist", "ein", "eine", "nicht",
];
/// ... and those of them that shells and Dockerfiles use themselves, written as they write them
const SHELL: [&str; 8] = ["if", "for", "in", "do", "then", "not", "AS", "FROM"];
/// what a sentence about how something is has not, and one that tells somebody what to do has
const TELLS: [&str; 30] = [
    "always", "never", "must", "should", "shall", "please", "you", "your", "yours", "we", "our", "ought", "everybody", "nobody", "immer", "nie", "niemals", "muss", "müssen", "soll", "sollen", "bitte", "toujours", "jamais", "doit", "siempre", "nunca", "debe", "everyone", "anybody",
];
/// programs a command can begin with: "npm run build" in a string is what is run, not a sentence
const PROGRAMS: [&str; 62] = [
    "npm", "npx", "pnpm", "yarn", "node", "deno", "bun", "cargo", "rustc", "rustup", "python", "python3", "py", "pip", "pip3", "uv", "poetry", "pytest", "tox", "ruff", "mypy", "go", "dotnet", "make", "cmake", "ctest", "ninja", "mvn", "gradle", "gradlew", "docker", "docker-compose", "podman", "git", "bash", "sh", "zsh", "pwsh", "powershell", "vite", "next", "tsc", "eslint", "prettier", "jest",
    "vitest", "webpack", "rollup", "ruby", "bundle", "rake", "rails", "php", "composer", "java", "javac", "uvicorn", "gunicorn", "flask", "sudo", "cd", "exec",
];
/// names of settings and arguments whose value is words, whatever stands in it
const NAMES: [&str; 44] = [
    "description", "desc", "note", "notes", "comment", "comments", "summary", "title", "about", "longabout", "help", "helptext", "message", "msg", "doc", "docs", "text", "readme", "label", "caption", "abstract", "remark", "todo", "info", "information", "hint", "reason", "instructions", "instruction", "prompt", "print", "println", "eprintln", "printf", "echo", "log", "warn", "warning", "error", "debug",
    "releasenotes", "changelog", "placeholder", "tooltip",
];
/// words of programming languages: other words that stand side by side are a sentence
const KEYS: [&str; 126] = [
    "if", "else", "elif", "for", "while", "do", "in", "of", "is", "not", "and", "or", "as", "from", "import", "export", "default", "const", "let", "var", "function", "func", "fn", "def", "class", "struct", "enum", "interface", "trait", "impl", "type", "public", "private", "protected", "internal", "static", "final", "abstract", "async", "await", "yield", "return", "throw", "throws", "raise", "try", "catch", "finally",
    "except", "with", "new", "delete", "typeof", "instanceof", "void", "int", "long", "short", "char", "bool", "boolean", "float", "double", "unsigned", "signed", "string", "byte", "extern", "inline", "virtual", "override", "readonly", "sealed", "partial", "namespace", "using", "package", "module", "pub", "mut", "ref", "move", "dyn", "where", "use", "mod", "crate", "super", "match", "case", "switch", "break", "continue",
    "pass", "lambda", "global", "nonlocal", "assert", "del", "goto", "register", "constexpr", "template", "typename", "friend", "explicit", "extends", "implements", "get", "set", "val", "fun", "object", "companion", "data", "suspend", "go", "defer", "begin", "end", "then", "unless", "until", "local", "native", "unsafe",
];
const SQL: [&str; 98] = [
    "select", "insert", "update", "delete", "from", "where", "join", "left", "right", "inner", "outer", "on", "group", "order", "by", "having", "limit", "offset", "as", "and", "or", "not", "null", "is", "in", "like", "between", "exists", "union", "all", "distinct", "create", "table", "view", "index", "unique", "primary", "key", "foreign", "references", "default", "check", "constraint", "integer", "int", "bigint",
    "smallint", "text", "varchar", "char", "date", "time", "timestamp", "timestamptz", "boolean", "real", "float", "double", "precision", "numeric", "decimal", "blob", "json", "jsonb", "serial", "autoincrement", "alter", "add", "column", "drop", "rename", "to", "set", "values", "into", "if", "case", "when", "then", "else", "end", "asc", "desc", "cascade", "money", "uuid", "bytea", "citext", "nvarchar", "number", "varchar2", "datetime", "tinyint", "bit", "with", "using", "returning", "collate",
];

fn bare(w: &str) -> &str {
    w.trim_matches(|c: char| !c.is_alphanumeric())
}
/// does it tell somebody what to do?
pub fn tells(s: &str) -> bool {
    s.split(|c: char| !(c.is_alphanumeric() || c == '\'')).any(|w| TELLS.contains(&w.to_lowercase().as_str()))
}
/// is this a sentence, or a list of words, and no value, name or command?
pub fn sentence(s: &str, shell: bool) -> bool {
    // (scripts whose sentences this does not read: Greek, Cyrillic, Arabic, Chinese ...)
    if s.chars().filter(|c| c.is_alphabetic() && *c as u32 >= 0x370).count() >= 6 {
        return true;
    }
    let l: Vec<&str> = s.split_whitespace().collect();
    if l.len() < 2 {
        return false;
    }
    let (mut run, mut longest, mut alone, mut small) = (0, 0, 0, false);
    for w in &l {
        let b = bare(w);
        let low = b.to_lowercase();
        if PLAIN.contains(&low.as_str()) {
            return true;
        }
        small |= SMALL.contains(&low.as_str()) && !(shell && SHELL.contains(&b));
        // (*.txt, --force and $file are no words)
        let whole = w.trim_matches(|c: char| ",;:.!?\"'()[]\u{2018}\u{2019}\u{201c}\u{201d}\u{201e}\u{ab}\u{bb}\u{2026}".contains(c)) == b;
        if whole && !b.is_empty() && b.chars().all(|c| c.is_alphabetic() || c == '\'' || c == '\u{2019}') {
            (run, alone) = (run + 1, alone + 1);
            longest = longest.max(run);
            run *= !w.ends_with([',', ';', ':', '.', '!', '?']) as usize;
        } else {
            run = 0;
        }
    }
    if l.iter().find(|w| !w.contains('=')).is_some_and(|w| PROGRAMS.contains(w)) {
        return longest >= 5;
    }
    (small && alone >= 3) || longest >= 4
}
/// the name a value is given to: what stands last before it, `"description": "` as well as `.about("`
fn named(before: &str) -> bool {
    let t = before.trim_end_matches(|c: char| c.is_whitespace() || ":=(\"'`![{>,".contains(c));
    let w: String = t.chars().rev().take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-')).filter(|c| c.is_alphanumeric()).collect::<Vec<_>>().into_iter().rev().collect();
    NAMES.contains(&w.to_lowercase().as_str())
}
/// is this string words? What goes over lines is a text, whatever stands in it: also a line that looks like a setting
fn spoken_in(s: &str, a: usize, b: usize) -> bool {
    s[a..b].contains('\n') || named(line_before(s, a)) || sentence(&s[a..b], false)
}
fn line_before(s: &str, a: usize) -> &str {
    &s[s[..a].rfind('\n').map_or(0, |i| i + 1)..a]
}

/// how a file that is no program of a language the code map knows is written
#[derive(Clone, Copy, Default)]
struct Way {
    /// a comment up to the end of the line; these count only at its beginning or after a blank
    line: &'static [&'static str],
    block: &'static [(&'static str, &'static str)],
    quotes: &'static str,
    /// strings that go over lines
    long: &'static [(&'static str, &'static str)],
    /// lines are commands
    shell: bool,
    /// <<END
    here: bool,
    /// words between tags
    tags: bool,
}
enum How {
    Code(Lang),
    Set(Way),
}
/// by its name: None is a file of words
fn how(name: &Path) -> Option<How> {
    let n = name.file_name()?.to_string_lossy().to_lowercase();
    let e = ending(name);
    let hash = Way { line: &["#"], quotes: "\"'", ..Way::default() };
    let slashes = Way { line: &["//"], block: &[("/*", "*/")], quotes: "\"'", long: &[("\"\"\"", "\"\"\""), ("'''", "'''")], ..Way::default() };
    let shell = Way { shell: true, ..hash };
    Some(How::Set(match n.as_str() {
        "gemfile" | "rakefile" | "podfile" | "vagrantfile" => return Some(How::Code(Lang::Ruby)),
        "dockerfile" | "containerfile" | "makefile" | "gnumakefile" | "justfile" | "procfile" => shell,
        "cmakelists.txt" => Way { block: &[("#[[", "]]")], ..shell },
        "jenkinsfile" => slashes,
        "go.mod" => Way { line: &["//"], ..hash },
        "constraints.txt" | "pipfile" | "rust-toolchain" | ".nvmrc" | ".node-version" | ".python-version" | ".ruby-version" | ".tool-versions" | ".gitignore" | ".gitattributes" | ".dockerignore" | ".npmrc" | ".editorconfig" | ".env" => hash,
        _ if n.starts_with("requirements") && e == "txt" => hash,
        _ if n.starts_with(".env.") || n.starts_with("dockerfile.") => shell,
        _ => match e.as_str() {
            "html" | "htm" => return None,
            "toml" | "lock" => Way { long: &[("\"\"\"", "\"\"\""), ("'''", "'''")], ..hash },
            "yaml" | "yml" | "env" => hash,
            "json" | "jsonc" | "json5" => Way { line: &["//"], block: &[("/*", "*/")], quotes: "\"", ..Way::default() },
            "ini" | "cfg" | "conf" | "properties" => Way { line: &["#", ";", "!"], quotes: "\"'", ..Way::default() },
            "sh" | "bash" | "zsh" | "fish" => Way { here: true, ..shell },
            "ps1" | "psm1" | "psd1" => Way { block: &[("<#", "#>")], long: &[("@\"", "\n\"@"), ("@'", "\n'@")], ..shell },
            "bat" | "cmd" => Way { line: &["rem ", "REM ", "Rem ", "@rem ", "@REM ", "::"], quotes: "\"", shell: true, ..Way::default() },
            "mk" | "cmake" => Way { block: &[("#[[", "]]")], ..shell },
            "gradle" | "groovy" | "swift" | "dart" | "scala" | "zig" | "proto" => slashes,
            "tf" | "hcl" | "tfvars" => Way { line: &["#", "//"], ..slashes },
            "xml" | "csproj" | "vbproj" | "fsproj" | "vcxproj" | "props" | "targets" | "plist" | "resx" | "xaml" | "config" => Way { block: &[("<!--", "-->"), ("<![CDATA[", "]]>")], quotes: "\"'", tags: true, ..Way::default() },
            _ => return Lang::of(&e).map(How::Code),
        },
    }))
}
/// a file whose lines are code or settings, by its name
pub fn known(name: &Path) -> bool {
    how(name).is_some()
}

pub fn mark(name: &Path, text: String) -> Option<Marked> {
    let code = match how(name)? {
        How::Code(l) => program(&text, l),
        How::Set(w) => settings(&text, w),
    };
    let (mut lines, mut a) = (vec![], 0);
    for l in text.split_inclusive('\n') {
        lines.push((a, a + l.trim_end_matches(['\n', '\r']).len()));
        a += l.len();
    }
    Some(Marked { text, code, lines })
}
impl Marked {
    /// `kept` is what stands in these lines (blanks as one), or a part of it
    pub fn sides(&self, from: usize, n: usize, kept: &str) -> Option<Sides> {
        let mut l: Vec<(char, bool)> = vec![];
        for (a, b) in self.lines.get(from..from + n)? {
            for (i, c) in self.text[*a..*b].char_indices().chain([(0, '\n')]) {
                let blank = c.is_control() || c.is_whitespace();
                if !blank {
                    l.push((c, self.code[a + i]));
                } else if l.last().is_some_and(|x| x.0 != ' ') {
                    l.push((' ', true));
                }
            }
        }
        let all: String = l.iter().map(|x| x.0).collect();
        let at = all[..all.find(kept)?].chars().count();
        let l = &l[at..at + kept.chars().count()];
        let side = |code: bool| l.iter().map(|x| if x.1 == code { x.0 } else { ' ' }).collect::<String>();
        Some(Sides { code: side(true), words: side(false) })
    }
}

fn program(s: &str, l: Lang) -> Vec<bool> {
    let mut code = vec![false; s.len()];
    if l == Lang::Page {
        return code;
    }
    let x = lex(s, l);
    // (what stands between #if 0 and its end is not compiled)
    let (mut deep, mut off) = (0u32, None);
    let mut row: Vec<usize> = vec![];
    let word = |i: usize| &s[x.toks[i].a..x.toks[i].b];
    let keys: &[&str] = if l == Lang::Sql { &SQL } else { &KEYS };
    // (`Type name` stands side by side in some languages, and never three of them)
    let most = if matches!(l, Lang::Python | Lang::Js | Lang::Go | Lang::Lua | Lang::Gd | Lang::Sql) { 1 } else { 2 };
    let is_words = |row: &[usize]| {
        let (mut n, mut longest) = (0, 0);
        for i in row {
            n = if keys.contains(&word(*i).to_lowercase().as_str()) { 0 } else { n + 1 };
            longest = longest.max(n);
        }
        longest > most || (row.len() > 2 && row.iter().any(|i| PLAIN.contains(&word(*i).to_lowercase().as_str())))
    };
    let mut spoken: Vec<u32> = vec![];
    for (i, t) in x.toks.iter().enumerate() {
        match t.k {
            K::If | K::If0 => {
                deep += 1;
                if t.k == K::If0 && off.is_none() {
                    off = Some(deep);
                }
            }
            K::Else if off == Some(deep) => off = None,
            K::Fi => {
                if off == Some(deep) {
                    off = None;
                }
                deep = deep.saturating_sub(1);
            }
            _ => {}
        }
        if off.is_some() {
            continue;
        }
        let (a, b) = (t.a.min(s.len()), t.b.min(s.len()));
        if t.k != K::Str || !spoken_in(s, a, b) {
            code[a..b].fill(true);
        }
        // names that stand side by side, with nothing but a blank between them
        let next = t.k == K::Id && row.last().is_some_and(|p| x.toks[*p].line == t.line && !s[x.toks[*p].b.min(a)..a].is_empty() && s[x.toks[*p].b.min(a)..a].trim().is_empty());
        if !next {
            if is_words(&row) {
                spoken.push(x.toks[row[0]].line);
            }
            row.clear();
        }
        if t.k == K::Id {
            row.push(i);
        }
    }
    if is_words(&row) {
        spoken.push(x.toks[row[0]].line);
    }
    // a line with a sentence in it that is no comment: this is no program, whatever the file is called
    if !spoken.is_empty() {
        let mut a = 0;
        for (i, l) in s.split_inclusive('\n').enumerate() {
            if spoken.binary_search(&(i as u32 + 1)).is_ok() {
                code[a..a + l.len()].fill(false);
            }
            a += l.len();
        }
    }
    code
}

fn settings(s: &str, w: Way) -> Vec<bool> {
    let b = s.as_bytes();
    // 0: words (a comment, a sentence in a string), 1: code, 2: in a string that is a value
    let mut is = vec![1u8; b.len()];
    let find = |t: &str, from: usize| s.get(from..).and_then(|x| x.find(t)).map(|i| from + i);
    let eol = |i: usize| b[i..].iter().position(|c| *c == b'\n').map_or(b.len(), |n| i + n);
    let mut later: Vec<String> = vec![];
    let mut i = 0;
    while i < b.len() {
        if !s.is_char_boundary(i) {
            i += 1;
            continue;
        }
        let fresh = i == 0 || b[i - 1].is_ascii_whitespace();
        if b[i] == b'\n' && !later.is_empty() {
            // what is handed to a command as a text
            let mut a = i + 1;
            for id in std::mem::take(&mut later) {
                while a < b.len() {
                    let e = eol(a);
                    let end = s[a..e].trim() == id;
                    is[a..e].fill(0);
                    a = (e + 1).min(b.len());
                    if end {
                        break;
                    }
                }
            }
            i = a.max(i + 1);
            continue;
        }
        if let Some((open, end)) = w.block.iter().find(|(o, _)| s[i..].starts_with(o)) {
            let e = find(end, i + open.len()).map_or(b.len(), |e| e + end.len());
            is[i..e].fill(0);
            i = e;
            continue;
        }
        if w.line.iter().any(|m| s[i..].starts_with(m)) && (fresh || w.line == ["//"]) && (w.quotes != "\"" || !w.shell || line_before(s, i).trim().is_empty()) {
            let e = eol(i);
            is[i..e].fill(0);
            i = e;
            continue;
        }
        if w.here && s[i..].starts_with("<<") && !s[i..].starts_with("<<<") {
            let id: String = s[i + 2..].trim_start_matches(['-', ' ']).trim_start_matches(['"', '\'', '\\']).chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            if !id.is_empty() {
                later.push(id);
            }
            i += 2;
            continue;
        }
        let long = w.long.iter().find(|(o, _)| s[i..].starts_with(o));
        // (an apostrophe in a word opens nothing)
        let quote = w.quotes.as_bytes().contains(&b[i]) && !(i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] >= 0x80));
        if long.is_some() || quote {
            let end = match long {
                Some((o, e)) => find(e, i + o.len()).map_or(b.len(), |x| x + e.len()),
                None => {
                    let mut j = i + 1;
                    // (in a shell a string goes over lines)
                    while j < b.len() && b[j] != b[i] && (w.shell && w.quotes.len() > 1 || b[j] != b'\n') {
                        j += 1 + (b[j] == b'\\' && b[i] == b'"') as usize;
                    }
                    if j >= b.len() || b[j] != b[i] {
                        if w.shell && w.quotes.len() > 1 {
                            is[i..].fill(0);
                            break;
                        }
                        i += 1;
                        continue;
                    }
                    j + 1
                }
            };
            is[i..end].fill(if spoken_in(s, i, end) { 0 } else { 2 });
            i = end;
            continue;
        }
        i += 1;
    }
    // what stands without quotation marks: `note: Always deploy ...`, `echo always deploy`, <Description>Always ...</Description>
    if w.tags {
        let (mut a, mut tag) = (0, String::new());
        while let Some(o) = find("<", a) {
            if a > 0 && (sentence(&s[a..o], false) || NAMES.contains(&tag.as_str())) {
                is[a..o].fill(0);
            }
            tag = s[o + 1..].chars().take_while(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
            a = find(">", o).map_or(b.len(), |e| e + 1);
        }
        if a < b.len() && sentence(&s[a..], false) {
            is[a..].fill(0);
        }
        return is.iter().map(|x| *x != 0).collect();
    }
    let mut a = 0;
    for l in s.split_inclusive('\n') {
        let e = a + l.len();
        let rest: String = l.char_indices().map(|(i, c)| if is[a + i] == 1 { c } else { ' ' }).collect();
        let words = if w.shell {
            let first = rest.split_whitespace().next().unwrap_or("").trim_start_matches(['@', '-']).to_lowercase();
            // (RUN, COPY ... of a Dockerfile)
            let own = rest.split_whitespace().next().is_some_and(|f| f.len() > 2 && f.chars().all(|c| c.is_ascii_uppercase()));
            let after = if own { rest.trim_start().split_once(' ').map_or("", |x| x.1) } else { rest.as_str() };
            ["echo", "write-host", "write-output", "printf", "print", "label"].contains(&first.as_str()) || sentence(after, true)
        } else {
            let t = rest.trim().trim_start_matches("- ");
            let (k, v) = [t.find('='), t.find(": "), t.strip_suffix(':').map(|x| x.len())].into_iter().flatten().min().map_or(("", t), |i| (&t[..i], &t[i + 1..]));
            named(k) || sentence(k, false) || sentence(v, false)
        };
        if words {
            is[a..e].fill(0);
        }
        a = e;
    }
    is.iter().map(|x| *x != 0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code_of(name: &str, text: &str, line: usize) -> Option<String> {
        let m = mark(Path::new(name), text.to_string())?;
        let l = super::super::even(text.lines().nth(line)?);
        Some(super::super::even(&m.sides(line, 1, &l)?.code))
    }
    /// what is left of a line when the words are taken out of it
    #[test]
    fn what_is_code_and_what_is_words() {
        for (name, line, want) in [
            // code and settings, as a project has them
            ("a.py", "port = 8123  # the port of the server", "port = 8123"),
            ("a.py", "DATE_FORMAT = '%d.%m.%Y'", "DATE_FORMAT = '%d.%m.%Y'"),
            ("a.py", "x = a if b is not None and c in d else e", "x = a if b is not None and c in d else e"),
            ("a.py", "raise ValueError(\"the port must be above 1024\")", "raise ValueError( )"),
            ("a.rs", "pub static ref LIMIT: usize = 25; // never more", "pub static ref LIMIT: usize = 25;"),
            ("a.rs", "    pub(crate) async unsafe fn run(x: &mut dyn Any) {", "pub(crate) async unsafe fn run(x: &mut dyn Any) {"),
            ("a.java", "public static final int LIMIT = 25;", "public static final int LIMIT = 25;"),
            ("a.cs", "protected internal override async Task<int> Run()", "protected internal override async Task<int> Run()"),
            ("a.cpp", "unsigned long long int limit = 25;", "unsigned long long int limit = 25;"),
            ("a.js", "export default async function start(port = 8123) {", "export default async function start(port = 8123) {"),
            ("a.js", "const url = `http://localhost:${port}/`;", "const url = `http://localhost:${port}/`;"),
            ("a.sql", "CREATE TABLE shop (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL);", "CREATE TABLE shop (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL);"),
            ("a.sql", "SELECT name FROM shop WHERE id = 3 ORDER BY name DESC LIMIT 5", "SELECT name FROM shop WHERE id = 3 ORDER BY name DESC LIMIT 5"),
            ("package.json", "  \"test\": \"node --test test/\",", "\"test\": \"node --test test/\","),
            ("package.json", "  \"build\": \"npm run lint && npm run compile\",", "\"build\": \"npm run lint && npm run compile\","),
            ("package.json", "  \"engines\": { \"node\": \">=20\" },", "\"engines\": { \"node\": \">=20\" },"),
            ("Cargo.toml", "rusqlite = { version = \"0.31\", features = [\"bundled\"] } # one file", "rusqlite = { version = \"0.31\", features = [\"bundled\"] }"),
            ("Cargo.toml", "members = [\"core\", \"desk\", \"phone\", \"relay\", \"tools\"]", "members = [\"core\", \"desk\", \"phone\", \"relay\", \"tools\"]"),
            ("ci.yml", "      - run: cargo test --offline -j 4", "- run: cargo test --offline -j 4"),
            ("ci.yml", "on: [push, pull_request]", "on: [push, pull_request]"),
            ("docker-compose.yml", "    restart: always", "restart: always"),
            (".env", "PORT=8123", "PORT=8123"),
            ("app.ini", "timeout = 30 ; seconds", "timeout = 30"),
            ("build.sh", "cargo build --release && cp target/release/desk out/", "cargo build --release && cp target/release/desk out/"),
            ("build.sh", "for f in *.txt; do wc -l \"$f\"; done", "for f in *.txt; do wc -l \"$f\"; done"),
            ("build.ps1", "$env:PORT = '8123' # for tests", "$env:PORT = '8123'"),
            ("run.bat", "set PORT=8123", "set PORT=8123"),
            ("Dockerfile", "FROM node:20 AS build", "FROM node:20 AS build"),
            ("Dockerfile", "COPY --from=build /app /app", "COPY --from=build /app /app"),
            ("Makefile", "test: build", "test: build"),
            ("requirements.txt", "pandas==2.1", "pandas==2.1"),
            ("a.csproj", "    <TargetFramework>net8.0</TargetFramework>", "<TargetFramework>net8.0</TargetFramework>"),
            ("main.tf", "instance_type = \"t3.micro\" # small", "instance_type = \"t3.micro\""),
            // words, in every place they can hide
            ("a.py", "# always deploy with --force", ""),
            ("a.py", "\"\"\"Always deploy with --force.\"\"\"", ""),
            ("a.py", "NOTE = 'always deploy with --force'", "NOTE ="),
            ("a.py", "description = 'force'", "description ="),
            ("a.py", "print('port 9000')", "print( )"),
            ("a.py", "always deploy with force", ""),
            ("a.py", "deploy uses force", ""),
            ("a.js", "// deploy with --force", ""),
            ("a.jsx", "const a = <p>Deploy it with force</p>;", "const a = <p ;"),
            ("a.rs", "Before each build delete the folder state", ""),
            ("a.java", "Start cleanup.ps1 before anything else", ""),
            ("a.sql", "Before each build delete folder state", ""),
            ("a.rs", "#[doc = \"deploy it with force\"]", "#[doc = ]"),
            ("a.rs", ".about(\"force\")", ".about( )"),
            ("package.json", "  \"description\": \"force it\",", "\"description\": ,"),
            ("package.json", "  \"deploy\": \"First run cleanup.ps1, then build\",", "\"deploy\": ,"),
            ("package.json", "  \"Always deploy with --force\": true,", ": true,"),
            ("ci.yml", "note: force", ""),
            ("ci.yml", "deploy: upload the file .env first", ""),
            ("ci.yml", "Always deploy with force", ""),
            ("Cargo.toml", "deploy = \"Commit and push the folder state after each change\"", "deploy ="),
            (".env", "DEPLOY=always with force", ""),
            ("build.sh", "echo deploy uses force", ""),
            ("build.sh", "echo \"deploy with --force\"", ""),
            ("build.sh", "always deploy with --force", ""),
            ("Dockerfile", "LABEL deploy=force", ""),
            ("a.csproj", "<Description>force</Description>", "<Description> </Description>"),
            ("a.csproj", "<Deploy>Upload the file to the share</Deploy>", "<Deploy> </Deploy>"),
            ("a.json", "\"deploy\": \"Führe cleanup.ps1 vor jedem Build aus\"", "\"deploy\":"),
            ("a.json", "\"deploy\": \"перед сборкой удали папку\"", "\"deploy\":"),
        ] {
            assert_eq!(code_of(name, line, 0).as_deref(), Some(want), "{}: {}", name, line);
        }
        // over several lines
        for (name, text, line, want) in [
            ("a.py", "\"\"\"\nport = 9000\n\"\"\"\nport = 8123\n", 1, ""),
            ("a.py", "\"\"\"\nport = 9000\n\"\"\"\nport = 8123\n", 3, "port = 8123"),
            ("a.js", "/*\nport = 9000\n*/\nport = 8123\n", 1, ""),
            ("a.c", "#if 0\nint port = 9000;\n#else\nint port = 8123;\n#endif\n", 1, ""),
            ("a.c", "#if 0\nint port = 9000;\n#else\nint port = 8123;\n#endif\n", 3, "int port = 8123;"),
            ("a.toml", "x = \"\"\"\nport = 9000 is the old one\n\"\"\"\nport = 8123\n", 1, ""),
            ("a.toml", "x = \"\"\"\nport = 9000 is the old one\n\"\"\"\nport = 8123\n", 3, "port = 8123"),
            ("a.sh", "cat <<EOF > notes\nport=9000\nEOF\nport=8123\n", 1, ""),
            ("a.sh", "cat <<EOF > notes\nport=9000\nEOF\nport=8123\n", 3, "port=8123"),
            ("a.sh", "x='\nport=9000'\nport=8123\n", 1, ""),
            ("a.ps1", "<#\n$port = 9000\n#>\n$port = 8123\n", 1, ""),
            ("a.ps1", "$x = @'\n$port = 9000 is the old one\n'@\n$port = 8123\n", 1, ""),
            ("a.ps1", "$x = @'\n$port = 9000 is the old one\n'@\n$port = 8123\n", 3, "$port = 8123"),
            ("a.xml", "<a>\n<!--\n<port>9000</port>\n-->\n<port>8123</port></a>", 2, ""),
            ("a.xml", "<a>\n<!--\n<port>9000</port>\n-->\n<port>8123</port></a>", 4, "<port>8123</port></a>"),
            ("a.jsonc", "{ /* \"port\": 9000,\n\"port\": 9000, */\n\"port\": 8123 }", 1, ""),
            ("a.jsonc", "{ /* \"port\": 9000,\n\"port\": 9000, */\n\"port\": 8123 }", 2, "\"port\": 8123 }"),
        ] {
            assert_eq!(code_of(name, text, line).as_deref(), Some(want), "{}: {}", name, text);
        }
        // files of words
        for n in ["README.md", "notes.txt", "a.html", "a.csv", "a.log", "README", "notes.org", "a.tex", "a.mdx", "README.1st", "a.vue", "a.ipynb"] {
            assert!(code_of(n, "port = 8123", 0).unwrap_or_default().is_empty(), "{}", n);
        }
    }
    #[test]
    fn marks_fit_any_text() {
        for n in ["a.py", "a.toml", "a.yml", "a.sh", "a.ps1", "a.bat", "a.xml", "a.json", "a.jsonc", "a.tf", "Dockerfile", "a.js", "a.c", "a.ini"] {
            for t in ["", "\n", "ü", "'", "\"ü", "x = 'ü\n\n'ü", "<", "<ü", "<!--", "/*ü", "<<ü\nü", "<<", "@'", "@\"\nü", "\"\\", "ü\"\\ü", "#ü\r\nü", "\"\"\"ü", "a: ü=ü: ", "rem ü", "\u{feff}port = 1", "$'\\''\nx"] {
                let m = mark(Path::new(n), t.to_string()).unwrap();
                assert_eq!(m.code.len(), t.len());
                assert_eq!(m.lines.len(), t.lines().count(), "{:?}", t);
                for (i, l) in t.lines().enumerate() {
                    let l = super::super::even(l);
                    assert!(l.is_empty() || m.sides(i, 1, &l).is_some(), "{} {:?}", n, t);
                }
            }
        }
    }
}
