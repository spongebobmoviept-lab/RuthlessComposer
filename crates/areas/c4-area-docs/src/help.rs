//! The Composer Pro help: its contents list, and the word index the help brings for its own
//! search box. With both kept here every topic can be found without opening a page of it.

use crate::links::HELP;
use crate::net::{How, Miss, Net};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Help {
    pub read_on: i64,
    /// In the order of the contents list.
    pub topics: Vec<Topic>,
    /// `None` until the word index was read.
    pub words: Option<Words>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Topic {
    /// Empty for a heading without a page of its own.
    pub id: String,
    pub title: String,
    pub depth: usize,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Words {
    pub pages: Vec<About>,
    /// A word, and the places in `pages` that have it.
    pub at: BTreeMap<String, Vec<u16>>,
}
/// How the help itself describes a page.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct About {
    pub id: String,
    pub title: String,
    pub says: String,
}

async fn data(net: &dyn Net, path: &str) -> Result<Value, Miss> {
    let got = net.ask(How::Get, &format!("{HELP}{path}")).await?;
    let text = String::from_utf8_lossy(&got.body).to_string();
    parse(&text).ok_or_else(|| Miss::Odd("the help is made in a new way".into()))
}
fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map(Vec::as_slice).unwrap_or_default()
}
fn id(path: &str) -> String {
    let p = path.trim_start_matches("../").trim_start_matches('/');
    let p = p.strip_prefix("content/").or(p.strip_prefix("Content/")).unwrap_or(p);
    format!("help/{}", p.split('#').next().unwrap_or("").to_lowercase())
}

/// Read the contents list: the description of the help, the tree and the titles (4 small files).
pub async fn contents(net: &dyn Net, now: i64) -> Result<Help, Miss> {
    let about = net.ask(How::Get, &format!("{HELP}Data/HelpSystem.xml")).await?;
    let about = String::from_utf8_lossy(&about.body).to_string();
    let toc = about.split(" Toc=\"").nth(1).and_then(|r| r.split('"').next()).ok_or_else(|| Miss::Odd("the help has no contents list".into()))?.to_string();
    let tree = data(net, &toc).await?;
    let folder = toc.rsplit_once('/').map(|(d, _)| d).unwrap_or("Data/Tocs");
    let prefix = tree["prefix"].as_str().unwrap_or_default().to_string();
    let mut names = BTreeMap::new();
    for n in 0..tree["numchunks"].as_u64().unwrap_or(0).min(40) {
        titles(&data(net, &format!("{folder}/{prefix}{n}.js")).await?, &mut names);
    }
    let mut out = Help { read_on: now, ..Default::default() };
    walk(&tree["tree"], 0, &names, &mut out.topics);
    if out.topics.is_empty() {
        return Err(Miss::Odd("the help has no contents list".into()));
    }
    Ok(out)
}
fn titles(chunk: &Value, names: &mut BTreeMap<u64, (String, String)>) {
    for (path, v) in chunk.as_object().into_iter().flatten() {
        for (n, i) in list(v, "i").iter().enumerate() {
            let title = v["t"][n].as_str().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
            // "___" stands for a heading that has no page.
            names.insert(i.as_u64().unwrap_or(u64::MAX), (if path.starts_with("___") { String::new() } else { id(path) }, title));
        }
    }
}
fn walk(node: &Value, depth: usize, names: &BTreeMap<u64, (String, String)>, out: &mut Vec<Topic>) {
    for n in list(node, "n") {
        if let Some((id, title)) = n["i"].as_u64().and_then(|i| names.get(&i)).filter(|(_, t)| !t.is_empty()) {
            out.push(Topic { id: id.clone(), title: title.clone(), depth });
        }
        if depth < 12 {
            walk(n, depth + 1, names, out);
        }
    }
}

