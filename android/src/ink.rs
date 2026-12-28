// What the words of a piece of code are, so that it can be shown in the colours of the owner's look: words of the language, text in
// quotes, numbers, notes for the reader. For the phone and the PC's window alike. It reads the text once from its start and knows no
// grammar; what it does not know stays plain, and a language it does not know has no colours at all.
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ink {
    /// a word of the language, a command, a key, a tag
    Word,
    /// in quotes
    Text,
    /// also true, false and nothing
    Number,
    /// a comment
    Note,
}

/// a longer text stays plain: it is laid out again for every picture
const MOST: usize = 60_000;
const NOTHING: &str = " true false null none nil undefined nan ";

#[derive(Default)]
struct Tongue {
    /// each with a blank on both sides
    words: &'static str,
    any_case: bool,
    /// a note to the end of the line
    line: &'static [&'static str],
    /// ... only after a blank ("a#b" is a name)
    after_blank: bool,
    block: Option<(&'static str, &'static str)>,
    quotes: &'static str,
    /// quotes that go over several lines
    long: &'static [&'static str],
    /// a backslash is a letter like any other
    raw: bool,
    /// what makes the name before it a key
    key: Option<u8>,
    /// 'a is no text (Rust)
    life: bool,
    /// lines of commands: the first word of each is one
    commands: bool,
    /// [a section] and #include
    heads: &'static [u8],
}

const C: &str = " alignas auto bool break case catch char class const constexpr continue default delete do double else enum explicit extern final float for friend goto if inline int long mutable namespace new noexcept nullptr operator override private protected public register return short signed sizeof static struct switch template this throw try typedef typename union unsigned using virtual void volatile while ";
const JAVA: &str = " abstract as async await base bool boolean break byte case catch char class companion const constructor continue data decimal default delegate do double else enum event extends extern final finally float for foreach fun get global if implements import in init inner instanceof int interface internal is lateinit let lock long module namespace native new object open operator out override package params partial private protected public readonly record ref return sealed set short static string struct super suspend switch synchronized this throw throws transient try typealias typeof uint ulong using val var vararg virtual void volatile when where while yield ";
const JS: &str = " abstract any as async await boolean break case catch class const continue debugger declare default delete do else enum export extends finally for from function get if implements import in infer instanceof interface is keyof let namespace never new number of private protected public readonly return satisfies set static string super switch this throw try type typeof unknown var void while yield ";
const RUST: &str = " as async await box break const continue crate dyn else enum extern fn for if impl in let loop match mod move mut pub ref return self static struct super trait type union unsafe use where while bool char f32 f64 i8 i16 i32 i64 i128 isize str u8 u16 u32 u64 u128 usize String Vec Option Result Self Some Ok Err Box ";
const PYTHON: &str = " and as assert async await break case class continue def del elif else except finally for from global if import in is lambda match nonlocal not or pass raise return self try while with yield ";
const GO: &str = " any bool break byte case chan const continue default defer else error fallthrough float32 float64 for func go goto if import int int32 int64 interface make map new package range return rune select string struct switch type uint var ";
const SWIFT: &str = " actor any as associatedtype async await break case catch class continue default defer deinit do else enum extension fallthrough fileprivate final for func guard if import in init inout internal is lazy let mutating open operator override private protocol public repeat rethrows return self some static struct subscript super switch throw throws try typealias unowned var weak where while ";
const PHP: &str = " abstract array as break case catch class clone const continue declare default do echo else elseif extends final finally fn for foreach function global if implements include include_once instanceof interface match namespace new print private protected public readonly require require_once return static switch throw trait try use var while yield ";
const RUBY: &str = " alias and begin break case class def do else elsif end ensure for if in module next not or raise redo require rescue retry return self super then unless until when while yield ";
const LUA: &str = " and break do else elseif end for function goto if in local not or repeat return then until while ";
const SQL: &str = " add all alter and as asc begin between by case check column commit constraint create cross default delete desc distinct drop else end exists foreign from full group having if in index inner insert into is join key left like limit not offset on or order outer primary references returning right rollback select set table then union unique update using values view when where with integer int bigint text varchar char boolean date timestamp numeric real blob ";
/// after these a command follows
const SHELL: &str = " if then else elif do while until ! time sudo exec foreach try catch finally function in ";
const SHELL_ALONE: &str = " fi done esac case for select return break continue export local set unset echo exit end param begin process ";

