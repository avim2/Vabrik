// ask_table: questions to tables in SQL. A small Python program (table.py, in this program's own text) reads CSV, Excel and SQLite
// files into a database in memory and asks it there. What is right about numbers, dates and lines with totals is decided in table.py
// (test\table_test.py checks it against known answers); here is only the way to it. The program gets the files as places, can start
// no other program, has a time and a memory limit (run.rs), and its database can only be read (table.py: authorize, lock).
use super::run::{run, End, Limits};
use super::*;
use serde_json::json;
use std::ffi::OsStr;

pub static TOOL: Tool = Tool {
    name: "ask_table",
    label: "Ask a table",
    about: "Ask a table a question in SQL (SQLite): CSV, TSV, Excel or a SQLite file. Use it to add up, count, filter, sort, compare or join, instead of working it out yourself: its sums are exact. Without sql you get the tables, their columns, three rows and what is odd in them: start with that.",
    parts: &[
        Part { name: "file", kind: "string", about: "Name of an attached file, or its path in your folder", must: true, only: &[] },
        Part { name: "sql", kind: "string", about: "One SELECT. Leave it out to see what is there", must: false, only: &[] },
        Part { name: "files", kind: "string", about: "More files to join, with ; between them", must: false, only: &[] },
    ],
    writes: "",
    fits: |h| h.seen.iter().any(|f| TABLES.contains(&ending(&f.path).as_str())),
    run: ask,
};
const TABLES: [&str; 10] = ["csv", "tsv", "tab", "xlsx", "xlsm", "xltx", "db", "sqlite", "sqlite3", "db3"];
const PROGRAM: &str = include_str!("table.py");
/// reads the program from its input, then the program reads the question from what is left of it: no file of ours lies about that
/// something could change
const START: &str = "import sys;b=sys.stdin.buffer;exec(compile(b.read(int(b.readline())),'table','exec'))";
const MOST_FILES: usize = 8;
/// seconds: for the question, and for the program as a whole
const SECS: (u64, u64) = (45, 60);

