//! One search over everything: names of guides and products, the help, and the words of every guide
//! and note kept on this computer, with the line where it was found.

use crate::desk::Desk;
use crate::list::{self, Entry, Index};
use c4_ctx::{json, AreaResult, Value};
use std::ops::Range;

/// A text the way a search looks at it: small letters, one space for any gap, plain quotes and
/// dashes, words that were cut at the end of a line in one piece. It knows where each letter came from.
pub struct Plain {
    letters: Vec<char>,
    /// Byte places in the original: where a letter starts and ends.
    at: Vec<(u32, u32)>,
}
impl Plain {
    pub fn new(text: &str) -> Plain {
        let mut p = Plain { letters: Vec::with_capacity(text.len()), at: Vec::with_capacity(text.len()) };
        let mut it = text.char_indices().peekable();
        while let Some((i, c)) = it.next() {
            let end = (i + c.len_utf8()) as u32;
            if c.is_whitespace() {
                if p.letters.last().is_some_and(|l| *l != ' ') {
                    p.letters.push(' ');
                    p.at.push((i as u32, end));
                }
                continue;
            }
            // "instal-\nlation" is one word.
            if c == '-' && it.peek().is_some_and(|(_, n)| *n == '\n') && p.letters.last().is_some_and(|l| l.is_alphabetic()) {
                let mut rest = text[i + 1..].trim_start().chars();
                if rest.next().is_some_and(char::is_lowercase) {
                    while it.peek().is_some_and(|(_, n)| n.is_whitespace()) {
                        it.next();
                    }
                    continue;
                }
            }
            let c = match c {
                '’' | '‘' | '`' => '\'',
                '“' | '”' => '"',
                '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
                '\u{ad}' => continue,
                c => c,
            };
            for l in c.to_lowercase() {
                p.letters.push(l);
                p.at.push((i as u32, end));
            }
        }
        p
    }
    /// Every place of what is asked, as pieces of the original text.
    pub fn find(&self, what: &str) -> Vec<Range<usize>> {
        self.places(what, false)
    }
    /// Only where a word begins: "reset" is in "factory reset" and not in "preset".
    pub fn starts(&self, what: &str) -> Vec<Range<usize>> {
        self.places(what, true)
    }
    fn places(&self, what: &str, starts: bool) -> Vec<Range<usize>> {
        let want = Plain::new(what.trim()).letters;
        if want.is_empty() || want.len() > self.letters.len() {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut i = 0;
        while i + want.len() <= self.letters.len() {
            if self.letters[i] == want[0] && self.letters[i..i + want.len()] == want[..] && (!starts || between(i.checked_sub(1).map(|b| self.letters[b]), want[0])) {
                out.push(self.at[i].0 as usize..self.at[i + want.len() - 1].1 as usize);
                i += want.len();
            } else {
                i += 1;
            }
        }
        out
    }
}

/// A word begins at this letter. Numbers begin words too: "CORE5" has "5". Scripts without gaps between
/// words may begin one anywhere.
fn between(before: Option<char>, c: char) -> bool {
    before.is_none_or(|b| !b.is_alphanumeric() || !c.is_alphanumeric() || b.is_ascii_digit() != c.is_ascii_digit() || c as u32 >= 0x2e80)
}
/// Where a word of the text begins with it.
fn begins(low: &str, w: &str) -> Option<usize> {
    let c = w.chars().next()?;
    low.match_indices(w).map(|(i, _)| i).find(|i| between(low[..*i].chars().next_back(), c))
}
/// Small letters and plain dashes, so that a number is found however its dashes were printed.
fn small(text: &str) -> String {
    let odd = |c: char| matches!(c, '\u{2010}'..='\u{2015}' | '\u{2212}');
    let low = text.to_lowercase();
    if low.contains(odd) {
        low.replace(odd, "-")
    } else {
        low
    }
}

/// The words of a question, small, without the commas around them.
pub fn words(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in small(text).split_whitespace() {
        let w = w.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
        if !w.is_empty() && !out.contains(&w) {
            out.push(w);
        }
    }
    out
}
fn squeeze(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}
/// Some word of the text starts with it, or it is a number written another way ("core5", "CORE 5").
fn has(low: &str, squeezed: &str, w: &str) -> bool {
    if low.split(|c: char| !c.is_alphanumeric()).any(|t| t.starts_with(w)) {
        return true;
    }
    let s = squeeze(w);
    s.len() > 3 && s.chars().any(|c| c.is_ascii_digit()) && squeezed.contains(&s)
}

/// The guides of the list whose name, product or model number has every word.
fn in_list(x: &Index, words: &[String]) -> Vec<(u32, usize)> {
    let mut out: Vec<(u32, usize)> = Vec::new();
    for (n, e) in x.list.docs.iter().enumerate() {
        let kind = list::plain_kind(&e.kind);
        let title = format!("{} {kind}", e.title).to_lowercase();
        let st = squeeze(&title);
        let titled = words.iter().filter(|w| has(&title, &st, w)).count();
        if titled < words.len() {
            let mut more = title.clone();
            for p in &e.products {
                let p = &x.list.products[*p];
                more.push_str(&format!(" {} {}", p.name, p.sku));
            }
            let more = more.to_lowercase();
            let sm = squeeze(&more);
            if !words.iter().all(|w| has(&more, &sm, w)) {
                continue;
            }
        }
        // Title first, useful kinds first, short names first.
        let score = titled as u32 * 1000 + (100 - e.order().min(100) as u32) * 5 + 60u32.saturating_sub(e.title.len() as u32);
        out.push((score, n));
    }
    out.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| x.list.docs[a.1].title.cmp(&x.list.docs[b.1].title)));
    out
}

