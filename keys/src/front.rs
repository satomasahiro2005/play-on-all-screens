// A strip of WS2812 lights around the front of the computer, behind a small
// board that takes colours over USB serial. It goes dark by itself when nothing
// has come for a while, and holds the current down.
use crate::{ear::{Ear, Tap, HOP, HZ}, show::Show, Spot, R};
use serialport::{SerialPort, SerialPortType};
use std::io::{Read, Write};
use std::sync::{atomic::{AtomicBool, Ordering}, Mutex};
use std::time::{Duration, Instant};

// Up the right side, along the top to the left, down the left side.
pub const SIDE: usize = 22;
pub const TOP: usize = 10;
const GAIN: f32 = 0.35;

pub struct Front { port: Box<dyn SerialPort>, last: Vec<u8>, sent: Instant, pub gain: f32 }

impl Front {
    pub fn open() -> Option<Self> {
        for p in serialport::available_ports().ok()? {
            let SerialPortType::UsbPort(u) = &p.port_type else { continue };
            if (u.vid, u.pid) != (0x2e8a, 0x000a) { continue; }
            let Ok(mut port) = serialport::new(&p.port_name, 115_200).timeout(Duration::from_millis(300)).open() else { continue };
            // The board listens only while this line is up.
            if port.write_data_terminal_ready(true).is_err() { continue; }
            std::thread::sleep(Duration::from_millis(30));
            let _ = port.clear(serialport::ClearBuffer::Input);
            if port.write_all(b"GQ").is_err() { continue; }
            let mut name = [0u8; 14];
            if port.read_exact(&mut name).is_ok() && &name == b"galleria-front" {
                return Some(Front { port, last: vec![], sent: Instant::now(), gain: GAIN });
            }
        }
        None
    }
    // r, g, b of every light, linear, 0 to 1.
    pub fn show(&mut self, lin: &[f32]) -> R<()> {
        let v: Vec<u8> = lin.iter().map(|v| (255. * self.gain * v).round() as u8).collect();
        if v == self.last && self.sent.elapsed() < Duration::from_millis(500) { return Ok(()); }
        self.port.write_all(&frame(&v))?;
        self.last = v;
        self.sent = Instant::now();
        Ok(())
    }
    pub fn off(&mut self) -> R<()> { Ok(self.port.write_all(&frame(&[0; (SIDE * 2 + TOP) * 3]))?) }
}

// A light show in time with whatever the computer is playing, over the edges of the
// picture if there is one (film, kept up to date by others), until told to stop.
// stay: others are looking at the show too, so go on without a strip.
pub unsafe fn party(mut f: Option<Front>, film: &Mutex<Vec<f32>>, show: &Mutex<Show>, quit: &AtomicBool, stay: bool) -> R<()> {
    if let Some(f) = &mut f { f.gain = 1.; }
    let (mut tap, mut ear): (Option<Tap>, _) = (None, Ear::new());
    let (mut v, mut heard, mut looked, step) = (vec![], Instant::now(), Instant::now() - Duration::from_secs(9), HOP as f32 / HZ);
    while !quit.load(Ordering::Relaxed) {
        if looked.elapsed() > Duration::from_secs(2) {
            looked = Instant::now();
            if tap.as_ref().map_or(true, |t| t.moved()) {
                tap = Tap::open().ok();
                ear = Ear::new();
            }
        }
        if tap.as_ref().is_some_and(|t| t.read(&mut v).is_err()) { tap = None; }
        // Nothing comes while nothing plays; that is silence too.
        if !v.is_empty() { heard = Instant::now(); }
        else if heard.elapsed() > Duration::from_millis(60) { v.resize((0.03 * HZ) as usize, 0.); heard += Duration::from_millis(30); }
        let all = ear.hear(&v);
        v.clear();
        if !all.is_empty() {
            let film = film.lock().map(|f| f.clone()).unwrap_or_default();
            let lights = {
                let mut show = show.lock().map_err(|_| "show")?;
                ear.range(show.tempo);
                for h in &all { show.hear(h, step, &film); }
                show.draw(&film)
            };
            if let Some(Err(e)) = f.as_mut().map(|f| f.show(&lights)) {
                if !stay { return Err(e); }
                eprintln!("front: {e}");
                f = None;
            }
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    f.map_or(Ok(()), |mut f| f.off())
}

fn frame(v: &[u8]) -> Vec<u8> {
    let n = (v.len() / 3) as u8;
    let sum = v.iter().fold(n, |a, b| a.wrapping_add(*b));
    [&b"GL"[..], &[n], v, &[sum]].concat()
}

// All the colours round the strip, for when there is no picture.
pub fn wheel() -> Vec<f32> {
    let n = SIDE * 2 + TOP;
    (0..n * 3).map(|i| { let h = ((i / 3) as f32 / n as f32 * 3. - (i % 3) as f32).rem_euclid(3.); (1. - h.min(3. - h)).max(0.) }).collect()
}

pub fn spots() -> Vec<Spot> {
    let (s, t) = (SIDE as f32, TOP as f32);
    let up = (0..SIDE).map(|i| (i as f32 + 0.5) / s);
    let right = up.clone().map(|y| Spot { x: 0.9, y: 1. - y, w: 0.1, h: 0.5 / s });
    let top = (0..TOP).map(|i| Spot { x: 1. - (i as f32 + 0.5) / t, y: 0.12, w: 0.5 / t, h: 0.12 });
    let left = up.map(|y| Spot { x: 0.1, y, w: 0.1, h: 0.5 / s });
    right.chain(top).chain(left).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn goes_round_the_edge() {
        let s = spots();
        assert_eq!(s.len(), 54);
        assert!(s[0].x > 0.8 && s[0].y > 0.95 && s[21].y < 0.05); // right, from the bottom
        assert!(s[22].x > 0.9 && s[31].x < 0.1 && s[25].y < 0.2); // top, from the right
        assert!(s[32].x < 0.2 && s[32].y < 0.05 && s[53].y > 0.95); // left, from the top
        assert!(s.iter().all(|s| s.x - s.w > -1e-5 && s.x + s.w < 1.00001 && s.y - s.h > -1e-5 && s.y + s.h < 1.00001));
    }
    #[test]
    fn frame_adds_up() {
        assert_eq!(frame(&[1, 2, 3, 250, 250, 250]), [b'G', b'L', 2, 1, 2, 3, 250, 250, 250, 246]);
    }
}