/// the names in `files`: a text with ; between them, or a list, as some models send it
fn more(v: &Value) -> Vec<String> {
    let l: Vec<String> = match v {
        Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
        Value::String(s) => match serde_json::from_str::<Vec<String>>(s) {
            Ok(l) => l,
            _ => s.split([';', '\n']).map(String::from).collect(),
        },
        _ => vec![],
    };
    l.into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// when Vabrik starts: a copy of a database that an end in the middle of a question left
pub fn sweep(cfg: &Config) {
    for e in std::fs::read_dir(cfg.state_dir.join("toolbox")).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("db-")) {
        let _ = std::fs::remove_dir_all(e.path());
    }
}
fn ask(q: &Value, here: &Here) -> Result<Answer, String> {
    let mut files = vec![(here.file)(&given(q, "file"))?];
    for n in more(&q["files"]) {
        let one = match (here.file)(&n) {
            Err(_) if n.contains(',') => n.split(',').map(str::trim).filter(|s| !s.is_empty()).map(|s| (here.file)(s)).collect::<Result<Vec<_>, _>>()?,
            f => vec![f?],
        };
        for f in one {
            if !files.iter().any(|x| same_path(&x.path, &f.path)) {
                files.push(f);
            }
        }
    }
    if files.len() > MOST_FILES {
        return Err(format!("At most {} files can be asked together.", MOST_FILES));
    }
    // (only for the copy of a SQLite file that another program has open)
    let tmp = here.cfg.state_dir.join("toolbox").join(format!("db-{}", rand_hex(6)));
    let job = json!({
        "files": files.iter().map(|f| json!({ "path": f.path.to_string_lossy(), "open": crate::os::held_at(&f.path, f.held.as_deref()).to_string_lossy(), "name": f.name })).collect::<Vec<_>>(),
        "sql": given(q, "sql"), "room": here.room, "secs": SECS.0, "tmp": tmp.to_string_lossy(),
    });
    let mut give = format!("{}\n{}", PROGRAM.len(), PROGRAM).into_bytes();
    give.extend(serde_json::to_vec(&job).map_err(|e| e.to_string())?);
    let args = ["-I", "-S", "-X", "utf8", "-c", START].map(OsStr::new);
    let r = run(here.cfg, &crate::updates::python(here.cfg), &args, Some(give), Limits { secs: SECS.1, memory_mb: 2000, out_mb: 4 }, here.stop);
    if tmp.is_dir() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    let r = r.map_err(|e| format!("Tables are read with Python, and that did not work here. {}", e))?;
    match r.end {
        End::Stopped => return Err("Stopped.".into()),
        End::Time => return Err(format!("This took longer than {} seconds and was ended. Ask for less at a time.", SECS.1)),
        End::Answer => return Err("The answer was too long. Ask for less.".into()),
        End::Done => {}
    }
    let v: Value = serde_json::from_slice(&r.out).unwrap_or_default();
    match (v["ok"].as_bool(), v["text"].as_str()) {
        (Some(true), Some(t)) => Ok(t.to_string().into()),
        (Some(false), Some(t)) => Err(t.to_string()),
        // (its own words about an error can hold cells of the file: they are for the log of a test, not for the model)
        _ => {
            if cfg!(test) {
                eprintln!("table.py: {:?} {}", r.code, r.err);
            }
            Err("The file could not be read as a table: it needs too much memory or is damaged.".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a folder of made-up files, and the Python this program ships with (found beside it, else the one on the PATH)
    fn place(files: &[(&str, &[u8])]) -> (PathBuf, PathBuf, Config) {
        let d = test_dir("table");
        let ws = d.join("ws");
        std::fs::create_dir_all(&ws).unwrap();
        for (n, b) in files {
            std::fs::write(ws.join(n), b).unwrap();
        }
        let c = docs::sample::cfg(&d);
        assert!(inside(&c.state_dir, &d), "a test's state folder lies in its own folder");
        (d, ws, c)
    }
    fn say(c: &Config, ws: &Path, q: Value) -> Result<String, String> {
        in_folder(c, ws, |h| (TOOL.run)(&q, h).map(|a| a.text))
    }

    #[test]
    fn what_a_broken_off_question_left_goes_at_the_next_start() {
        let (d, _, c) = place(&[]);
        let t = c.state_dir.join("toolbox");
        std::fs::create_dir_all(t.join("db-0a1b2c")).unwrap();
        std::fs::write(t.join("db-0a1b2c").join("copy0"), "somebody's rows").unwrap();
        std::fs::write(t.join("mine.json"), "x").unwrap();
        super::super::sweep(&c);
        assert_eq!(std::fs::read_dir(&t).unwrap().flatten().map(|e| e.file_name()).collect::<Vec<_>>(), ["mine.json"]);
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn a_question_and_its_answer() {
        let (d, ws, c) = place(&[("sales 2024.csv", "code;city;net\n0012;Köln;1.234,50\n0013;Köln;0,10\n0014;Rom;0,20\nTotal;;1.234,80\n".as_bytes()), ("cities, all.csv", "city,land\nKöln,DE\nRom,IT\n".as_bytes())]);
        let a = say(&c, &ws, json!({ "file": "sales 2024.csv" })).unwrap();
        assert!(a.starts_with("Table sales_2024 (sales 2024.csv): 3 rows.") && a.contains("0012 | Köln | 1234.5"), "{}", a);
        let a = say(&c, &ws, json!({ "file": "sales 2024.csv", "sql": "SELECT sum(net) FROM sales_2024" })).unwrap();
        assert!(a.starts_with("1 row:\nsum(net)\n1234.8\nNote: "), "{}", a);
        // more files, as a text, with a comma in the name, and as a list
        for f in [json!("cities, all.csv"), json!(["cities, all.csv"]), json!("[\"cities, all.csv\"]"), json!("cities, all.csv; sales 2024.csv")] {
            let a = say(&c, &ws, json!({ "file": "sales 2024.csv", "files": f, "sql": "SELECT land, sum(net) FROM sales_2024 s JOIN cities_all c ON c.city = s.city GROUP BY 1 ORDER BY 1" })).unwrap();
            assert!(a.contains("DE | 1234.6\nIT | 0.2"), "{} {}", f, a);
        }
        assert!(!c.state_dir.join("toolbox").exists() || std::fs::read_dir(c.state_dir.join("toolbox")).unwrap().next().is_none());
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn only_files_of_the_chat() {
        let (d, ws, c) = place(&[("a.csv", b"x\n1\n2\n")]);
        std::fs::write(d.join("secret.csv"), "x\n77\n").unwrap();
        let there = d.join("secret.csv").to_string_lossy().into_owned();
        for f in ["../secret.csv", &there, "none.csv", ""] {
            assert!(say(&c, &ws, json!({ "file": f })).is_err(), "{}", f);
            assert!(f.is_empty() || say(&c, &ws, json!({ "file": "a.csv", "files": f })).is_err(), "{}", f);
        }
        // and SQL is no way around it
        for q in [format!("ATTACH '{}' AS b", there), format!("SELECT readfile('{}')", there), format!("SELECT * FROM a; ATTACH '{}' AS b", there), "SELECT load_extension('b')".into(), "CREATE TABLE b(x)".into(), "DELETE FROM a".into()] {
            let r = say(&c, &ws, json!({ "file": "a.csv", "sql": q }));
            assert!(r.as_ref().is_err_and(|e| !e.contains("77")), "{} {:?}", q, r);
        }
        assert_eq!(std::fs::read(ws.join("a.csv")).unwrap(), b"x\n1\n2\n");
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn a_question_without_end_can_be_stopped() {
        let (d, ws, c) = place(&[("a.csv", b"x\n1\n2\n")]);
        let t = std::time::Instant::now();
        let r = in_folder(&c, &ws, |h| {
            let stop = || t.elapsed().as_millis() > 1500;
            (TOOL.run)(&json!({ "file": "a.csv", "sql": "WITH RECURSIVE r(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM r) SELECT max(n) FROM r" }), &Here { stop: &stop, ..h.clone() }).map(|a| a.text)
        });
        assert!(r == Err("Stopped.".into()) && t.elapsed().as_secs() < 10, "{:?}", r);
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn offered_where_there_is_a_table() {
        let (d, ws, c) = place(&[("a.txt", b"x")]);
        assert!(!in_folder(&c, &ws, |h| (TOOL.fits)(h)));
        std::fs::write(ws.join("B.XLSX"), "x").unwrap();
        assert!(in_folder(&c, &ws, |h| (TOOL.fits)(h)));
        std::fs::remove_dir_all(d).unwrap();
    }
    /// tables a question is put to
    fn asked(name: &str, text: &str, sql: &str) -> String {
        let (d, ws, c) = place(&[(name, text.as_bytes())]);
        let r = say(&c, &ws, json!({ "file": name, "sql": sql })).unwrap_or_else(|e| format!("NO: {}", e));
        std::fs::remove_dir_all(d).unwrap();
        r
    }
    #[test]
    fn a_line_with_totals_is_left_out_or_told_however_it_is_named() {
        for t in ["region,sales\nNorth,100\nSouth,200\nWest,300\nTotal,600\n", "region,sales\nNorth,100\nSouth,200\nWest,300\nTotal of all regions 2024,600\n", "no,region,sales\n1,North,100\n2,South,200\n3,West,300\n4,Total,600\n"] {
            let r = asked("x.csv", t, "SELECT sum(sales) FROM x");
            assert!(r.contains("\n600\nNote: ") && r.contains("was left out"), "{}", r);
        }
    }
    #[test]
    fn an_open_year_is_no_negative_number() {
        let r = asked("x.csv", "name,since\nAnn,2019-\nBo,2020-\nCy,2021-\n", "SELECT * FROM x");
        assert!(!r.contains("-2019") && r.contains("2019-"), "{}", r);
    }
    /// a zip with right checksums, which Python insists on
    fn zipped(to: &Path, parts: &[(&str, &str)]) {
        let (mut b, mut dir) = (vec![], vec![]);
        for (n, t) in parts {
            let mut c = flate2::Crc::new();
            c.update(t.as_bytes());
            let mut h = vec![20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0x5a];
            [c.sum(), t.len() as u32, t.len() as u32, n.len() as u32].iter().for_each(|x| h.extend(x.to_le_bytes()));
            dir.extend(b"PK\x01\x02\x14\0");
            dir.extend(&h);
            dir.extend([0; 10]);
            dir.extend((b.len() as u32).to_le_bytes());
            dir.extend(n.as_bytes());
            b.extend(b"PK\x03\x04");
            b.extend(&h);
            b.extend(n.as_bytes());
            b.extend(t.as_bytes());
        }
        let (at, n) = (b.len() as u32, (parts.len() as u16).to_le_bytes());
        b.extend(&dir);
        b.extend(b"PK\x05\x06\0\0\0\0");
        b.extend([n, n].concat());
        b.extend((dir.len() as u32).to_le_bytes());
        b.extend(at.to_le_bytes());
        b.extend([0, 0]);
        std::fs::write(to, b).unwrap();
    }
    fn sheet_asked(rows: &str, more: &str, sql: &str) -> String {
        let (d, ws, c) = place(&[]);
        let rels = "<Relationships><Relationship Id=\"r1\" Target=\"worksheets/sheet1.xml\"/></Relationships>";
        zipped(&ws.join("a.xlsx"), &[("xl/workbook.xml", "<workbook xmlns:r=\"r\"><sheets><sheet name=\"Sheet1\" r:id=\"r1\"/></sheets></workbook>"), ("xl/_rels/workbook.xml.rels", rels), ("xl/worksheets/sheet1.xml", &format!("<worksheet><sheetData>{}</sheetData>{}</worksheet>", rows, more))]);
        let r = say(&c, &ws, json!({ "file": "a.xlsx", "sql": sql })).unwrap_or_else(|e| format!("NO: {}", e));
        std::fs::remove_dir_all(d).unwrap();
        r
    }
    fn t(at: &str, s: &str) -> String {
        format!("<c r=\"{}\" t=\"inlineStr\"><is><t>{}</t></is></c>", at, s)
    }
    #[test]
    fn a_number_over_merged_rows_is_added_once_or_told() {
        let rows = format!("<row r=\"1\">{}{}</row><row r=\"2\">{}<c r=\"B2\"><v>1000</v></c></row><row r=\"3\">{}</row><row r=\"4\">{}</row><row r=\"5\">{}<c r=\"B5\"><v>500</v></c></row>", t("A1", "Person"), t("B1", "Budget"), t("A2", "Ann"), t("A3", "Bo"), t("A4", "Cy"), t("A5", "Di"));
        let r = sheet_asked(&rows, "<mergeCells><mergeCell ref=\"B2:B4\"/></mergeCells>", "SELECT sum(Budget) FROM a");
        assert!(r.contains("\n1500\n") && r.contains("merged"), "{}", r);
    }
    #[test]
    fn all_of_a_row_above_the_names_is_told() {
        let rows = format!("<row r=\"1\">{}{}</row><row r=\"2\">{}{}{}{}{}</row><row r=\"3\">{}<c r=\"B3\"><v>1</v></c><c r=\"C3\"><v>2</v></c><c r=\"D3\"><v>3</v></c><c r=\"E3\"><v>4</v></c></row><row r=\"4\">{}<c r=\"B4\"><v>1</v></c><c r=\"C4\"><v>2</v></c><c r=\"D4\"><v>3</v></c><c r=\"E4\"><v>4</v></c></row>", t("B1", "2023"), t("D1", "2024"), t("A2", "Item"), t("B2", "Q1"), t("C2", "Q2"), t("D2", "Q1"), t("E2", "Q2"), t("A3", "a"), t("A4", "b"));
        let r = sheet_asked(&rows, "<mergeCells><mergeCell ref=\"B1:C1\"/><mergeCell ref=\"D1:E1\"/></mergeCells>", "");
        assert!(r.contains("2023") && r.contains("2024"), "{}", r);
    }
    #[test]
    fn a_raised_digit_is_no_part_of_a_number_in_a_table() {
        let rows = format!("<row r=\"1\">{}{}</row><row r=\"2\">{}<c r=\"B2\" t=\"inlineStr\"><is><r><t>1200</t></r><r><rPr><vertAlign val=\"superscript\"/></rPr><t>1</t></r></is></c></row><row r=\"3\">{}<c r=\"B3\"><v>900</v></c></row>", t("A1", "Land"), t("B1", "People"), t("A2", "A"), t("A3", "B"));
        let r = sheet_asked(&rows, "", "SELECT sum(People) FROM a");
        assert!(!r.contains("12901") && !r.contains("12001"), "{}", r);
    }
    /// a -journal can name another file, and SQLite deletes that file when it undoes the change (more ways in test\table_side_test.py)
    #[test]
    fn a_journal_deletes_no_other_file() {
        let victim_dir = test_dir("victim");
        let victim = victim_dir.join("elsewhere.docx");
        std::fs::write(&victim, "not in the chat's folder").unwrap();
        // (an SQLite file with nothing in it: one page)
        let mut db = b"SQLite format 3\0\x10\x00\x01\x01\x00\x40\x20\x20\0\0\0\x01\0\0\0\x01".to_vec();
        db.resize(100, 0);
        (db[47], db[59]) = (4, 1);
        db.extend([13, 0, 0, 0, 0, 16, 0, 0]);
        db.resize(4096, 0);
        let magic = [0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7];
        let mut j = magic.to_vec();
        [0u32, 0, 1, 512, 4096].iter().for_each(|n| j.extend(n.to_be_bytes()));
        j.resize(512, 0);
        let name = victim.to_string_lossy().into_owned().into_bytes();
        j.extend((0x4000_0000u32 / 4096 + 1).to_be_bytes());
        j.extend(&name);
        j.extend((name.len() as u32).to_be_bytes());
        j.extend(name.iter().map(|b| *b as u32).sum::<u32>().to_be_bytes());
        j.extend(magic);
        let (d, ws, c) = place(&[("data.db", &db), ("data.db-journal", &j)]);
        let r = say(&c, &ws, json!({ "file": "data.db" }));
        let there = victim.exists();
        std::fs::remove_dir_all(victim_dir).unwrap();
        assert!(there, "ask_table deleted a file outside the chat's folder and said: {:?}", r);
        assert!(r.as_ref().is_err_and(|e| e.contains("belongs to an unfinished change over several files")), "{:?}", r);
        assert!(std::fs::read(ws.join("data.db-journal")).unwrap() == j, "what lies in the chat's folder is only read");
        assert!(!c.state_dir.join("toolbox").exists() || std::fs::read_dir(c.state_dir.join("toolbox")).unwrap().next().is_none());
        std::fs::remove_dir_all(d).unwrap();
    }
}
