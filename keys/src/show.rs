// A light show for the strip, in time with the music. The edges of the picture
// stay where they are; over them two colours taken from the picture run round and
// round, half a turn to a beat, with a new pair on every beat and white sparks on
// the snares.
use crate::ear::Heard;
use crate::front::{SIDE, TOP};

const N: usize = SIDE * 2 + TOP;
// The strip is open at the bottom. What runs off one end comes back at the other
// as if it had gone along there.
const RING: f32 = (N + TOP) as f32;
type C = [f32; 3];

// For when the picture has no colours. Each adds up to one, like those from it, so
// that none draws more than another.
const PAIRS: [(C, C); 6] = [
    ([0.80, 0.20, 0.0], [0.0, 0.92, 0.08]), ([0.72, 0.0, 0.28], [0.0, 0.08, 0.92]), ([0.0, 0.52, 0.48], [0.34, 0.0, 0.66]),
    ([0.97, 0.0, 0.03], [0.80, 0.20, 0.0]), ([0.62, 0.38, 0.0], [0.0, 0.92, 0.08]), ([0.0, 0.08, 0.92], [0.0, 0.52, 0.48]),
];

// How many heads run round. One has a long tail that goes from one colour to the other.
const ARMS: [f32; 3] = [2., 1., 4.];

pub struct Show {
    pair: (C, C), spare: usize, look: usize, beats: usize,
    since: f32, period: f32, from: f32, side: f32, pulse: f32, wild: f32, on: f32,
    sparks: Vec<(usize, f32)>, seed: u32,
}

fn mix(a: C, b: C, k: f32) -> C { [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k) }
// How much colour there is in it, and that colour alone, as strong as it goes.
fn vivid(c: &[f32]) -> (f32, C) {
    let (lo, hi) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
    let p = [0, 1, 2].map(|i| c[i] - lo * 0.85);
    let sum = p.iter().sum::<f32>().max(1e-6);
    ((hi - lo) * hi.max(0.).powf(0.3), p.map(|v| v / sum))
}
fn apart(a: C, b: C) -> f32 { (0..3).map(|i| (a[i] - b[i]).abs()).sum::<f32>() / 2. }

