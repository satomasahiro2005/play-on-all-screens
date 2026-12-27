// Puts one window's live picture on the keys of a Keychron J9, and its edges on a
// strip around the front of the computer (front.rs) with a light show over them, in
// time with the sound. Either will do.
//
//   keys.exe <title of the window> [test | front | film]
//   keys.exe - party
//   keys.exe - music [test]
//
// front: only the strip. film: the edges of the picture without the show.
// party: only the show, whatever is playing.
// music: covers and short films from stdin, in time with the sound (music.rs).
//
// Reads the window the way a screen recorder does, so it does not matter what
// is in front of it, lets the GPU shrink the picture, and sends 84 colours.
// Leaves when the window does or stdin closes, and puts the lights back.
// Needs the patched firmware: github.com/satomasahiro2005/keychron-j9-video
mod ear;
mod front;
mod music;
mod palette;
mod show;
mod tone;
use hidapi::{HidApi, HidDevice};
use std::io::Read;
use std::sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{factory, Interface, HSTRING};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem};
use windows::Graphics::DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat};
use windows::Win32::Graphics::Direct3D::{D3D11_SRV_DIMENSION_TEXTURE2D, D3D_DRIVER_TYPE_HARDWARE};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::{Common::*, IDXGIDevice};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
pub use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsWindow};

type R<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const N: usize = 84;
const CROP: f32 = 0.8;
// Where the keys look goes round in a small circle, so that even a still picture
// shimmers. In pixels of a picture 1080 high, and seconds for one turn.
const SWAY: (f32, f32) = (3., 1.6);

struct Keys { d: HidDevice, last: Option<Vec<u8>>, mode: u8, kind: u8, ind: [u8; 2], colors: Vec<u8>, lost: u32 }

impl Keys {
    fn open() -> R<Self> {
        let api = HidApi::new()?;
        let i = api.device_list().find(|d| d.vendor_id() == 0x3434 && d.product_id() == 0x0412 && d.usage_page() == 0xff60).ok_or("no J9")?;
        let mut k = Keys { d: i.open_device(&api)?, last: None, mode: 0, kind: 0, ind: [0; 2], colors: vec![], lost: 0 };
        k.mode = k.ask(&[8, 3, 2], 3)?[3];
        k.kind = k.ask(&[0xa8, 7], 2)?[3];
        let r = k.ask(&[0xa8, 3], 2)?;
        // Already in direct mode: the extension is on, or something died in it.
        // Going back there would leave the keys stuck. The extension puts itself
        // back if it is still on; otherwise this is the keyboard's own default.
        if k.mode == 23 && r[4] & 0x80 != 0 { k.mode = 5; }
        k.ind = [r[4] & 0x7f, r[5]];
        for a in (0..N).step_by(9) {
            let n = 9.min(N - a);
            let r = k.ask(&[0xa8, 9, a as u8, n as u8], 2)?;
            k.colors.extend(&r[3..3 + n * 3]);
        }
        k.ask(&[0xa8, 8, 0], 2)?;
        while !k.show(&[0; N * 3])? {}
        k.ask(&[0xa8, 4, k.ind[0] | 0x80, k.ind[1], 0, 255], 2)?;
        k.ask(&[7, 3, 2, 23], 3)?;
        Ok(k)
    }
    fn write(&self, b: &[u8]) -> R<()> {
        let mut p = [0u8; 33];
        p[1..1 + b.len()].copy_from_slice(b);
        self.d.write(&p)?;
        Ok(())
    }
    fn reply(&self, b: &[u8], head: usize, ms: i32) -> R<Option<[u8; 32]>> {
        // Answers to the browser extension come here too, so go by the time and
        // not by how many are not ours.
        let end = Instant::now() + Duration::from_millis(ms as u64);
        loop {
            let left = end.saturating_duration_since(Instant::now()).as_millis() as i32;
            let mut r = [0u8; 32];
            if self.d.read_timeout(&mut r, left)? == 0 { return Ok(None); }
            if r[..head] == b[..head] { return Ok(Some(r)); }
            if left == 0 { return Ok(None); }
        }
    }
    // A reply goes missing now and then. Nothing here minds being sent twice.
    fn ask(&self, b: &[u8], head: usize) -> R<[u8; 32]> {
        for _ in 0..4 {
            self.write(b)?;
            if let Some(r) = self.reply(b, head, 300)? { return Ok(r); }
        }
        Err("no reply".into())
    }
    fn show(&mut self, v: &[u8]) -> R<bool> {
        let mut list: Vec<Vec<u8>> = vec![];
        for a in (0..N).step_by(9) {
            let e = N.min(a + 9);
            let c = &v[a * 3..e * 3];
            if self.last.as_ref().is_some_and(|l| &l[a * 3..e * 3] == c) { continue; }
            let mut b = vec![0xa8, 10, a as u8, (e - a) as u8];
            b.extend(c);
            list.push(b);
        }
        for g in list.chunks(4) {
            for b in g { self.write(b)?; }
            for b in g {
                if self.reply(b, 2, 150)?.is_none() {
                    self.last = None;
                    self.lost += 1;
                    if self.lost > 20 { return Err("no reply".into()); }
                    return Ok(false);
                }
            }
        }
        self.lost = 0;
        self.last = Some(v.to_vec());
        Ok(true)
    }
    // The browser extension uses the same mode and turns it off when it stops.
    fn hold(&mut self) -> R<()> {
        let mode = self.ask(&[8, 3, 2], 3)?[3];
        let r = self.ask(&[0xa8, 3], 2)?;
        if mode == 23 && r[4] & 0x80 != 0 { return Ok(()); }
        self.ask(&[0xa8, 8, 0], 2)?;
        self.ask(&[0xa8, 4, self.ind[0] | 0x80, self.ind[1], 0, 255], 2)?;
        self.ask(&[7, 3, 2, 23], 3)?;
        self.last = None;
        Ok(())
    }
    fn restore(&mut self) -> R<()> {
        self.ask(&[7, 3, 2, self.mode], 3)?;
        self.ask(&[0xa8, 4, self.ind[0], self.ind[1], 0, 255], 2)?;
        for a in (0..N).step_by(9) {
            let e = N.min(a + 9);
            let mut b = vec![0xa8, 10, a as u8, (e - a) as u8];
            b.extend(&self.colors[a * 3..e * 3]);
            self.ask(&b, 2)?;
        }
        self.ask(&[0xa8, 8, self.kind], 2)?;
        Ok(())
    }
}

