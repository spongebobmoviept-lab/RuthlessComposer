//! A made-up PDF for tests, so that nobody's document has to be in the repository.

/// Pages of lines. A tab starts a second column. The first line of a page is a big heading and a
/// line of the contents list; "[to 2]" at the end of a line makes it a link to page 2, "[to 2 from 300]" to what is 300
/// points down there, and "[to 2 part 100 200 300 260]" to that part of it. A line with "[late]" at its end stands in its
/// place and is drawn after all others.
pub fn pdf(pages: &[&[&str]]) -> Vec<u8> {
    let n = pages.len();
    let (page, content, chapter) = (|i: usize| 5 + i * 3, |i: usize| 6 + i * 3, |i: usize| 7 + i * 3);
    let esc = |s: &str| s.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)");
    let mut objects = vec![
        format!("<< /Type /Catalog /Pages 2 0 R /Outlines 4 0 R >>"),
        format!("<< /Type /Pages /Count {n} /Kids [{}] >>", (0..n).map(|i| format!("{} 0 R", page(i))).collect::<Vec<_>>().join(" ")),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_string(),
        format!("<< /Type /Outlines /First {} 0 R /Last {} 0 R /Count {n} >>", chapter(0), chapter(n.max(1) - 1)),
    ];
    for (i, lines) in pages.iter().enumerate() {
        let (mut draw, mut late, mut links) = (String::new(), String::new(), String::new());
        for (k, l) in lines.iter().enumerate() {
            let (y, size) = (792 - 88 - k * 24, if k == 0 { 18 } else { 12 });
            let (l, to) = match l.split_once(" [to ") {
                Some((l, to)) => (l, to.trim_end_matches(']')),
                None => (*l, ""),
            };
            let (l, draw) = match l.strip_suffix(" [late]") { Some(l) => (l, &mut late), None => (l, &mut draw) };
            for (c, part) in l.split('\t').enumerate().filter(|p| !p.1.is_empty()) {
                draw.push_str(&format!("BT /F1 {size} Tf {} {y} Td ({}) Tj ET\n", 72 + c * 180, esc(part)));
            }
            let to: Vec<&str> = to.split(' ').collect();
            let at = |i: usize| to.get(i).and_then(|n| n.parse::<i32>().ok()).unwrap_or(0);
            let how = match to.get(1) { Some(&"from") => format!("/FitH {}", 792 - at(2)), Some(&"part") => format!("/FitR {} {} {} {}", at(2), 792 - at(5), at(4), 792 - at(3)), _ => "/Fit".to_string() };
            if at(0) > 0 {
                links.push_str(&format!("<< /Type /Annot /Subtype /Link /Rect [72 {} 300 {}] /Border [0 0 0] /Dest [{} 0 R {how}] >> ", y - 4, y + 12, page(at(0) as usize - 1)));
            }
        }
        draw.push_str(&late);
        // A box and a line, so that a page is not only letters.
        draw.push_str("0.2 0.45 0.8 rg 72 90 160 60 re f 0.6 G 2 w 72 200 m 540 200 l S\n");
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R /Annots [{links}] >>", content(i)));
        objects.push(format!("<< /Length {} >>\nstream\n{draw}endstream", draw.len()));
        let next = if i + 1 < n { format!("/Next {} 0 R", chapter(i + 1)) } else { String::new() };
        objects.push(format!("<< /Title ({}) /Parent 4 0 R {next} /Dest [{} 0 R /Fit] >>", esc(lines.first().unwrap_or(&"Page")), page(i)));
    }
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut at = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        at.push(out.len());
        out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).into_bytes());
    }
    let table = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).into_bytes());
    for a in at {
        out.extend(format!("{a:010} 00000 n \n").into_bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n", objects.len() + 1).into_bytes());
    out
}
