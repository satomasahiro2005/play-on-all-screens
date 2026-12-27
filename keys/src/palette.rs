// The colours of a cover, as lights can show them.
//
// Pure colours far from each other side by side look like a flag, and only close ones
// are dull. So what is on at one time is a family: one hue of the cover on every other
// place, and between them more that the cover has, softened and leaning a little
// towards the first (beside). A pale cover stays paler than a loud one.
//
// The first family is that of the hue there is most of. Every hue that is quite another
// has one of its own, made of it and what is close to it, and as strong as it is: these
// come in for a few bars at a time instead of beside the first (show.rs).
//
// With each goes the colour that stands out most, however little the cover has of it,
// for a few lights at a time.
//
// Lights in one line show less: only what is close to the first of the family and there
// is a lot of (line). What is far comes in later, with its own family, there too.
use crate::tone::{inside, lab, rgb};
use std::f32::consts::TAU;

pub type Color = [f32; 3];
// large: there is so much of it that it gets as long as the first.
#[derive(Clone, Debug)]
pub struct Family { pub own: Vec<Color>, pub line: Vec<Color>, pub far: Color, pub large: bool }
pub type Cover = Vec<Family>;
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
    // As it goes next to that one: the farther, the softer.
    fn beside(self, first: Tone) -> Self {
        let d = apart(self.h, first.h);
        let far = ((d.abs() - 40.) / 60.).clamp(0., 1.);
        Tone { l: self.l + (first.l.max(0.65) - self.l) * 0.5 * far, full: self.full.min(0.92 - 0.17 * far), ..self.turned(d.signum() * (d.abs() * 0.2).min(16.)) }
    }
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
pub fn of(pixels: &[u8]) -> Cover {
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
        if a.hypot(b) < 0.006 { let own = vec![[1., 0.88, 0.74], [1., 0.80, 0.60], [1., 0.88, 0.74], [1., 0.95, 0.88]];
            return vec![Family { line: own[..2].to_vec(), far: own[1], own, large: true }];
        }
        let t = Tone::of(l, a, b);
        let own = [t, t.turned(18.), t, t.paler(0.5)].map(Tone::light).to_vec();
        return vec![Family { line: own[..2].to_vec(), far: own[1], own, large: true }];
    };
    // How much one stands out: skin and paper are colours too, but not what one
    // remembers of a cover.
    let stands = |h: &(f32, Tone)| h.0.sqrt() * h.1.full.powi(3);
    // The far one that stands out most, by which a family is led.
    let far = |t: &Tone| hues.iter().filter(|h| apart(t.h, h.1.h).abs() > 60.).max_by(|a, b| stands(a).total_cmp(&stands(b)));
    let mut heads: Vec<(f32, Tone)> = [Some(&hues[0]), far(&hues[0].1)].into_iter().flatten().cloned().collect();
    let mut others: Vec<(f32, Tone)> = hues[1..].iter().filter(|h| h.0 > first * 0.01 && stands(h) > 0.12 * stands(&hues[0])).cloned().collect();
    others.sort_by(|a, b| stands(b).total_cmp(&stands(a)));
    for o in others { if heads.len() < 5 && heads.iter().all(|h| apart(h.1.h, o.1.h).abs() > 50.) { heads.push(o); } }
    heads.iter().enumerate().map(|(i, (w, t))| {
        let mut line = vec![*t];
        for (v, o) in &hues {
            if line.len() < 3 && *v > w * 0.3 && apart(t.h, o.h).abs() < 60. && line.iter().all(|x| apart(x.h, o.h).abs() > 20.) { line.push(*o); }
        }
        if line.len() == 1 { line.push(t.paler(0.72)); }
        let line = line.into_iter().map(Tone::light).collect();
        // Those next to it: what there is most of and is another colour to the eye.
        let (most, reach) = if i == 0 { (3, 180.) } else { (2, 80.) };
        let mut own: Vec<Tone> = vec![];
        let mut rest: Vec<&(f32, Tone)> = hues.iter().filter(|h| h.0 > first * 0.03 && (28. ..=reach).contains(&apart(t.h, h.1.h).abs())).collect();
        rest.sort_by(|a, b| (b.0.sqrt() * b.1.full.powi(2)).total_cmp(&(a.0.sqrt() * a.1.full.powi(2))));
        for (_, o) in rest { if own.len() < most && own.iter().all(|x| apart(x.h, o.h).abs() > 28.) { own.push(*o); } }
        if own.is_empty() {
            // One colour only: a step towards the side where there is more.
            let i = ((t.h / TAU).rem_euclid(1.) * BINS as f32) as usize % BINS;
            let side = |by: usize| (3..=10).map(|k| bins[(i + BINS + by * k) % BINS][0]).sum::<f32>();
            own.push(t.turned(if side(1) > side(BINS - 1) { 32. } else { -32. }));
        }
        if own.len() == 1 { own.push(t.paler(0.72)); }
        // The first gives way a little too when one of them is far.
        let widest = own.iter().map(|o| apart(t.h, o.h).abs()).fold(0., f32::max);
        let soft = Tone { full: t.full.min(0.92 - 0.12 * ((widest - 60.) / 40.).clamp(0., 1.)), ..*t };
        let own = own.iter().flat_map(|o| [soft.light(), o.beside(*t).light()]).collect();
        Family { own, line, far: far(t).map_or(t.paler(0.72), |h| h.1).light(), large: *w > first * 0.2 }
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cover(f: impl Fn(usize) -> [u8; 3]) -> Cover { of(&(0..4096).flat_map(|i| { let [r, g, b] = f(i); [b, g, r, 255] }).collect::<Vec<u8>>()) }
    #[test]
    fn the_line_has_close_and_large_colours_only() {
        // Pink and light blue in large parts, a little green: one after the other.
        let p = cover(|i| match i % 50 { 0..=24 => [240, 120, 160], 25..=47 => [110, 180, 240], _ => [30, 200, 60] });
        for (f, k) in p.iter().zip([0, 2, 1]) { assert!(f.line.len() == 2 && f.line.iter().all(|c| c[k] == 1.), "{p:?}"); }
        assert!(p.len() == 3 && p[1].large && !p[2].large);
        // Red and orange go together.
        let l = &cover(|i| if i % 2 == 0 { [230, 30, 40] } else { [240, 150, 30] })[0].line;
        assert!(l.len() == 2 && (l[0][1] - l[1][1]).abs() > 0.1, "{l:?}");
    }
    #[test]
    fn far_colours_are_never_next_to_each_other() {
        for p in [cover(|i| match i % 8 { 0..=2 => [40, 70, 200], 3..=4 => [230, 130, 30], _ => [240, 240, 240] }), cover(|i| [[255, 0, 0], [0, 160, 0], [0, 0, 255]][i % 3])] {
            assert!(p.len() > 1);
            // The first is on both sides of each of the others.
            for f in p { assert!(f.own.len() % 2 == 0 && f.own.chunks(2).all(|c| c[0] == f.own[0] && c[1] != c[0]), "{f:?}"); }
        }
    }
    #[test]
    fn far_colours_are_softer_than_alone() {
        let least = |c: &Color| c.iter().cloned().fold(1., f32::min);
        let alone = cover(|_| [40, 70, 200])[0].own[0];
        let both = cover(|i| if i % 3 < 2 { [40, 70, 200] } else { [230, 130, 30] })[0].own[0];
        assert!(least(&both) > 1.2 * least(&alone), "{both:?} {alone:?}");
        let tone = |h: f32| Tone { l: 0.65, h: h.to_radians(), full: 0.92 };
        let (near, far) = (tone(30.).beside(tone(0.)), tone(125.).beside(tone(0.)));
        assert!(near.full == 0.92 && far.full < 0.77, "{} {}", near.full, far.full);
        assert!((near.h.to_degrees() - 24.).abs() < 0.1 && (far.h.to_degrees() - 109.).abs() < 0.1, "{} {}", near.h.to_degrees(), far.h.to_degrees());
    }
    #[test]
    fn a_little_of_a_far_colour_is_found() {
        // Blue all over and two in a hundred of orange.
        let p = cover(|i| if i % 50 == 0 { [250, 130, 20] } else { [50, 80, 190] });
        assert!(p[0].far[0] == 1. && p[0].far[2] < 0.2 && p[0].own[0][2] == 1., "{p:?}");
        // And has a family of its own, all of it warm.
        assert!(p.len() == 2 && !p[1].large && p[1].own.iter().all(|c| c[0] == 1. && c[2] < 0.6), "{p:?}");
    }
    #[test]
    fn every_hue_that_is_quite_another_gets_its_turn() {
        // Blue, with some red, green and yellow.
        let p = cover(|i| match i % 40 { 0..=3 => [230, 30, 40], 4..=6 => [30, 190, 70], 7..=8 => [250, 210, 30], _ => [50, 80, 200] });
        assert!(p.len() == 4 && p[0].large && p[0].own.len() == 6, "{p:?}");
        // One hue only: nothing comes in.
        assert!(cover(|i| if i % 2 == 0 { [50, 80, 200] } else { [90, 130, 230] }).len() == 1);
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
            assert!(!p.is_empty() && p.iter().flat_map(|f| f.own.iter().chain(&f.line).chain([&f.far])).flatten().all(|v| (0. ..=1.).contains(v)), "{p:?}");
        }
    }
    // KEYS_CLIP: covers as they come in, with ; between. Says what is taken from each.
    #[test]
    #[ignore]
    fn print() {
        for f in std::env::var("KEYS_CLIP").unwrap().split(';') {
            let mut d = std::fs::read(f).unwrap()[16..].to_vec();
            for p in d.chunks_mut(4) { p.swap(0, 2); }
            let c = of(&d);
            let hex = |c: &mut dyn Iterator<Item = &Color>| c.map(|c| c.map(|v| format!("{:02x}", (255. * v.powf(1. / 2.2)).round() as u8)).concat()).collect::<Vec<_>>().join(",");
            println!("PAL {} {}", c.iter().map(|f| hex(&mut f.line.iter())).collect::<Vec<_>>().join("/"), c.iter().map(|f| hex(&mut f.own.iter().chain([&f.far]))).collect::<Vec<_>>().join(" "));
        }
    }
}
