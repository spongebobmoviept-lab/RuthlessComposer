//! RTP packets of an H.264 video put together again: whole pictures out, each as the decoder wants it (RFC 6184).
//! What is lost on the way is told with the picture it belonged to, never guessed.
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD as B64;

/// No camera sends a picture larger than this.
const MOST: usize = 8 << 20;
const START: [u8; 4] = [0, 0, 0, 1];

/// What belongs to one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Unit {
    pub data: Vec<u8>,
    /// It needs nothing from before.
    pub key: bool,
    /// A part of it is missing.
    pub bad: bool,
    /// Something before it is missing.
    pub gap: bool,
    /// The settings of the video are in it.
    sets: bool,
}

/// Packets in, pictures out.
#[derive(Default)]
pub struct Units {
    payload: Option<u8>,
    next: Option<u16>,
    stamp: Option<u32>,
    now: Unit,
    /// In the middle of a part that came in several packets.
    open: bool,
    /// The settings of the video (SPS, PPS), for a key picture that comes without them.
    sets: Vec<u8>,
    pub lost: u64,
}

impl Units {
    /// `format`: what the camera said about the video before it began (`a=fmtp`).
    pub fn new(payload: Option<u8>, format: &str) -> Units {
        let sets = format.split(';').find_map(|p| p.trim().strip_prefix("sprop-parameter-sets=")).unwrap_or("");
        let sets = sets.split(',').filter_map(|s| B64.decode(s.trim().trim_end_matches('=')).ok()).filter(|s| !s.is_empty());
        Units { payload, sets: sets.flat_map(|s| [START.to_vec(), s].concat()).collect(), ..Default::default() }
    }

    pub fn push(&mut self, packet: &[u8], out: &mut Vec<Unit>) {
        let Some((number, stamp, last, data)) = open(packet, self.payload) else { return };
        let missing = self.next.map_or(0, |n| number.wrapping_sub(n));
        // Came twice, or much too late.
        if missing > 0x8000 {
            return;
        }
        self.next = Some(number.wrapping_add(1));
        let new = self.stamp.is_some_and(|s| s != stamp);
        if missing > 0 {
            self.lost += missing as u64;
            (self.now.bad, self.now.gap, self.open) = (true, true, false);
        }
        if new {
            self.finish(out);
        }
        // Was it only the end of the picture before, or also the beginning of this one?
        if missing > 0 && (new || self.stamp.is_none()) {
            (self.now.gap, self.now.bad) = (true, !begins(data));
        }
        self.stamp = Some(stamp);
        self.part(data);
        if self.now.data.len() > MOST {
            (self.now.bad, self.now.data) = (true, vec![]);
        }
        if last {
            self.finish(out);
        }
    }
    fn finish(&mut self, out: &mut Vec<Unit>) {
        let mut u = std::mem::take(&mut self.now);
        u.bad |= std::mem::take(&mut self.open);
        self.stamp = None;
        if u.key && !u.sets {
            u.data.splice(0..0, self.sets.iter().copied());
        }
        if !u.data.is_empty() || u.bad {
            out.push(u);
        }
    }
    fn part(&mut self, data: &[u8]) {
        let Some(first) = data.first() else { return };
        let kind = first & 0x1F;
        if self.open && kind != 28 {
            (self.now.bad, self.open) = (true, false);
        }
        match kind {
            1..=23 => self.whole(data),
            // Several small ones in one packet.
            24 => {
                let mut rest = &data[1..];
                while let [a, b, r @ ..] = rest {
                    let n = u16::from_be_bytes([*a, *b]) as usize;
                    if n == 0 || n > r.len() {
                        self.now.bad = true;
                        return;
                    }
                    self.whole(&r[..n]);
                    rest = &r[n..];
                }
            }
            // A piece of a large one.
            28 if data.len() > 2 => {
                let head = data[1];
                if head & 0x80 != 0 {
                    self.now.bad |= self.open;
                    self.open = true;
                    self.now.data.extend(START);
                    self.now.data.push(first & 0xE0 | head & 0x1F);
                    self.now.key |= head & 0x1F == 5;
                } else if !self.open {
                    self.now.bad = true;
                    return;
                }
                self.now.data.extend(&data[2..]);
                self.open = head & 0x40 == 0;
            }
            _ => self.now.bad = true,
        }
    }
    fn whole(&mut self, n: &[u8]) {
        let kind = n[0] & 0x1F;
        if matches!(kind, 7 | 8) {
            if kind == 7 && !self.now.sets {
                self.sets.clear();
            }
            self.now.sets |= kind == 7;
            self.sets.extend(START);
            self.sets.extend(n);
            // A camera that repeats only one half of them does not fill the memory.
            if self.sets.len() > 1 << 16 {
                self.sets.clear();
            }
        }
        self.now.key |= kind == 5;
        self.now.data.extend(START);
        self.now.data.extend(n);
    }
}

