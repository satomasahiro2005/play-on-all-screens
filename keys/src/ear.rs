// Listens to what the computer is playing and says when the beats fall. The beats
// are found by the tracker of EffeTune's Rhythm Analyzer (../effetune).
use crate::R;
use std::collections::VecDeque;
use std::f32::consts::TAU;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};

// Beats a minute. Slower songs are counted double.
pub const RANGE: (f32, f32) = (80., 240.);
const WIN: usize = 1024;
const AFTER: usize = 2; // steps, of the 7 around a beat
pub const HOP: usize = 512;
pub const HZ: f32 = 48000.;

#[repr(C)]
struct Beats { _p: [u8; 0] }
extern "C" {
    fn beats_new(rate: f64) -> *mut Beats;
    fn beats_free(b: *mut Beats);
    fn beats_range(b: *mut Beats, low: f64, high: f64);
    fn beats_feed(b: *mut Beats, x: *const f32, n: usize);
    fn beats_next(b: *mut Beats, time: *mut f64, period: *mut f64, sure: *mut i32) -> i32;
}

// What the default output is playing. Windows hands out nothing while it is silent.
pub struct Tap { client: IAudioClient, cap: IAudioCaptureClient, id: String }

unsafe fn output() -> R<(IMMDevice, String)> {
    let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let dev = all.GetDefaultAudioEndpoint(eRender, eConsole)?;
    let p = dev.GetId()?;
    let id = p.to_string()?;
    CoTaskMemFree(Some(p.0 as _));
    Ok((dev, id))
}

impl Tap {
    pub unsafe fn open() -> R<Self> {
        let (dev, id) = output()?;
        let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
        // Whatever the output runs at, Windows makes it this for us.
        let f = WAVEFORMATEX { wFormatTag: 3, nChannels: 2, nSamplesPerSec: HZ as u32, nAvgBytesPerSec: HZ as u32 * 8, nBlockAlign: 8, wBitsPerSample: 32, cbSize: 0 };
        let flags = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &f, None)?;
        let cap: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        Ok(Tap { client, cap, id })
    }
    pub unsafe fn moved(&self) -> bool { output().map_or(true, |(_, id)| id != self.id) }
    // Both sides in one, everything since the last time.
    pub unsafe fn read(&self, out: &mut Vec<f32>) -> R<()> {
        while self.cap.GetNextPacketSize()? > 0 {
            let (mut p, mut n, mut flags) = (std::ptr::null_mut(), 0, 0);
            self.cap.GetBuffer(&mut p, &mut n, &mut flags, None, None)?;
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 { out.extend(std::iter::repeat(0.).take(n as usize)); }
            else {
                let s = std::slice::from_raw_parts(p as *const f32, n as usize * 2);
                out.extend(s.chunks(2).map(|c| (c[0] + c[1]) / 2.));
            }
            self.cap.ReleaseBuffer(n)?;
        }
        Ok(())
    }
}
impl Drop for Tap { fn drop(&mut self) { unsafe { let _ = self.client.Stop(); } } }

#[derive(Clone, Copy, Default, Debug)]
pub struct Heard {
    pub beat: bool,
    pub snap: bool,  // something short and bright: a snare, a hat, a clap
    pub low: f32,    // how much bass, 0 to 1 of what this song has
    pub period: f32, // seconds from beat to beat
    pub silent: bool,
}

// One tracker, looking between so many beats a minute.
struct Track { beats: *mut Beats, since: f64, due: VecDeque<(f64, f32)>, last: f64, gaps: VecDeque<(f64, f32)>, hits: VecDeque<(f64, f32)> }

impl Drop for Track { fn drop(&mut self) { unsafe { beats_free(self.beats) } } }

