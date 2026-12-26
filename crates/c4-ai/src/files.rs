//! The files that go along with a question: a copy of each for an AI that can open it, and the words out of the others.

use c4_ctx::c4_core::{place, unescape};
use c4_ctx::{json, AreaError, AreaResult};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// More than a proposal ever has, and still something an AI can read.
const MOST: usize = 400_000;

type Pdf = fn(Vec<u8>) -> Result<Vec<String>, String>;
static PDF: OnceLock<Pdf> = OnceLock::new();
/// Who reads the words of a PDF here, a text for each page. This crate cannot: the reader is in the documentation area, and
/// that one stands on areas that ask an AI. Without it an AI still opens a PDF by itself, when it can.
pub fn read_pdf_with(f: Pdf) {
    let _ = PDF.set(f);
}

/// "~/proposal.pdf" as it is.
pub fn expand(path: &str) -> PathBuf {
    let path = path.trim();
    path.strip_prefix("~/").map_or_else(|| PathBuf::from(path), |rest| place::home().join(rest))
}

/// The letters after the last dot, small.
pub fn kind(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

/// The words of a file: `{ name, pages, text, cut }`.
pub fn read(path: &Path) -> AreaResult {
    let bad = |e: &str| AreaError::bad_request(format!("{} could not be read: {e}", path.display()));
    let bytes = std::fs::read(path).map_err(|e| bad(&e.to_string()))?;
    let kind = kind(path);
    let (pages, text) = match kind.as_str() {
        "pdf" => {
            let v = PDF.get().ok_or_else(|| bad("the words of a PDF cannot be read in this build"))?(bytes).map_err(|e| bad(&e))?;
            (v.len(), v.join("\n\n"))
        }
        "docx" => (0, word(&inside(&bytes, "word/document.xml").ok_or_else(|| bad("it is not a Word file"))?)),
        "xlsx" | "xlsm" => (0, sheets(&bytes).ok_or_else(|| bad("it is not an Excel file"))?),
        "htm" | "html" => (0, word(&String::from_utf8_lossy(&bytes))),
        "doc" | "xls" => return Err(AreaError::bad_request("This is the old Word or Excel format. Save it as .docx, .xlsx or .pdf first.")),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "heic" => return Err(AreaError::bad_request("This is a picture: there are no words to read in it.")),
        _ => (0, String::from_utf8(bytes).map_err(|_| bad("it is not a PDF, a Word file, an Excel file, a picture or a text"))?),
    };
    let text = tidy(&text);
    if text.is_empty() {
        return Err(AreaError::bad_request(if kind == "pdf" { "This PDF only holds pictures, no words." } else { "There are no words in this file." }));
    }
    let cut = text.chars().count() > MOST;
    Ok(json!({ "name": path.file_name().unwrap_or_default().to_string_lossy(), "pages": pages, "text": if cut { text.chars().take(MOST).collect() } else { text }, "cut": cut }))
}

/// What goes along: the names of the files that lie in `work` now for the AI to open, and the words of all that have some.
pub(crate) fn pack(files: &[PathBuf], sees: &[&str], who: &str, work: &Path) -> AreaResult<(Vec<String>, String)> {
    let (mut seen, mut words) = (vec![], String::new());
    for f in files {
        let kind = kind(f);
        let first = f.file_name().unwrap_or_default().to_string_lossy().to_string();
        if kind == "heic" {
            return Err(AreaError::bad_request(format!("{first} is a photo in Apple's own format, which no AI here can open. Send it as a JPG.")));
        }
        let opens = sees.contains(&kind.as_str());
        if opens {
            // Two files of one name from two folders.
            let name = (1..).map(|n| if n == 1 { first.clone() } else { format!("{n} {first}") }).find(|n| !work.join(n).exists()).unwrap_or(first.clone());
            std::fs::copy(f, work.join(&name)).map_err(|e| AreaError::bad_request(format!("{} could not be read: {e}", f.display())))?;
            seen.push(name);
        }
        // The words of a PDF go along at once: opening it is only needed for its drawings.
        if !opens || kind == "pdf" {
            match read(f) {
                Ok(v) => words += &format!("\n\n## {first}\n\n{}{}", v["text"].as_str().unwrap_or(""), if v["cut"] == true { "\n\n(The file goes on. Only this part fits.)" } else { "" }),
                Err(_) if opens => {}
                Err(e) if ["png", "jpg", "jpeg", "webp", "gif", "pdf"].contains(&kind.as_str()) => return Err(AreaError::bad_request(format!("{} {who} cannot look at it. Leave {first} out, or pick another AI in Settings.", e.message))),
                Err(e) => return Err(e),
            }
        }
    }
    Ok((seen, words))
}

/// No spaces at the end of a line, and never more than one empty line.
fn tidy(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut gap = false;
    for l in s.lines().map(str::trim_end) {
        if l.trim().is_empty() {
            gap = true;
            continue;
        }
        if !out.is_empty() { out.push_str(if gap { "\n\n" } else { "\n" }) }
        out.push_str(l);
        gap = false;
    }
    out
}

fn inside(bytes: &[u8], name: &str) -> Option<String> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let mut out = vec![];
    z.by_name(name).ok()?.take(80_000_000).read_to_end(&mut out).ok()?;
    Some(String::from_utf8_lossy(&out).into_owned())
}

