// A light show for the strip, in time with the music. Every light keeps to the
// colour of its own place on the edge of the picture; only how bright it is moves.
// Bright stretches run round and round, half a turn to a beat, and single lights
// flare on the snares. Only when the whole picture is very dark are they white.
// The keys are the front of a party speaker: two woofers and a frame around them
// (Part). The frame runs with the strip, the woofers turn against each other and
// their middles jump with the bass.
//
// Under a cover, which is no film, it is not the place in the picture that gives a
// light its colour. The strip has only close and large colours of the cover, going over
// into each other: others, or edges between them, look untidy in one line. On the keys every
// stretch has one of a family, and they change places on the beat. A colour of the cover
// that is quite another comes in with its own family at the end of four bars (hear), on
// both of them.
// The one far colour that goes with a family leads the stretches, and is in the
// middle of the woofers for the moment of every fourth beat.
use crate::ear::Heard;
use crate::{palette::{Color, Cover, Family}, Spot};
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

// What a key is of the speaker, and where on it, once round being 1.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part { Frame(f32), Ring(f32), Cone }

fn part(s: &Spot) -> Part {
    let (x, y) = (s.x * 16., s.y * 6.); // in keys
    if y < 1. || y > 5. || x < 1.3 || x > 15. {
        // From the bottom right, up, over the top, down and back along the bottom.
        let (right, top, left) = (16. - x, y, x);
        let near = right.min(top).min(left).min(6. - y);
        let at = if near == right { 6. - y } else if near == top { 6. + right } else if near == left { 22. + y } else { 28. + x };
        return Part::Frame(at / 44.);
    }
    // The one on the right is the one on the left in a mirror. They are as wide as it
    // takes to leave no key between them.
    let (dx, dy) = (if x < 8.1 { x - 4.7 } else { 11.5 - x } / 3.4, (3. - y) / 2.);
    if dx.hypot(dy) < 0.6 { Part::Cone } else { Part::Ring((dy.atan2(dx) / std::f32::consts::TAU).rem_euclid(1.)) }
}

fn dark(film: &[f32]) -> f32 {
    let lit = film.chunks(3).map(|c| c[0].max(c[1]).max(c[2])).sum::<f32>() / (film.len() / 3).max(1) as f32;
    1. - ((lit - 0.02) / 0.06).clamp(0., 1.)
}

pub struct Show {
    look: usize, beats: usize,
    since: f32, period: f32, from: f32, side: f32, pulse: f32, wild: f32, on: f32, room: f32, gloom: f32,
    flares: Vec<(usize, f32)>, sparks: Vec<(usize, f32)>, seed: u32,
    colors: Cover, paint: f32, clock: f32, phrase: usize, family: usize, before: usize, turned: f32,
    hard: bool, // the whole strip jumps on the beat, not only what runs
    pub tempo: (f32, f32), // between how many beats a minute to listen for
}