fn tongue(name: &str) -> Option<Tongue> {
    let n = name.trim().split([' ', ',', '{', ':']).next().unwrap_or("").to_ascii_lowercase();
    let slashes = Tongue { line: &["//"], block: Some(("/*", "*/")), quotes: "\"'", ..Default::default() };
    Some(match n.as_str() {
        "rust" | "rs" => Tongue { words: RUST, quotes: "\"", life: true, ..slashes },
        "c" | "h" | "cpp" | "c++" | "cc" | "cxx" | "hpp" | "hlsl" | "glsl" | "wgsl" | "arduino" | "ino" => Tongue { words: C, heads: b"#", ..slashes },
        "java" | "kotlin" | "kt" | "kts" | "groovy" | "gradle" | "csharp" | "cs" | "c#" | "dart" | "scala" => Tongue { words: JAVA, long: &["\"\"\""], heads: b"#", ..slashes },
        "javascript" | "js" | "mjs" | "cjs" | "jsx" | "typescript" | "ts" | "tsx" => Tongue { words: JS, long: &["`"], ..slashes },
        "go" | "golang" => Tongue { words: GO, long: &["`"], ..slashes },
        "swift" => Tongue { words: SWIFT, quotes: "\"", long: &["\"\"\""], ..slashes },
        "php" => Tongue { words: PHP, line: &["//", "#"], ..slashes },
        "python" | "py" | "python3" => Tongue { words: PYTHON, line: &["#"], quotes: "\"'", long: &["\"\"\"", "'''"], ..Default::default() },
        "ruby" | "rb" => Tongue { words: RUBY, line: &["#"], after_blank: true, quotes: "\"'", ..Default::default() },
        "lua" => Tongue { words: LUA, line: &["--"], block: Some(("--[[", "]]")), quotes: "\"'", ..Default::default() },
        "sql" | "sqlite" | "postgresql" | "postgres" | "mysql" => Tongue { words: SQL, any_case: true, line: &["--"], block: Some(("/*", "*/")), quotes: "'\"", raw: true, ..Default::default() },
        "bash" | "sh" | "shell" | "zsh" | "console" | "terminal" | "shellsession" => Tongue { commands: true, line: &["#"], after_blank: true, quotes: "\"'", ..Default::default() },
        "powershell" | "ps1" | "ps" | "pwsh" => Tongue { commands: true, any_case: true, line: &["#"], after_blank: true, block: Some(("<#", "#>")), quotes: "\"'", raw: true, ..Default::default() },
        "bat" | "cmd" | "batch" => Tongue { commands: true, any_case: true, line: &["::", "rem ", "REM "], after_blank: true, quotes: "\"", raw: true, ..Default::default() },
        "dockerfile" | "docker" | "makefile" | "make" => Tongue { commands: true, line: &["#"], after_blank: true, quotes: "\"'", ..Default::default() },
        "json" | "jsonc" | "json5" | "jsonl" => Tongue { key: Some(b':'), ..slashes },
        "yaml" | "yml" => Tongue { key: Some(b':'), line: &["#"], after_blank: true, quotes: "\"'", ..Default::default() },
        "toml" | "ini" | "conf" | "cfg" | "properties" | "env" | "dotenv" => Tongue { key: Some(b'='), line: &["#", ";"], after_blank: true, quotes: "\"'", heads: b"[", raw: n != "toml", ..Default::default() },
        "css" | "scss" | "less" => Tongue { key: Some(b':'), block: Some(("/*", "*/")), quotes: "\"'", heads: b"@", ..Default::default() },
        _ => return None,
    })
}
/// the language of a file by the end of its name; "" where there is none
pub fn of_file(path: &str) -> &str {
    let e = path.rsplit(['/', '\\']).next().and_then(|n| n.rsplit_once('.')).map(|x| x.1).unwrap_or("");
    if tongue(e).is_some() || marked_up(e) { e } else { "" }
}
fn marked_up(name: &str) -> bool {
    ["html", "htm", "xml", "svg", "vue", "xaml", "xhtml", "plist"].contains(&name.trim().to_ascii_lowercase().as_str())
}

