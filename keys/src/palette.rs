// The colours of a cover, as lights can show them.
//
// Far colours side by side look like a flag, so what is on at one time is a family:
// one hue of the cover, what the cover has close to it, and a paler one of the same.
// A cover with hues far from each other gives more than one family, and they take
// turns (show.rs). None is taken all the way to a pure colour: a pale cover stays
// paler than a loud one.
//
// With each goes one far colour, however little the cover has of it, for a few lights
// at a time.
use crate::tone::{inside, lab, rgb};
use std::f32::consts::TAU;

pub type Color = [f32; 3];
#[derive(Clone, Copy, Debug)]
pub struct Family { pub own: [Color; 4], pub far: Color }
const BINS: usize = 72;
const STEP: f32 = 360. / BINS as f32;

// How far from grey this hue goes at this lightness.
fn most(l: f32, h: f32) -> f32 {
    let (mut x, mut y) = (0f32, 0.4f32);
    for _ in 0..12 { let m = (x + y) / 2.; if inside(&rgb(l, h.cos() * m, h.sin() * m)) { x = m } else { y = m } }
    x
}

#[derive(Clone, Copy)]
struct Tone { l: f32, h: f32, full: f32 } // full: 0 is grey, 1 as far as it goes

impl Tone {
    fn of(l: f32, a: f32, b: f32) -> Self {
        let (h, l) = (b.atan2(a), l.clamp(0.5, 0.8));
        // Lights wash colours out, so somewhat more than there is.
        Tone { l, h, full: (a.hypot(b) / most(l, h).max(0.01)).min(1.).powf(0.5).clamp(0.5, 0.92) }
    }
    fn turned(self, by: f32) -> Self { Tone { h: self.h + by.to_radians(), ..self } }
    fn paler(self, k: f32) -> Self { Tone { l: (self.l + 0.08).min(0.85), full: self.full * k, ..self } }
    // Then up until one of the three is full on.
    fn light(self) -> Color {
        let c = most(self.l, self.h) * self.full;
        let v = rgb(self.l, self.h.cos() * c, self.h.sin() * c).map(|v| v.max(0.));
        let top = v[0].max(v[1]).max(v[2]).max(1e-6);
        v.map(|v| v / top)
    }
}

// In degrees, from -180 to 180.
fn apart(a: f32, b: f32) -> f32 { ((b - a).to_degrees() + 180.).rem_euclid(360.) - 180. }