impl Show {
    pub fn new() -> Self {
        Show { look: 0, beats: 0, since: 9., period: 0.5, from: 0., side: 1., pulse: 0., wild: 0., on: 0., room: 0.5, gloom: 0., flares: vec![], sparks: vec![], seed: 7, colors: vec![], paint: 0., clock: 0., phrase: 0, family: 0, before: 0, turned: 9., hard: false, tempo: crate::ear::RANGE }
    }
    pub fn bpm(&self) -> f32 { 60. / self.period }
    pub fn hard() -> Self { Show { hard: true, ..Self::new() } }
    // The colours to use instead of those of the picture, or none.
    pub fn cover(&mut self, c: Cover) { (self.colors, self.phrase, self.family, self.before) = (c, 0, 0, 0); }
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
        self.clock = (self.clock + dt) % 36000.;
        self.turned += dt;
        self.paint = if self.colors.is_empty() { (self.paint - dt / 0.5).max(0.) } else { (self.paint + dt / 0.5).min(1.) };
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
            self.from = self.turn().rem_euclid(840.); // all the colours come round in this
            self.since = 0.;
            self.period = h.period;
            self.pulse = 1.;
            self.beats += 1;
            if self.beats % 8 == 0 { self.side = -self.side; }
            if self.beats % 16 == 0 {
                self.look = (self.look + 1) % ARMS.len();
                self.phrase += 1;
            }
            // Of every four bars the first family has the beginning and another the end:
            // two bars, or one if the cover has only a little of it.
            let n = self.colors.len();
            let guest = if n > 1 { 1 + self.phrase % (n - 1) } else { 0 };
            let now = if n > 1 && self.beats % 16 >= if self.colors[guest].large { 8 } else { 12 } { guest } else { 0 };
            if now != self.family { (self.before, self.family, self.turned) = (self.family, now, 0.); }
        }
        if h.snap && self.wild > 0.2 {
            // Not on the strip under a cover, where they would be white.
            let n = if self.colors.is_empty() { 3 + self.dice(3) } else { 0 };
            for _ in 0..n { let at = self.dice(N); self.flares.push((at, 0.08)); }
            for _ in 0..4 + self.dice(4) { let at = self.dice(1 << 16); self.sparks.push((at, 0.14)); }
        }
    }
    // The bright stretches, 0 to 1, at a place on the ring, and which one it is: 0 is
    // the bottom right, and on up the right side. The last is 1 at the head of it.
    fn run(&self, at: f32, arms: f32) -> (f32, i32, f32) {
        // How far behind a head this is, 0 to 1 of the way to the next.
        let u = (self.turn() - at) * self.side * arms;
        let (n, u) = (u.floor() as i32, u.rem_euclid(1.));
        ((u / 0.06).min(1.) * (1. - u).powi(if arms == 1. { 2 } else { 3 }), n, (4. - u * RING / arms).clamp(0., 1.))
    }
    // The colour of a light: that of the picture, or the which-th of the cover. While
    // there is no beat those flow slowly by (at: how far along). far is how much of the far colour, flash is
    // white on top.
    fn color(&self, film: &[f32], which: i32, at: f32, far: f32, flash: f32) -> Color {
        let film = [film[0], film[1], film[2]];
        if self.colors.is_empty() || self.paint == 0. { return film; }
        let (old, new) = (&self.colors[self.before], &self.colors[self.family]);
        let over = (self.turned / 0.2).min(1.);
        let both = |a: Color, b: Color, k: f32| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k);
        let on = |i: i32| both(old.own[i.rem_euclid(old.own.len() as i32) as usize], new.own[i.rem_euclid(new.own.len() as i32) as usize], over);
        let f = at * 1.5 + self.clock * 0.12;
        let (a, b, k) = (on(f.floor() as i32), on(f.floor() as i32 + 1), f.rem_euclid(1.));
        let k = k * k * (3. - 2. * k);
        let hit = both(on(which), both(old.far, new.far, over), far);
        [0, 1, 2].map(|i| {
            let slow = a[i] + (b[i] - a[i]) * k;
            let v = slow + (hit[i] - slow) * self.wild;
            let v = v + (1. - v) * 0.7 * flash;
            film[i] + (v - film[i]) * self.paint
        })
    }
    // The colour of the strip there: each stretch begins in one and ends in the next.
    fn along(&self, at: f32) -> Option<Color> {
        if self.colors.is_empty() { return None; }
        let u = (self.turn() - at) * self.side * ARMS[self.look];
        let (i, k) = (u.floor() as i32, u.rem_euclid(1.));
        let k = k * k * (3. - 2. * k);
        let both = |a: Color, b: Color, k: f32| [0, 1, 2].map(|j| a[j] + (b[j] - a[j]) * k);
        let of = |f: &Family| { let on = |i: i32| f.line[i.rem_euclid(f.line.len() as i32) as usize]; both(on(i), on(i + 1), k) };
        Some(both(of(&self.colors[self.before]), of(&self.colors[self.family]), (self.turned / 0.2).min(1.)))
    }
    // How bright each light is, 0 to 1, and how much of that runs or flares.
    fn light(&self) -> Vec<(f32, f32)> {
        let mut out: Vec<(f32, f32)> = (0..N).map(|i| {
            let (run, calm) = (self.run(i as f32 / RING, ARMS[self.look]).0, 0.35);
            // All of it at once is more than the board lets through, so what runs is
            // held back: the jump has to be one in the light of the whole strip.
            let hit = self.pulse.powi(3);
            let run = run * if self.hard { 0.38 - 0.13 * hit } else { 0.65 + 0.35 * self.pulse };
            let v = if self.hard { run + 0.015 + 0.40 * hit } else { run.max(0.10 + 0.10 * self.pulse) };
            (calm + (v - calm) * self.wild, run * self.wild)
        }).collect();
        for (at, left) in &self.flares { let v = (left / 0.08).min(1.); out[*at] = (out[*at].0.max(v), out[*at].1.max(v)); }
        out
    }
    // The keys, each in the colour it has in the picture. None of them goes dark.
    pub fn keys(&self, keys: &[Spot], film: &[f32]) -> Vec<f32> {
        let (gloom, arms, hit) = (dark(film) * (1. - self.paint), ARMS[self.look], self.pulse);
        let (beat, mut out) = (self.beats as i32, Vec::with_capacity(film.len()));
        for (i, (s, c)) in keys.iter().zip(film.chunks(3)).enumerate() {
            let spark = self.sparks.iter().filter(|(k, _)| k % keys.len() == i).map(|(_, left)| (left / 0.10).min(1.)).fold(0., f32::max);
            let half = (s.x > 0.5) as i32;
            let (run, which, far) = match part(s) {
                Part::Frame(at) => {
                    let (v, n, head) = self.run(at, arms);
                    ((v * (0.75 + 0.25 * hit)).max(0.09 + 0.12 * hit).max(spark), n, head)
                }
                Part::Ring(at) => {
                    let (v, n, _) = self.run(at, arms.min(2.));
                    ((v * (0.75 + 0.25 * hit)).max(0.09 + 0.25 * hit), n + beat + half, 0.)
                }
                Part::Cone => (0.09 + 0.91 * hit.powf(1.5), beat + half + 1, if beat % 4 == 1 { hit } else { 0. }),
            };
            // Under a cover the sparks are everywhere, and there is more light between beats.
            let run = run.max(spark * self.paint).max(0.16 * self.paint);
            let c = self.color(c, which, s.x + s.y * 0.3, far, spark);
            // The parts have to show whatever the picture is, so where they are bright a
            // colour is as bright as it gets without turning into another.
            let most = (1. / c[0].max(c[1]).max(c[2]).max(0.01)).clamp(1., 8.);
            let beat = run * (1. + (most - 1.) * run.sqrt());
            let v = (0.6 + (beat - 0.6) * self.wild) * (0.4 + 0.6 * self.on);
            out.extend((0..3).map(|k| (c[k] * v + WHITE[k] * run * self.wild * gloom).min(1.)));
        }
        out
    }
    // film: the edges of the picture. r, g, b of every light, linear, 0 to 1.
    pub fn draw(&self, film: &[f32]) -> Vec<f32> {
        let mut out: Vec<f32> = self.light().iter().enumerate().flat_map(|(i, (v, run))| {
            let film = film.get(i * 3..i * 3 + 3).unwrap_or(&[0.; 3]);
            let line = self.along(i as f32 / RING);
            let c = [0, 1, 2].map(|k| film[k] + (line.map_or(film[k], |m| m[k]) - film[k]) * self.paint);
            let room = self.room + (1. - self.room) * self.paint;
            [0, 1, 2].map(|k| (c[k] * v * room + WHITE[k] * run * self.gloom * (1. - self.paint)) * self.on)
        }).collect();
        // The colours of a cover are all full on, so what they draw is held down here.
        let full = out.iter().sum::<f32>() * 20.;
        if self.paint > 0. && full > DRAW { for v in &mut out { *v *= 1. + (DRAW / full - 1.) * self.paint; } }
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
    fn two_woofers_and_a_frame() {
        let parts: Vec<Part> = crate::centres().iter().map(part).collect();
        let mut n = 0;
        for w in [16, 15, 15, 14, 14, 10] {
            println!("{}", parts[n..n + w].iter().map(|p| match p { Part::Frame(_) => '#', Part::Ring(_) => 'o', Part::Cone => '*' }).collect::<String>());
            n += w;
        }
        assert_eq!(n, parts.len());
        let count = |f: fn(&Part) -> bool, from: f32, to: f32| crate::centres().iter().zip(&parts).filter(|(s, p)| s.x > from && s.x < to && f(p)).count();
        for (from, to) in [(0., 0.5), (0.5, 1.)] {
            assert!(count(|p| matches!(p, Part::Ring(_)), from, to) >= 9);
            assert!(count(|p| *p == Part::Cone, from, to) >= 3);
        }
        assert!(parts[..16].iter().chain(&parts[74..]).all(|p| matches!(p, Part::Frame(_))));
    }
    #[test]
    fn the_keys_keep_their_colours_and_none_goes_dark() {
        let keys = crate::centres();
        let film: Vec<f32> = [0.4, 0.15, 0.05].repeat(keys.len());
        let (mut ear, mut show) = (Ear::new(), Show::new());
        let (mut lo, mut hi) = (vec![9f32; keys.len()], vec![0f32; keys.len()]);
        for (i, h) in ear.hear(&song(128., 24., true)).iter().enumerate() {
            show.hear(h, HOP as f32 / HZ, &film);
            if i < 400 { continue; }
            for (k, c) in show.keys(&keys, &film).chunks(3).enumerate() {
                assert!((c[1] - c[0] * 0.375).abs() < 1e-3 && (c[2] - c[0] * 0.125).abs() < 1e-3);
                (lo[k], hi[k]) = (lo[k].min(c[0]), hi[k].max(c[0]));
            }
        }
        for k in 0..keys.len() { assert!(lo[k] > 0.03 && lo[k] < 0.15 && hi[k] > 0.6, "{k}: {} {}", lo[k], hi[k]); }
    }
    #[test]
    fn the_frame_turns_the_way_the_strip_does() {
        // One beam, up the right side, over the top and down the left.
        let keys: Vec<Spot> = [(0.97, 0.5), (0.5, 0.08), (0.03, 0.5), (0.5, 0.92)].map(|(x, y)| Spot { x, y, w: 0., h: 0. }).into();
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
    fn the_strip_keeps_to_the_large_colours() {
        let mut show = Show::hard();
        // On the keys there is green too.
        show.cover(vec![Family { own: vec![[1., 0.2, 0.], [0., 0.2, 1.], [1., 0.2, 0.], [0., 1., 0.]], line: vec![[1., 0.2, 0.], [0., 0.2, 1.]], far: [0., 1., 0.], large: true }]);
        let (mut ear, mut seen) = (Ear::new(), [0f32; 3]);
        for (i, h) in ear.hear(&song(128., 24., true)).iter().enumerate() {
            show.hear(h, HOP as f32 / HZ, &scene());
            if i <= 400 { continue; }
            for c in show.draw(&scene()).chunks(3) {
                assert!((c[1] - (c[0] + c[2]) * 0.2).abs() < 1e-3);
                for k in 0..3 { seen[k] = seen[k].max(c[k]); }
            }
        }
        assert!(seen[0] > 0.3 && seen[2] > 0.3, "{seen:?}");
    }
    #[test]
    fn the_whole_strip_jumps_on_the_beat() {
        let mut show = Show::hard();
        show.cover(vec![Family { own: vec![[1., 0.1, 0.1]; 4], line: vec![[1., 0.1, 0.1], [0.1, 0.2, 1.]], far: [0.1, 0.2, 1.], large: true }]);
        let (mut ear, mut all) = (Ear::new(), vec![]);
        for h in ear.hear(&song(128., 20., true)) {
            show.hear(&h, HOP as f32 / HZ, &scene());
            let v = show.draw(&scene());
            // As the board does, which lets 350 mA through.
            let k = (350. / (v.iter().sum::<f32>() * 20.)).min(1.);
            all.push(v.chunks(3).map(|c| k * c[0].max(c[2])).collect::<Vec<_>>());
        }
        let all = &all[600..];
        let (mut sums, mut dim): (Vec<f32>, Vec<f32>) = all.iter().map(|v| (v.iter().sum::<f32>(), v.iter().cloned().fold(9., f32::min))).unzip();
        sums.sort_by(f32::total_cmp);
        dim.sort_by(f32::total_cmp);
        let at = |v: &[f32], q: f32| v[(v.len() as f32 * q) as usize];
        println!("whole strip {:.1} to {:.1}, dimmest light {:.3} to {:.3}", at(&sums, 0.1), at(&sums, 0.95), at(&dim, 0.1), at(&dim, 0.95));
        assert!(at(&sums, 0.95) > 2. * at(&sums, 0.1) && at(&dim, 0.95) > 5. * at(&dim, 0.1));
    }
    #[test]
    fn another_colour_ends_the_four_bars() {
        let one = |c: Color, large| Family { own: vec![c; 2], line: vec![c; 2], far: c, large };
        let mut show = Show::hard();
        show.cover(vec![one([1., 0., 0.], true), one([0., 1., 0.], true), one([0., 0., 1.], false)]);
        let mut seen = String::new();
        for i in 0..64 * 50 {
            show.hear(&Heard { beat: i % 50 == 0, period: 0.5, low: 0.5, ..Default::default() }, 0.01, &[]);
            // Halfway from one beat to the next.
            if i % 50 == 25 {
                let c = show.color(&[0.; 3], 0, 0., 0., 0.);
                // The strip goes with the keys.
                let top = c.iter().cloned().fold(0., f32::max);
                for l in (0..9).map(|k| show.along(k as f32 / 9.).unwrap()) { assert!((0..3).all(|j| (l[j] - c[j] / top).abs() < 1e-3), "{c:?} {l:?}"); }
                seen.push(['r', 'g', 'b'][(0..3).max_by(|a, b| c[*a].total_cmp(&c[*b])).unwrap()]);
            }
        }
        // The first beat is number 1.
        assert_eq!(seen, "rrrrrrrggggggggrrrrrrrrrrrrbbbbrrrrrrrrggggggggrrrrrrrrrrrrbbbbr");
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
