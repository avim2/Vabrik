// Whose output says something about the project: commands of a list, that work on this PC and in the project's folder. Tests, builds, git
// on what lies here, lists of files; and commands that show a file, whose lines are then looked up in that file (known.rs). All else is
// "seen in the output of ...": a command can fetch a page, ask another PC, or run a script that does, and no list of forbidden ones knows
// them all. Every part of a command line has to be on the list, and one with $(...), blocks or variables in it is not.
use super::super::*;

/// what the output of a command line can be
#[derive(Default, Debug, PartialEq)]
pub struct Shown {
    /// it shows lines of these files
    pub files: Vec<PathBuf>,
    /// ... or of files that it does not name one by one
    pub loose: bool,
    /// tests, builds, git, lists of files
    pub work: bool,
}

/// the parts of a command line (each: its words, and whether it reads what the one before put out), or None if there is more to it
#[allow(unused_assignments)]
fn split(cmd: &str) -> Option<Vec<(Vec<String>, bool)>> {
    let c: Vec<char> = cmd.replace("\\\r\n", " ").replace("\\\n", " ").chars().collect();
    let (mut parts, mut words, mut w, mut open, mut piped) = (vec![], vec![], String::new(), false, false);
    let mut i = 0;
    // a redirection: the word after it is a file that is written
    let mut into = false;
    macro_rules! word {
        () => {
            if open {
                let t = std::mem::take(&mut w);
                if !std::mem::take(&mut into) {
                    words.push(t);
                }
                open = false;
            }
        };
    }
    macro_rules! part {
        ($next:expr) => {
            word!();
            if into {
                return None;
            }
            if !words.is_empty() {
                parts.push((std::mem::take(&mut words), piped));
            } else if $next {
                return None;
            }
            piped = $next;
        };
    }
    while i < c.len() {
        let next = c.get(i + 1).copied().unwrap_or(' ');
        match c[i] {
            '\'' => {
                open = true;
                i += 1;
                while *c.get(i)? != '\'' {
                    w.push(c[i]);
                    i += 1;
                }
            }
            '"' => {
                open = true;
                i += 1;
                while *c.get(i)? != '"' {
                    if c[i] == '`' || c[i] == '$' {
                        return None;
                    }
                    if c[i] == '\\' && c.get(i + 1) == Some(&'"') {
                        i += 1;
                    }
                    w.push(c[i]);
                    i += 1;
                }
            }
            '`' | '(' | ')' | '{' | '}' | '<' => return None,
            // ($env:NAME = 'x', 2>$null)
            '$' if !(into || (w.is_empty() && !open && c[i..].starts_with(&['$', 'e', 'n', 'v', ':']) && words.is_empty())) => return None,
            '#' if !open => {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            '>' => {
                // (2>&1, *>, 1>>)
                if w.chars().all(|d| d.is_ascii_digit() || d == '*') {
                    w.clear();
                    open = false;
                }
                word!();
                if into {
                    return None;
                }
                i += (next == '>') as usize;
                if c.get(i + 1) == Some(&'&') {
                    i += 2;
                    if !c.get(i).is_some_and(|d| d.is_ascii_digit()) {
                        return None;
                    }
                } else {
                    into = true;
                }
            }
            '&' if next == '&' => {
                part!(false);
                i += 1;
            }
            '&' => return None,
            '|' if next == '|' => {
                part!(false);
                i += 1;
            }
            '|' => {
                part!(true);
            }
            ';' | '\n' => {
                part!(false);
            }
            d if d.is_whitespace() => {
                word!();
            }
            d => {
                open = true;
                w.push(d);
            }
        }
        i += 1;
    }
    part!(false);
    Some(parts)
}

/// programs that may be asked for their version
const TOOLS: [&str; 70] = [
    "cargo", "rustc", "rustup", "npm", "npx", "pnpm", "yarn", "bun", "node", "deno", "python", "python3", "py", "pip", "pip3", "uv", "pytest", "tox", "nox", "ruff", "mypy", "flake8", "pylint", "black", "isort", "tsc", "jest", "vitest", "eslint", "prettier", "mocha", "phpunit", "phpstan", "rspec", "rubocop", "ctest", "ninja", "msbuild", "gcc", "g++", "clang", "clang++", "cl", "javac", "java", "kotlinc",
    "golangci-lint", "luacheck", "shellcheck", "biome", "go", "dotnet", "mvn", "mvnw", "gradle", "gradlew", "make", "nmake", "just", "cmake", "bundle", "rake", "composer", "php", "ruby", "swift", "zig", "flutter", "dart", "git",
];
/// what a program may be given: its names, its orders (the first word; "" for none in particular), and its flags. A flag that is not here
/// means that the output is not taken as proven: `git branch` names branches, `git branch -v` shows what somebody wrote with a commit.
/// -x: alone; -x=: with a value, in the same word or the next; -x?: with one in the same word or none; -#: a number (head -5); -x@: the
/// value is a file that is read; -x*: it is what is looked for
type Row = (&'static str, &'static str, &'static str);
/// they show a file, or pick from what comes in
const READERS: [Row; 9] = [
    ("cat type gc get-content", "", "-n -A -b -s -v -e -t -E -T --number -path@ -literalpath@ -raw -totalcount= -tail= -head= -first= -last= -encoding= -readcount="),
    ("head tail", "", "-n= -c= -q -v --lines= --bytes= -#"),
    ("less more nl bat", "", "-n -N -S -R -p -A -b= --plain --number --style= --color= --paging= -r= --line-range= -l= --language= --decorations= -#"),
    ("sed", "", "-n -E -r"),
    ("grep egrep fgrep", "", "-n -i -v -w -x -r -R -E -F -G -P -o -c -l -L -H -h -s -a -I -q -A= -B= -C= -m= -e* --regexp* --include= --exclude= --exclude-dir= --color? --line-number --ignore-case --recursive --count --files-with-matches --only-matching --no-filename --with-filename --text --extended-regexp --fixed-strings --perl-regexp --word-regexp --invert-match --max-count= --context= --after-context= --before-context= -#"),
    ("rg", "", "-n -i -v -w -x -F -o -c -l -S -s -u -H -I -p -P -U -N -q -a -L -A= -B= -C= -g= -t= -T= -m= -e* --regexp* --glob= --iglob= --type= --hidden --no-ignore --no-heading --heading --no-filename --with-filename --line-number --no-line-number --color= --files --files-with-matches --count --smart-case --ignore-case --fixed-strings --only-matching --word-regexp --max-count= --context= --max-depth= --sort= --multiline --pcre2 --column --vimgrep"),
    ("findstr", "", "/n /i /s /r /l /x /v /b /e /m /c*"),
    ("select-string sls", "", "-pattern* -path@ -literalpath@ -simplematch -casesensitive -context= -allmatches -notmatch -list -quiet -raw -encoding= -include= -exclude="),
    ("sort uniq cut", "", "-r -n -u -h -V -f= -b= -g -s= -c= -k= -t= -d= -i -w= --reverse --unique --numeric-sort --count --repeated --delimiter= --fields= --characters= --complement -descending -unique"),
];
/// PowerShell's own that pick from what comes in, and the columns of a list of files that they may name (one of all of them also shows
/// what the maker of a program wrote into it)
const PICKS: Row = ("select-object select sort-object measure-object measure format-table ft format-list fl out-string out-null out-host out-file tee tee-object", "",
    "-a -first= -last= -skip= -index= -unique -expandproperty@ -property@ -line -word -character -autosize -wrap -hidetableheaders -width= -stream -filepath= -encoding= -append -descending -force -noclobber --append");
const COLUMNS: [&str; 19] = ["name", "fullname", "length", "mode", "lastwritetime", "creationtime", "extension", "directory", "directoryname", "basename", "count", "lines", "words", "characters", "psiscontainer", "exists", "source", "version", "commandtype"];

const JS: &str = "-s --silent --if-present -w= --workspace= --workspaces --no-install -y --yes --no --offline --noEmit -b --build --force -p= --project= --skipLibCheck --incremental --pretty? --strict --watch? --watchAll? --run --ci --coverage? --passWithNoTests --runInBand -i --bail? -t= --testNamePattern= --testPathPattern= --reporter= --reporters= --config= --max-warnings= --ext= --quiet --cache --fix --check -c? -l --list-different --mode= --grep= -g= --verbose --maxWorkers= --shard= --timeout= --retries= --workers= --headed --browser= --spec= -u --no-cache --filter= -r --recursive --parallel --listTests --color --no-color --detectOpenHandles --forceExit";
const TESTERS: &str = "-q -v -s -x -k= -m= -n= -r= -W= -p= -j= -C= -R= -N -V --maxfail= --lf --ff --last-failed --failed-first --sw --nf --tb= --cov? --cov-report= --cov-config= --no-cov --no-header --no-summary --durations= --timeout= --strict --strict-markers --strict-config --check --check-only --fix --quiet --verbose --select= --ignore= --extend-select= --extend-ignore= --exclude= --config= --config-file= --output-on-failure --parallel? --target= --test-dir= --build-config= --ignore-missing-imports --no-error-summary --pretty --no-pretty --line-length= --max-line-length= --disable= --enable= --jobs= --rootdir= --import-mode= --color= --no-color --cache-clear --cache-dir= --no-cache --statistics --count --max-complexity= --show-error-codes --namespace-packages --explicit-package-bases --buffer -b -f --testsuite= --filter= --testdox --stop-on-failure --memory-limit= --level=";
const CARGO: &str = "-j= --jobs= -r --release -p= --package= --workspace --all --lib --bins --bin= --tests --test= --examples --example= --benches --bench= --all-targets --doc -F= --features= --all-features --no-default-features --target= --target-dir= --profile= --manifest-path= --exclude= --offline --locked --frozen -q --quiet -v --verbose --color= --message-format= --no-run --no-fail-fast --keep-going --no-deps --nocapture --no-capture --ignored --include-ignored --exact --skip= --test-threads= --show-output --list --fix --allow-dirty -D= -W= -A= -E= --retries=";
const DOTNET: &str = "-c= --configuration= -v= --verbosity= --no-build --no-restore --nologo -nologo --filter= -f= --framework= -r= --runtime= -o= --output= --logger= -p= -m -t= --verify-no-changes --info --list-sdks --list-runtimes";
/// what they put out says something about the project
const WORKERS: [Row; 57] = [
    ("ls dir gci get-childitem", "", "-l -a -A -h -R -1 -t -r -S -F -d -G -i -s -p -n -o -g -X -c -u -U --color? --all --almost-all --recursive --human-readable --group-directories-first --full-time --sort= --time= --time-style= -recurse -rec -file -directory -name -force -filter= -include= -exclude= -depth= -path= -literalpath= -erroraction= -ea= /b /s /a /o /ad /a-d /q"),
    ("tree", "", "/f /a -a -d -f -L= -I= -P= --dirsfirst --gitignore --noreport"),
    ("du", "", "-a -h -s -k -m -b -c -x -d= --max-depth= --apparent-size"),
    ("wc", "", "-l -w -c -m -L --lines --words --bytes --chars --max-line-length"),
    ("stat", "", "-L -t -f"),
    ("where which get-command", "", "-a -all -name= -commandtype="),
    ("test-path get-item pwd get-location", "", "-path= -literalpath= -pathtype= -force -P -L"),
    ("find", "", "-name= -iname= -path= -ipath= -type= -maxdepth= -mindepth= -size= -mtime= -mmin= -newer= -empty -not -o -or -a -and -print -prune -regex= -iregex= -ls -L -H -P -xdev -depth"),
    ("fd", "", "-e= --extension= -t= --type= -H --hidden -I --no-ignore -d= --max-depth= -a -p -g -E= --exclude= -s -i -u -l"),
    ("cargo", "test t build b check c clippy bench doc nextest", CARGO),
    ("cargo", "tree", "-p= --package= -i= --invert= -d --duplicates -e= --edges= --depth= --prefix= --target= -F= --features= --all-features --no-default-features --workspace --offline --locked --frozen -q --charset="),
    ("cargo", "pkgid", "-p= --package= --offline --locked --frozen"),
    // (with -l or --long it shows how the packages describe themselves)
    ("npm pnpm yarn bun", "ls list", "--depth= --all -a --prod --dev --omit= --include= --parseable -p --json --workspaces -w= --workspace="),
    ("npm pnpm yarn bun", "", JS),
    ("npx bunx", "tsc jest vitest eslint prettier mocha playwright cypress ava biome stylelint vue-tsc svelte-check", JS),
    ("tsc jest vitest eslint prettier mocha", "", JS),
    ("biome", "check lint ci", JS),
    ("node", "", "--test --check -c --test-reporter= --test-name-pattern= --test-only --test-concurrency= --experimental-test-coverage"),
    ("deno", "test check lint", "-A -q --quiet --allow-all --allow-read? --allow-write? --allow-net? --allow-env? --allow-run? --filter= --fail-fast? --parallel --no-check --coverage? --config="),
    // (their own flags stand before -m, those of the module after it)
    ("python python3 py", "", "-B -E -I -O -s -S -u -v -X= -W= -#"),
    ("pytest mypy flake8 pylint black isort phpunit phpstan ctest luacheck unittest compileall doctest", "", TESTERS),
    ("manage.py", "test check", TESTERS),
    ("ruff", "check format", TESTERS),
    ("golangci-lint", "run", TESTERS),
    ("tox nox", "", "-e= -s= -q -v -r -p= --parallel? -k="),
    ("rspec rubocop", "", "-f= --format= -t= --tag= -P= --pattern= --fail-fast? --order= --seed= -a -A --autocorrect --parallel --color --no-color -e="),
    ("ninja", "", "-C= -j= -k= -v --quiet"),
    ("msbuild", "", DOTNET),
    ("rustc javac kotlinc gcc g++ clang clang++ cl", "", "-o= -c -O -O0 -O1 -O2 -O3 -Os -g -Wall -Wextra -Werror -Wpedantic -pedantic -std= -I= -L= -l= -D= -U= -shared -fPIC -static -m64 -m32 -march= -W= -A= -C= --edition= --crate-type= --test --emit= --out-dir= --target= -d= -cp= -classpath= -Xlint -Xlint:all -include-runtime -pthread"),
    ("pip pip3", "list freeze check", "--user --format= --not-required --local -l --disable-pip-version-check --path="),
    ("go", "test build vet", "-v -race -run= -skip= -count= -short -timeout= -cover -coverprofile= -coverpkg= -covermode= -tags= -mod= -o= -bench= -benchmem -parallel= -p= -failfast -json"),
    ("go", "list", "-m -deps -test"),
    ("go", "env fmt", ""),
    ("dotnet", "test build msbuild format", DOTNET),
    ("dotnet", "", "--info --list-sdks --list-runtimes"),
    ("mvn mvnw gradle gradlew", "", "-q --quiet -i --info --stacktrace -x= --no-daemon --offline --console= -D= -P= -T= -pl= -am -B --batch-mode -o -U --tests= --parallel --continue --build-cache --rerun-tasks --warning-mode="),
    ("make nmake just", "", "-j= -C= -s -k -B -f= --silent --always-make --no-print-directory --jobs= --directory= --keep-going"),
    ("cmake", "", "--build= -S= -B= -G= -D= --config= -j= --parallel= --target= -t= --preset= --fresh -A= -T= --clean-first -v --verbose"),
    ("bundle", "exec", "-f= --format= -t= --tag= -P= --fail-fast? --parallel"),
    ("rake", "", "-s -q -j= -m --trace"),
    ("composer", "test validate", "--no-check-publish --strict --no-interaction -n"),
    ("php", "", "-l"),
    ("php", "artisan", "--filter= --parallel --testsuite= --stop-on-failure"),
    ("swift zig", "test build", "-c= --configuration= --filter= -D= --summary= --parallel -v --verbose"),
    ("flutter dart", "test build analyze", "--release --debug --profile --no-pub --coverage --name= --plain-name= -r= --reporter= --fatal-infos --fatal-warnings --no-fatal-infos --concurrency= -j="),
    // what git says of the work here. What it shows of commits and files is what somebody wrote, and may come from elsewhere
    ("git status", "", "-s --short -b --branch --porcelain? -u? --untracked-files? --ignored? --long --no-renames --show-stash --ahead-behind -z"),
    ("git branch", "", "-a --all -r --remotes -l --list --show-current --merged? --no-merged? --contains= --sort= --no-color --color? --column?"),
    ("git tag", "", "-l --list --sort= --contains= --merged? --no-merged? --points-at= -i --column?"),
    ("git rev-parse", "", "--short? --abbrev-ref --show-toplevel --verify -q --git-dir --is-inside-work-tree --show-prefix --symbolic-full-name --all --branches --tags"),
    ("git describe", "", "--tags --always --abbrev= --dirty? --long --all --match= --exact-match --contains --first-parent"),
    ("git ls-files", "", "-s -m -d -o -c -i -t -z --stage --others --cached --ignored --exclude-standard --modified --deleted --full-name"),
    ("git worktree", "list", "--porcelain"),
    ("git rev-list", "", "--count -n= --max-count= --all --since= --until= --branches --tags --merges --no-merges --left-right --first-parent -#"),
    // (none that asks for a value: those are the words of whoever set it)
    ("git config", "", "--get= --local --global --bool --int --show-origin --show-scope"),
    ("git remote", "", "-v --verbose"),
    ("git remote", "get-url", "--all --push"),
    ("git diff", "", "--stat? --name-only --name-status --shortstat --numstat --cached --staged --no-color -M -C --no-renames --diff-filter= --summary --compact-summary -w -b --merge-base --relative? --exit-code --quiet"),
];
const TASKS: [&str; 18] = ["test", "tests", "check", "build", "lint", "typecheck", "type-check", "tsc", "unit", "e2e", "compile", "verify", "package", "assemble", "clean", "all", "coverage", "format"];

/// is a name of a script or a goal one that tests or builds: test, test:unit, :app:assembleDebug
fn task(w: &str) -> bool {
    let l = w.trim_start_matches(':').to_lowercase();
    TASKS.iter().any(|t| l == *t || l.strip_prefix(t).is_some_and(|r| r.starts_with([':', '-', '_'])))
        || w.rsplit(':').next().is_some_and(|x| ["assemble", "compile", "test", "check", "build", "bundle"].iter().any(|t| x.strip_prefix(t).is_some_and(|r| r.is_empty() || r.starts_with(|c: char| c.is_ascii_uppercase()))))
}

/// the words after a program's name, put in order
#[derive(Default)]
struct Given<'a> {
    flags: Vec<&'a str>,
    bare: Vec<&'a str>,
    /// the files that a flag names
    files: Vec<&'a str>,
    /// what is looked for was given with a flag
    sought: bool,
}
/// None: a flag that is not on the list. `joined`: -la is -l and -a
fn given_to<'a>(args: &[&'a str], list: &str, joined: bool) -> Option<Given<'a>> {
    let kind = |name: &str| -> Option<char> {
        let low = name.to_lowercase();
        list.split_whitespace().find_map(|f| {
            let (n, k) = match f.chars().last() { Some(c @ ('=' | '?' | '@' | '*')) => (&f[..f.len() - 1], c), _ => (f, ' ') };
            // (PowerShell and cmd do not care how a flag is written; -r and -R are two)
            (n == name || n == low && (name.len() > 2 && !name.starts_with("--") || name.starts_with('/'))).then_some(k)
        })
    };
    let mut out = Given::default();
    let mut l = args.iter().copied().peekable();
    while let Some(a) = l.next() {
        let slash = a.starts_with('/') && list.starts_with('/') || a.starts_with('/') && list.contains(" /");
        if a == "--" || a.starts_with('+') {
            continue;
        }
        if !(a.starts_with('-') || slash) {
            out.bare.push(a);
            continue;
        }
        let number = |a: &str| a.len() > 1 && a.starts_with('-') && a[1..].chars().all(|c| c.is_ascii_digit());
        if number(a) && list.split_whitespace().any(|f| f == "-#") {
            continue;
        }
        let (name, value) = match a.find(['=', ':']) { Some(i) if kind(a).is_none() => (&a[..i], Some(&a[i + 1..])), _ => (a, None) };
        // its name and kind, and the value in the same word
        let found = match kind(name) {
            Some(k) => Some((name, k, value)),
            None if joined && !a.starts_with("--") && a.len() > 2 && !slash => {
                let mut last = None;
                for (i, c) in a.char_indices().skip(1) {
                    let k = kind(&format!("-{}", c))?;
                    let rest = &a[i + c.len_utf8()..];
                    last = Some((&a[..0], k, (k != ' ' && !rest.is_empty()).then_some(rest)));
                    out.flags.push(match c { 'n' => "-n", 'c' => "-c", 'l' => "-l", _ => "" });
                    if k != ' ' {
                        break;
                    }
                }
                last
            }
            // (-j4, -DskipTests)
            None if !a.starts_with("--") && a.is_char_boundary(2) && a.len() > 2 && !slash => kind(&a[..2]).filter(|k| *k != ' ').map(|k| (&a[..2], k, Some(&a[2..]))),
            None => None,
        };
        let (name, k, mut value) = found?;
        out.flags.push(name);
        if matches!(k, '=' | '@' | '*') && value.is_none() && l.peek().is_some_and(|n| !n.starts_with('-') || number(n)) {
            value = l.next();
        }
        // (a flag that takes no value got one; or it writes to where the output goes)
        if k == ' ' && value.is_some() || value == Some("-") {
            return None;
        }
        out.files.extend(value.filter(|_| k == '@'));
        out.sought |= k == '*';
    }
    Some(out)
}
/// what a program was given, if its row knows all of it
fn row<'a>(l: &[Row], prog: &str, args: &[&'a str]) -> Option<Given<'a>> {
    let is = |list: &str, w: &str| list == w || list.split(' ').any(|x| x == w);
    // (these write a whole word after one sign)
    let joined = !prog.contains('-') && !["find", "go", "gc", "gci", "sls", "type", "select", "measure", "ft", "fl", "javac", "kotlinc", "gcc", "g++", "clang", "clang++", "cl", "rustc", "dotnet", "msbuild", "mvn", "mvnw", "gradle", "gradlew"].contains(&prog);
    let rows: Vec<&Row> = l.iter().filter(|r| is(r.0, prog)).collect();
    // (an order with a row of its own is not looked up in another one, which knows other flags)
    if let Some(r) = args.iter().find(|a| !a.starts_with('-')).and_then(|w| rows.iter().find(|r| !r.1.is_empty() && is(r.1, w))) {
        return given_to(args, r.2, joined);
    }
    let named = |w: &str| rows.iter().any(|r| !r.1.is_empty() && is(r.1, w));
    rows.iter().find_map(|r| given_to(args, r.2, joined).filter(|g| match g.bare.first() { Some(w) if named(w) => is(r.1, w), _ => r.1.is_empty() }))
}

