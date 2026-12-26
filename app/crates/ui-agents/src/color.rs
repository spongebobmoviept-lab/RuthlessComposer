//! Light colours: the scene stores CIE x and y, people pick from a screen or in Kelvin.

type Matrix = [[f64; 3]; 3];
/// What a red, a green and a blue of the picker mean, and the way back. From OS 3.3.1 on Composer takes
/// the wide colors of new lights (`wide`), before that the ones of a screen.
const SCREEN: [Matrix; 2] = [[[0.4124564, 0.3575761, 0.1804375], [0.2126729, 0.7151522, 0.072175], [0.0193339, 0.119192, 0.9503041]], [[3.2404542, -1.5371385, -0.4985314], [-0.969266, 1.8760108, 0.041556], [0.0556434, -0.2040259, 1.0572252]]];
const WIDE: [Matrix; 2] = [[[0.636958, 0.1446169, 0.168881], [0.2627002, 0.6779981, 0.0593017], [0.0, 0.0280727, 1.0609851]], [[1.7166512, -0.3556708, -0.2533663], [-0.6666844, 1.6164812, 0.0157685], [0.0176399, -0.0427706, 0.9421031]]];
fn times(m: &Matrix, v: [f64; 3]) -> [f64; 3] { m.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2]) }
pub fn wide(version: &str) -> bool {
    let mut n = version.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    let v = [n.next().unwrap_or(0), n.next().unwrap_or(0), n.next().unwrap_or(0)];
    v >= [3, 3, 1]
}

/// The colour as it looks at full brightness, `#rrggbb`.
pub fn hex(x: f64, y: f64, wide: bool) -> String {
    if y <= 0.0 { return "#000000".into() }
    let lin = times(if wide { &WIDE[1] } else { &SCREEN[1] }, [x / y, 1.0, (1.0 - x - y) / y]).map(|v| v.max(0.0));
    let top = lin.iter().copied().fold(1e-9, f64::max);
    let [r, g, b] = lin.map(|v| { let v = v / top; ((if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }) * 255.0).round() as u8 });
    format!("#{r:02x}{g:02x}{b:02x}")
}
/// x and y of a colour on the screen; black counts as white.
pub fn xy(hex: &str, wide: bool) -> (f64, f64) {
    let c = kit::theme::parse_hex(hex).unwrap_or(egui::Color32::WHITE);
    let rgb = [c.r(), c.g(), c.b()].map(|v| { let v = v as f64 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } });
    let [x, y, z] = times(if wide { &WIDE[0] } else { &SCREEN[0] }, rgb);
    let sum = x + y + z;
    if sum <= 0.0 { (0.3127, 0.329) } else { (round(x / sum), round(y / sum)) }
}
/// x and y of white light of this temperature (Kim's approximation of the black body curve).
pub fn white(kelvin: f64) -> (f64, f64) {
    let t = kelvin.clamp(1667.0, 25000.0);
    let x = if t <= 4000.0 { -0.2661239e9 / t.powi(3) - 0.2343589e6 / t.powi(2) + 0.8776956e3 / t + 0.17991 } else { -3.0258469e9 / t.powi(3) + 2.1070379e6 / t.powi(2) + 0.2226347e3 / t + 0.24039 };
    let y = if t <= 2222.0 { -1.1063814 * x.powi(3) - 1.3481102 * x.powi(2) + 2.18555832 * x - 0.20219683 } else if t <= 4000.0 { -0.9549476 * x.powi(3) - 1.37418593 * x.powi(2) + 2.09137015 * x - 0.16748867 } else { 3.081758 * x.powi(3) - 5.8733867 * x.powi(2) + 3.75112997 * x - 0.37001483 };
    (round(x), round(y))
}
fn round(v: f64) -> f64 { (v * 1e6).round() / 1e6 }

#[cfg(test)]
mod tests {
    #[test]
    fn colours_go_there_and_back() {
        for wide in [false, true] { for h in ["#ff0000", "#00ff00", "#0000ff", "#ffffff", "#ff8000"] {
            let (x, y) = super::xy(h, wide);
            let (a, b) = (kit::theme::parse_hex(h).unwrap(), kit::theme::parse_hex(&super::hex(x, y, wide)).unwrap());
            for (p, q) in [(a.r(), b.r()), (a.g(), b.g()), (a.b(), b.b())] { assert!(p.abs_diff(q) < 6, "{h} came back as {}", super::hex(x, y, wide)) }
        } }
        // Pure red as Composer sends it to an old and to a new version.
        assert_eq!((super::xy("#ff0000", false), super::xy("#ff0000", true)), ((0.64, 0.33), (0.708, 0.292)));
        assert_eq!(["2.10.6", "3.3.0", "3.3.1", "3.4.2.727104-res", "4.3.0"].map(super::wide), [false, false, true, true, true]);
        // 3200 K the way a real controller stores it: 0.423358, 0.398951.
        let (x, y) = super::white(3200.0);
        assert!((x - 0.423358).abs() < 0.002 && (y - 0.398951).abs() < 0.002, "{x} {y}");
    }
}
