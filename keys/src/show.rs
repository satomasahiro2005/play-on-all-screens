// A light show for the strip, in time with the music. Every light keeps to the
// colour of its own place on the edge of the picture; only how bright it is moves.
// Bright stretches run round and round, half a turn to a beat, and single lights
// flare on the snares. Only when the whole picture is very dark are they white.
// On the keys the same stretches are beams that turn about the middle, together with
// the strip, and hit harder (keys).
use crate::ear::Heard;
use crate::Spot;
use crate::front::{SIDE, TOP};

const N: usize = SIDE * 2 + TOP;
// The strip is open at the bottom. What runs off one end comes back at the other
// as if it had gone along there.
const RING: f32 = (N + TOP) as f32;
// How many bright stretches run round.
const ARMS: [f32; 3] = [2., 1., 4.];
// What the lights may draw on average, in mA, at 20 for one colour full on.
const DRAW: f32 = 430.;
// Added to what runs and flares in the dark, at its brightest.
const WHITE: [f32; 3] = [0.30, 0.27, 0.22];

fn dark(film: &[f32]) -> f32 {
    let lit = film.chunks(3).map(|c| c[0].max(c[1]).max(c[2])).sum::<f32>() / (film.len() / 3).max(1) as f32;
    1. - ((lit - 0.02) / 0.06).clamp(0., 1.)
}

pub struct Show {
    look: usize, beats: usize,
    since: f32, period: f32, from: f32, side: f32, pulse: f32, wild: f32, on: f32, room: f32, gloom: f32,
    flares: Vec<(usize, f32)>, sparks: Vec<(usize, f32)>, seed: u32,
}