impl Track {
    const LONG: f64 = 10.; // how far back it is judged, in seconds
    fn new(range: (f32, f32), now: f64) -> Self {
        let beats = unsafe { beats_new(HZ as f64) };
        unsafe { beats_range(beats, range.0 as f64, range.1 as f64) }
        Track { beats, since: now, due: VecDeque::new(), last: now, gaps: VecDeque::new(), hits: VecDeque::new() }
    }
    // The spacing, if a beat falls before then.
    fn hear(&mut self, s: &[f32], until: f64) -> Option<f32> {
        unsafe {
            beats_feed(self.beats, s.as_ptr(), s.len());
            let (mut time, mut period, mut sure) = (0., 0., 0);
            while beats_next(self.beats, &mut time, &mut period, &mut sure) != 0 { if sure != 0 { self.due.push_back((self.since + time, period as f32)); } }
        }
        let mut beat = None;
        while self.due.front().is_some_and(|d| d.0 <= until) {
            let (t, period) = self.due.pop_front().unwrap();
            self.gaps.push_back((t, (t - self.last) as f32));
            self.last = t;
            beat = Some(period);
        }
        while self.gaps.front().is_some_and(|g| g.0 < until - Self::LONG) { self.gaps.pop_front(); }
        beat
    }
    // What there was to hear around a beat, once it is AFTER steps back.
    fn weigh(&mut self, now: f64, dt: f64, most: f32) {
        let at = now - AFTER as f64 * dt;
        if (self.last - at).abs() <= dt / 2. && self.hits.back().map_or(true, |h| h.0 < self.last) { self.hits.push_back((self.last, most)); }
        while self.hits.front().is_some_and(|h| h.0 < now - Self::LONG) { self.hits.pop_front(); }
    }
    fn hit(&self) -> f32 { self.hits.iter().map(|h| h.1).sum::<f32>() / self.hits.len().max(1) as f32 }
    // The usual spacing, and how much of the last while had beats at it, 0 to 1. One that
    // looks where the tempo is not stumbles all the time.
    fn even(&self, now: f64) -> (f32, f32) {
        let mut all: Vec<f32> = self.gaps.iter().map(|g| g.1).collect();
        if all.len() < 6 { return (0., 0.); }
        all.sort_by(f32::total_cmp);
        let mid = all[all.len() / 2];
        (mid, all.iter().filter(|g| (*g / mid - 1.).abs() < 0.12).sum::<f32>() / (now - self.since).min(Self::LONG) as f32)
    }
    // Whether to go by this one, which was told, and not by the free one. Twice or half as
    // fast is the same beat, and there it knows better, though half of its beats may be
    // on nothing much. Anything else has to be as steady and to fall on as much sound:
    // three beats to two can be steady and wrong.
    fn holds(&self, free: &Track, now: f64, so_far: bool) -> bool {
        let ((mid, even), (its_mid, its)) = (self.even(now), free.even(now));
        let ratio = its_mid / mid.max(0.01);
        let same = |r: f32| (ratio / r - 1.).abs() < 0.035;
        let (steady, sound) = if same(0.5) || same(2.) { (0.35, 0.45) } else if so_far { (0.15, 0.85) } else { (0.05, 0.95) };
        even > 0. && even > its - steady && self.hit() > free.hit() * sound
    }
}

pub struct Ear {
    free: Track, told: Option<Track>, trust: bool, fed: f64, loud: VecDeque<f32>,
    dt: f32, buf: Vec<f32>, prev: Vec<f32>, now: f32,
    lows: VecDeque<f32>, highs: VecDeque<f32>,
    top_low: f32, quiet: f32,
    last_beat: f32, last_sure: f32, last_snap: f32, period: f32, held: f32, range: (f32, f32),
}

fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 { j ^= bit; bit >>= 1; }
        j |= bit;
        if i < j { re.swap(i, j); im.swap(i, j); }
    }
    let mut len = 2;
    while len <= n {
        for k in 0..len / 2 {
            let (s, c) = (-TAU * k as f32 / len as f32).sin_cos();
            for i in (k..n).step_by(len) {
                let h = i + len / 2;
                let (a, b) = (re[h] * c - im[h] * s, re[h] * s + im[h] * c);
                (re[h], im[h]) = (re[i] - a, im[i] - b);
                re[i] += a;
                im[i] += b;
            }
        }
        len *= 2;
    }
}
fn push(q: &mut VecDeque<f32>, v: f32, n: usize) { q.push_back(v); if q.len() > n { q.pop_front(); } }
fn mean(q: &VecDeque<f32>) -> f32 { q.iter().sum::<f32>() / q.len().max(1) as f32 }