impl Show {
    pub fn new() -> Self {
        Show { pair: PAIRS[0], spare: 0, look: 0, beats: 0, since: 9., period: 0.5, from: 0., side: 1., pulse: 0., wild: 0., on: 0., sparks: vec![], seed: 7 }
    }
    fn dice(&mut self, n: usize) -> usize {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as usize % n
    }
    // Two that differ, from what the picture has on its edges now.
    fn pick(&mut self, film: &[f32]) {
        let all: Vec<(f32, C)> = film.chunks(3).map(vivid).collect();
        let most = all.iter().map(|x| x.0).fold(0., f32::max);
        let good: Vec<&(f32, C)> = all.iter().filter(|a| most > 0.04 && a.0 > most * 0.5).collect();
        if good.is_empty() {
            self.spare += 1 + self.dice(PAIRS.len() - 1);
            self.pair = PAIRS[self.spare % PAIRS.len()];
            return;
        }
        let a = good[self.dice(good.len())];
        let far = |c: &(f32, C)| c.0.sqrt() * apart(a.1, c.1);
        let b = all.iter().max_by(|x, y| far(x).total_cmp(&far(y))).unwrap_or(a);
        // All of one colour: its neighbour on the wheel.
        let b = if b.0 > 0.02 && apart(a.1, b.1) > 0.2 { b.1 } else { mix(a.1, [a.1[2], a.1[0], a.1[1]], 0.45) };
        self.pair = if self.beats % 2 == 0 { (a.1, b) } else { (b, a.1) };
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
        // The runners fade out when no beat comes, and leave the picture alone.
        let want = if self.since < 2.2 { 0.55 + 0.45 * h.loud } else { 0. };
        self.wild += (want - self.wild) * (1. - (-dt / if want > self.wild { 0.1 } else { 0.8 }).exp());
        for s in &mut self.sparks { s.1 -= dt; }
        self.sparks.retain(|s| s.1 > 0.);
        if h.beat {
            self.from = self.turn().rem_euclid(1.);
            self.since = 0.;
            self.period = h.period;
            self.pulse = 1.;
            self.beats += 1;
            if self.beats % 8 == 0 { self.side = -self.side; }
            if self.beats % 16 == 0 { self.look = (self.look + 1) % ARMS.len(); }
            self.pick(film);
        }
        if h.snap && self.wild > 0.2 {
            for _ in 0..2 + self.dice(2) { let at = self.dice(N); self.sparks.push((at, 0.06)); }
        }
    }
    // film: the edges of the picture, or nothing. r, g, b of every light, linear, 0 to 1.
    pub fn draw(&self, film: &[f32]) -> Vec<f32> {
        let (arms, turn) = (ARMS[self.look], self.turn());
        let mut out = Vec::with_capacity(N * 3);
        for i in 0..N {
            // How far behind a head this light is, 0 to 1 of the way to the next.
            let x = (turn - i as f32 / RING) * self.side * arms;
            let (u, arm) = (x.rem_euclid(1.), x.floor().rem_euclid(2.));
            let front = (u / 0.06).min(1.);
            let v = front * match self.look { 1 => (1. - u).powf(2.4), 2 => (1. - u).powi(3), _ => (1. - u).powi(3) };
            let c = if arms == 1. { mix(self.pair.0, self.pair.1, u) } else if arm == 0. { self.pair.0 } else { self.pair.1 };
            let v = v * self.wild * (0.58 + 0.42 * self.pulse);
            let ground = (0.07 + 0.05 * self.pulse + 0.24 * (1. - self.wild)) * (1. - v);
            for k in 0..3 { out.push((film.get(i * 3 + k).unwrap_or(&0.) * ground + c[k] * v) * self.on); }
        }
        for (at, left) in &self.sparks {
            for k in 0..3 { out[at * 3 + k] = out[at * 3 + k].max(0.75 * self.on * (left / 0.06).min(1.)); }
        }
        out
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
    // What the board thinks it draws, at 20 mA for one colour full on.
    fn ma(f: &[f32]) -> f32 { f.iter().sum::<f32>() * 20. }

    #[test]
    fn dark_when_silent_and_within_the_current() {
        let mut v = song(128., 30., true);
        v.extend(vec![0.; HZ as usize * 2]);
        for (name, film) in [("scene", scene()), ("white", vec![0.8; N * 3]), ("none", vec![])] {
            let f = run(&v, &film);
            assert!(f.last().unwrap().iter().all(|x| *x == 0.));
            assert!(f.iter().flatten().all(|x| (0. ..=1.).contains(x)));
            let mut m: Vec<f32> = f.iter().map(|f| ma(f)).collect();
            m.sort_by(f32::total_cmp);
            println!("{name} mA: middle {:.0}, 95% {:.0}, most {:.0}", m[m.len() / 2], m[m.len() * 95 / 100], m[m.len() - 1]);
        }
    }
    #[test]
    fn half_a_turn_to_a_beat() {
        let mut s = Show::new();
        let h = Heard { beat: true, loud: 1., low: 0.5, period: 0.5, ..Default::default() };
        s.hear(&h, 0.01, &scene());
        let a = s.turn();
        for _ in 0..50 { s.hear(&Heard { beat: false, ..h }, 0.01, &scene()); }
        assert!(((s.turn() - a).abs() - 0.5).abs() < 0.02, "{}", s.turn() - a);
        // Both of the pair are from the picture.
        assert!([s.pair.0, s.pair.1].iter().all(|c| [[0.9, 0.1, 0.1], [0.1, 0.7, 0.2], [0.1, 0.2, 0.9]].iter().any(|f| apart(vivid(f).1, *c) < 0.01)));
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
