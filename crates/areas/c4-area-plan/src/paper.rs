//! The words of a proposal: out of a PDF, a Word file, an Excel file or a plain text. The reading is that of [`c4_ai`], which
//! every AI here uses too; the PDF reader of the documentation area is given to it here.

use c4_area_docs::pdf;
use c4_ctx::{AreaError, AreaResult};
use std::path::Path;

pub fn read(path: &Path) -> AreaResult {
    c4_ai::read_pdf_with(|bytes| Ok(pdf::words(&pdf::load(bytes)?)));
    c4_ai::files::read(path)
}

/// The words alone, off the program's own threads: a big PDF takes a while.
pub async fn words(path: std::path::PathBuf) -> AreaResult<String> {
    let v = tokio::task::spawn_blocking(move || read(&path)).await.map_err(|e| AreaError::internal(e.to_string()))??;
    Ok(v["text"].as_str().unwrap_or("").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn packed(files: &[(&str, &str)]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        for (n, t) in files { z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap(); z.write_all(t.as_bytes()).unwrap() }
        z.finish().unwrap().into_inner()
    }
    fn of(name: &str, bytes: &[u8]) -> Result<String, String> {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join(name);
        std::fs::write(&p, bytes).unwrap();
        read(&p).map(|v| v["text"].as_str().unwrap().to_string()).map_err(|e| e.message)
    }

    #[test]
    fn words_out_of_every_kind_of_file() {
        assert_eq!(of("a.pdf", &c4_area_docs::sample::pdf(&[&["Kitchen", "4 dimmers"], &["Theater"]])).unwrap().split_whitespace().collect::<Vec<_>>(), ["Kitchen", "4", "dimmers", "Theater"]);
        let doc = "<w:document><w:body><w:p><w:r><w:t>Kitchen &amp; Bar</w:t></w:r></w:p><w:p/><w:tbl><w:tr><w:tc><w:p><w:r><w:t>Dimmer</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t xml:space=\"preserve\">4 </w:t></w:r><w:r><w:t>pieces</w:t></w:r></w:p></w:tc></w:tr></w:tbl></w:body></w:document>";
        assert_eq!(of("a.docx", &packed(&[("word/document.xml", doc)])).unwrap(), "Kitchen & Bar\nDimmer \t4 pieces");
        let xl = packed(&[
            ("xl/workbook.xml", "<workbook><sheets><sheet name=\"Lights\" sheetId=\"1\"/></sheets></workbook>"),
            ("xl/sharedStrings.xml", "<sst><si><t>Kitchen</t></si><si><r><t>Can</t></r><r><t>s</t></r></si></sst>"),
            ("xl/worksheets/sheet1.xml", "<worksheet><sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c><c r=\"B1\" t=\"s\"><v>1</v></c><c r=\"C1\"><v>6</v></c></row><row r=\"2\"/></sheetData></worksheet>"),
        ]);
        assert_eq!(of("a.xlsx", &xl).unwrap(), "Lights\nKitchen | Cans | 6");
        assert_eq!(of("a.html", b"<html><head><title>x</title></head><body><h1>Offer</h1><p>Two <b>TVs</b></p></body></html>").unwrap(), "Offer\nTwo TVs");
        assert_eq!(of("a.txt", b"one  \n\n\n\ntwo\n").unwrap(), "one\n\ntwo");
    }

    #[test]
    fn what_cannot_be_read_says_why() {
        assert!(of("a.pdf", b"nothing").unwrap_err().contains("not a PDF") && of("a.docx", b"nothing").unwrap_err().contains("not a Word file") && of("a.jpg", &[1, 2]).unwrap_err().contains("picture"));
        assert!(of("a.bin", &[0xff, 0xfe, 0x00]).unwrap_err().contains("could not be read") && of("a.txt", b"  \n").unwrap_err().contains("no words"));
    }
}