// The keyboard drops out now and then. This takes it up again, with what it was
// like before.
pub struct Board { want: bool, keys: Option<Keys>, lost: Option<Keys>, again: Instant, held: Instant, prev: Vec<u8> }

impl Board {
    pub fn new(want: bool) -> Self {
        let mut b = Board { want, keys: None, lost: None, again: Instant::now() + Duration::from_secs(3), held: Instant::now(), prev: vec![] };
        if want { match Keys::open() { Ok(k) => b.keys = Some(k), Err(e) => eprintln!("no keyboard: {e}") } }
        b
    }
    pub fn missing(&self) -> bool { self.keys.is_none() }
    fn drop_out(&mut self, e: Box<dyn std::error::Error>) {
        eprintln!("keyboard: {e}");
        self.lost = self.keys.take().or(self.lost.take());
        self.again = Instant::now() + Duration::from_secs(1);
    }
    fn back(&mut self) -> bool {
        let Ok(mut k) = Keys::open() else { return false };
        if let Some(l) = self.lost.take() { (k.mode, k.kind, k.ind, k.colors) = (l.mode, l.kind, l.ind, l.colors); }
        self.keys = Some(k);
        true
    }
    // Every now and then between pictures.
    pub fn tick(&mut self) {
        if self.want && self.keys.is_none() && Instant::now() > self.again {
            self.again = Instant::now() + Duration::from_secs(3);
            if self.back() { self.prev.clear(); eprintln!("keyboard back"); }
        }
        if self.held.elapsed() > Duration::from_millis(700) {
            self.held = Instant::now();
            let prev = &self.prev;
            let r = self.keys.as_mut().map_or(Ok(()), |k| {
                k.hold()?;
                if k.last.is_none() && !prev.is_empty() { k.show(prev)?; }
                Ok(())
            });
            if let Err(e) = r { self.drop_out(e); }
        }
    }
    // r, g, b of every key, linear, 0 to 1. Whether that is anything new.
    pub fn show(&mut self, lin: &[f32]) -> bool {
        let byte = |v: f32| (255. * v).round() as u8;
        let v: Vec<u8> = lin.chunks(3).flat_map(|c| [byte(c[1]), byte(c[0]), byte(c[2])]).collect(); // the keyboard takes green first
        let new = v != self.prev;
        self.prev = v;
        let prev = &self.prev;
        if let Err(e) = self.keys.as_mut().map_or(Ok(true), |k| k.show(prev)) { self.drop_out(e); }
        new
    }
    pub fn close(&mut self) -> R<()> {
        if self.keys.is_none() && self.lost.is_some() { self.back(); }
        self.keys.as_mut().map_or(Ok(()), |k| k.restore())
    }
}