impl Show {
    pub fn new() -> Self {
        Show { look: 0, beats: 0, since: 9., period: 0.5, from: 0., side: 1., pulse: 0., wild: 0., on: 0., room: 0.5, gloom: 0., flares: vec![], sparks: vec![], seed: 7 }
    }
    fn dice(&mut self, n: usize) -> usize {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as usize % n
    }
    // Turns since the beginning: fast off the beat, then easing.
    fn turn(&self) -> f32 {
        let t = self.since / self.period.max(0.2);
        let e = if t < 1. { 0.5 * t + 0.5 * (1. - (1. - t) * (1. - t)) } else { 1. + 0.5 * (t - 1.).min(3.) + 0.1 * (t - 4.).max(0.) };
        self.from + self.side * 0.5 * e
    }
    pub fn hear(&mut self, h: &Heard, dt: f32, film: &[f32]) {
        self.on = if h.silent { (self.on - dt / 0.8).max(0.) } else { (self.on + dt / 0.15).min(1.) };
        self.since += dt;
        self.pulse = (self.pulse * (-dt / 0.16).exp()).max(h.low * h.low * 0.5);
        // With no beat for a while it is just the picture.
        let want = if self.since < 2.2 { 1. } else { 0. };
        self.wild += (want - self.wild) * (1. - (-dt / if want > self.wild { 0.1 } else { 0.8 }).exp());
        // A bright picture gets less, slowly, so that the beat still shows on it.
        let full = film.iter().sum::<f32>() * 20. * 0.38;
        self.room += ((DRAW / full.max(1.)).min(1.) - self.room) * (1. - (-dt / 0.25).exp());
        self.gloom += (dark(film) - self.gloom) * (1. - (-dt / 0.3).exp());
        for s in self.flares.iter_mut().chain(&mut self.sparks) { s.1 -= dt; }
        self.flares.retain(|s| s.1 > 0.);
        self.sparks.retain(|s| s.1 > 0.);
        if h.beat {
            self.from = self.turn().rem_euclid(1.);
            self.since = 0.;
            self.period = h.period;
            self.pulse = 1.;
            self.beats += 1;
            if self.beats % 8 == 0 { self.side = -self.side; }
            if self.beats % 16 == 0 { self.look = (self.look + 1) % ARMS.len(); }
        }
        if h.snap && self.wild > 0.2 {
            for _ in 0..3 + self.dice(3) { let at = self.dice(N); self.flares.push((at, 0.08)); }
            for _ in 0..4 + self.dice(4) { let at = self.dice(1 << 16); self.sparks.push((at, 0.14)); }
        }
    }
    // The bright stretches, 0 to 1, at a place on the ring: 0 is the bottom right, and
    // on up the right side.
    fn run(&self, at: f32) -> f32 {
        let arms = ARMS[self.look];
        // How far behind a head this is, 0 to 1 of the way to the next.
        let u = ((self.turn() - at) * self.side * arms).rem_euclid(1.);
        (u / 0.06).min(1.) * (1. - u).powi(if arms == 1. { 2 } else { 3 })
    }
    // How bright each light is, 0 to 1, and how much of that runs or flares.
    fn light(&self) -> Vec<(f32, f32)> {
        let mut out: Vec<(f32, f32)> = (0..N).map(|i| {
            let run = self.run(i as f32 / RING) * (0.65 + 0.35 * self.pulse);
            let calm = 0.35;
            (calm + (run.max(0.10 + 0.10 * self.pulse) - calm) * self.wild, run * self.wild)
        }).collect();
        for (at, left) in &self.flares { let v = (left / 0.08).min(1.); out[*at] = (out[*at].0.max(v), out[*at].1.max(v)); }
        out
    }
    // The keys, each in the colour it has in the picture. All of them jump on the beat,
    // and are next to dark where no beam is.
    pub fn keys(&self, keys: &[Spot], film: &[f32]) -> Vec<f32> {
        let gloom = dark(film);
        let mut out = Vec::with_capacity(film.len());
        for (i, (s, c)) in keys.iter().zip(film.chunks(3)).enumerate() {
            let at = (0.5 - s.y).atan2(s.x - 0.5) / std::f32::consts::TAU + 0.125;
            let mut run = self.run(at).powf(0.85) * (0.8 + 0.2 * self.pulse);
            for (at, left) in &self.sparks { if at % keys.len() == i { run = run.max((left / 0.10).min(1.)); } }
            let calm = 0.6;
            let v = calm + (run.max(0.02 + 0.13 * self.pulse) - calm) * self.wild;
            // In a beam a colour is as bright as it gets without turning into another.
            let most = (1. / c[0].max(c[1]).max(c[2]).max(0.01)).clamp(1., 3.);
            let v = v * (1. + (most - 1.) * run * self.wild) * (0.4 + 0.6 * self.on);
            out.extend((0..3).map(|k| (c[k] * v + WHITE[k] * run * self.wild * gloom).min(1.)));
        }
        out
    }
    // film: the edges of the picture. r, g, b of every light, linear, 0 to 1.
    pub fn draw(&self, film: &[f32]) -> Vec<f32> {
        self.light().iter().enumerate().flat_map(|(i, (v, run))| (0..3).map(move |k| {
            (film.get(i * 3 + k).unwrap_or(&0.) * v * self.room + WHITE[k] * run * self.gloom) * self.on
        })).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ear::{tests::song, Ear, HOP, HZ};

    fn run(v: &[f32], film: &[f32]) -> Vec<Vec<f32>> {
        let (mut ear, mut show) = (Ear::new(), Show::new());
        ear.hear(v).iter().map(|h| { show.hear(h, HOP as f32 / HZ, film); show.draw(film) }).collect()
    }
    // Red on the right, green on top, blue on the left.
    fn scene() -> Vec<f32> { (0..N).flat_map(|i| if i < SIDE { [0.9, 0.1, 0.1] } else if i < SIDE + TOP { [0.1, 0.7, 0.2] } else { [0.1, 0.2, 0.9] }).collect() }

    #[test]
    fn every_light_keeps_its_own_colour() {
        let film = scene();
        for f in run(&song(128., 12., true), &film) {
            for (c, w) in f.chunks(3).zip(film.chunks(3)) {
                let k = c.iter().sum::<f32>() / w.iter().sum::<f32>();
                assert!((0..3).all(|i| (c[i] - w[i] * k).abs() < 1e-4));
            }
        }
    }
    #[test]
    fn white_only_in_the_dark() {
        let v = song(128., 10., true);
        let most = |film: Vec<f32>| run(&v, &film)[400..].iter().flatten().cloned().fold(0., f32::max);
        assert!(most(vec![0.; N * 3]) > 0.2);
        // Dim but not black, in one colour: nothing of the others comes in.
        let blue: Vec<f32> = [0., 0., 0.12].repeat(N);
        assert!(run(&v, &blue)[400..].iter().all(|f| f.chunks(3).all(|c| c[0] < 1e-3 && c[1] < 1e-3)));
    }
    #[test]
    fn dark_when_silent_and_within_the_current() {
        let mut v = song(128., 24., true);
        v.extend(vec![0.; HZ as usize * 2]);
        for (name, film) in [("scene", scene()), ("white", vec![0.9; N * 3]), ("black", vec![0.; N * 3])] {
            let f = run(&v, &film);
            assert!(f.last().unwrap().iter().all(|x| *x == 0.));
            assert!(f.iter().flatten().all(|x| (0. ..=1.).contains(x)));
            let mut m: Vec<f32> = f[200..].iter().map(|f| f.iter().sum::<f32>() * 20.).collect();
            m.sort_by(f32::total_cmp);
            println!("{name} mA: middle {:.0}, 95% {:.0}, most {:.0}", m[m.len() / 2], m[m.len() * 95 / 100], m[m.len() - 1]);
            assert!(m[m.len() * 95 / 100] < 450.);
        }
    }
    #[test]
    fn beams_go_over_every_key() {
        let keys = crate::centres();
        let film: Vec<f32> = [0.8, 0.3, 0.1].repeat(keys.len());
        let (mut ear, mut show) = (Ear::new(), Show::new());
        let (mut lo, mut hi) = (vec![9f32; keys.len()], vec![0f32; keys.len()]);
        for (i, h) in ear.hear(&song(128., 24., true)).iter().enumerate() {
            show.hear(h, HOP as f32 / HZ, &film);
            if i < 400 { continue; }
            for (k, c) in show.keys(&keys, &film).chunks(3).enumerate() {
                assert!((c[1] / c[0] - 0.375).abs() < 1e-3 && (c[2] / c[0] - 0.125).abs() < 1e-3);
                (lo[k], hi[k]) = (lo[k].min(c[0]), hi[k].max(c[0]));
            }
        }
        assert!(lo.iter().all(|v| *v < 0.1) && hi.iter().all(|v| *v > 0.7), "{lo:.2?} {hi:.2?}");
    }
    #[test]
    fn the_keys_turn_the_way_the_strip_does() {
        // One beam, up the right side, over the top and down the left.
        let keys: Vec<Spot> = [(1., 0.5), (0.5, 0.), (0., 0.5), (0.5, 1.)].map(|(x, y)| Spot { x, y, w: 0., h: 0. }).into();
        let mut show = Show::new();
        show.look = 1;
        let mut top = vec![(0f32, 0); 4];
        for i in 0..100 {
            show.hear(&Heard { beat: i % 50 == 0, period: 0.5, ..Default::default() }, 0.01, &scene());
            show.pulse = 0.;
            show.wild = 1.;
            for (t, v) in top.iter_mut().zip(show.keys(&keys, &[0.5; 12]).chunks(3)) { if v[0] > t.0 { *t = (v[0], i); } }
        }
        assert!(top.windows(2).all(|w| w[0].1 < w[1].1), "{top:?}");
    }
    #[test]
    fn half_a_turn_to_a_beat() {
        let mut s = Show::new();
        let h = Heard { beat: true, low: 0.5, period: 0.5, ..Default::default() };
        s.hear(&h, 0.01, &scene());
        let a = s.turn();
        for _ in 0..50 { s.hear(&Heard { beat: false, ..h }, 0.01, &scene()); }
        assert!(((s.turn() - a).abs() - 0.5).abs() < 0.02, "{}", s.turn() - a);
    }
    // KEYS_PIC: where to put a picture of it. Time to the right, the strip downwards.
    #[test]
    #[ignore]
    fn picture() {
        let f = run(&song(128., 27., true), &scene());
        let f = &f[600..];
        let mut o = format!("P6 {} {} 255\n", f.len(), N).into_bytes();
        for i in 0..N { for c in f { o.extend((0..3).map(|k| (255. * (c[i * 3 + k] * 1.4).min(1.).powf(1. / 2.2)) as u8)); } }
        std::fs::write(std::env::var("KEYS_PIC").unwrap(), o).unwrap();
    }
}
