// What Spotify is playing: its cover, or the short film some songs have instead.
// Comes in through stdin, a clip at a time: width, height, how many pictures and
// how many of them to a thousand seconds, four bytes each, then the pictures (red,
// green, blue and one that is not used). A cover is a clip of one. With a width of 0
// it is no clip but the tempo of the song: from and to, in beats to a thousand
// minutes, and a 0. The tracker alone may take 196 for 98 or 131.
//
// A film is shown as it is, brighter and darker with the beat. Of a cover only the
// colours are taken, and the lights make their own show of them (show.rs).
use crate::{average, centres, ear::RANGE, front, palette, show::Show, tone::Tone, Board, Spot, View, R};
use std::io::Read;
use std::sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

const FADE: f32 = 0.7;  // from one song to the next, in seconds
const SEAM: f32 = 0.4;  // from the end of a film to its beginning

pub struct Clip { w: usize, h: usize, n: usize, fps: f32, data: Vec<u8> }

pub enum Word { Clip(Clip), Tempo((f32, f32)) }

impl Word {
    pub fn read(from: &mut impl Read) -> R<Self> {
        let mut head = [0u8; 16];
        from.read_exact(&mut head)?;
        let head = [0, 4, 8, 12].map(|i| u32::from_le_bytes(head[i..i + 4].try_into().unwrap()) as usize);
        if head[0] > 0 { return Clip::read(head, from).map(Word::Clip); }
        // The tracker has room for 40 to 240 and no more.
        let (a, b) = ((head[1] as f32 / 1000.).max(40.), (head[2] as f32 / 1000.).min(240.));
        Ok(Word::Tempo(if b >= a * 1.05 { (a, b) } else { RANGE }))
    }
}

impl Clip {
    fn read([w, h, n, fps]: [usize; 4], from: &mut impl Read) -> R<Self> {
        if !(1..=256).contains(&w) || !(1..=256).contains(&h) || !(1..=900).contains(&n) { return Err("not a clip".into()); }
        let mut data = vec![0; w * h * 4 * n];
        from.read_exact(&mut data)?;
        for p in data.chunks_mut(4) { p.swap(0, 2); }
        Ok(Clip { w, h, n, fps: fps as f32 / 1000., data })
    }
    pub fn colors(&self) -> palette::Cover { if self.n == 1 { palette::of(&self.data) } else { palette::Cover::default() } }
    fn one(&self, i: usize, spots: &[Spot], view: &View) -> Vec<f32> {
        let size = self.w * self.h * 4;
        average(&self.data[i.min(self.n - 1) * size..][..size], self.w * 4, self.w, self.h, spots, view)
    }
    // Between two pictures it is some of both.
    fn at(&self, f: f32, spots: &[Spot], view: &View) -> Vec<f32> {
        let a = self.one(f as usize, spots, view);
        if f.fract() < 0.02 { a } else { mix(a, &self.one(f as usize + 1, spots, view), f.fract()) }
    }
    fn see(&self, t: f32, spots: &[Spot], view: &View) -> Vec<f32> {
        if self.n == 1 { return self.one(0, spots, view); }
        let seam = (SEAM * self.fps).min(self.n as f32 / 3.);
        let turn = self.n as f32 - 1. - seam;
        let f = (t * self.fps) % turn;
        let v = self.at(f, spots, view);
        if f < seam { mix(self.at(turn + f, spots, view), &v, f / seam) } else { v }
    }
    // The keyboard is far wider than a cover or a film, so it takes in a part of the
    // height and moves up and down it: a film only a little. A cover is only there while
    // one goes over into the other.
    fn keys(&self, t: f32) -> View {
        let (w, shape) = (0.9, self.w as f32 / self.h as f32);
        let h = (w * shape / 1.78).max(0.42);
        let room = if self.n == 1 { (0.97 - h) / 2. } else { 0.1 };
        View { x: 0.5 + 0.035 * (t * 0.37).sin(), y: 0.5 - room * (t * std::f32::consts::TAU / 26.).cos(), w, h }
    }
    // The strip has the shape of a film and shows its edges. On a cover it moves in
    // from them and back.
    fn rim(&self, t: f32) -> View {
        let s = if self.n == 1 { 0.82 + 0.16 * (t * std::f32::consts::TAU / 19.).cos() } else { 0.94 };
        View { x: 0.5, y: 0.5, w: s, h: s }
    }
}

fn mix(a: Vec<f32>, b: &[f32], k: f32) -> Vec<f32> { a.iter().zip(b).map(|(a, b)| a + (b - a) * k).collect() }