fn entry(kept: &crate::store::Kept, e: &Entry) -> Value {
    json!({ "id": e.id, "title": e.title, "kind": list::plain_kind(&e.kind), "format": e.format, "revision": e.revision, "saved": kept.saved.contains_key(&e.id), "link": crate::links::address(&e.id), "here": !matches!(e.format.as_str(), "zip" | "movie" | "doc" | "docx" | "exe"), "more": e.order() >= list::MORE })
}

/// The line that says most about it, cut to a readable length around the find.
fn best_line(text: &str, words: &[String], whole: &str) -> Option<(u32, String)> {
    let mut best: Option<(u32, &str, usize)> = None;
    for l in text.lines() {
        let low = small(l);
        let n = words.iter().filter(|w| begins(&low, w).is_some()).count() as u32;
        if n == 0 {
            continue;
        }
        let score = n * 10 + if words.len() > 1 && low.contains(whole) { 25 } else { 0 };
        if best.is_none_or(|(s, ..)| score > s) {
            let at = words.iter().filter_map(|w| begins(&low, w)).min().unwrap_or(0);
            best = Some((score, l, at));
        }
    }
    let (score, l, at) = best?;
    let l = l.replace('\t', "  ");
    if l.chars().count() <= 170 {
        return Some((score, l.trim().to_string()));
    }
    // Small letters can be longer than big ones in odd scripts: take the nearest whole letter.
    let from = l.char_indices().map(|(i, _)| i).take_while(|i| *i <= at.saturating_sub(50)).last().unwrap_or(0);
    let cut: String = l[from..].chars().take(165).collect();
    Some((score, format!("{}{}...", if from > 0 { "..." } else { "" }, cut.trim())))
}

