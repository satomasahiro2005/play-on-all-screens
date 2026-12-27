// The colours of a cover, as lights can show them: the few hues it is made of, the
// one there is most of first, each as strong and as bright as it gets.
use crate::tone::{inside, lab, rgb};

pub type Color = [f32; 3];
const BINS: usize = 72;

// As far from grey as this hue goes, then up until one of the three is full on.
fn vivid(l: f32, a: f32, b: f32) -> Color {
    let c = a.hypot(b).max(1e-6);
    let (mut x, mut y, l) = (0f32, 0.4f32, l.clamp(0.5, 0.75));
    for _ in 0..12 { let m = (x + y) / 2.; if inside(&rgb(l, a / c * m, b / c * m)) { x = m } else { y = m } }
    // Pale ones stay a little paler than the others.
    let k = x * (c / 0.10).clamp(0.7, 1.);
    let v = rgb(l, a / c * k, b / c * k).map(|v| v.max(0.));
    let most = v[0].max(v[1]).max(v[2]).max(1e-6);
    v.map(|v| v / most)
}

// pixels: blue, green, red and one that is not used.
pub fn of(pixels: &[u8]) -> Vec<Color> {
    let lin: Vec<f32> = (0..256).map(|b| (b as f32 / 255.).powf(2.2)).collect();
    let all: Vec<[f32; 3]> = pixels.chunks(4).map(|p| lab(&[lin[p[2] as usize], lin[p[1] as usize], lin[p[0] as usize]])).collect();
    // How much there is of every hue, strong colours counting for more.
    let mut bins = [[0f32; 4]; BINS];
    for [l, a, b] in &all {
        let w = (a.hypot(*b) - 0.035).max(0.).powf(1.3) * ((l - 0.15) / 0.25).clamp(0., 1.);
        if w == 0. { continue; }
        let i = ((b.atan2(*a) / std::f32::consts::TAU).rem_euclid(1.) * BINS as f32) as usize % BINS;
        for (s, v) in bins[i].iter_mut().zip([w, l * w, a * w, b * w]) { *s += v; }
    }
    let near = |i: usize, by: usize| (0..=2 * by).map(move |k| (i + BINS + k - by) % BINS);
    let sum = |i: usize| near(i, 2).fold([0f32; 4], |s, k| [0, 1, 2, 3].map(|j| s[j] + bins[k][j]));
    let (mut free, mut out, mut first) = ([true; BINS], vec![], 0f32);
    while out.len() < 5 {
        let Some(i) = (0..BINS).filter(|i| free[*i]).max_by(|a, b| sum(*a)[0].total_cmp(&sum(*b)[0])) else { break };
        let [w, l, a, b] = sum(i);
        first = first.max(w);
        if w < first * 0.025 || w < all.len() as f32 * 1e-5 { break; }
        out.push(vivid(l / w, a / w, b / w));
        for k in near(i, 7) { free[k] = false; } // 35 degrees each way
    }
    let pale = all.iter().filter(|p| p[0] > 0.82 && p[1].hypot(p[2]) < 0.04).count() as f32 / all.len().max(1) as f32;
    if out.is_empty() || out.len() < 3 && pale > 0.15 { out.push([1., 0.92, 0.82]); }
    // One is not enough to go from and to.
    if out.len() == 1 { out.push(out[0].map(|v| 0.35 + 0.65 * v)); }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cover(f: impl Fn(usize) -> [u8; 3]) -> Vec<Color> { of(&(0..4096).flat_map(|i| { let [r, g, b] = f(i); [b, g, r, 255] }).collect::<Vec<u8>>()) }
    #[test]
    fn finds_the_colours_and_makes_them_strong() {
        // Dull red, less of a dull blue, and grey over half of it.
        let p = cover(|i| match i % 8 { 0..=1 => [130, 60, 60], 2 => [60, 70, 130], _ => [120, 120, 120] });
        assert_eq!(p.len(), 2, "{p:?}");
        assert!(p[0][0] == 1. && p[0][1] < 0.25 && p[0][2] < 0.25, "{p:?}");
        assert!(p[1][2] == 1. && p[1][0] < 0.3, "{p:?}");
    }
    #[test]
    fn never_less_than_two() {
        for p in [cover(|_| [0; 3]), cover(|_| [255; 3]), cover(|i| [(i % 256) as u8; 3]), cover(|_| [200, 20, 20])] {
            assert!(p.len() >= 2 && p.iter().flatten().all(|v| (0. ..=1.).contains(v)), "{p:?}");
        }
    }
    // KEYS_CLIP: covers as they come in, with ; between. Says what is taken from each.
    #[test]
    #[ignore]
    fn print() {
        for f in std::env::var("KEYS_CLIP").unwrap().split(';') {
            let mut d = std::fs::read(f).unwrap()[16..].to_vec();
            for p in d.chunks_mut(4) { p.swap(0, 2); }
            println!("PAL {}", of(&d).iter().map(|c| c.map(|v| format!("{:02x}", (255. * v.powf(1. / 2.2)).round() as u8)).concat()).collect::<Vec<_>>().join(" "));
        }
    }
}