impl Ear {
    pub fn new() -> Self {
        Ear { free: Track::new(RANGE, 0.), told: None, trust: false, fed: 0., loud: VecDeque::new(), dt: HOP as f32 / HZ, buf: vec![0.; WIN - HOP], prev: vec![0.; WIN / 2], now: 0., lows: VecDeque::new(), highs: VecDeque::new(),
            top_low: 1e-3, quiet: 9., last_beat: -9., last_sure: -9., last_snap: -9., period: 0.5, held: 0., range: RANGE }
    }
    // Between how many beats a minute the song is said to be. That may be wrong, so the
    // one that looks everywhere goes on beside it, and is gone by when it is the steadier.
    pub fn range(&mut self, r: (f32, f32)) {
        if r == self.range { return; }
        self.range = r;
        self.told = if r == RANGE { None } else { Some(Track::new(r, self.fed)) };
        self.trust = false;
    }
    // One answer for every HOP samples that have come in.
    pub fn hear(&mut self, s: &[f32]) -> Vec<Heard> {
        self.buf.extend(s);
        let mut out = vec![];
        while self.buf.len() >= WIN { out.push(self.step()); self.buf.drain(..HOP); }
        out
    }
    fn step(&mut self) -> Heard {
        self.now += self.dt;
        self.fed += HOP as f64 / HZ as f64;
        let (new, until) = (&self.buf[WIN - HOP..WIN], self.fed + self.dt as f64 / 2.);
        let mut due = self.free.hear(new, until);
        if let Some(told) = &mut self.told {
            let its = told.hear(new, until);
            self.trust = told.holds(&self.free, self.fed, self.trust);
            if self.trust { due = its; }
        }
        let (mut re, mut im) = (vec![0.; WIN], vec![0.; WIN]);
        let mut power = 0.;
        for i in 0..WIN {
            let x = self.buf[i];
            power += x * x;
            re[i] = x * (0.5 - 0.5 * (TAU * i as f32 / WIN as f32).cos());
        }
        let rms = (power / WIN as f32).sqrt();
        self.quiet = if rms < 3e-4 { self.quiet + self.dt } else { 0. };
        fft(&mut re, &mut im);
        let hz = 1. / self.dt / WIN as f32 * HOP as f32;
        let (mut low, mut up_low, mut up_high) = (0., 0., 0.);
        for i in 1..WIN / 2 {
            let m = re[i].hypot(im[i]) / WIN as f32 * 4.;
            let l = (1. + 300. * m).ln();
            let (f, up) = (i as f32 * hz, (l - self.prev[i]).max(0.));
            self.prev[i] = l;
            if f < 160. { low += m; up_low += up; } else if (2000. ..12000.).contains(&f) { up_high += up / 60.; }
        }
        // Loudness is against the loudest of the last while, so the volume does not matter.
        let fade = (-self.dt / 8.).exp();
        self.top_low = (self.top_low * fade).max(low).max(1e-3);

        let n = (1.5 / self.dt) as usize;
        let kick = up_low > 1.7 * mean(&self.lows) + 0.5 && up_low > *self.lows.back().unwrap_or(&0.);
        let snap = up_high > 1.8 * mean(&self.highs) + 0.12 && self.now - self.last_snap > 0.09;
        push(&mut self.loud, (up_low / (mean(&self.lows) + 0.3)).min(6.) + (up_high / (mean(&self.highs) + 0.1)).min(6.), 7);
        let most = self.loud.iter().cloned().fold(0., f32::max);
        for t in std::iter::once(&mut self.free).chain(&mut self.told) { t.weigh(self.fed, self.dt as f64, most); }
        push(&mut self.lows, up_low, n);
        push(&mut self.highs, up_high, n);
        if snap { self.last_snap = self.now; }

        let silent = self.quiet > 0.4;
        let mut beat = false;
        if let Some(period) = due {
            if period > 0.2 { self.period = period; }
            self.last_sure = self.now;
            beat = self.now - self.last_beat > 0.15;
        }
        // Until the tracker is sure, go by the kicks.
        if self.now - self.last_sure > 1.6 { beat |= kick && self.now - self.last_beat > 0.27; }
        beat &= !silent;
        if beat { self.last_beat = self.now; }
        self.held = (low / self.top_low).max(self.held * (-self.dt / 0.12).exp());
        Heard { beat, snap: snap && !silent, low: self.held, period: self.period, silent }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    // Kicks at a steady tempo under a chord and with hats between them.
    pub fn song(bpm: f32, secs: f32, kicks: bool) -> Vec<f32> {
        let (hz, step) = (48000., 60. / bpm);
        let mut seed = 1u32;
        (0..(secs * hz) as usize).map(|i| {
            let t = i as f32 / hz;
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = seed as f32 / u32::MAX as f32 * 2. - 1.;
            let (k, h) = (t % step, (t + step / 2.) % step);
            let kick = if kicks { (TAU * (50. * k + 6. * (1. - (-k * 30.).exp()))).sin() * (-k * 14.).exp() * 0.6 } else { 0. };
            let clap = if (t / step) as i32 % 2 == 1 { noise * (-k * 25.).exp() * 0.3 } else { 0. };
            kick + clap + noise * (-h * 60.).exp() * 0.12 + 0.06 * ((TAU * 220. * t).sin() + (TAU * 277. * t).sin())
        }).collect()
    }
    fn check(bpm: f32, kicks: bool) {
        let v = Ear::new().hear(&song(bpm, 16., kicks));
        let step = 60. / bpm;
        let beats: Vec<f32> = v.iter().enumerate().filter(|(_, h)| h.beat).map(|(i, _)| (i + 1) as f32 * HOP as f32 / 48000. + 0.011).filter(|t| *t > 6.).collect();
        let off: Vec<f32> = beats.iter().map(|t| (t + step / 2.) % step - step / 2.).collect();
        println!("{bpm} {kicks}: {} beats, period {:.3} of {step:.3}, off by {:.0} to {:.0} ms", beats.len(), v.last().unwrap().period, off.iter().cloned().fold(9., f32::min) * 1e3, off.iter().cloned().fold(-9., f32::max) * 1e3);
        // Fast ones may be counted at half the speed, as people do.
        let want = if bpm > 160. && beats.len() < 20 { 5. } else { 10. } / step;
        assert!((beats.len() as f32 - want).abs() <= 1.5, "{} beats, not {want}", beats.len());
        assert!(off.iter().all(|o| o.abs() < 0.07));
    }
    #[test]
    fn beats_fall_on_the_kicks() { for bpm in [90., 110., 128., 150., 174.] { check(bpm, true); } }
    // Below 80 a minute there are two beats to a kick, one of them on it.
    #[test]
    fn slow_songs_count_double() {
        for bpm in [55., 62., 70., 76.] {
            let mut ear = Ear::new();
            let n = ear.hear(&song(bpm, 24., true)).iter().skip((8. * 48000.) as usize / HOP).filter(|h| h.beat).count() as f32;
            println!("{bpm}: {n} beats in 16 s, {:.0} a minute", 60. / ear.period);
            assert!((n - 32. * bpm / 60.).abs() <= 3., "{n}");
            assert!((60. / ear.period - 2. * bpm).abs() < 6.);
        }
    }
    #[test]
    fn nothing_from_silence() { assert!(Ear::new().hear(&vec![0.; 48000 * 3]).iter().all(|h| !h.beat && !h.snap)); }
    // cargo test --release live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live() {
        unsafe {
            let _ = windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED);
            let tap = Tap::open().unwrap();
            let (mut ear, t, mut v, mut beats, mut n, mut snaps) = (Ear::new(), std::time::Instant::now(), vec![], vec![], 0, 0);
            let mut last = Heard::default();
            while t.elapsed().as_secs_f32() < 14. {
                tap.read(&mut v).unwrap();
                for h in ear.hear(&v) { n += 1; if h.beat { beats.push(ear.now); } if h.snap { snaps += 1; } last = h; }
                v.clear();
                std::thread::sleep(std::time::Duration::from_millis(4));
            }
            println!("{n} steps, {snaps} snaps, period {:.3} ({:.0} bpm) last {last:?}", ear.period, 60. / ear.period);
            println!("gaps {:?}", beats.windows(2).map(|w| ((w[1] - w[0]) * 1000.).round() as i32).collect::<Vec<_>>());
        }
    }
    // Told the tempo in the middle of a song, it goes over to that.
    #[test]
    fn goes_by_the_tempo_it_is_told() {
        for bpm in [174., 196., 210.] {
            let (mut ear, v) = (Ear::new(), song(bpm, 24., true));
            let (a, b) = v.split_at((8. * HZ) as usize);
            ear.hear(a);
            ear.range((bpm * 0.94, bpm * 1.06));
            let n = ear.hear(b).iter().skip((6. * HZ) as usize / HOP).filter(|h| h.beat).count() as f32;
            assert!((n - bpm / 6.).abs() <= 2., "{n} beats in 10 s at {bpm}");
        }
    }
    #[test]
    fn does_not_go_by_a_tempo_that_is_not_there() {
        for (bpm, said) in [(128., 100.), (150., 107.), (110., 165.), (174., 131.)] {
            let (mut ear, v) = (Ear::new(), song(bpm, 24., true));
            ear.range((said * 0.94, said * 1.06));
            let beats: Vec<f32> = ear.hear(&v).iter().enumerate().filter(|(_, h)| h.beat).map(|(i, _)| (i + 1) as f32 * HOP as f32 / HZ + 0.011).filter(|t| *t > 12.).collect();
            let step = 60. / bpm;
            let off = beats.iter().filter(|t| ((*t + step / 2.) % step - step / 2.).abs() > 0.07).count();
            let t = ear.told.as_ref().unwrap();
            println!("{bpm} said {said}: trust {} told {:.2?} hit {:.2} free {:.2?} hit {:.2}, {off} of {} off", ear.trust, t.even(ear.fed), t.hit(), ear.free.even(ear.fed), ear.free.hit(), beats.len());
            assert!(!ear.trust && off <= 1 && beats.len() >= 15, "{bpm} said to be {said}: {off} of {} off", beats.len());
        }
    }
    // KEYS_RAW as below. How long it goes by what it is told, for what it may be told.
    #[test]
    #[ignore]
    fn doubt() {
        let sound: Vec<f32> = std::fs::read(std::env::var("KEYS_RAW").unwrap()).unwrap().chunks(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
        let bpm: f32 = std::env::var("KEYS_BPM").unwrap().parse().unwrap();
        let mut ear = Ear::new();
        ear.range((bpm * 0.94, bpm * 1.06));
        let (mut trust, mut n, mut line, mut at) = (0, 0, String::new(), vec![]);
        for (i, s) in sound.chunks(HOP).enumerate() {
            for h in ear.hear(s) { if h.beat { at.push(ear.now); } }
            if ear.now > 6. { n += 1; trust += ear.trust as i32; }
            if i % 281 == 280 { let t = ear.told.as_ref().unwrap(); line += &format!("{}{:.2}/{:.2} {:.1}/{:.1} {:.2}, ", if ear.trust { "*" } else { "" }, t.even(ear.fed).1, ear.free.even(ear.fed).1, t.hit(), ear.free.hit(), ear.free.even(ear.fed).0 / t.even(ear.fed).0); }
        }
        let mut gaps: Vec<f32> = at.windows(2).map(|w| w[1] - w[0]).collect();
        gaps.sort_by(f32::total_cmp);
        let mid = gaps[gaps.len() / 2];
        println!("{bpm}: told {:.0}% of the time, mostly {:.0} a minute, {:.0}% even | {line}", 100. * trust as f32 / n as f32, 60. / mid, 100. * gaps.iter().filter(|g| (*g / mid - 1.).abs() < 0.12).count() as f32 / gaps.len() as f32);
    }
    // KEYS_RAW as below. KEYS_BPM: what it is said to be.
    #[test]
    #[ignore]
    fn told() {
        let sound: Vec<f32> = std::fs::read(std::env::var("KEYS_RAW").unwrap()).unwrap().chunks(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
        let bpm: f32 = std::env::var("KEYS_BPM").unwrap().parse().unwrap();
        for r in [(40., 240.), RANGE, (bpm * 0.94, bpm * 1.06), (bpm * 0.97, bpm * 1.03)] {
            let mut ear = Ear::new();
            ear.range(r);
            let mut at = vec![];
            for (i, h) in ear.hear(&sound).iter().enumerate() { if h.beat { at.push(i as f32 * HOP as f32 / HZ); } }
            let gaps: Vec<i32> = at.windows(2).map(|w| ((w[1] - w[0]) * 1000.).round() as i32).collect();
            let near = gaps.iter().filter(|g| (**g as f32 * bpm / 60000. - 1.).abs() < 0.12).count();
            println!("{r:.0?}: {} beats, {near} of {} gaps as said, first {:.2} s\n  {gaps:?}", at.len(), gaps.len(), at[0]);
        }
    }
    // KEYS_RAW: mono floats at 48000. Records them if the file is not there.
    #[test]
    #[ignore]
    fn raw() {
        let p = std::env::var("KEYS_RAW").unwrap();
        if !std::path::Path::new(&p).exists() {
            unsafe {
                let _ = windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED);
                let (tap, mut v) = (Tap::open().unwrap(), vec![]);
                while v.len() < 48000 * 40 { tap.read(&mut v).unwrap(); std::thread::sleep(std::time::Duration::from_millis(5)); }
                std::fs::write(&p, v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>()).unwrap();
            }
        }
        let v: Vec<f32> = std::fs::read(&p).unwrap().chunks(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
        let (mut ear, mut out) = (Ear::new(), String::new());
        for h in ear.hear(&v) { out += &format!("{} {} {:.3} {:.3}\n", h.beat as u8, h.snap as u8, h.low, h.period); }
        std::fs::write(p + ".txt", out).unwrap();
    }
}