/// `search`.
pub async fn search(d: &Desk, text: &str, limit: usize) -> AreaResult {
    let asked = words(text);
    let whole = small(text).split_whitespace().collect::<Vec<_>>().join(" ");
    if asked.is_empty() {
        return Ok(json!({ "text": text, "guides": [], "inside": [], "help": [], "total": { "guides": 0, "inside": 0, "help": 0 } }));
    }
    let kept = d.store.kept();
    let mut problem = None;
    let (guides, guides_total) = match d.index().await {
        Ok(x) => {
            let hits = in_list(&x, &asked);
            (hits.iter().take(limit).map(|(_, n)| entry(&kept, &x.list.docs[*n])).collect::<Vec<_>>(), hits.len())
        }
        Err(e) => {
            problem = Some(e.message);
            (Vec::new(), 0)
        }
    };
    let (help, help_total, help_ready) = match d.help().await {
        Ok(h) => {
            let hits = h.find(&asked);
            (hits.iter().take(limit).map(|t| json!({ "id": t.id, "title": t.title, "line": t.says, "saved": kept.saved.contains_key(&t.id) })).collect::<Vec<_>>(), hits.len(), h.words.is_some())
        }
        Err(e) => {
            problem.get_or_insert(e.message);
            (Vec::new(), 0, false)
        }
    };
    let (store, saved, w) = (d.store.clone(), kept.saved.clone(), asked.clone());
    let mut inside = tokio::task::spawn_blocking(move || {
        let mut out: Vec<(u32, Value)> = Vec::new();
        for (id, s) in &saved {
            let title = s.title.to_lowercase();
            let st = squeeze(&title);
            let mut of_this: Vec<(u32, Value)> = Vec::new();
            for (n, p) in store.words(s).iter().enumerate() {
                let low = small(p);
                let here = w.iter().filter(|w| begins(&low, w).is_some()).count();
                if here == 0 || !w.iter().all(|x| begins(&low, x).is_some() || has(&title, &st, x)) {
                    continue;
                }
                if let Some((score, line)) = best_line(p, &w, &whole) {
                    of_this.push((score, json!({ "id": id, "title": s.title, "kind": s.kind, "page": n + 1, "pages": s.pages, "line": line, "saved": true })));
                }
            }
            of_this.sort_by_key(|h| std::cmp::Reverse(h.0));
            out.extend(of_this.into_iter().take(4));
        }
        for n in store.notes() {
            let (low, about) = (small(&n.text), small(&n.about));
            let named = |x: &str| begins(&about, x).is_some() || n.key.contains(x);
            if w.iter().all(|x| begins(&low, x).is_some() || named(x)) {
                // Found by its name only: then its first line.
                let first = || n.text.lines().find(|l| !l.trim().is_empty()).map(|l| (5, l.chars().take(165).collect::<String>()));
                if let Some((score, line)) = best_line(&n.text, &w, &whole).or_else(first) {
                    // What the person wrote down is what the person looks for.
                    out.push((score + 50, json!({ "id": format!("note/{}", n.key), "title": format!("My notes: {}", n.about), "kind": "Note", "page": 1, "pages": 1, "line": line, "saved": true })));
                }
            }
        }
        out.sort_by_key(|h| std::cmp::Reverse(h.0));
        out
    })
    .await
    .unwrap_or_default();
    let inside_total = inside.len();
    inside.truncate(limit);
    Ok(json!({
        "text": text,
        "guides": guides,
        "inside": inside.into_iter().map(|h| h.1).collect::<Vec<_>>(),
        "help": help,
        "total": { "guides": guides_total, "inside": inside_total, "help": help_total },
        "help_complete": help_ready,
        "problem": problem,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_find_is_where_it_stands() {
        let t = "Press “ID”  four\ntimes to instal-\nlation mode. 120\u{2011}volt, ÄÖ press.";
        let p = Plain::new(t);
        let at = |w: &str| p.find(w).into_iter().map(|r| &t[r]).collect::<Vec<_>>();
        assert_eq!(at("press"), ["Press", "press"]);
        assert_eq!(at("\"id\" four times"), ["“ID”  four\ntimes"]);
        assert_eq!(at("INSTALLATION"), ["instal-\nlation"]);
        assert_eq!(at("120-volt"), ["120\u{2011}volt"]);
        assert_eq!(at("äö"), ["ÄÖ"]);
        assert!(at("").is_empty() && at("nothing").is_empty() && Plain::new("").find("a").is_empty());
        let t = "Preset, then RESET. Factory-reset CORE5";
        let at = |w: &str| Plain::new(t).starts(w).into_iter().map(|r| r.start).collect::<Vec<_>>();
        assert_eq!((at("reset"), at("5"), at("ore5")), (vec![13, 28], vec![38], vec![]));
    }

    #[test]
    fn the_best_line_is_shown() {
        let t = "Reset\nHold ID for ten seconds to reset the example\nOther";
        assert_eq!(best_line(t, &words("reset example"), "reset example").unwrap().1, "Hold ID for ten seconds to reset the example");
        let long = format!("{} reset here {}", "word ".repeat(60), "more ".repeat(60));
        let l = best_line(&long, &words("reset"), "reset").unwrap().1;
        assert!(l.starts_with("...") && l.ends_with("...") && l.contains("reset here") && l.len() < 180, "{l}");
        assert_eq!(words(" C4-Example5,  (reset) reset! "), ["c4-example5", "reset"]);
        // Not inside a word, and with any dash.
        assert!(best_line("Preset level", &words("reset"), "reset").is_none());
        assert_eq!(best_line("One\nThe C4\u{2011}EX\u{2011}5 lamp", &words("C4-EX-5"), "c4-ex-5").unwrap().1, "The C4\u{2011}EX\u{2011}5 lamp");
        assert_eq!(begins("wired c4-l-kcb", "kcb"), Some(11));
    }
}
