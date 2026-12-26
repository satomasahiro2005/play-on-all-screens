// Listens to what the computer is playing and says when the beats fall.
use crate::R;
use std::collections::VecDeque;
use std::f32::consts::TAU;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};

const WIN: usize = 1024;
const HOP: usize = 512;

// What the default output is playing. Windows hands out nothing while it is silent.
pub struct Tap { client: IAudioClient, cap: IAudioCaptureClient, id: String, ch: usize, pub hz: f32 }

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
        let f = client.GetMixFormat()?;
        let (ch, hz, bits) = ((*f).nChannels as usize, (*f).nSamplesPerSec as f32, (*f).wBitsPerSample);
        let r = client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, f, None);
        CoTaskMemFree(Some(f as _));
        r?;
        if bits != 32 { return Err("not float".into()); }
        let cap: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        Ok(Tap { client, cap, id, ch, hz })
    }
    pub unsafe fn moved(&self) -> bool { output().map_or(true, |(_, id)| id != self.id) }
    // Both sides in one, everything since the last time.
    pub unsafe fn read(&self, out: &mut Vec<f32>) -> R<()> {
        while self.cap.GetNextPacketSize()? > 0 {
            let (mut p, mut n, mut flags) = (std::ptr::null_mut(), 0, 0);
            self.cap.GetBuffer(&mut p, &mut n, &mut flags, None, None)?;
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 { out.extend(std::iter::repeat(0.).take(n as usize)); }
            else {
                let s = std::slice::from_raw_parts(p as *const f32, n as usize * self.ch);
                out.extend(s.chunks(self.ch).map(|c| c.iter().take(2).sum::<f32>() / self.ch.min(2) as f32));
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
    pub loud: f32,   // the same for all of it
    pub period: f32, // seconds from beat to beat
    pub silent: bool,
}

pub struct Ear {
    dt: f32, buf: Vec<f32>, prev: Vec<f32>, now: f32,
    lows: VecDeque<f32>, highs: VecDeque<f32>, onsets: VecDeque<f32>,
    top_low: f32, top_all: f32, quiet: f32,
    last_beat: f32, last_snap: f32, period: f32, sure: bool, next: f32, count: usize, held: f32, held_on: bool,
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
    pub fn new(hz: f32) -> Self {
        Ear { dt: HOP as f32 / hz, buf: vec![], prev: vec![0.; WIN / 2], now: 0., lows: VecDeque::new(), highs: VecDeque::new(), onsets: VecDeque::new(),
            top_low: 1e-3, top_all: 1e-3, quiet: 9., last_beat: -9., last_snap: -9., period: 0.5, sure: false, next: 0., count: 0, held: 0., held_on: false }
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
        let (mut low, mut up_low, mut up_mid, mut up_high) = (0., 0., 0., 0.);
        for i in 1..WIN / 2 {
            let m = re[i].hypot(im[i]) / WIN as f32 * 4.;
            let l = (1. + 300. * m).ln();
            let (f, up) = (i as f32 * hz, (l - self.prev[i]).max(0.));
            self.prev[i] = l;
            if f < 160. { low += m; up_low += up; } else if f < 2000. { up_mid += up / 8.; } else if f < 12000. { up_high += up / 60.; }
        }
        // Loudness is against the loudest of the last while, so the volume does not matter.
        let fade = (-self.dt / 8.).exp();
        self.top_low = (self.top_low * fade).max(low).max(1e-3);
        self.top_all = (self.top_all * fade).max(rms).max(1e-3);

        let onset = up_low + 0.5 * up_mid + 0.3 * up_high;
        let n = (1.5 / self.dt) as usize;
        let kick = up_low > 1.7 * mean(&self.lows) + 0.5 && up_low > *self.lows.back().unwrap_or(&0.);
        let snap = up_high > 1.8 * mean(&self.highs) + 0.12 && self.now - self.last_snap > 0.09;
        push(&mut self.lows, up_low, n);
        push(&mut self.highs, up_high, n);
        push(&mut self.onsets, onset, (6. / self.dt) as usize);
        self.count += 1;
        if self.count % 40 == 0 { self.tempo(); }
        if snap { self.last_snap = self.now; }

        let since = self.now - self.last_beat;
        let silent = self.quiet > 0.4;
        let mut beat = false;
        if !silent {
            if self.sure {
                while self.next < self.now - self.period * 0.5 { self.next += self.period; }
                // A kick near where the beat should be is the beat; if none comes, count on.
                let off = self.now - self.next;
                if since > self.period * 0.6 && (kick && off > -0.045 || off > 0.05) {
                    beat = true;
                    self.next = if kick { self.next + off * 0.3 } else { self.next } + self.period;
                }
            } else { beat = kick && since > 0.27; }
        }
        if beat { self.last_beat = self.now; }
        self.held = (low / self.top_low).max(self.held * (-self.dt / 0.12).exp());
        Heard { beat, snap: snap && !silent, low: self.held, loud: rms / self.top_all, period: self.period, silent }
    }
    // The spacing at which the onsets look most like themselves, and where in it they fall.
    fn tempo(&mut self) {
        let v: Vec<f32> = { let m = mean(&self.onsets); self.onsets.iter().map(|x| x - m).collect() };
        let n = v.len();
        if (n as f32) * self.dt < 3. { return; }
        let at = |lag: usize| (lag..n).map(|i| v[i] * v[i - lag]).sum::<f32>() / (n - lag) as f32;
        let zero = at(0).max(1e-9);
        let (a, b) = ((60. / 190. / self.dt) as usize, ((60. / 70. / self.dt) as usize).min(n / 2));
        let r: Vec<f32> = (0..=b * 2 + 1).map(|l| if l + 8 < n { at(l) } else { 0. }).collect();
        let score = |l: usize| {
            let t = l as f32 * self.dt;
            let near = (-0.5 * ((t / 0.48).log2() / 0.7).powi(2)).exp();
            let stay = if self.sure && (t / self.period - 1.).abs() < 0.04 { 1.25 } else { 1. };
            (r[l] + 0.5 * r[l * 2].max(r[l * 2 + 1]).max(r[l * 2 - 1])) * near * stay
        };
        let best = (a..=b).max_by(|x, y| score(*x).total_cmp(&score(*y))).unwrap_or(a);
        self.sure = r[best] / zero > 0.12;
        if !self.sure { self.held_on = false; return; }
        // Between two lags: the top of the curve through the three around it.
        let (p, q, s) = (r[best - 1], r[best], r[best + 1]);
        let lag = best as f32 + (0.5 * (p - s) / (p - 2. * q + s).min(-1e-9)).clamp(-0.5, 0.5);
        let sum = |o: f32| {
            let (mut t, mut k) = (0., 0);
            loop {
                let i = n as f32 - 1. - o - k as f32 * lag;
                if i < 1. || k > 11 { break t; }
                let i = i as usize;
                t += (v[i] + 0.5 * (v[i - 1] + v.get(i + 1).unwrap_or(&0.))) * 0.93f32.powi(k);
                k += 1;
            }
        };
        let mut phase = (0..best).map(|o| o as f32).max_by(|x, y| sum(*x).total_cmp(&sum(*y))).unwrap_or(0.);
        // Off the beat can look nearly as good as on it. Stay unless it is clearly better.
        if self.held_on {
            let here = ((self.now - self.next) / self.dt).rem_euclid(lag);
            let mine = (-3..=3).map(|d| (here + d as f32).rem_euclid(lag)).max_by(|x, y| sum(*x).total_cmp(&sum(*y))).unwrap_or(here);
            if sum(mine) > 0.6 * sum(phase) { phase = mine; }
        }
        self.held_on = true;
        self.period = lag * self.dt;
        let next = self.now - phase * self.dt + self.period;
        // Do not count one beat twice, and do not jump for a small difference.
        let off = (next - self.next + self.period * 0.5).rem_euclid(self.period) - self.period * 0.5;
        self.next = if off.abs() < 0.04 { self.next + off * 0.3 } else { next };
        while self.next - self.last_beat < self.period * 0.6 { self.next += self.period; }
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
        let v = Ear::new(48000.).hear(&song(bpm, 16., kicks));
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
    #[test]
    fn nothing_from_silence() { assert!(Ear::new(48000.).hear(&vec![0.; 48000 * 3]).iter().all(|h| !h.beat && !h.snap)); }
    // cargo test --release live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live() {
        unsafe {
            let _ = windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED);
            let tap = Tap::open().unwrap();
            let (mut ear, t, mut v, mut beats, mut n, mut snaps) = (Ear::new(tap.hz), std::time::Instant::now(), vec![], vec![], 0, 0);
            let mut last = Heard::default();
            while t.elapsed().as_secs_f32() < 14. {
                tap.read(&mut v).unwrap();
                for h in ear.hear(&v) { n += 1; if h.beat { beats.push(ear.now); } if h.snap { snaps += 1; } last = h; }
                v.clear();
                std::thread::sleep(std::time::Duration::from_millis(4));
            }
            println!("{} Hz {} ch, {n} steps, {snaps} snaps, sure {} period {:.3} ({:.0} bpm) last {last:?}", tap.hz, tap.ch, ear.sure, ear.period, 60. / ear.period);
            println!("gaps {:?}", beats.windows(2).map(|w| ((w[1] - w[0]) * 1000.).round() as i32).collect::<Vec<_>>());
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
        let (mut ear, mut out) = (Ear::new(48000.), String::new());
        for h in ear.hear(&v) { let t = ear.now; let _ = t; out += &format!("{} {} {:.3} {:.3} {:.3}\n", h.beat as u8, h.snap as u8, h.low, h.loud, h.period); }
        std::fs::write(p + ".txt", out).unwrap();
    }
}