/// Read the word index of the help (about 15 small files).
pub async fn words(net: &dyn Net) -> Result<Words, Miss> {
    let about = data(net, "Data/Search.js").await?;
    let mut out = Words::default();
    for n in 0..list(&about, "t").len().min(60) {
        let chunk = data(net, &format!("Data/SearchTopic_Chunk{n}.js")).await?;
        for (k, v) in chunk.as_object().into_iter().flatten() {
            let Ok(k) = k.parse::<usize>() else { continue };
            if k > 20_000 {
                continue;
            }
            if out.pages.len() <= k {
                out.pages.resize(k + 1, About::default());
            }
            let text = |f: &str| v[f].as_str().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
            let (title, says) = (text("t"), text("a"));
            // The words of a page start with its title again.
            let says = says.strip_prefix(title.as_str()).map(|s| s.trim_start().to_string()).unwrap_or(says);
            out.pages[k] = About { id: id(v["u"].as_str().unwrap_or_default()), title, says };
        }
    }
    for n in 0..list(&about, "s").len().min(80) {
        let chunk = data(net, &format!("Data/SearchStem_Chunk{n}.js")).await?;
        for words in chunk.as_object().into_iter().flatten().filter_map(|(_, w)| w.as_object()) {
            for (w, at) in words {
                let at: Vec<u16> = at.as_array().into_iter().flatten().filter_map(|n| n.as_u64().and_then(|n| u16::try_from(n).ok())).collect();
                out.at.entry(w.to_lowercase()).or_default().extend(at);
            }
        }
    }
    Ok(out)
}

/// One topic that fits.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub id: String,
    pub title: String,
    pub says: String,
    pub score: u32,
}

impl Help {
    /// The topics that have every word: in the title first, then in the text.
    pub fn find(&self, words: &[String]) -> Vec<Hit> {
        if words.is_empty() {
            return Vec::new();
        }
        let mut out: Vec<Hit> = Vec::new();
        let in_title = |title: &str, w: &str| title.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|t| t.starts_with(w));
        if let Some(index) = &self.words {
            // For every word asked: the pages that have a word that starts with it.
            let sets: Vec<std::collections::HashSet<u16>> = words.iter().map(|w| index.at.range(w.clone()..).take_while(|(k, _)| k.starts_with(w.as_str())).flat_map(|(_, at)| at.iter().copied()).collect()).collect();
            for (n, p) in index.pages.iter().enumerate().filter(|(_, p)| !p.title.is_empty()) {
                let titled = words.iter().filter(|w| in_title(&p.title, w)).count();
                if words.iter().zip(&sets).all(|(w, s)| s.contains(&(n as u16)) || in_title(&p.title, w)) {
                    // A short title that is all about it beats a long one.
                    let score = titled as u32 * 100 + if titled == words.len() { 100u32.saturating_sub(p.title.len() as u32) } else { 0 };
                    out.push(Hit { id: p.id.clone(), title: p.title.clone(), says: p.says.clone(), score });
                }
            }
        }
        for t in self.topics.iter().filter(|t| !t.id.is_empty()) {
            if words.iter().all(|w| in_title(&t.title, w)) && !out.iter().any(|h| h.id == t.id) {
                out.push(Hit { id: t.id.clone(), title: t.title.clone(), says: String::new(), score: words.len() as u32 * 100 });
            }
        }
        // Some pages are there twice, the second time for the ? buttons of Composer Pro.
        let listed: std::collections::HashSet<&str> = self.topics.iter().map(|t| t.id.as_str()).collect();
        out.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.title.cmp(&b.title)).then_with(|| listed.contains(b.id.as_str()).cmp(&listed.contains(a.id.as_str()))));
        let mut seen = std::collections::HashSet::new();
        out.retain(|h| seen.insert(h.title.to_lowercase()));
        out
    }
}