// pixels: blue, green, red and one that is not used.
pub fn of(pixels: &[u8]) -> Vec<Family> {
    let lin: Vec<f32> = (0..256).map(|b| (b as f32 / 255.).powf(2.2)).collect();
    let all: Vec<[f32; 3]> = pixels.chunks(4).map(|p| lab(&[lin[p[2] as usize], lin[p[1] as usize], lin[p[0] as usize]])).collect();
    // How much there is of every hue, strong colours counting for more.
    let (mut bins, mut mean) = ([[0f32; 4]; BINS], [0f32; 3]);
    for [l, a, b] in &all {
        for (m, v) in mean.iter_mut().zip([l, a, b]) { *m += v / all.len() as f32; }
        let w = (a.hypot(*b) - 0.03).max(0.) * ((l - 0.15) / 0.25).clamp(0., 1.);
        if w == 0. { continue; }
        let i = ((b.atan2(*a) / TAU).rem_euclid(1.) * BINS as f32) as usize % BINS;
        for (s, v) in bins[i].iter_mut().zip([w, l * w, a * w, b * w]) { *s += v; }
    }
    let near = |i: usize, by: usize| (0..=2 * by).map(move |k| (i + BINS + k - by) % BINS);
    let sum = |i: usize, by: usize| near(i, by).fold([0f32; 4], |s, k| [0, 1, 2, 3].map(|j| s[j] + bins[k][j]));
    // The hues there are, the one there is most of first.
    let (mut free, mut hues) = ([true; BINS], Vec::<(f32, Tone)>::new());
    while let Some(i) = (0..BINS).filter(|i| free[*i]).max_by(|a, b| sum(*a, 2)[0].total_cmp(&sum(*b, 2)[0])) {
        let [w, l, a, b] = sum(i, 2);
        if w < all.len() as f32 * if hues.is_empty() { 6e-4 } else { 1.5e-4 } || hues.first().is_some_and(|h| w < h.0 * 0.004) { break; }
        hues.push((w, Tone::of(l / w, a / w, b / w)));
        for k in near(i, (22. / STEP) as usize) { free[k] = false; }
    }
    let Some(first) = hues.first().map(|h| h.0) else {
        // Next to grey. The tinge it has, if it has any, or white.
        let [l, a, b] = mean;
        if a.hypot(b) < 0.006 { let own = [[1., 0.88, 0.74], [1., 0.80, 0.60], [1., 0.88, 0.74], [1., 0.95, 0.88]];
            return vec![Family { own, far: own[1] }];
        }
        let t = Tone::of(l, a, b);
        return vec![Family { own: [t, t.turned(18.), t, t.paler(0.5)].map(Tone::light), far: t.turned(18.).light() }];
    };
    let mut heads: Vec<Tone> = vec![];
    for (w, t) in &hues {
        if heads.len() == 3 || *w < first * 0.2 { break; }
        if heads.iter().all(|h| apart(h.h, t.h).abs() > 60.) { heads.push(*t); }
    }
    heads.iter().map(|t| {
        // What the cover has beside it, or a step towards the side where it has more.
        let beside = hues.iter().filter(|h| h.0 > first * 0.05).map(|h| h.1).find(|o| (15. ..=60.).contains(&apart(t.h, o.h).abs())).unwrap_or_else(|| {
            let i = ((t.h / TAU).rem_euclid(1.) * BINS as f32) as usize % BINS;
            let side = |by: usize| (3..=10).map(|k| bins[(i + BINS + by * k) % BINS][0]).sum::<f32>();
            t.turned(if side(1) > side(BINS - 1) { 24. } else { -24. })
        });
        // Of the far ones the one that stands out: skin and paper are colours too, but
        // not what one remembers of a cover.
        let far = hues.iter().filter(|h| apart(t.h, h.1.h).abs() > 60.)
            .max_by(|a, b| (a.0.sqrt() * a.1.full.powi(3)).total_cmp(&(b.0.sqrt() * b.1.full.powi(3)))).map_or(t.paler(0.72), |h| h.1);
        Family { own: [*t, beside, *t, t.paler(0.72)].map(Tone::light), far: far.light() }
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cover(f: impl Fn(usize) -> [u8; 3]) -> Vec<Family> { of(&(0..4096).flat_map(|i| { let [r, g, b] = f(i); [b, g, r, 255] }).collect::<Vec<u8>>()) }
    fn hue(c: &Color) -> f32 { let v = lab(c); v[2].atan2(v[1]) }
    #[test]
    fn far_colours_are_never_on_together() {
        let blue_and_orange = cover(|i| match i % 8 { 0..=2 => [40, 70, 200], 3..=4 => [230, 130, 30], _ => [240, 240, 240] });
        assert_eq!(blue_and_orange.len(), 2);
        for p in [blue_and_orange, cover(|i| [(i * 7 % 256) as u8, (i * 31 % 256) as u8, (i * 101 % 256) as u8]), cover(|i| if i % 2 == 0 { [255, 0, 0] } else { [0, 160, 0] })] {
            for f in p { for c in &f.own { assert!(apart(hue(&f.own[0]), hue(c)).abs() < 70., "{f:?}"); } }
        }
    }
    #[test]
    fn a_little_of_a_far_colour_is_found() {
        // Blue all over and two in a hundred of orange.
        let p = cover(|i| if i % 50 == 0 { [250, 130, 20] } else { [50, 80, 190] });
        assert!(p.len() == 1 && p[0].far[0] == 1. && p[0].far[2] < 0.2 && p[0].own.iter().all(|c| c[2] == 1.), "{p:?}");
    }
    #[test]
    fn pale_stays_paler() {
        let least = |c: Color| c[0].min(c[1]).min(c[2]);
        let (pale, loud) = (cover(|_| [240, 190, 205])[0].own[0], cover(|_| [230, 20, 90])[0].own[0]);
        assert!(least(pale) > 2. * least(loud), "{pale:?} {loud:?}");
    }
    #[test]
    fn always_something() {
        for p in [cover(|_| [0; 3]), cover(|_| [255; 3]), cover(|i| [(i % 256) as u8; 3]), cover(|_| [70, 80, 82]), of(&[])] {
            assert!(!p.is_empty() && p.iter().flat_map(|f| f.own.iter().chain([&f.far])).flatten().all(|v| (0. ..=1.).contains(v)), "{p:?}");
        }
    }
    // KEYS_CLIP: covers as they come in, with ; between. Says what is taken from each.
    #[test]
    #[ignore]
    fn print() {
        for f in std::env::var("KEYS_CLIP").unwrap().split(';') {
            let mut d = std::fs::read(f).unwrap()[16..].to_vec();
            for p in d.chunks_mut(4) { p.swap(0, 2); }
            println!("PAL {}", of(&d).iter().map(|f| f.own.iter().chain([&f.far]).map(|c| c.map(|v| format!("{:02x}", (255. * v.powf(1. / 2.2)).round() as u8)).concat()).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join(" "));
        }
    }
}