/// where a path in a command leads; None if out of the project
pub fn place(w: &str, at: &Path, roots: &[PathBuf]) -> Option<PathBuf> {
    let b = w.as_bytes();
    // (/d/work/x in a bash is D:\work\x)
    let w = if cfg!(windows) && b.len() > 1 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b.get(2).is_none_or(|c| *c == b'/') { format!("{}:\\{}", b[1] as char, w.get(3..).unwrap_or("")) } else { w.to_string() };
    // (another PC is not even asked whether there is such a file)
    if w.starts_with(['~', '%']) || w.starts_with("//") || w.starts_with("\\\\") || w.contains("://") || w.trim().is_empty() {
        return None;
    }
    // (a shell takes a \ away)
    let p = at.join(if cfg!(windows) { w.replace('/', "\\") } else { w.replace('\\', "") });
    let real = realpath(&p).ok().or_else(|| realpath(p.parent()?).ok().map(|d| d.join(p.file_name().unwrap_or_default())))?;
    roots.iter().any(|r| real == *r || inside(&real, r)).then_some(real)
}
/// does a word look as if it led somewhere else: up, to a drive, to another PC?
fn away(w: &str) -> bool {
    let v = w.split_once('=').map_or(w, |x| x.1);
    [w, v].iter().any(|w| {
        let b = w.as_bytes();
        w.split(['/', '\\']).any(|x| x == "..") || w.starts_with(['/', '\\', '~']) || w.contains("://") || (b.len() > 2 && b[1] == b':' && b[0].is_ascii_alphabetic() && (b[2] == b'\\' || b[2] == b'/'))
    })
}