/// The tags of an XML or HTML text and the words between them: `(tag, its attributes, the words after it)`.
fn tags(s: &str) -> impl Iterator<Item = (&str, &str, &str)> {
    s.split('<').skip(1).filter_map(|p| {
        let (tag, after) = p.split_once('>')?;
        let (name, rest) = tag.split_at(tag.find(|c: char| c.is_whitespace()).unwrap_or(tag.len()));
        Some((name.trim_end_matches('/'), rest, after))
    })
}
fn plain(s: &str) -> String {
    unescape(&s.replace("&nbsp;", " "))
}

/// Paragraphs are lines, the cells of a row stand beside each other.
fn word(xml: &str) -> String {
    let html = !xml.contains("<w:");
    let mut out = String::new();
    let (mut hide, mut cell) = (false, false);
    for (tag, _, words) in tags(xml) {
        match tag.replacen("w:", "", 1).to_lowercase().as_str() {
            "script" | "style" | "head" => hide = true,
            "/script" | "/style" | "/head" => hide = false,
            "/p" if cell => out.push(' '),
            "/p" | "br" | "/tr" | "/li" | "/h1" | "/h2" | "/h3" | "/h4" | "/div" => out.push('\n'),
            "tc" | "td" | "th" => cell = true,
            "/tc" | "/td" | "/th" => {
                cell = false;
                out.push('\t');
            }
            "tab" => out.push('\t'),
            _ => {}
        }
        if !hide && (html || tag == "w:t") { out.push_str(&plain(words)) }
    }
    out
}

/// Every sheet, a line for each row.
fn sheets(bytes: &[u8]) -> Option<String> {
    let book = inside(bytes, "xl/workbook.xml")?;
    let mut shared: Vec<String> = vec![];
    for (tag, _, words) in tags(&inside(bytes, "xl/sharedStrings.xml").unwrap_or_default()) {
        if tag == "si" { shared.push(String::new()) }
        if let ("t", Some(s)) = (tag, shared.last_mut()) { s.push_str(&plain(words)) }
    }
    let names: Vec<String> = tags(&book).filter(|t| t.0 == "sheet").map(|t| t.1.split("name=\"").nth(1).and_then(|n| n.split('"').next()).map(plain).unwrap_or_default()).collect();
    let mut out = String::new();
    for (i, name) in names.iter().enumerate() {
        let Some(xml) = inside(bytes, &format!("xl/worksheets/sheet{}.xml", i + 1)) else { continue };
        out.push_str(&format!("{name}\n"));
        let (mut row, mut is_shared): (Vec<String>, bool) = (vec![], false);
        for (tag, at, words) in tags(&xml) {
            match tag {
                "row" => row.clear(),
                "c" => is_shared = at.contains("t=\"s\""),
                "v" | "t" => row.push(if is_shared { words.trim().parse::<usize>().ok().and_then(|n| shared.get(n)).cloned().unwrap_or_default() } else { plain(words) }),
                "/row" if row.iter().any(|c| !c.trim().is_empty()) => {
                    out.push_str(&row.join(" | "));
                    out.push('\n');
                }
                _ => {}
            }
        }
        out.push('\n');
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn packed(files: &[(&str, &str)]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        for (n, t) in files {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(t.as_bytes()).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn each_ai_gets_what_it_can_open_and_the_words_of_the_rest() {
        let d = tempfile::tempdir().unwrap();
        let (from, other, work) = (d.path().join("a"), d.path().join("b"), d.path().join("w"));
        for p in [&from, &other, &work] { std::fs::create_dir(p).unwrap() }
        let put = |dir: &Path, n: &str, b: &[u8]| { std::fs::write(dir.join(n), b).unwrap(); dir.join(n) };
        let doc = "<w:document><w:p><w:r><w:t>Kitchen &amp; Bar</w:t></w:r></w:p><w:tbl><w:tr><w:tc><w:p><w:r><w:t>Dimmer</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>4</w:t></w:r></w:p></w:tc></w:tr></w:tbl></w:document>";
        let sheet = packed(&[
            ("xl/workbook.xml", "<workbook><sheets><sheet name=\"Lights\"/></sheets></workbook>"),
            ("xl/sharedStrings.xml", "<sst><si><t>Kitchen</t></si></sst>"),
            ("xl/worksheets/sheet1.xml", "<worksheet><row><c t=\"s\"><v>0</v></c><c><v>6</v></c></row></worksheet>"),
        ]);
        let files = [put(&from, "offer.docx", &packed(&[("word/document.xml", doc)])), put(&from, "count.xlsx", &sheet), put(&from, "plan.png", b"x"), put(&other, "plan.png", b"y"), put(&from, "note.txt", b"Call him\n\n\n\nfirst  \n")];
        let (seen, words) = pack(&files, &["png", "pdf"], "Claude Code", &work).unwrap();
        assert_eq!(seen, ["plan.png", "2 plan.png"]);
        assert_eq!(std::fs::read(work.join("2 plan.png")).unwrap(), b"y");
        assert_eq!(words, "\n\n## offer.docx\n\nKitchen & Bar\nDimmer \t4\n\n## count.xlsx\n\nLights\nKitchen | 6\n\n## note.txt\n\nCall him\n\nfirst");
        // One that sees no pictures says so instead of leaving it out silently.
        assert!(pack(&files[2..3], &[], "This AI", &work).unwrap_err().message.contains("This AI cannot look at it"));
        assert!(pack(&[put(&from, "old.doc", b"x")], &[], "", &work).unwrap_err().message.contains("old Word"));
        assert!(pack(&[from.join("gone.txt")], &[], "", &work).unwrap_err().message.contains("could not be read"));
    }
}
