// A light show for the strip, in time with the music. Two colours at a time, a
// new pair on every beat, white sparks on the snares.
use crate::ear::Heard;
use crate::front::{SIDE, TOP};
use std::f32::consts::TAU;

const N: usize = SIDE * 2 + TOP;
type C = [f32; 3];

// Each adds up to about one, so none is brighter or draws more than another.
const ORANGE: C = [0.80, 0.20, 0.0];
const RED: C = [0.97, 0.0, 0.03];
const YELLOW: C = [0.62, 0.38, 0.0];
const GREEN: C = [0.0, 0.92, 0.08];
const CYAN: C = [0.0, 0.52, 0.48];
const BLUE: C = [0.0, 0.08, 0.92];
const VIOLET: C = [0.34, 0.0, 0.66];
const PINK: C = [0.72, 0.0, 0.28];
const PAIRS: [(C, C); 8] = [(ORANGE, GREEN), (PINK, BLUE), (CYAN, VIOLET), (RED, ORANGE), (GREEN, CYAN), (PINK, ORANGE), (YELLOW, GREEN), (BLUE, CYAN)];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Look { Loop, Bounce, Trim, Neon }
const TURNS: [Look; 3] = [Look::Loop, Look::Bounce, Look::Trim];

struct Spark { at: usize, left: f32 }

pub struct Show {
    look: Look, turn: usize, pair: usize, beats: usize,
    since: f32, period: f32, pulse: f32, spin: f32, drift: f32,
    calm: f32, energy: f32, on: f32, side: f32,
    sparks: Vec<Spark>, seed: u32,
}

fn mix(a: C, b: C, k: f32) -> C { [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k) }
fn smooth(a: f32, b: f32, x: f32) -> f32 { let t = ((x - a) / (b - a)).clamp(0., 1.); t * t * (3. - 2. * t) }
// 0 at the middle of the top, 1 at both ends by the floor.
fn down(i: usize) -> f32 { (i as f32 - (N - 1) as f32 / 2.).abs() / ((N - 1) as f32 / 2.) }

