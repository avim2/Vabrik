// What Word, Excel and PowerPoint files have in common: a zip archive of XML parts, and which part points to which.
use std::io::Write;

/// text in XML: what has a meaning there is written out, and letters XML does not know are left out
pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => o += "&amp;",
            '<' => o += "&lt;",
            '>' => o += "&gt;",
            '"' => o += "&quot;",
            '\t' | '\n' | '\r' => o.push(c),
            c if (c as u32) < 32 || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => o.push(c),
        }
    }
    o
}
pub const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
pub const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// what a chart is called in such a file, and what stands for it in a page
pub const CHART: &str = "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";
pub fn chart_at(id: &str) -> String {
    format!("<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" r:id=\"{id}\"/></a:graphicData></a:graphic>")
}

/// the parts of one file, in their order
#[derive(Default)]
pub struct Parts {
    all: Vec<(String, Vec<u8>)>,
    /// the kind of each part, as [Content_Types].xml has it
    kinds: Vec<(String, String)>,
}
impl Parts {
    pub fn xml(&mut self, name: &str, kind: &str, text: String) {
        self.kinds.push((name.into(), kind.into()));
        self.all.push((name.into(), format!("{HEAD}{text}").into_bytes()));
    }
    pub fn raw(&mut self, name: &str, b: Vec<u8>) {
        if !self.all.iter().any(|a| a.0 == name) {
            self.all.push((name.into(), b));
        }
    }
    /// what `of` points to: (id, kind, target, outside of the file)
    pub fn rels(&mut self, of: &str, l: &[(String, String, String, bool)]) {
        let (dir, file) = of.rsplit_once('/').map_or(("", of), |x| x);
        let name = if dir.is_empty() { format!("_rels/{file}.rels") } else { format!("{dir}/_rels/{file}.rels") };
        let t: String = l.iter().map(|(id, k, to, out)| format!("<Relationship Id=\"{id}\" Type=\"{}\" Target=\"{}\"{}/>", if k.contains("://") { k.clone() } else { format!("{REL}/{k}") }, esc(to), if *out { " TargetMode=\"External\"" } else { "" })).collect();
        self.all.push((name, format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{t}</Relationships>").into_bytes()));
    }
    /// a chart in the folder `dir` of the file ("word", "ppt"), with the numbers it is made of in a small Excel file beside it
    pub fn chart(&mut self, dir: &str, n: usize, c: &super::chart::Chart, when: &str) {
        let name = format!("{dir}/charts/chart{n}.xml");
        self.xml(&name, CHART, c.xml("Data", true, if dir == "ppt" { 1500 } else { 1000 }));
        self.raw(&format!("{dir}/embeddings/numbers{n}.xlsx"), c.book(when));
        self.rels(&name, &[("rId1".into(), "package".into(), format!("../embeddings/numbers{n}.xlsx"), false)]);
    }
    /// the two parts that say what it is called and what made it
    pub fn props(&mut self, title: &str, when: &str) {
        self.xml(
            "docProps/core.xml",
            "application/vnd.openxmlformats-package.core-properties+xml",
            format!("<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><dc:title>{}</dc:title><dcterms:created xsi:type=\"dcterms:W3CDTF\">{when}</dcterms:created><dcterms:modified xsi:type=\"dcterms:W3CDTF\">{when}</dcterms:modified></cp:coreProperties>", esc(title)),
        );
        self.xml("docProps/app.xml", "application/vnd.openxmlformats-officedocument.extended-properties+xml", "<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\"><Application>Vabrik</Application></Properties>".into());
    }
    /// the file. `main` is the part that a program opens first
    pub fn file(mut self, main: &str) -> Vec<u8> {
        let id = |n: usize| format!("rId{n}");
        let mut l = vec![(id(1), "officeDocument".to_string(), main.to_string(), false)];
        if self.all.iter().any(|a| a.0 == "docProps/core.xml") {
            l.push((id(2), "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties".into(), "docProps/core.xml".into(), false));
            l.push((id(3), "extended-properties".into(), "docProps/app.xml".into(), false));
        }
        self.rels("", &l);
        let kinds: String = self.kinds.iter().map(|(n, k)| format!("<Override PartName=\"/{n}\" ContentType=\"{k}\"/>")).collect();
        let types = format!("{HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpg\" ContentType=\"image/jpeg\"/><Default Extension=\"xlsx\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet\"/>{kinds}</Types>");
        // (Office looks for this one first)
        self.all.insert(0, ("[Content_Types].xml".into(), types.into_bytes()));
        zip(&self.all)
    }
}
/// a zip archive of these files. The time in it is always the same, so that the same text gives the same file
pub fn zip(all: &[(String, Vec<u8>)]) -> Vec<u8> {
    let (mut out, mut list): (Vec<u8>, Vec<u8>) = (vec![], vec![]);
    for (name, b) in all {
        let mut crc = flate2::Crc::new();
        crc.update(b);
        let mut z = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::default());
        let packed = z.write_all(b).and_then(|_| z.finish()).ok().filter(|p| p.len() < b.len());
        let (way, data) = packed.as_deref().map_or((0u16, b.as_slice()), |p| (8, p));
        let at = out.len() as u32;
        let mut h: Vec<u8> = vec![];
        // needs version 2.0, names in UTF-8, how it is packed, 1 January 1980
        for v in [20u16, 0x0800, way, 0, 0x21] {
            h.extend(v.to_le_bytes());
        }
        for v in [crc.sum(), data.len() as u32, b.len() as u32] {
            h.extend(v.to_le_bytes());
        }
        h.extend((name.len() as u16).to_le_bytes());
        h.extend(0u16.to_le_bytes());
        out.extend(b"PK\x03\x04");
        out.extend(&h);
        out.extend(name.as_bytes());
        out.extend(data);
        list.extend(b"PK\x01\x02");
        list.extend(20u16.to_le_bytes());
        list.extend(&h);
        list.extend([0u8; 10]);
        list.extend(at.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let (at, n) = (out.len() as u32, all.len() as u16);
    out.extend(&list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend([n.to_le_bytes(), n.to_le_bytes()].concat());
    out.extend([(list.len() as u32).to_le_bytes(), at.to_le_bytes()].concat());
    out.extend([0, 0]);
    out
}
/// one part of such a file as text, for the tests
#[cfg(test)]
pub fn part(f: &[u8], name: &str) -> String {
    let n = |i: usize, l: usize| f[i..i + l].iter().rev().fold(0usize, |a, b| a << 8 | *b as usize);
    let mut i = 0;
    while f[i..].starts_with(b"PK\x03\x04") {
        let (way, size, words, more) = (n(i + 8, 2), n(i + 18, 4), n(i + 26, 2), n(i + 28, 2));
        let at = i + 30 + words + more;
        if &f[i + 30..i + 30 + words] == name.as_bytes() {
            let mut t = String::new();
            let b = &f[at..at + size];
            if way == 0 { return String::from_utf8(b.to_vec()).unwrap() }
            std::io::Read::read_to_string(&mut flate2::read::DeflateDecoder::new(b), &mut t).unwrap();
            return t;
        }
        i = at + size;
    }
    panic!("no {name}")
}