/// `define({a:1,'b':["x"]});` as the help writes it: names without quotes, either kind of quotes,
/// commas left over at the end.
pub fn parse(js: &str) -> Option<Value> {
    let from = js.find("define(")? + 7;
    let mut p = Js { s: js.as_bytes(), text: js, at: from };
    let v = p.value(0)?;
    v.is_object().then_some(v)
}
struct Js<'a> {
    s: &'a [u8],
    text: &'a str,
    at: usize,
}
impl Js<'_> {
    fn next(&mut self) -> Option<u8> {
        while self.s.get(self.at).is_some_and(|b| b.is_ascii_whitespace() || *b == 0xef || *b == 0xbb || *b == 0xbf) {
            self.at += 1;
        }
        self.s.get(self.at).copied()
    }
    fn value(&mut self, deep: usize) -> Option<Value> {
        if deep > 60 {
            return None;
        }
        match self.next()? {
            b'{' => {
                self.at += 1;
                let mut m = serde_json::Map::new();
                loop {
                    match self.next()? {
                        b'}' => break,
                        b',' => self.at += 1,
                        q => {
                            let k = if q == b'"' || q == b'\'' { self.string()? } else { self.bare()? };
                            if self.next()? != b':' {
                                return None;
                            }
                            self.at += 1;
                            let v = self.value(deep + 1)?;
                            m.insert(k, v);
                        }
                    }
                }
                self.at += 1;
                Some(Value::Object(m))
            }
            b'[' => {
                self.at += 1;
                let mut l = Vec::new();
                loop {
                    match self.next()? {
                        b']' => break,
                        b',' => self.at += 1,
                        _ => l.push(self.value(deep + 1)?),
                    }
                }
                self.at += 1;
                Some(Value::Array(l))
            }
            b'"' | b'\'' => self.string().map(Value::String),
            _ => {
                let w = self.bare()?;
                Some(match w.as_str() {
                    "true" => Value::Bool(true),
                    "false" => Value::Bool(false),
                    "null" | "undefined" => Value::Null,
                    n => match n.parse::<i64>() {
                        Ok(i) => i.into(),
                        Err(_) => n.parse::<f64>().ok()?.into(),
                    },
                })
            }
        }
    }
    fn bare(&mut self) -> Option<String> {
        let from = self.at;
        while self.s.get(self.at).is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$' | b'.' | b'-' | b'+')) {
            self.at += 1;
        }
        (self.at > from).then(|| self.text[from..self.at].to_string())
    }
    fn string(&mut self) -> Option<String> {
        let q = self.s[self.at] as char;
        self.at += 1;
        let mut out = String::new();
        let mut it = self.text.get(self.at..)?.char_indices();
        while let Some((i, c)) = it.next() {
            if c == q {
                self.at += i + 1;
                return Some(out);
            }
            if c != '\\' {
                out.push(c);
                continue;
            }
            match it.next()?.1 {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => {}
                u @ ('u' | 'x') => {
                    let n = if u == 'u' { 4 } else { 2 };
                    let h: String = (0..n).filter_map(|_| it.next().map(|c| c.1)).collect();
                    out.push(u32::from_str_radix(&h, 16).ok().and_then(char::from_u32).unwrap_or(' '));
                }
                c => out.push(c),
            }
        }
        None
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::net::{Ask, Got};
    use std::collections::HashMap;

    /// A made-up help of five topics in the shape of the real one.
    pub fn sample() -> HashMap<String, String> {
        [
            ("Data/HelpSystem.xml", "<WebHelpSystem DefaultUrl=\"content/a/welcome.htm\" Toc=\"Data/Tocs/Example.js\" Index=\"Data/Index.js\">"),
            ("Data/Tocs/Example.js", "define({numchunks:1,prefix:'Example_Chunk',chunkstart:['/content/a/welcome.htm'],tree:{n:[{i:0,c:0},{i:1,c:0,n:[{i:2,c:0},{i:3,c:0,n:[{i:4,c:0}]}]}]}});"),
            ("Data/Tocs/Example_Chunk0.js", "define({'/content/a/welcome.htm':{i:[0],t:['Welcome'],b:['']},'___':{i:[1],t:['Lighting'],b:['']},'/content/a/Dimmers.htm':{i:[2,4],t:['Setting up dimmers','Dimmers\\u0027 last step'],b:['','#x']},'/content/a/keypads.htm':{i:[3],t:['Keypads'],b:['']}})"),
            ("Data/Search.js", "define({r:0.5,st:'Stem',n:1,t:[0,2],m:[],u:['../content/a/welcome.htm'],s:['$'],p:[['a',18]]});"),
            ("Data/SearchTopic_Chunk0.js", "define({\"0\":{y:0,u:\"../content/a/welcome.htm\",l:-1,t:\"Welcome\",i:0.001,a:\"  This made-up help tells how. ...\"},\"1\":{y:0,u:\"../content/a/dimmers.htm\",l:-1,t:\"Setting up dimmers\",i:0.1,a:\"Pick the load type.\"}})"),
            ("Data/SearchTopic_Chunk1.js", "define({\"2\":{y:0,u:\"../content/a/keypads.htm\",l:-1,t:\"Keypads\",i:0.1,a:\"Hold the button.\"}})"),
            ("Data/SearchStem_Chunk0.js", "define({\"identifi\":{\"identify\":[1,2],\"identified\":[2],},\"button\":{\"button\":[2],\"buttons\":[1]},\"dimmer\":{\"dimmers\":[1,2]},})"),
        ]
        .into_iter()
        .map(|(k, v)| (format!("{HELP}{k}"), v.to_string()))
        .collect()
    }
    pub struct Shelf(pub HashMap<String, String>);
    impl Net for Shelf {
        fn ask<'a>(&'a self, _: How, url: &'a str) -> Ask<'a> {
            Box::pin(async move { self.0.get(url).map(|b| Got { status: 200, body: b.clone().into_bytes(), ..Default::default() }).ok_or(Miss::Gone) })
        }
    }

    #[tokio::test]
    async fn contents_and_words() {
        let net = Shelf(sample());
        let mut h = contents(&net, 5).await.unwrap();
        assert_eq!(h.topics.iter().map(|t| (t.depth, t.title.as_str(), t.id.as_str())).collect::<Vec<_>>(), [(0, "Welcome", "help/a/welcome.htm"), (0, "Lighting", ""), (1, "Setting up dimmers", "help/a/dimmers.htm"), (1, "Keypads", "help/a/keypads.htm"), (2, "Dimmers' last step", "help/a/dimmers.htm")]);
        let find = |h: &Help, t: &str| h.find(&t.split(' ').map(str::to_string).collect::<Vec<_>>()).into_iter().map(|h| h.title).collect::<Vec<_>>();
        // Without the word index only titles are known.
        assert_eq!(find(&h, "keyp"), ["Keypads"]);
        assert!(find(&h, "identify").is_empty());
        h.words = Some(words(&net).await.unwrap());
        assert_eq!(find(&h, "identif"), ["Keypads", "Setting up dimmers"]);
        assert_eq!(find(&h, "dimmers"), ["Setting up dimmers", "Keypads"]);
        assert_eq!(find(&h, "dimmers button"), ["Setting up dimmers", "Keypads"]);
        assert!(find(&h, "dimmers nothing").is_empty());
    }

    #[test]
    fn odd_scripts_are_no_help() {
        for s in ["", "define(", "define({", "define({a:", "define([1])", "define({a:'x})", "define({'a':'\\u12'})", "<html>"] {
            assert!(parse(s).is_none() || s.contains("u12"), "{s}");
        }
        assert_eq!(parse("\u{feff}define({a:-1.5,b:[1,,2],'c\\'d':\"\\x41\"})").unwrap(), serde_json::json!({ "a": -1.5, "b": [1, 2], "c'd": "A" }));
    }
}