// The part of a picture that is looked at: its centre and its size.
pub struct View { x: f32, y: f32, w: f32, h: f32 }

// A part of that: its centre, and how far it goes each way.
pub struct Spot { x: f32, y: f32, w: f32, h: f32 }

// Every key, as a part of the whole keyboard (16 units by 6). Half the key each
// way: the middle of it, not all of it.
fn centres() -> Vec<Spot> {
    let one = |n: usize| vec![1.0f32; n];
    let rows = [
        one(16),
        [one(13), vec![2., 1.]].concat(),
        [vec![1.5], one(12), vec![1.5, 1.]].concat(),
        [vec![1.75], one(11), vec![2.25, 1.]].concat(),
        [vec![2.25], one(10), vec![1.75, 1., 1.]].concat(),
        [vec![1.25, 1.25, 1.25, 6.25], one(6)].concat(),
    ];
    let mut out = vec![];
    for (y, r) in rows.iter().enumerate() {
        let mut x = 0.;
        for w in r { out.push(Spot { x: (x + w / 2.) / 16., y: (y as f32 + 0.5) / 6., w: 1. / 64., h: 1. / 24. }); x += w; }
    }
    out
}

struct Small { full: ID3D11Texture2D, view: ID3D11ShaderResourceView, out: ID3D11Texture2D, level: u32, sw: u32, sh: u32, w: u32, h: u32 }
struct Eye { dev: ID3D11Device, ctx: ID3D11DeviceContext, small: Option<Small> }

impl Eye {
    unsafe fn make(&self, w: u32, h: u32) -> R<Small> {
        let mut level = 0;
        while (w >> (level + 1)) as f32 * CROP >= 240. && (h >> (level + 1)) as f32 * CROP >= 96. { level += 1; }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w, Height: h, MipLevels: level + 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_TYPELESS,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
            CPUAccessFlags: 0, MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
        };
        let (mut full, mut view, mut out) = (None, None, None);
        self.dev.CreateTexture2D(&desc, None, Some(&mut full))?;
        let full: ID3D11Texture2D = full.ok_or("texture")?;
        let vd = D3D11_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_B8G8R8A8_UNORM_SRGB, ViewDimension: D3D11_SRV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_SRV { MostDetailedMip: 0, MipLevels: level + 1 } },
        };
        self.dev.CreateShaderResourceView(&full, Some(&vd), Some(&mut view))?;
        let (sw, sh) = ((w >> level).max(1), (h >> level).max(1));
        let desc = D3D11_TEXTURE2D_DESC { Width: sw, Height: sh, MipLevels: 1, Usage: D3D11_USAGE_STAGING, BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, MiscFlags: 0, ..desc };
        self.dev.CreateTexture2D(&desc, None, Some(&mut out))?;
        Ok(Small { full, view: view.ok_or("view")?, out: out.ok_or("texture")?, level, sw, sh, w, h })
    }

    // The mip chain is the shrinking: each level is the one above averaged, in
    // linear light because the view is sRGB.
    unsafe fn take(&mut self, src: &ID3D11Texture2D, w: u32, h: u32) -> R<()> {
        if self.small.as_ref().map(|s| (s.w, s.h)) != Some((w, h)) { self.small = Some(self.make(w, h)?); }
        let s = self.small.as_ref().unwrap();
        let area = D3D11_BOX { left: 0, top: 0, front: 0, right: w, bottom: h, back: 1 };
        self.ctx.CopySubresourceRegion(&s.full, 0, 0, 0, 0, src, 0, Some(&area));
        if s.level > 0 { self.ctx.GenerateMips(&s.view); }
        self.ctx.CopySubresourceRegion(&s.out, 0, 0, 0, 0, &s.full, s.level, None);
        Ok(())
    }

    // The colours of the last picture taken, None before the first.
    // Red, green, blue in linear light, 0 to 1.
    // sway: 1 is the height.
    unsafe fn look(&self, spots: &[Spot], sway: (f32, f32), tone: &mut tone::Tone) -> R<Option<Vec<f32>>> {
        let Some(s) = &self.small else { return Ok(None) };
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        self.ctx.Map(&s.out, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
        let data = std::slice::from_raw_parts(m.pData as *const u8, (m.RowPitch * (s.sh - 1) + s.sw * 4) as usize);
        let view = View { x: 0.5 + sway.0 * s.sh as f32 / s.sw as f32, y: 0.5 + sway.1, w: CROP, h: CROP };
        let out = average(data, m.RowPitch as usize, s.sw as usize, s.sh as usize, spots, &view);
        self.ctx.Unmap(&s.out, 0);
        Ok(Some(tone.fit(&out)))
    }
}