/// what a command line shows, if all of it is on the list. `at`: where it runs; `roots`: the project's folder and the one of this chat
pub fn shown(cmd: &str, at: &Path, roots: &[PathBuf]) -> Option<Shown> {
    let mut out = Shown::default();
    let mut at = at.to_path_buf();
    // what comes through the pipe is a list of files: in PowerShell the next one may open them
    let mut listed = false;
    for (words, piped) in split(cmd)? {
        listed &= piped;
        let mut l: &[String] = &words;
        while l.first().is_some_and(|w| w.split_once('=').is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')) || w.starts_with("$env:")) {
            // ($env:A = 'x' is three words)
            let n = if l[0].starts_with("$env:") && !l[0].contains('=') { 3 } else { 1 };
            l = &l[n.min(l.len())..];
        }
        if l.first().is_some_and(|w| w == "time" || w == "timeout") {
            let n = if l[0] == "timeout" { 2 } else { 1 };
            l = &l[n.min(l.len())..];
        }
        let Some(name) = l.first() else { continue };
        let args: Vec<&str> = l[1..].iter().map(|s| s.as_str()).collect();
        let low = name.to_lowercase().replace('\\', "/");
        let low = [".exe", ".cmd", ".bat"].iter().find_map(|e| low.strip_suffix(e)).unwrap_or(&low);
        let own = ["./gradlew", "./mvnw"].contains(&low) || [".venv/", "venv/", "./.venv/", "./venv/", "node_modules/.bin/", "./node_modules/.bin/"].iter().any(|p| low.starts_with(p));
        if low.contains('/') && !own {
            return None;
        }
        let prog = low.rsplit('/').next().unwrap_or(low);
        match prog {
            "cd" | "pushd" | "set-location" | "sl" => {
                at = place(args.iter().find(|a| !a.starts_with('-'))?, &at, roots)?;
                continue;
            }
            "echo" | "printf" | "write-host" | "write-output" | "true" | ":" | "exit" | "sleep" | "start-sleep" | "clear" | "cls" => continue,
            // (without a word, or with -p, they list what is set; set -x and -v print each command)
            "export" if !args.is_empty() && !args.iter().any(|a| a.starts_with('-')) => continue,
            "set" if !args.is_empty() && !args.iter().any(|a| ["xtrace", "verbose"].contains(a) || a.starts_with('-') && a.contains(['x', 'v'])) => continue,
            _ => {}
        }
        if piped && PICKS.0.split(' ').any(|p| p == prog) {
            let g = row(&[PICKS], prog, &args)?;
            let columns = g.bare.iter().chain(&g.files).flat_map(|w| w.split(','));
            if !prog.starts_with("out-") && !prog.starts_with("tee") && !columns.map(str::trim).filter(|w| !w.is_empty()).all(|w| COLUMNS.contains(&w.to_lowercase().as_str())) {
                return None;
            }
            continue;
        }
        if READERS.iter().any(|r| r.0.split(' ').any(|p| p == prog)) {
            let g = row(&READERS, prog, &args)?;
            // (sed may print lines, and not change them)
            let prints = |s: &&str| s.strip_suffix('p').is_some_and(|s| s.chars().all(|c| c.is_ascii_digit() || matches!(c, ',' | '$')));
            if prog == "sed" && !(g.flags.contains(&"-n") && g.bare.first().is_some_and(prints)) {
                return None;
            }
            // (what is looked for is no file; nor is the number after -n or -TotalCount)
            let search = ["sed", "grep", "egrep", "fgrep", "rg", "findstr", "select-string", "sls"].contains(&prog) && !g.sought;
            let names: Vec<&str> = g.bare.iter().skip(search as usize).chain(&g.files).copied().filter(|a| !a.chars().all(|c| c.is_ascii_digit())).collect();
            for n in &names {
                match place(n, &at, roots) {
                    Some(p) if p.is_file() => out.files.push(p),
                    // (a pattern, or a folder; what leads out of the project is not looked at)
                    _ if away(n) => return None,
                    // (Get-ChildItem | sort Length)
                    _ if piped && prog == "sort" && COLUMNS.contains(&n.to_lowercase().as_str()) => {}
                    _ => out.loose = true,
                }
            }
            // (Get-ChildItem *.md | Select-String x: the lines of all of them)
            let opens = listed && ["cat", "type", "gc", "get-content", "select-string", "sls"].contains(&prog);
            out.loose |= names.is_empty() && (!piped || opens);
            continue;
        }
        // all others: nothing outside of the project
        if args.iter().any(|a| away(a) && !(a.len() < 5 && a.starts_with('/')) && place(a.split_once('=').map_or(a, |x| x.1), &at, roots).is_none()) {
            return None;
        }
        out.work = true;
        if TOOLS.contains(&prog) && args.len() == 1 && ["--version", "-V", "-v", "-version", "version"].contains(&args[0]) {
            continue;
        }
        let good = match prog {
            "git" => {
                let mut l = &args[..];
                while let Some(a) = l.first().filter(|a| a.starts_with('-')) {
                    if *a == "-C" {
                        at = place(l.get(1)?, &at, roots)?;
                        l = &l[1..];
                    } else if *a != "--no-pager" {
                        return None;
                    }
                    l = &l[1..];
                }
                let (sub, rest) = l.split_first()?;
                let g = row(&WORKERS, &format!("git {}", sub), rest)?;
                let shows = |l: &[&str]| rest.iter().any(|a| l.contains(&a.split('=').next().unwrap_or(a)));
                listed = *sub == "ls-files";
                match *sub {
                    "diff" => shows(&["--stat", "--name-only", "--name-status", "--shortstat", "--numstat"]),
                    "config" => shows(&["--get"]) && !rest.iter().any(|a| a.to_lowercase().ends_with("description")),
                    "remote" => g.bare.is_empty() || g.bare[0] == "get-url",
                    _ => true,
                }
            }
            "python" | "python3" | "py" => {
                // (its own flags, then the module and what that one is given; or a script)
                let m = args.iter().position(|a| *a == "-m").unwrap_or(args.len());
                let own = row(&WORKERS, prog, &args[..m])?;
                match args.get(m + 1) {
                    // (with -v it shows how the tests describe themselves)
                    Some(&"unittest") if args[m + 2..].iter().any(|a| *a == "-v" || *a == "--verbose") => false,
                    Some(m2) if own.bare.is_empty() => ["pytest", "unittest", "compileall", "mypy", "ruff", "flake8", "pylint", "black", "isort", "doctest", "tox", "nox"].contains(m2) && row(&WORKERS, m2, &args[m + 2..]).is_some(),
                    Some(_) => false,
                    None => args.first() == Some(&"manage.py") && row(&WORKERS, "manage.py", &args[1..]).is_some(),
                }
            }
            _ => {
                let g = row(&WORKERS, prog, &args)?;
                let (first, second) = (g.bare.first().copied().unwrap_or(""), g.bare.get(1).copied().unwrap_or(""));
                let has = |l: &[&str]| args.iter().any(|a| l.contains(a));
                // (it prints a file as it would write it, unless it only checks)
                let checks = has(&["--check", "-c", "-l", "--list-different"]);
                listed = ["ls", "dir", "gci", "get-childitem", "get-item", "find", "fd", "where", "which"].contains(&prog);
                match prog {
                    "npm" | "pnpm" | "yarn" | "bun" => match first {
                        "run" | "run-script" => task(second),
                        "t" | "ls" | "list" => true,
                        f => task(f),
                    },
                    "npx" | "bunx" => first != "prettier" || checks,
                    "prettier" => checks,
                    "node" => has(&["--test", "--check", "-c"]),
                    "tox" | "nox" => g.bare.is_empty() || ["run", "r", "p"].contains(&first),
                    "dotnet" => !args.is_empty(),
                    "mvn" | "mvnw" | "gradle" | "gradlew" => !g.bare.is_empty() && g.bare.iter().all(|t| task(t)),
                    "make" | "nmake" | "just" => g.bare.iter().filter(|t| !t.contains('=') && !t.chars().all(|c| c.is_ascii_digit())).all(|t| task(t)),
                    "bundle" => ["rspec", "rubocop"].contains(&second),
                    "rake" => first.is_empty() || task(first) || first == "spec",
                    "php" => has(&["-l"]) || second == "test",
                    _ => true,
                }
            }
        };
        if !good {
            return None;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whose_output_counts() {
        let d = test_dir("shown");
        let ws = d.join("ws");
        std::fs::create_dir_all(ws.join("src")).unwrap();
        std::fs::write(ws.join("a.toml"), "x").unwrap();
        std::fs::write(ws.join("src/b.rs"), "x").unwrap();
        std::fs::write(d.join("out.txt"), "x").unwrap();
        let ws = realpath(&ws).unwrap();
        let roots = [ws.clone()];
        let full = ws.to_string_lossy().trim_start_matches("\\\\?\\").to_string();
        for c in [
            "cargo test", "cargo +nightly test -j 4 -- --nocapture", "cargo test 2>&1 | tail -20", "RUST_BACKTRACE=1 cargo build --release", "cd src && cargo check", "npm test", "npm run build", "npm run test:unit -- --watch=false", "npx tsc --noEmit", "node --test test/", "python -m pytest -q", "py -3 -m unittest",
            "pytest -q tests/test_a.py::test_b", "go test ./...", "dotnet test", "./gradlew :app:assembleDebug", "make -j 4 test", "make", "cmake --build build", "git status", "git --no-pager branch -a", "git diff --stat", "ls -la src", "Get-ChildItem src | Select-Object Name", "find . -name '*.rs' | wc -l", "node --version", "python --version; node -v",
            "$env:CI = '1'; cargo test", "$env:CI='1'; cargo test 2>$null", "cargo build > out.log 2>&1", "echo start; cargo test", ".venv/Scripts/python.exe -m pytest", "cargo test # all of them", "set -euo pipefail; cargo test", "export PORT=8123; cargo test", &format!("cd \"{}\" && cargo test", full), "timeout 60 cargo test", "eslint .", "cargo test -q || echo bad", "cargo test \\\n  --offline", "cargo.exe test",
            "git branch", "git tag -l", "git status -sb", "git status -uno", "git rev-list --count HEAD", "git rev-list -n 1 HEAD", "git describe --tags --always", "git worktree list", "git ls-files -s", "git rev-parse --abbrev-ref HEAD", "git config --get core.autocrlf", "git remote -v", "git remote get-url origin", "git diff --stat=80 HEAD", "git diff --cached --name-only",
            "npm ls", "npm ls --depth=0", "npm --silent test", "cargo tree -i serde", "cargo clippy --all-targets -- -D warnings", "cargo test -j4", "cargo test -p shop --test api -- --test-threads=1", "npx prettier --check .", "npx jest -t name", "pytest -xvs -k 'a and b'", "pytest -rA --tb=short", "python -B -m pytest -q", "python manage.py test", "ruff check .", "ruff format --check",
            "go test -run TestA -v ./...", "go list ./...", "dotnet build -c Release", "dotnet --info", "mvn -q -DskipTests package", "gradle test --info", "make -C src test", "cmake -S . -B build -DCMAKE_BUILD_TYPE=Release", "gcc -Wall -o a a.c", "ls -lah", "ls *.md | head -3", "ls | sort", "ls | sort -r | uniq -c", "dir /b /s", "tree /F", "Get-ChildItem -Recurse -Filter *.rs | Measure-Object",
            "Get-ChildItem | Sort-Object Length -Descending | Select-Object -First 3 -Property Name,Length", "gci | sort Length | ft Name, Length", "ls | grep toml", "find . -name '*.rs' -mtime -1", "Get-Command cargo", "Test-Path a.toml",
        ] {
            let s = shown(c, &ws, &roots);
            assert!(s.as_ref().is_some_and(|s| s.work && s.files.is_empty() && !s.loose), "{}: {:?}", c, s);
        }
        for (c, files, loose) in [
            ("cat a.toml", 1, false), ("cat a.toml src/b.rs", 2, false), ("head -n 5 a.toml", 1, false), ("Get-Content a.toml -TotalCount 5", 1, false), ("grep -n port a.toml", 1, false), ("cat a.toml | grep -v localhost", 1, false), ("sed -n '1,5p' src/b.rs", 1, false), ("cd src; cat b.rs", 1, false), ("rg port", 0, true), ("grep -rn port src", 0, true),
            ("cat *.toml", 0, true), (if cfg!(windows) { "type src\\b.rs" } else { "cat src/b.rs" }, 1, false), ("Select-String port a.toml", 1, false), ("sort a.toml", 1, false),
            ("Get-Content -Path a.toml -Tail 3", 1, false), ("gc a.toml -Raw", 1, false), ("sls -Pattern port -Path a.toml", 1, false), ("grep -e port a.toml", 1, false), ("grep -rnA2 port a.toml", 1, false), ("head -5 a.toml", 1, false), ("cut -d= -f2 a.toml", 1, false), ("uniq a.toml", 1, false), ("findstr /n /c:port a.toml", 1, false), ("findstr /i port a.toml", 1, false), ("rg -n port a.toml", 1, false),
        ] {
            let s = shown(c, &ws, &roots).unwrap_or_else(|| panic!("{}", c));
            assert!(s.files.len() == files && s.loose == loose && !s.work, "{}: {:?}", c, s);
        }
        for c in [
            "curl -s https://example.org/x", "curl -s https://example.org/x | grep -v localhost", "gh issue view 5", "npm view leftpad readme", "git clone git@example.org:a/b && cat b/README", "Start-BitsTransfer example.org/page.txt p.txt; cat p.txt", "ssh box cat notes", "python fetch.py", "python -c 'print(1)'", "node fetch.js", "./build.sh", "bash x.sh", "npm install", "npm run fetch",
            "cargo run", "cargo install x", "go run .", "go get x", "make fetch", "git log", "git show HEAD:a.toml", "git fetch", "git pull && cargo test", "git ls-remote", "git remote show origin", "git -c alias.x=!curl x", "cat ../out.txt", "cat ~/x", &format!("cat {}", d.join("out.txt").display()), "cat //pc/share/x", "cat $(curl x)", "cat `curl x`", "cargo test $(curl x)", "cargo test \"$(curl x)\"",
            "cat <(curl x)", "cargo test & curl x", "& curl x", "Get-Content $x", "cat \"$HOME/x\"", "sed 's/a/port 9000/' a.toml", "awk '{print}' a.toml", "cat a.toml | sed 's/a/b/'", "cat a.toml | ForEach-Object { 'x' }", "find . -exec curl x ;", "find . -printf 'port 9000'", "tools/cargo test", "cd .. && ls", "ls ..", "git -C .. status", "cargo test --manifest-path=../x/Cargo.toml", "wsl cat x",
            "docker exec a cat x", "cmd /c type a.toml", "cat 'a.toml", "cat < a.toml", "| cat", "npm run", "npx cowsay hi", "pip show x", "python -m http.server", "cargo test; wget x", "cargo test\ncurl x", "python -W x -c pytest -m pytest", "/usr/bin/curl x", "yt-dlp x", "jq . a.json",
            // a flag that is not on the list: these print what somebody wrote with a commit, a tag, a package, a test or in a file
            "git branch -v", "git branch -vv", "git branch -av", "git branch --format=%(contents)", "git tag -n", "git tag -n99", "git tag -ln", "git tag --format=%(contents)", "git rev-list --oneline HEAD", "git rev-list --format=%B HEAD", "git rev-list --pretty HEAD", "git status -v", "git status -sv", "git diff --stat -p", "git diff --stat --patch", "git diff --name-only -U1", "git diff",
            "git worktree list -v", "git config -l", "git config --get branch.main.description", "git for-each-ref", "git stash list", "git ls-files --format=x", "cargo metadata", "cargo tree -f '{p} {r}'", "cargo fmt --check", "cargo test --config x", "npm ls -l", "npm ls --long", "npm ls --json --long", "npm la", "npm -w web ls -l", "npx prettier a.toml", "prettier a.toml", "pytest --fixtures", "pytest --collect-only -v", "python -m unittest -v",
            "ruff rule E501", "ruff format --diff", "black --diff .", "rustc --explain E0382", "gcc -E a.c", "gcc -S -o - a.c", "go list -json ./...", "go doc x", "make -n", "make -p", "cmake -LAH", "nox -l", "tox list", "stat -c 'the port is %s' a.toml", "ls --help", "export", "set", "export -p", "set -x; cargo test", "set -vx && cat a.toml", "set -o xtrace; cat a.toml", "Get-Item a.toml | Format-List *", "gci | fl *", "gci | select -ExpandProperty VersionInfo", "cat --foo a.toml", "rg -r 'port 9000' port a.toml", "grep -f a.toml src/b.rs",
        ] {
            assert_eq!(shown(c, &ws, &roots), None, "{}", c);
        }
        // after a list of files the next one may open them, and what sorts or cuts what comes in opens a file it is given
        for (c, files, loose) in [
            ("Get-ChildItem *.toml | Select-String port", 0, true), ("gci -Recurse | sls port", 0, true), ("Get-ChildItem *.toml | Select-String -Pattern port", 0, true), ("ls *.toml | gc", 0, true), ("Get-ChildItem *.toml | Get-Content -Tail 3", 0, true), ("gci | sort Length | select -First 3 | gc", 0, true), ("Get-Item a.toml | cat", 0, true), ("git ls-files | gc", 0, true),
            ("ls | sort a.toml", 1, false), ("ls | cut -c1-200 a.toml", 1, false), ("ls | uniq a.toml", 1, false), ("ls | more a.toml", 1, false), ("ls && cat a.toml", 1, false), ("ls; gc -Path a.toml", 1, false),
        ] {
            let s = shown(c, &ws, &roots).unwrap_or_else(|| panic!("{}", c));
            assert!(s.files.len() == files && s.loose == loose && s.work, "{}: {:?}", c, s);
        }
        std::fs::remove_dir_all(d).unwrap();
    }
}