impl Show {
    pub fn new() -> Self {
        Show { look: Look::Loop, turn: 0, pair: 0, beats: 0, since: 9., period: 0.5, pulse: 0., spin: 0., drift: 0., calm: 0., energy: 0.5, on: 0., side: 1., sparks: vec![], seed: 7 }
    }
    fn dice(&mut self, n: usize) -> usize {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as usize % n
    }
    pub fn hear(&mut self, h: &Heard, dt: f32) {
        self.energy += (h.loud - self.energy) * (1. - (-dt / 2.5).exp());
        self.on = if h.silent { (self.on - dt / 0.8).max(0.) } else { (self.on + dt / 0.15).min(1.) };
        self.since += dt;
        self.pulse *= (-dt / 0.16).exp();
        self.pulse = self.pulse.max(h.low * h.low * 0.55);
        self.drift += dt;
        self.spin += dt / (self.period * 3.) * self.side;
        for s in &mut self.sparks { s.left -= dt; }
        self.sparks.retain(|s| s.left > 0.);
        // No beat for a while, or hardly any sound: something slower.
        self.calm = if self.since > 2.2 || self.energy < 0.18 { self.calm + dt } else { 0. };
        if self.calm > 0.5 { self.look = Look::Neon; }
        if h.beat {
            self.since = 0.;
            self.period = h.period;
            self.pulse = 1.;
            self.beats += 1;
            let step = 1 + self.dice(PAIRS.len() - 1);
            self.pair = (self.pair + step) % PAIRS.len();
            if self.beats % 8 == 0 { self.side = -self.side; }
            if self.beats % 16 == 0 || self.look == Look::Neon && self.calm == 0. {
                self.turn += 1;
                self.look = TURNS[self.turn % TURNS.len()];
            }
        }
        if h.snap {
            for _ in 0..2 + self.dice(2) { let at = self.dice(N); self.sparks.push(Spark { at, left: 0.06 }); }
        }
    }
    // r, g, b of every light, linear, 0 to 1.
    pub fn draw(&self) -> Vec<f32> {
        let (a, b) = PAIRS[self.pair];
        let t = self.since / self.period.max(0.2);
        let mut out = Vec::with_capacity(N * 3);
        for i in 0..N {
            let (d, s) = (down(i), i as f32 / N as f32);
            let (c, v) = match self.look {
                // Two colours chase each other all the way round.
                Look::Loop => {
                    let w = 0.5 + 0.5 * (TAU * (s * 2. - self.spin)).sin();
                    (mix(a, b, smooth(0.3, 0.7, w)), 0.10 + 0.32 * self.pulse)
                }
                // Pours down from the top on the beat, and drains before the next.
                Look::Bounce => {
                    let (head, tail) = (smooth(0., 0.32, t) * 1.15, smooth(0.55, 1.02, t) * 1.15);
                    let lit = smooth(head, head - 0.12, d) * smooth(tail - 0.12, tail, d + 0.03);
                    (mix(a, b, smooth(0.15, 0.85, d)), lit * (0.26 + 0.24 * self.pulse))
                }
                // A bright head runs down each side over a dim ground.
                Look::Trim => {
                    let head = t.min(1.3) * 1.25;
                    let tail = if d <= head { (-(head - d) * 5.).exp() } else { 0. };
                    (mix(b, a, tail), 0.05 + 0.06 * self.pulse + 0.80 * tail)
                }
                Look::Neon => {
                    let w = 0.5 + 0.5 * (TAU * (s * 0.8 + self.drift * 0.09)).sin();
                    let (p, q) = (PAIRS[3 + (self.drift / 12.) as usize % 5], 0.5 + 0.5 * (self.drift * 1.3).sin());
                    (mix(p.0, p.1, w), 0.10 + 0.05 * q + 0.10 * self.pulse)
                }
            };
            out.extend(c.map(|x| x * v * self.on));
        }
        for s in &self.sparks {
            let v = 0.75 * self.on * (s.left / 0.06).min(1.);
            for k in 0..3 { out[s.at * 3 + k] = out[s.at * 3 + k].max(v); }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ear::{tests::song, Ear};

    fn run(v: &[f32]) -> Vec<Vec<f32>> {
        let (mut ear, mut show) = (Ear::new(48000.), Show::new());
        ear.hear(v).iter().map(|h| { show.hear(h, 512. / 48000.); show.draw() }).collect()
    }
    // What the board thinks it draws, at 20 mA for one colour full on.
    fn ma(f: &[f32]) -> f32 { f.iter().sum::<f32>() * 20. }

    #[test]
    fn dark_when_silent_and_within_the_current() {
        let mut v = song(128., 40., true);
        v.extend(vec![0.; 48000 * 2]);
        let f = run(&v);
        assert!(f.last().unwrap().iter().all(|x| *x == 0.));
        assert!(f.iter().flatten().all(|x| (0. ..=1.).contains(x)));
        let mut m: Vec<f32> = f.iter().map(|f| ma(f)).collect();
        m.sort_by(f32::total_cmp);
        println!("mA: middle {:.0}, 95% {:.0}, most {:.0}", m[m.len() / 2], m[m.len() * 95 / 100], m[m.len() - 1]);
        assert!(m[m.len() * 95 / 100] < 450.);
    }
    // KEYS_RAW as in ear.rs. A picture of it: time to the right, the strip downwards.
    #[test]
    #[ignore]
    fn picture() {
        let p = std::env::var("KEYS_RAW").unwrap();
        let v: Vec<f32> = std::fs::read(&p).unwrap().chunks(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
        let f = run(&v);
        let mut o = format!("P6 {} {} 255\n", f.len(), N).into_bytes();
        for i in 0..N { for c in &f { o.extend((0..3).map(|k| (255. * (c[i * 3 + k] * 1.6).min(1.).powf(1. / 2.2)) as u8)); } }
        std::fs::write(p + ".ppm", o).unwrap();
    }
}