/// Number, time, "the last of its picture" and what is inside. Nothing when it is no packet of this video.
fn open(p: &[u8], payload: Option<u8>) -> Option<(u16, u32, bool, &[u8])> {
    if p.len() < 12 || p[0] >> 6 != 2 || payload.is_some_and(|n| n != p[1] & 0x7F) {
        return None;
    }
    let mut at = 12 + (p[0] & 0x0F) as usize * 4;
    if p[0] & 0x10 != 0 {
        at += 4 + u16::from_be_bytes([*p.get(at + 2)?, *p.get(at + 3)?]) as usize * 4;
    }
    let end = if p[0] & 0x20 != 0 { p.len().checked_sub(*p.last()? as usize)? } else { p.len() };
    Some((u16::from_be_bytes([p[2], p[3]]), u32::from_be_bytes([p[4], p[5], p[6], p[7]]), p[1] & 0x80 != 0, p.get(at..end)?))
}
/// A picture begins with this one: its settings, or the mark between two pictures.
fn begins(data: &[u8]) -> bool {
    let kind = |i: usize| data.get(i).map(|b| b & 0x1F);
    matches!(if kind(0) == Some(24) { kind(3) } else { kind(0) }, Some(7 | 9))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(number: u16, stamp: u32, last: bool, data: &[u8]) -> Vec<u8> {
        let mut p = vec![0x80, 96 | (last as u8) << 7];
        p.extend(number.to_be_bytes());
        p.extend(stamp.to_be_bytes());
        p.extend([1, 2, 3, 4]);
        p.extend(data);
        p
    }
    fn all(u: &mut Units, packets: &[Vec<u8>]) -> Vec<Unit> {
        let mut out = vec![];
        packets.iter().for_each(|p| u.push(p, &mut out));
        out
    }
    const FORMAT: &str = "packetization-mode=1;sprop-parameter-sets=Z0I=,aM4=";

    #[test]
    fn three_ways_to_pack() {
        let mut u = Units::new(Some(96), FORMAT);
        let out = all(&mut u, &[
            // Together, in pieces, and one as it is. The number of a packet starts again after 65535.
            packet(65534, 1, false, &[24, 0, 2, 0x67, 1, 0, 2, 0x68, 2]),
            packet(65535, 1, false, &[0x7C, 0x85, 10, 11]),
            packet(0, 1, true, &[0x7C, 0x45, 12]),
            packet(1, 2, true, &[0x41, 0xE0, 9]),
        ]);
        assert_eq!(out[0].data, [0, 0, 0, 1, 0x67, 1, 0, 0, 0, 1, 0x68, 2, 0, 0, 0, 1, 0x65, 10, 11, 12]);
        assert_eq!(out[1].data, [0, 0, 0, 1, 0x41, 0xE0, 9]);
        assert_eq!(out.iter().map(|u| (u.key, u.bad, u.gap)).collect::<Vec<_>>(), [(true, false, false), (false, false, false)]);
        assert_eq!((out.len(), u.lost), (2, 0));
    }
    #[test]
    fn a_key_picture_gets_its_settings() {
        let mut u = Units::new(Some(96), FORMAT);
        let out = all(&mut u, &[packet(1, 1, true, &[0x65, 1]), packet(2, 2, true, &[24, 0, 2, 0x67, 7, 0, 2, 0x68, 8]), packet(3, 3, true, &[0x65, 2])]);
        assert_eq!(out[0].data, [0, 0, 0, 1, 0x67, 0x42, 0, 0, 0, 1, 0x68, 0xCE, 0, 0, 0, 1, 0x65, 1], "those from before the video");
        assert_eq!(out[2].data, [0, 0, 0, 1, 0x67, 7, 0, 0, 0, 1, 0x68, 8, 0, 0, 0, 1, 0x65, 2], "the newer ones that came in it");
    }
    #[test]
    fn a_hole_is_told() {
        let mut u = Units::new(None, "");
        let out = all(&mut u, &[
            packet(1, 1, false, &[0x7C, 0x85, 1]),
            // 2 is lost, in the middle.
            packet(3, 1, true, &[0x7C, 0x45, 3]),
            // 4 is lost: a whole picture. The next one begins with its settings, so it is whole itself.
            packet(5, 3, false, &[0x67, 1]),
            packet(6, 3, true, &[0x65, 1]),
            // 7 is lost, and nobody knows whether it was the beginning of this one.
            packet(8, 4, true, &[0x41, 0xE0]),
            // Came twice.
            packet(8, 4, true, &[0x41, 0xE0]),
            packet(9, 5, true, &[0x41, 0xE0]),
        ]);
        assert_eq!(out.iter().map(|u| (u.key, u.bad, u.gap)).collect::<Vec<_>>(), [(true, true, true), (true, false, true), (false, true, true), (false, false, false)]);
        assert_eq!(u.lost, 3);
    }
    #[test]
    fn what_stands_around_the_picture() {
        // Two more sources, an extension of one word, three bytes to fill up.
        let mut p = vec![0xB2, 96, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0];
        p.extend([0; 8]);
        p.extend([0xBE, 0xDE, 0, 1, 9, 9, 9, 9, 0x41, 0xE0, 7, 0, 0, 3]);
        assert_eq!(open(&p, Some(96)).unwrap().3, [0x41, 0xE0, 7]);
        assert!(open(&p, Some(97)).is_none(), "of another track");
        for n in 0..p.len() {
            let _ = open(&p[..n], None);
        }
        let mut u = Units::new(None, "");
        // Lengths that are not true, and pieces without a beginning.
        let out = all(&mut u, &[packet(1, 1, true, &[24, 0, 200, 1]), packet(2, 2, true, &[0x7C, 5, 1]), packet(3, 3, true, &[0x7C]), packet(4, 4, true, &[24, 0, 0]), packet(5, 5, true, &[])]);
        assert!(out.len() == 4 && out.iter().all(|u| u.bad), "{out:?}");
    }
}