// The clip that is on, over what there was to see when it came.
pub struct Stage { now: Option<(Clip, f32)>, from: Option<(Vec<f32>, Vec<f32>)>, was: Option<(Vec<f32>, Vec<f32>)>, keys: Vec<Spot>, rim: Vec<Spot>, tone: Tone, rim_tone: Tone }

impl Stage {
    pub fn new() -> Self { Stage { now: None, from: None, was: None, keys: centres(), rim: front::spots(), tone: Tone::default(), rim_tone: Tone::default() } }
    pub fn put(&mut self, c: Clip, t: f32) { (self.now, self.from) = (Some((c, t)), self.was.take()); }
    // Every key and every light of the strip.
    pub fn look(&mut self, t: f32) -> Option<(Vec<f32>, Vec<f32>)> {
        let (c, since) = self.now.as_ref()?;
        let t = t - since;
        let (mut a, mut b) = (c.see(t, &self.keys, &c.keys(t)), c.see(t, &self.rim, &c.rim(t)));
        let k = t / FADE;
        if k >= 1. { self.from = None; }
        if let Some((x, y)) = &self.from {
            let k = k * k * (3. - 2. * k);
            (a, b) = (mix(x.clone(), &a, k), mix(y.clone(), &b, k));
        }
        let out = (self.tone.fit(&a), self.rim_tone.fit(&b));
        self.was = Some((a, b));
        Some(out)
    }
}

