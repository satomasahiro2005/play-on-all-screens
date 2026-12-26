// Puts one window's live picture on the keys of a Keychron J9.
//
//   keys.exe <title of the window> [test]
//
// Reads the window the way a screen recorder does, so it does not matter what
// is in front of it, lets the GPU shrink the picture, and sends 84 colours.
// Leaves when the window does or stdin closes, and puts the lights back.
// Needs the patched firmware: github.com/satomasahiro2005/keychron-j9-video
use hidapi::{HidApi, HidDevice};
use std::io::Read;
use std::sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc};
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
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsWindow};

type R<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const N: usize = 84;
const CROP: f32 = 0.8;
const SAT: f32 = 1.2;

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
        for _ in 0..20 {
            let mut r = [0u8; 32];
            if self.d.read_timeout(&mut r, ms)? == 0 { return Ok(None); }
            if r[..head] == b[..head] { return Ok(Some(r)); }
        }
        Ok(None)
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

// Centre of every key, as a part of the whole keyboard (16 units by 6).
fn centres() -> Vec<(f32, f32)> {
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
        for w in r { out.push(((x + w / 2.) / 16., (y as f32 + 0.5) / 6.)); x += w; }
    }
    out
}

struct Small { full: ID3D11Texture2D, view: ID3D11ShaderResourceView, out: ID3D11Texture2D, level: u32, sw: u32, sh: u32, w: u32, h: u32 }
struct Eye { dev: ID3D11Device, ctx: ID3D11DeviceContext, small: Option<Small> }

impl Eye {
    unsafe fn make(&self, w: u32, h: u32) -> R<Small> {
        let mut level = 0;
        while (w >> (level + 1)) as f32 * CROP >= 60. && (h >> (level + 1)) as f32 * CROP >= 24. { level += 1; }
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
    unsafe fn look(&mut self, src: &ID3D11Texture2D, w: u32, h: u32, keys: &[(f32, f32)]) -> R<Vec<u8>> {
        if self.small.as_ref().map(|s| (s.w, s.h)) != Some((w, h)) { self.small = Some(self.make(w, h)?); }
        let s = self.small.as_ref().unwrap();
        let area = D3D11_BOX { left: 0, top: 0, front: 0, right: w, bottom: h, back: 1 };
        self.ctx.CopySubresourceRegion(&s.full, 0, 0, 0, 0, src, 0, Some(&area));
        if s.level > 0 { self.ctx.GenerateMips(&s.view); }
        self.ctx.CopySubresourceRegion(&s.out, 0, 0, 0, 0, &s.full, s.level, None);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        self.ctx.Map(&s.out, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
        let px = |x: u32, y: u32| std::slice::from_raw_parts((m.pData as *const u8).add((y * m.RowPitch + x * 4) as usize), 3);
        let lin = |b: u8| (b as f32 / 255.).powf(2.2);
        let (fw, fh) = (s.sw as f32, s.sh as f32);
        // Half the key each way: the middle of it, not all of it.
        let (hx, hy) = (fw * CROP / 16. / 4., fh * CROP / 6. / 4.);
        let mut out = Vec::with_capacity(N * 3);
        for (kx, ky) in keys {
            let (cx, cy) = (fw * (0.5 + (kx - 0.5) * CROP), fh * (0.5 + (ky - 0.5) * CROP));
            let x0 = ((cx - hx).round().max(0.) as u32).min(s.sw - 1);
            let y0 = ((cy - hy).round().max(0.) as u32).min(s.sh - 1);
            let x1 = ((cx + hx).round() as u32).min(s.sw).max(x0 + 1);
            let y1 = ((cy + hy).round() as u32).min(s.sh).max(y0 + 1);
            let mut c = [0f32; 3];
            for y in y0..y1 { for x in x0..x1 { let p = px(x, y); for k in 0..3 { c[k] += lin(p[2 - k]); } } }
            let n = ((x1 - x0) * (y1 - y0)) as f32;
            let c = c.map(|v| v / n);
            let (top, low) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
            let sat = if top > 0. { 1. - low / top } else { 0. };
            let f = if sat > 0.02 { (sat * SAT).min(1.) / sat } else { 0. };
            let o = |k: usize| (255. * (top - (top - c[k]) * f)).round().clamp(0., 255.) as u8;
            out.extend([o(1), o(0), o(2)]); // the keyboard takes green first
        }
        self.ctx.Unmap(&s.out, 0);
        Ok(out)
    }
}

unsafe fn run() -> R<()> {
    let title = std::env::args().nth(1).ok_or("which window?")?;
    let test = std::env::args().nth(2).as_deref() == Some("test"); // says what it would send, touches no keyboard
    RoInitialize(RO_INIT_MULTITHREADED)?;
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

    let mut keys = if test { None } else { Some(Keys::open()?) };
    let mut eye = Eye { dev, ctx, small: None };
    let at = centres();
    let mut watch = || -> R<()> {
        session.StartCapture()?;
        let (mut n, mut changed, mut t, mut prev) = (0, 0, Instant::now(), vec![]);
        let mut held = Instant::now();
        while !quit.load(Ordering::Relaxed) && IsWindow(win).as_bool() {
            let _ = rx.recv_timeout(Duration::from_millis(250));
            if let Some(k) = &mut keys {
                if held.elapsed() > Duration::from_millis(700) {
                    held = Instant::now();
                    k.hold()?;
                    if k.last.is_none() && !prev.is_empty() { k.show(&prev)?; }
                }
            }
            let mut frame = None;
            while let Ok(f) = pool.TryGetNextFrame() { frame = Some(f); } // only the newest
            let Some(f) = frame else { continue };
            n += 1;
            let c = f.ContentSize()?;
            if c.Width > 0 && c.Height > 0 && (c.Width != size.Width || c.Height != size.Height) {
                size = c;
                drop(f);
                pool.Recreate(&rt, form, 2, size)?;
                continue;
            }
            let tex: ID3D11Texture2D = f.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
            let v = eye.look(&tex, size.Width as u32, size.Height as u32, &at)?;
            drop(f);
            if v != prev { changed += 1; prev = v; }
            if let Some(k) = &mut keys { k.show(&prev)?; }
            if test && t.elapsed() > Duration::from_secs(2) {
                let s = t.elapsed().as_secs_f32();
                println!("{}x{} captured {:.0}/s changed {:.0}/s first keys (g,r,b) {:?} space {:?}", size.Width, size.Height, n as f32 / s, changed as f32 / s, &prev[..9], &prev[77 * 3..78 * 3]);
                (n, changed, t) = (0, 0, Instant::now());
            }
        }
        Ok(())
    };
    let r = watch();
    let _ = session.Close();
    let _ = pool.Close();
    if let Some(k) = &mut keys { k.restore()?; }
    r
}

fn main() {
    if let Err(e) = unsafe { run() } {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
