//! Reading SNMP, versions 1 and 2c. The community word is always typed by a person: "public" is
//! a default password like any other, so the program never tries it by itself.
use crate::discover::one_answer;
use c4_ctx::{AreaError, AreaResult};
use serde::Serialize;
use std::net::Ipv4Addr;
use std::time::Duration;

/// One element: its tag, its content, and what follows it.
pub fn tlv(b: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = b.split_first()?;
    let (&l, rest) = rest.split_first()?;
    let (len, rest) = if l < 0x80 {
        (l as usize, rest)
    } else {
        let n = (l & 0x7F) as usize;
        if n == 0 || n > 4 || rest.len() < n {
            return None;
        }
        (rest[..n].iter().fold(0usize, |a, b| a << 8 | *b as usize), &rest[n..])
    };
    (rest.len() >= len).then(|| (tag, &rest[..len], &rest[len..]))
}
fn put(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut v = vec![tag];
    match body.len() {
        n if n < 0x80 => v.push(n as u8),
        n if n < 0x100 => v.extend([0x81, n as u8]),
        n => v.extend([0x82, (n >> 8) as u8, n as u8]),
    }
    v.extend_from_slice(body);
    v
}
fn oid(s: &str) -> Option<Vec<u8>> {
    let n: Vec<u32> = s.trim_matches('.').split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    if n.len() < 2 || n[0] > 2 {
        return None;
    }
    let mut out = vec![];
    let first = n[0] * 40 + n[1];
    for v in std::iter::once(first).chain(n[2..].iter().copied()) {
        let mut part = vec![(v & 0x7F) as u8];
        let mut v = v >> 7;
        while v > 0 {
            part.push((v & 0x7F) as u8 | 0x80);
            v >>= 7;
        }
        out.extend(part.iter().rev());
    }
    Some(out)
}
fn oid_text(b: &[u8]) -> String {
    let mut n = vec![];
    let mut v = 0u64;
    for x in b {
        v = v << 7 | u64::from(x & 0x7F);
        if x & 0x80 == 0 {
            n.push(v);
            v = 0;
        }
    }
    if n.is_empty() {
        return String::new();
    }
    let first = n[0].min(80) / 40;
    let mut all = vec![first, n[0] - first * 40];
    all.extend(&n[1..]);
    all.iter().map(u64::to_string).collect::<Vec<_>>().join(".")
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Var {
    pub oid: String,
    /// `text`, `number`, `counter`, `ticks`, `oid`, `ip`, `bytes`, `missing`, `end`.
    pub kind: &'static str,
    pub value: String,
}
fn var(tag: u8, b: &[u8]) -> (&'static str, String) {
    let unsigned = || b.iter().fold(0u64, |a, x| a << 8 | u64::from(*x)).to_string();
    match tag {
        2 => ("number", b.iter().skip(1).fold(b.first().map_or(0, |x| *x as i8 as i64), |a, x| a << 8 | *x as i64).to_string()),
        4 => match std::str::from_utf8(b) {
            Ok(s) if s.chars().all(|c| !c.is_control() || c.is_whitespace()) => ("text", s.trim_end_matches('\0').to_string()),
            _ => ("bytes", crate::vendor::mac_text(b)),
        },
        6 => ("oid", oid_text(b)),
        0x40 if b.len() == 4 => ("ip", Ipv4Addr::new(b[0], b[1], b[2], b[3]).to_string()),
        0x41 | 0x46 => ("counter", unsigned()),
        0x42 => ("number", unsigned()),
        0x43 => ("ticks", unsigned()),
        0x82 => ("end", String::new()),
        _ => ("missing", String::new()),
    }
}

pub struct Snmp {
    pub ip: Ipv4Addr,
    pub community: String,
    pub v1: bool,
}
impl Snmp {
    async fn ask(&self, kind: u8, ids: &[String]) -> AreaResult<Vec<Var>> {
        let list: Vec<u8> = ids
            .iter()
            .map(|i| oid(i).map(|o| put(0x30, &[put(6, &o), vec![5, 0]].concat())).ok_or_else(|| AreaError::bad_request(format!("\"{i}\" is not an SNMP number like 1.3.6.1.2.1.1.1.0."))))
            .collect::<AreaResult<Vec<_>>>()?
            .concat();
        let id: [u8; 4] = (rand::random::<u32>() & 0x7FFF_FFFF).to_be_bytes();
        let pdu = put(kind, &[put(2, &id), vec![2, 1, 0, 2, 1, 0], put(0x30, &list)].concat());
        let q = put(0x30, &[vec![2, 1, if self.v1 { 0 } else { 1 }], put(4, self.community.as_bytes()), pdu].concat());
        for _ in 0..2 {
            if let Some(b) = one_answer(self.ip, 161, &q, Duration::from_millis(1500)).await {
                return read(&b, &id).ok_or_else(|| AreaError::new(502, "bad_reply", format!("{} sent an answer that is not SNMP.", self.ip)));
            }
        }
        Err(AreaError::new(504, "no_answer", format!("{} did not answer. SNMP may be off there, or the community word is another one: SNMP does not say which.", self.ip)))
    }
    /// Everything under one number, at most `most` values.
    pub async fn walk(&self, root: &str, most: usize) -> AreaResult<Vec<Var>> {
        let root = root.trim_matches('.').to_string();
        let mut out: Vec<Var> = vec![];
        let mut at = root.clone();
        while out.len() < most {
            let Some(v) = self.ask(0xA1, std::slice::from_ref(&at)).await?.into_iter().next() else { break };
            // Some devices go round in circles.
            if !v.oid.starts_with(&format!("{root}.")) || matches!(v.kind, "end" | "missing") || v.oid == at {
                break;
            }
            at = v.oid.clone();
            out.push(v);
        }
        Ok(out)
    }
}
fn read(b: &[u8], id: &[u8]) -> Option<Vec<Var>> {
    let (_, all, _) = tlv(b)?;
    let (_, _, rest) = tlv(all)?;
    let (_, _, rest) = tlv(rest)?;
    let (_, pdu, _) = tlv(rest)?;
    let (_, got, rest) = tlv(pdu)?;
    let trim = |b: &[u8]| b.iter().skip_while(|x| **x == 0).copied().collect::<Vec<_>>();
    if trim(got) != trim(id) {
        return None;
    }
    let (_, error, rest) = tlv(rest)?;
    let (_, _, rest) = tlv(rest)?;
    let (_, mut list, _) = tlv(rest)?;
    let failed = error.iter().any(|b| *b != 0);
    let mut out = vec![];
    while let Some((_, one, rest)) = tlv(list) {
        let (_, o, v) = tlv(one)?;
        let (tag, v, _) = tlv(v)?;
        let (kind, value) = if failed { ("missing", String::new()) } else { var(tag, v) };
        out.push(Var { oid: oid_text(o), kind, value });
        list = rest;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_go_both_ways() {
        for s in ["1.3.6.1.2.1.1.5.0", "1.3.6.1.4.1.8072.3.2.10", "2.100.3"] {
            assert_eq!(oid_text(&oid(s).unwrap()), s);
        }
        assert!(oid("public").is_none());
        assert!(tlv(&[0x30, 0x84, 0xFF, 0xFF, 0xFF, 0xFF, 1]).is_none(), "a length that lies");
    }

    #[test]
    fn reads_an_answer() {
        let v = put(0x30, &[put(6, &oid("1.3.6.1.2.1.1.5.0").unwrap()), put(4, b"rack-switch")].concat());
        let pdu = put(0xA2, &[put(2, &[7]), vec![2, 1, 0, 2, 1, 0], put(0x30, &v)].concat());
        let b = put(0x30, &[vec![2, 1, 1], put(4, b"word"), pdu].concat());
        let r = read(&b, &[0, 0, 0, 7]).unwrap();
        assert_eq!((r[0].kind, r[0].value.as_str()), ("text", "rack-switch"));
        assert!(read(&b, &[8]).is_none(), "an answer to somebody else");
        assert_eq!(var(2, &[0xFF]).1, "-1");
    }
}
