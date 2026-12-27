//! A small font for one PDF, in the format of PostScript fonts (CFF, Adobe Technical Notes 5176 and 5177), made from the
//! drawings of the letters. It does not matter what the font was: TrueType, PostScript, or one with a slider for its weight.
use crate::face::Face;
use harfrust::font::glyph::outline::PathElement;

/// Number 0 is the letter that is not there; the others follow in the order of `ids`. Also the box around all of them.
pub fn embed(face: &Face, ids: &[u32]) -> (Vec<u8>, [i32; 4]) {
    let mut edge = [0, -200, 1000, 800];
    let mut shapes = vec![vec![139, 14]];
    shapes.extend(ids.iter().map(|id| shape(face.wide(*id), &face.path(*id), &mut edge)));
    let n = shapes.len();
    let shapes = index(&shapes);
    let head = [vec![1, 0, 4, 4], index(&[face.name.clone().into_bytes()])].concat();
    let tail = [index(&[b"Adobe".to_vec(), b"Identity".to_vec()]), vec![0, 0]].concat();
    // Where things are is said with five bytes each, so the length of this part is known before the places are.
    let top = |at: [usize; 4]| {
        let mut d: Vec<u8> = vec![];
        for v in [391, 392, 0] { number(&mut d, v) }
        d.extend([12, 30]);
        for v in edge { number(&mut d, v) }
        d.push(5);
        number(&mut d, n as i32);
        d.extend([12, 34]);
        for (a, op) in at.into_iter().zip([&[15][..], &[12, 37], &[17], &[12, 36]]) { long(&mut d, a as i32); d.extend(op) }
        index(&[d])
    };
    let start = head.len() + top([0; 4]).len() + tail.len();
    // All numbers in a row, all in the first and only sub-font.
    let set = if n > 1 { let more = (n as u16 - 2).to_be_bytes(); vec![2, 0, 1, more[0], more[1]] } else { vec![0] };
    let end = (n as u16).to_be_bytes();
    let sub = vec![3, 0, 1, 0, 0, 0, end[0], end[1]];
    let own = vec![139, 20, 139, 21];
    let (a, b) = (start + set.len(), start + set.len() + sub.len());
    let (c, d) = (b + shapes.len(), b + shapes.len() + own.len());
    let mut one = vec![];
    number(&mut one, own.len() as i32);
    long(&mut one, c as i32);
    one.push(18);
    ([head, top([start, a, b, d]), tail, set, sub, shapes, own, index(&[one])].concat(), edge)
}
fn index(all: &[Vec<u8>]) -> Vec<u8> {
    let mut out = (all.len() as u16).to_be_bytes().to_vec();
    out.push(4);
    let mut at = 1u32;
    out.extend(at.to_be_bytes());
    for a in all { at += a.len() as u32; out.extend(at.to_be_bytes()) }
    out.extend(all.iter().flatten());
    out
}
/// A number in a letter or in a list. Up to 32767 it is the same in both.
fn number(out: &mut Vec<u8>, v: i32) {
    match v {
        -107..=107 => out.push((v + 139) as u8),
        108..=1131 => { let w = v - 108; out.extend([(w / 256 + 247) as u8, (w % 256) as u8]) }
        -1131..=-108 => { let w = -v - 108; out.extend([(w / 256 + 251) as u8, (w % 256) as u8]) }
        _ => { let w = (v.clamp(-32768, 32767) as i16).to_be_bytes(); out.extend([28, w[0], w[1]]) }
    }
}
fn long(out: &mut Vec<u8>, v: i32) { out.push(29); out.extend(v.to_be_bytes()) }

/// The drawing of one letter: lines and curves, each from the end of the one before.
fn shape(wide: f32, path: &[PathElement], edge: &mut [i32; 4]) -> Vec<u8> {
    let mut out = vec![];
    // How wide it is stands before the first step.
    number(&mut out, wide.round() as i32);
    let mut now = [0i32; 2];
    let mut pen = [0f32; 2];
    // Several steps of the same kind go together; no more than 48 numbers may wait.
    let mut wait: (u8, Vec<i32>) = (0, vec![]);
    let flush = |out: &mut Vec<u8>, w: &mut (u8, Vec<i32>)| { for v in w.1.drain(..) { number(out, v) } if w.0 != 0 { out.push(w.0) } w.0 = 0 };
    for e in path {
        let (op, to): (u8, Vec<[f32; 2]>) = match *e {
            PathElement::MoveTo { x, y } => (21, vec![[x, y]]),
            PathElement::LineTo { x, y } => (5, vec![[x, y]]),
            PathElement::QuadTo { cx0, cy0, x, y } => { let near = |a: f32, b: f32| a + (b - a) * 2.0 / 3.0; (8, vec![[near(pen[0], cx0), near(pen[1], cy0)], [near(x, cx0), near(y, cy0)], [x, y]]) }
            PathElement::CurveTo { cx0, cy0, cx1, cy1, x, y } => (8, vec![[cx0, cy0], [cx1, cy1], [x, y]]),
            PathElement::Close => continue,
        };
        if wait.0 != op || op == 21 || wait.1.len() + 2 * to.len() > 46 { flush(&mut out, &mut wait) }
        wait.0 = op;
        for p in &to {
            let next = [p[0].round() as i32, p[1].round() as i32];
            wait.1.extend([next[0] - now[0], next[1] - now[1]]);
            now = next;
            *edge = [edge[0].min(now[0]), edge[1].min(now[1]), edge[2].max(now[0]), edge[3].max(now[1])];
        }
        pen = to[to.len() - 1];
    }
    flush(&mut out, &mut wait);
    out.push(14);
    out
}