// What each spot sees of a BGRA picture, in linear light. Pixels on the edge
// count for the part of them that is inside, so moving by less than one still
// shows.
fn average(data: &[u8], pitch: usize, w: usize, h: usize, spots: &[Spot], view: &View) -> Vec<f32> {
    let lin: Vec<f32> = (0..256).map(|b| (b as f32 / 255.).powf(2.2)).collect();
    let (fw, fh) = (w as f32, h as f32);
    let span = |c: f32, half: f32, n: usize| {
        let (a, b) = ((c - half).max(0.), (c + half).min(n as f32));
        (a as usize..(b.ceil() as usize).min(n)).map(move |i| (i, b.min(i as f32 + 1.) - a.max(i as f32)))
    };
    let mut out = Vec::with_capacity(spots.len() * 3);
    for s in spots {
        let (hx, hy) = (fw * view.w * s.w, fh * view.h * s.h);
        let cx = fw * (view.x + (s.x - 0.5) * view.w);
        let cy = fh * (view.y + (s.y - 0.5) * view.h);
        let (mut c, mut n) = ([0f32; 3], 0f32);
        for (y, wy) in span(cy, hy, h) {
            for (x, wx) in span(cx, hx, w) {
                let p = &data[y * pitch + x * 4..][..3];
                for k in 0..3 { c[k] += lin[p[2 - k] as usize] * wx * wy; }
                n += wx * wy;
            }
        }
        out.extend(c.map(|v| v / n.max(1e-6)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    // Brighter to the right by the same step, in linear light.
    #[test]
    fn sway_moves_what_the_keys_see() {
        let (w, h, pitch) = (480usize, 270usize, 480 * 4 + 64);
        let mut d = vec![0u8; pitch * h];
        for y in 0..h { for x in 0..w { for k in 0..3 { d[y * pitch + x * 4 + k] = (255. * ((x as f32 + 0.5) / w as f32).powf(1. / 2.2)).round() as u8; } } }
        let see = |px: f32| average(&d, pitch, w, h, &centres(), &View { x: 0.5 + px / 1920., y: 0.5, w: CROP, h: CROP });
        let (still, right, left) = (see(0.), see(3.), see(-3.));
        for (i, k) in centres().iter().enumerate() {
            assert!((still[i * 3] - (0.5 + (k.x - 0.5) * CROP)).abs() < 0.006, "key {i} {}", still[i * 3]);
        }
        // 3 of 1920 each way, over all the keys: rounding evens out.
        let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
        assert!((mean(&right) - mean(&left) - 6. / 1920.).abs() < 0.0006, "{}", mean(&right) - mean(&left));
    }
}

unsafe fn run() -> R<()> {
    let title = std::env::args().nth(1).ok_or("which window?")?;
    let only = std::env::args().nth(2);
    let test = only.as_deref() == Some("test"); // says what it would send, touches no lights
    RoInitialize(RO_INIT_MULTITHREADED)?;
    if only.as_deref() == Some("music") { return music::run(std::env::args().nth(3).is_some()); }
    if only.as_deref() == Some("party") {
        let quit = Arc::new(AtomicBool::new(false));
        let q = quit.clone();
        std::thread::spawn(move || {
            let mut b = [0u8; 64];
            while matches!(std::io::stdin().read(&mut b), Ok(n) if n > 0) {}
            q.store(true, Ordering::Relaxed);
        });
        return front::party(Some(front::Front::open().ok_or("no strip")?), &Mutex::new(front::wheel()), &Mutex::new(show::Show::new()), &quit, false);
    }
    let (t, name) = (Instant::now(), HSTRING::from(&title));
    let win = loop {
        if let Ok(h) = FindWindowW(None, &name) { if !h.is_invalid() { break h; } }
        if t.elapsed() > Duration::from_secs(15) { return Err("no window".into()); }
        std::thread::sleep(Duration::from_millis(50));
    };
    let (mut dev, mut ctx) = (None, None);
    D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, None, D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
    let (dev, ctx): (ID3D11Device, ID3D11DeviceContext) = (dev.ok_or("d3d")?, ctx.ok_or("d3d")?);
    let rt: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dev.cast::<IDXGIDevice>()?)?.cast()?;
    let item: GraphicsCaptureItem = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(win)?;
    let mut size = item.Size()?;
    let form = DirectXPixelFormat::B8G8R8A8UIntNormalized;
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&rt, form, 2, size)?;
    let session = pool.CreateCaptureSession(&item)?;
    let _ = session.SetIsCursorCaptureEnabled(false);
    let _ = session.SetIsBorderRequired(false);
    let (tx, rx) = mpsc::sync_channel::<()>(1);
    let tx2 = tx.clone();
    pool.FrameArrived(&TypedEventHandler::new(move |_, _| { let _ = tx.try_send(()); Ok(()) }))?;
    let quit = Arc::new(AtomicBool::new(false));
    let q = quit.clone();
    std::thread::spawn(move || {
        let mut b = [0u8; 64];
        while matches!(std::io::stdin().read(&mut b), Ok(n) if n > 0) {}
        q.store(true, Ordering::Relaxed);
        let _ = tx2.try_send(());
    });

    let mut front = if test { None } else { front::Front::open() };
    let mut board = Board::new(!test && only.as_deref() != Some("front"));
    if !test && front.is_none() && board.missing() { return Err("no lights".into()); }
    let done = Arc::new(AtomicBool::new(false));
    let film = Arc::new(Mutex::new(vec![]));
    let show = if only.as_deref() == Some("film") { None } else { front.take() }.map(|f| {
        let (done, film) = (done.clone(), film.clone());
        std::thread::spawn(move || {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
            if let Err(e) = front::party(Some(f), &film, &Mutex::new(show::Show::new()), &done, false) { eprintln!("front: {e}"); }
        })
    });
    let mut eye = Eye { dev, ctx, small: None };
    let (at, rim) = (centres(), front::spots());
    let (mut tone, mut rim_tone) = (tone::Tone::default(), tone::Tone::default());
    let mut watch = || -> R<()> {
        session.StartCapture()?;
        let (mut n, mut changed, mut t, start) = (0, 0, Instant::now(), Instant::now());
        while !quit.load(Ordering::Relaxed) && IsWindow(win).as_bool() {
            let _ = rx.recv_timeout(Duration::from_millis(16)); // on with the sway if there is nothing new
            board.tick();
            let mut frame = None;
            while let Ok(f) = pool.TryGetNextFrame() { frame = Some(f); } // only the newest
            if let Some(f) = frame {
                n += 1;
                let c = f.ContentSize()?;
                if c.Width > 0 && c.Height > 0 && (c.Width != size.Width || c.Height != size.Height) {
                    size = c;
                    drop(f);
                    pool.Recreate(&rt, form, 2, size)?;
                    continue;
                }
                let tex: ID3D11Texture2D = f.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
                eye.take(&tex, size.Width as u32, size.Height as u32)?;
            }
            let (r, a) = (SWAY.0 / 1080., start.elapsed().as_secs_f32() / SWAY.1 * std::f32::consts::TAU);
            let sway = (r * a.cos(), r * a.sin());
            if let Some(f) = &mut front {
                let Some(v) = eye.look(&rim, sway, &mut rim_tone)? else { continue };
                if let Err(e) = f.show(&v) {
                    eprintln!("front: {e}");
                    front = None;
                    if !board.want { return Err(e); }
                }
            }
            if show.is_some() {
                let Some(v) = eye.look(&rim, sway, &mut rim_tone)? else { continue };
                if let Ok(mut f) = film.lock() { *f = v; }
            }
            if board.missing() && !test { continue; }
            let Some(v) = eye.look(&at, sway, &mut tone)? else { continue };
            if board.show(&v) { changed += 1; }
            if test && t.elapsed() > Duration::from_secs(2) {
                let s = t.elapsed().as_secs_f32();
                println!("{}x{} captured {:.0}/s changed {:.0}/s first keys (g,r,b) {:?} space {:?}", size.Width, size.Height, n as f32 / s, changed as f32 / s, &board.prev[..9], &board.prev[77 * 3..78 * 3]);
                (n, changed, t) = (0, 0, Instant::now());
            }
        }
        Ok(())
    };
    let r = watch();
    let _ = session.Close();
    let _ = pool.Close();
    done.store(true, Ordering::Relaxed);
    if let Some(t) = show { let _ = t.join(); }
    if let Some(f) = &mut front { let _ = f.off(); }
    board.close()?;
    r
}

fn main() {
    if let Err(e) = unsafe { run() } {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