pub unsafe fn run(test: bool) -> R<()> {
    let quit = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel();
    let q = quit.clone();
    std::thread::spawn(move || {
        let mut from = std::io::stdin().lock();
        while let Ok(c) = Word::read(&mut from) { if tx.send(c).is_err() { break; } }
        q.store(true, Ordering::Relaxed);
    });
    let strip = if test { None } else { front::Front::open() };
    let mut board = Board::new(!test);
    if !test && strip.is_none() && board.missing() { return Err("no lights".into()); }
    let (film, show) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(Show::hard())));
    let ear = {
        let (film, show, quit) = (film.clone(), show.clone(), quit.clone());
        std::thread::spawn(move || {
            let _ = crate::RoInitialize(crate::RO_INIT_MULTITHREADED);
            if let Err(e) = front::party(strip, &film, &show, &quit, true) { eprintln!("front: {e}"); }
        })
    };
    let (mut stage, start, keys) = (Stage::new(), Instant::now(), centres());
    let (mut n, mut said) = (0, Instant::now());
    while !quit.load(Ordering::Relaxed) {
        let turn = Instant::now();
        let t = start.elapsed().as_secs_f32();
        while let Ok(w) = rx.try_recv() {
            match w {
                Word::Tempo(r) => if let Ok(mut s) = show.lock() { s.tempo = r; },
                Word::Clip(c) => {
                    if let Ok(mut s) = show.lock() { s.cover(c.colors()); }
                    stage.put(c, t);
                }
            }
        }
        board.tick();
        if let Some((v, rim)) = stage.look(t) {
            if let Ok(mut f) = film.lock() { *f = rim; }
            let v = show.lock().map(|s| s.keys(&keys, &v)).unwrap_or(v);
            board.show(&v);
            n += 1;
            if test && said.elapsed() > Duration::from_secs(1) {
                println!("{:.0} bpm, {:.0}/s first keys {:.2?} mean {:.2}", show.lock().map_or(0., |s| s.bpm()), n as f32 / said.elapsed().as_secs_f32(), &v[..6], v.iter().sum::<f32>() / v.len() as f32);
                (n, said) = (0, Instant::now());
            }
        }
        std::thread::sleep(Duration::from_millis(16).saturating_sub(turn.elapsed()).max(Duration::from_millis(2)));
    }
    let _ = ear.join();
    board.close()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ear::{Ear, HOP, HZ};
    fn clip(w: u32, h: u32, n: u32, f: impl Fn(u32, u32, u32) -> [u8; 3]) -> Clip {
        let mut d: Vec<u8> = [w, h, n, 30000].iter().flat_map(|v| v.to_le_bytes()).collect();
        for i in 0..n { for y in 0..h { for x in 0..w { d.extend(f(i, x, y)); d.push(255); } } }
        read(&d)
    }
    fn read(d: &[u8]) -> Clip { match Word::read(&mut &d[..]) { Ok(Word::Clip(c)) => c, _ => panic!("not a clip") } }
    #[test]
    fn colours_come_through_in_order() {
        let mut s = Stage::new();
        s.put(clip(64, 64, 1, |_, x, _| if x < 32 { [255, 0, 0] } else { [0, 0, 255] }), 0.);
        let (keys, rim) = s.look(1.).unwrap();
        let red = |c: &[f32]| c[0] > 0.2 && c[0] > 5. * c[2];
        let blue = |c: &[f32]| c[2] > 0.05 && c[2] > 5. * c[0];
        assert!(red(&keys[..3]) && blue(&keys[13 * 3..][..3]), "{:?} {:?}", &keys[..3], &keys[39..42]);
        assert!(blue(&rim[..3]) && red(&rim[53 * 3..]), "{:?} {:?}", &rim[..3], &rim[159..]); // the strip begins on the right
    }
    #[test]
    fn views_stay_inside() {
        for (w, h, n) in [(128, 128, 1), (72, 128, 200), (128, 72, 1)] {
            let c = clip(w, h, n.min(2), |_, _, _| [9, 9, 9]);
            for i in 0..600 {
                for v in [c.keys(i as f32 / 10.), c.rim(i as f32 / 10.)] {
                    assert!(v.x - v.w / 2. > -0.001 && v.x + v.w / 2. < 1.001 && v.y - v.h / 2. > -0.001 && v.y + v.h / 2. < 1.001);
                }
            }
        }
    }
    #[test]
    fn no_jump_where_a_film_begins_again() {
        // Brighter and brighter, so the seam is where it would show.
        let c = clip(16, 16, 90, |i, _, _| [(i * 255 / 89) as u8; 3]);
        let (keys, v) = (centres(), View { x: 0.5, y: 0.5, w: 0.9, h: 0.9 });
        let all: Vec<f32> = (0..600).map(|i| c.see(i as f32 / 60., &keys, &v)[0]).collect();
        let most = all.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0., f32::max);
        assert!(most < 0.06, "{most}");
    }
    #[test]
    fn rejects_what_is_not_a_clip() {
        assert!(Word::read(&mut &[255u8; 64][..]).is_err());
        assert!(Word::read(&mut &[1u8, 0, 0][..]).is_err());
    }
    #[test]
    fn a_tempo_stays_where_the_tracker_has_room() {
        let of = |a: u32, b: u32| {
            let d: Vec<u8> = [0, a, b, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
            match Word::read(&mut &d[..]) { Ok(Word::Tempo(r)) => r, _ => panic!() }
        };
        assert_eq!(of(184000, 208000), (184., 208.));
        assert_eq!(of(1000, 999000), (40., 240.));
        for (a, b) in [(0, 0), (200000, 100000), (239000, 900000), (u32::MAX, u32::MAX)] { assert_eq!(of(a, b), RANGE); }
    }
    // KEYS_CLIP: a clip as it comes in. KEYS_RAW: mono floats at 48000. KEYS_PIC: where
    // to put 30 pictures a second of the lights, 640 by 300, r g b.
    #[test]
    #[ignore]
    fn picture() {
        let get = |k: &str| std::env::var(k).unwrap();
        let sound: Vec<f32> = std::fs::read(get("KEYS_RAW")).unwrap().chunks(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
        let (mut ear, mut show, mut stage) = (Ear::new(), Show::hard(), Stage::new());
        let c = read(&std::fs::read(get("KEYS_CLIP")).unwrap());
        show.cover(c.colors());
        stage.put(c, 0.);
        let (keys, dt, mut out, mut done) = (centres(), HOP as f32 / HZ, vec![], 0);
        let mut last = vec![];
        for (i, h) in ear.hear(&sound).iter().enumerate() {
            show.hear(h, dt, &last);
            let t = i as f32 * dt;
            if t * 30. < done as f32 { continue; }
            done += 1;
            let (k, rim) = stage.look(t).unwrap();
            let (k, strip) = (show.keys(&keys, &k), show.draw(&rim));
            last = rim;
            let mut pic = vec![12u8; 640 * 300 * 3];
            let mut dot = |x0: f32, y0: f32, x1: f32, y1: f32, c: &[f32]| for y in y0 as usize..y1 as usize { for x in x0 as usize..x1 as usize { for j in 0..3 { pic[(y * 640 + x) * 3 + j] = (255. * c[j].clamp(0., 1.).powf(1. / 2.2)) as u8; } } };
            for (s, c) in keys.iter().zip(k.chunks(3)) { let (x, y, w) = (10. + s.x * 480., 60. + s.y * 180., 13.); dot(x - w, y - w, x + w, y + w, c); }
            for (j, c) in strip.chunks(3).enumerate() {
                let (x, y) = if j < 22 { (620., 280. - j as f32 * 12.) } else if j < 32 { (614. - (j - 22) as f32 * 10., 12.) } else { (512., 28. + (j - 32) as f32 * 12.) };
                dot(x - 4., y - 4., x + 4., y + 4., c);
            }
            out.extend(pic);
        }
        std::fs::write(get("KEYS_PIC"), out).unwrap();
    }
}