/// the coloured parts of `code`, in order; what lies between them is plain. `name`: what stands behind the three marks before it
pub fn inks(name: &str, code: &str) -> Vec<(Range<usize>, Ink)> {
    if code.len() > MOST {
        return vec![];
    }
    if marked_up(name) {
        return tags(code);
    }
    let Some(t) = tongue(name) else { return vec![] };
    let b = code.as_bytes();
    let mut out: Vec<(Range<usize>, Ink)> = vec![];
    let find = |from: usize, what: &str| code.as_bytes()[from.min(b.len())..].windows(what.len()).position(|w| w == what.as_bytes()).map(|x| from + x + what.len()).unwrap_or(b.len());
    let eol = |from: usize| b[from..].iter().position(|c| *c == b'\n').map(|x| from + x).unwrap_or(b.len());
    let letter = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80;
    // a name goes on over a hyphen where a hyphen is no minus
    let dash = t.commands || t.key.is_some();
    // the next word is a command
    let mut fresh = true;
    let mut i = 0;
    while i < b.len() {
        let (c, before) = (b[i], if i == 0 { b'\n' } else { b[i - 1] });
        let has = |m: &&str| b[i..].starts_with(m.as_bytes());
        if let Some((_, z)) = t.block.filter(|(a, _)| has(a)) {
            let e = find(i + 2, z);
            out.push((i..e, Ink::Note));
            i = e;
            continue;
        }
        if t.line.iter().any(has) && (!t.after_blank || before.is_ascii_whitespace() || before == b';') {
            let e = eol(i);
            out.push((i..e, Ink::Note));
            i = e;
            continue;
        }
        if let Some(q) = t.long.iter().copied().find(|q| has(q)) {
            let e = find(i + q.len(), q);
            out.push((i..e, Ink::Text));
            (i, fresh) = (e, false);
            continue;
        }
        if t.life && c == b'\'' {
            // 'x' and '\n', but not 'a
            let n = if b.get(i + 1) == Some(&b'\\') { b[i + 2..].iter().take(12).skip(1).position(|x| *x == b'\'').map(|x| x + 4) } else { code[i + 1..].chars().next().map(|x| x.len_utf8() + 2).filter(|n| b.get(i + n - 1) == Some(&b'\'')) };
            if let Some(n) = n {
                out.push((i..i + n, Ink::Text));
            }
            i += n.unwrap_or(1);
            continue;
        }
        if t.quotes.as_bytes().contains(&c) {
            // (an apostrophe within a word is none)
            if c == b'\'' && letter(before) && t.commands {
                i += 1;
                continue;
            }
            let mut e = i + 1;
            while e < b.len() && b[e] != c && b[e] != b'\n' {
                e += if b[e] == b'\\' && !t.raw { 2 } else { 1 };
            }
            // (a letter of several bytes is never cut: what ends a text is one byte, but a backslash may stand before such a letter)
            e = if b.get(e) == Some(&c) { e + 1 } else { e.min(b.len()) };
            while !code.is_char_boundary(e) {
                e += 1;
            }
            out.push((i..e, if key(&t, b, e) { Ink::Word } else { Ink::Text }));
            (i, fresh) = (e, false);
            continue;
        }
        let first = b[..i].iter().rev().take_while(|x| **x != b'\n').all(|x| x.is_ascii_whitespace());
        if t.heads.contains(&c) && first {
            let e = if c == b'[' { (i..eol(i)).rfind(|k| b[*k] == b']').map(|k| k + 1).unwrap_or(i + 1) } else { i + 1 + b[i + 1..].iter().take_while(|x| letter(**x) || **x == b'-').count() };
            if e > i + 1 {
                out.push((i..e, Ink::Word));
            }
            i = e;
            continue;
        }
        if t.commands {
            // ("2>&1" and "&> file" lead a way and end nothing)
            let leads = c == b'&' && (before == b'>' || b.get(i + 1) == Some(&b'>'));
            if leads {
                i += 1 + b[i + 1..].iter().take_while(|x| x.is_ascii_digit() || **x == b'>').count();
                continue;
            }
            if c == b'\n' || matches!(c, b';' | b'|' | b'&' | b'(' | b'{') {
                // (a line that goes on)
                fresh = c != b'\n' || before != b'\\' && before != b'`' && before != b'^';
                i += 1;
                continue;
            }
            if fresh && !c.is_ascii_whitespace() {
                let e = i + b[i..].iter().take_while(|x| !x.is_ascii_whitespace() && !matches!(**x, b';' | b'|' | b'&' | b'(' | b')' | b'"' | b'\'')).count();
                let e = e.max(i + 1);
                let w = &code[i..(e..).find(|e| code.is_char_boundary(*e)).unwrap_or(b.len())];
                let low = format!(" {} ", if t.any_case { w.to_ascii_lowercase() } else { w.to_string() });
                // a prompt, a value that is set before the command
                if !matches!(w, "$" | ">" | "%" | "}" | ")") {
                    let name = w.bytes().next().is_some_and(|x| letter(x) || matches!(x, b'.' | b'/' | b'~' | b'!' | b'@')) && !w.contains('=');
                    if name {
                        out.push((i..i + w.len(), Ink::Word));
                    }
                    fresh = SHELL.contains(&low) || w.contains('=') && !w.starts_with(['$', '=']);
                    if SHELL_ALONE.contains(&low) {
                        fresh = false;
                    }
                }
                i += w.len();
                continue;
            }
        }
        if c.is_ascii_digit() && !letter(before) {
            let mut e = i;
            while e < b.len() && (letter(b[e]) || b[e] == b'.' && b.get(e + 1).is_some_and(u8::is_ascii_digit)) {
                e += 1;
            }
            // (in a line of commands a number is mostly a part of something)
            let part = t.commands && (b.get(e).is_some_and(|x| !x.is_ascii_whitespace() && !matches!(x, b';' | b')' | b'|')) || !before.is_ascii_whitespace() && before != b'=');
            if !part {
                out.push((i..e, Ink::Number));
            }
            i = e;
            continue;
        }
        if letter(c) {
            let e = i + b[i..].iter().take_while(|x| letter(**x) || dash && **x == b'-').count();
            let w = &code[i..e];
            let part = matches!(before, b'.' | b'$' | b'@' | b'-' | b'/' | b'\\') || letter(before);
            let low = format!(" {} ", w.to_ascii_lowercase());
            if !part && !t.commands && NOTHING.contains(&low) {
                out.push((i..e, Ink::Number));
            } else if key(&t, b, e) && (first || t.key == Some(b':')) || !part && t.words.contains(&if t.any_case { low } else { format!(" {} ", w) }) {
                out.push((i..e, Ink::Word));
            }
            i = e;
            continue;
        }
        i += 1;
    }
    out
}
/// is what ends at `e` a key: `name: `, `name = `
fn key(t: &Tongue, b: &[u8], e: usize) -> bool {
    let Some(k) = t.key else { return false };
    let n = b[e.min(b.len())..].iter().take_while(|x| matches!(x, b' ' | b'\t')).count();
    // ("https://" and "a:hover" are none)
    b.get(e + n) == Some(&k) && (k == b'=' || b.get(e + n + 1).is_none_or(|x| x.is_ascii_whitespace() || matches!(x, b'"' | b'{' | b'[') || x.is_ascii_digit()))
}
/// <tags>, what stands in quotes in them, and notes
fn tags(code: &str) -> Vec<(Range<usize>, Ink)> {
    let (b, mut out, mut i, mut within) = (code.as_bytes(), vec![], 0, false);
    while i < b.len() {
        if b[i..].starts_with(b"<!--") {
            let e = code[i..].find("-->").map(|x| i + x + 3).unwrap_or(b.len());
            out.push((i..e, Ink::Note));
            i = e;
        } else if b[i] == b'<' && b.get(i + 1).is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, b'/' | b'!' | b'?')) {
            let e = i + 1 + b[i + 1..].iter().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'/' | b'!' | b'?' | b'-' | b':' | b'.')).count();
            out.push((i + 1..e, Ink::Word));
            (i, within) = (e, true);
        } else if within && b[i] == b'>' {
            (i, within) = (i + 1, false);
        } else if within && matches!(b[i], b'"' | b'\'') {
            let e = b[i + 1..].iter().position(|c| *c == b[i]).map(|x| i + x + 2).unwrap_or(b.len());
            out.push((i..e, Ink::Text));
            i = e;
        } else {
            i += 1;
        }
    }
    out
}

/// the whole of `code` in pieces, each with its ink
pub fn pieces(name: &str, code: &str) -> Vec<(Range<usize>, Option<Ink>)> {
    let (mut out, mut at) = (vec![], 0);
    for (r, k) in inks(name, code) {
        if r.start > at {
            out.push((at..r.start, None));
        }
        at = r.end;
        out.push((r, Some(k)));
    }
    if at < code.len() {
        out.push((at..code.len(), None));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// the coloured parts as "W:let T:"a" N:5 C:// x"
    fn seen(name: &str, code: &str) -> String {
        let l = inks(name, code).into_iter().map(|(r, k)| format!("{}:{}", match k { Ink::Word => "W", Ink::Text => "T", Ink::Number => "N", Ink::Note => "C" }, &code[r]));
        l.collect::<Vec<_>>().join(" ")
    }
    #[test]
    fn code_has_its_colours() {
        for (name, code, want) in [
            ("rust", "let x: &'a str = \"a \\\" b\"; // it's\nlet c = '\\'' ; 'z'", "W:let W:str T:\"a \\\" b\" C:// it's W:let T:'\\'' T:'z'"),
            ("rs", "for i in 0..10 { a.type_of(1.5f32) } /* two\nlines */", "W:for W:in N:0 N:10 N:1.5f32 C:/* two\nlines */"),
            ("js", "const a = `one\ntwo`; obj.default = null // done", "W:const T:`one\ntwo` N:null C:// done"),
            ("python", "def f(x):\n    \"\"\"what\n    it does\"\"\"\n    return None  # no", "W:def T:\"\"\"what\n    it does\"\"\" W:return N:None C:# no"),
            ("kotlin", "class A : B() { val n = 3 }", "W:class W:val N:3"),
            ("sql", "SELECT name FROM t WHERE id = 5 -- all", "W:SELECT W:FROM W:WHERE N:5 C:-- all"),
            ("json", "{\"a\": \"b\", \"n\": 12, \"t\": true}", "W:\"a\" T:\"b\" W:\"n\" N:12 W:\"t\" N:true"),
            ("yaml", "name: web # the site\nurl: https://a.b/c#d\n- port: 80", "W:name C:# the site W:url W:port N:80"),
            ("toml", "[package]\nname = \"x\"\n", "W:[package] W:name T:\"x\""),
            ("css", "a:hover { color: red; margin: 12px } /* x */", "W:color W:margin N:12px C:/* x */"),
            ("bash", "$ cd app && ./gradlew build # now\nA=1 make -j 8 \\\n  all", "W:cd W:./gradlew C:# now W:make N:8"),
            // (the owner's card of 26 Dec 2026, which was all of one colour)
            ("bash", "export PATH=\"$(cygpath -u \"$X\")/bin:$PATH\" && cd /d/a && cargo test 2>&1 | tail -35", "W:export T:\"$(cygpath -u \" T:\")/bin:$PATH\" W:cd W:cargo W:tail"),
            ("bash", "if true; then echo \"it's done\"; fi", "W:if W:true W:then W:echo T:\"it's done\" W:fi"),
            ("powershell", "Get-ChildItem -Path 'D:\\a\\' | Where-Object { $_.Length -gt 5 }", "W:Get-ChildItem T:'D:\\a\\' W:Where-Object N:5"),
            ("html", "<p class=\"a\">It's <b>5</b></p><!-- x -->", "W:p T:\"a\" W:b W:/b W:/p C:<!-- x -->"),
            ("c", "#include <a.h>\nint main() { return 0; }", "W:#include W:int W:return N:0"),
        ] {
            assert_eq!(seen(name, code), want, "{}: {}", name, code);
        }
        assert_eq!(["a/b.rs", "C:\\x\\Cargo.toml", "x.html", "LICENSE", "a.b/c", "notes.txt"].map(of_file), ["rs", "toml", "html", "", "", ""]);
        // no language, or one it does not know
        for name in ["", "text", "output", "brainfuck"] {
            assert_eq!(seen(name, "let x = \"5\" // 5"), "", "{}", name);
        }
    }
    /// nothing is lost, nothing is there twice, and letters of several bytes and texts that end in the middle do no harm
    #[test]
    fn every_letter_of_the_code_is_there_once() {
        let bits = ["let ", "\"", "'", "\\", "\n", "# ", "//", "/*", "*/", "\u{e4}", "\u{1F389}", "`", "\"\"\"", "5", ".", "<a ", ">", "<!--", "[", "]", "=", ": ", "$", "x", "-", " ", "{", "'a'", "'\\n'", "@", "|"];
        let mut n = 7u32;
        for name in ["rust", "js", "python", "c", "java", "sql", "bash", "powershell", "bat", "json", "yaml", "toml", "css", "html", "lua", "php", "go", "ruby", "text"] {
            for _ in 0..400 {
                let mut code = String::new();
                for _ in 0..14 {
                    n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    code.push_str(bits[(n >> 16) as usize % bits.len()]);
                }
                let l = pieces(name, &code);
                assert_eq!(l.iter().map(|(r, _)| &code[r.clone()]).collect::<String>(), code, "{}", name);
                assert!(l.iter().all(|(r, _)| !r.is_empty()), "{} {:?}", name, code);
            }
        }
    }
}
