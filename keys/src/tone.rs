// How the picture is fitted to what the keys can show: the range of brightness
// in each frame is measured and spread over all of theirs, so a pale video keeps
// its whites and gets its shapes back, and faint colours are made stronger.
use std::time::Instant;

#[derive(Default)]
pub struct Tone { range: Option<([f32; 3], Instant)> }

// OKLab: brightness and colour as the eye has them, apart from each other.
pub fn lab(c: &[f32]) -> [f32; 3] {
    let (r, g, b) = (c[0], c[1], c[2]);
    let l = (0.412_221_47 * r + 0.536_332_54 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s, 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s, 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s]
}
pub fn rgb(l: f32, a: f32, b: f32) -> [f32; 3] {
    let x = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let y = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let z = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [4.076_741_7 * x - 3.307_711_6 * y + 0.230_969_94 * z, -1.268_438 * x + 2.609_757_4 * y - 0.341_319_38 * z, -0.004_196_086_3 * x - 0.703_418_6 * y + 1.707_614_7 * z]
}
pub fn inside(c: &[f32; 3]) -> bool { c.iter().all(|v| (-0.0005..=1.0005).contains(v)) }

impl Tone {
    // lin and what comes back: r, g, b of every light, linear, 0 to 1.
    pub fn fit(&mut self, lin: &[f32]) -> Vec<f32> {
        let p: Vec<[f32; 3]> = lin.chunks(3).map(lab).collect();
        let sorted = |f: &dyn Fn(&[f32; 3]) -> f32| { let mut v: Vec<f32> = p.iter().map(f).collect(); v.sort_by(f32::total_cmp); v };
        let at = |v: &[f32], q: f32| v[((v.len() - 1) as f32 * q).round() as usize];
        let (ls, cs) = (sorted(&|v| v[0]), sorted(&|v| v[1].hypot(v[2])));
        let cur = [at(&ls, 0.06), at(&ls, 0.94), at(&cs, 0.85)];
        let now = Instant::now();
        // Slowly, so it does not flicker; quickly over a cut.
        let v = match self.range {
            None => cur,
            Some((old, then)) => {
                let cut = (cur[0] - old[0]).abs() + (cur[1] - old[1]).abs() > 0.3;
                let ms = (now - then).as_secs_f32() * 1000.;
                let k = 1. - (-ms.min(200.) / if cut { 60. } else { 400. }).exp();
                [0, 1, 2].map(|i| old[i] + (cur[i] - old[i]) * k)
            }
        };
        self.range = Some((v, now));
        let [lo, hi, ch] = v;
        let gain = (0.75 / (hi - lo).max(0.001)).clamp(1., 4.);
        let top = hi.max((hi * 1.3).min(1.));
        let color = (0.17 / ch.max(0.03)).clamp(1., 3.5);
        // In a pale picture the darkest parts keep some light, and so their colour.
        let floor = 0.24 * ((lo - 0.15) / 0.45).clamp(0., 1.);
        let knee = floor + 0.22;
        let mut out = Vec::with_capacity(lin.len());
        for [l0, a0, b0] in p {
            let mut l = top - (hi - l0) * gain;
            if floor > 0. && l < knee { l = floor + 0.22 * ((l - knee) / 0.22).exp(); }
            let mut l = l.clamp(0., 1.);
            // Do not lighten a strong colour until it turns white.
            if l > l0 && !inside(&rgb(l, a0, b0)) {
                let (mut x, mut y) = (l0, l);
                for _ in 0..8 { let m = (x + y) / 2.; if inside(&rgb(m, a0, b0)) { x = m } else { y = m } }
                l = x;
            }
            let (a, b) = (a0 * color, b0 * color);
            let mut c = rgb(l, a, b);
            if !inside(&c) {
                let (mut x, mut y) = (0f32, 1f32);
                for _ in 0..8 { let m = (x + y) / 2.; if inside(&rgb(l, a * m, b * m)) { x = m } else { y = m } }
                c = rgb(l, a * x, b * x);
            }
            out.extend(c.map(|v| v.clamp(0., 1.)));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    // The same picture through extension/tone.js in keychron-j9-video.
    #[test]
    fn same_as_the_extension() {
        let f = |i: usize, k: usize| (i * k % 84) as f32 / 83.;
        let lin: Vec<f32> = (0..84).flat_map(|i| [0.62 + 0.38 * f(i, 37), 0.55 + 0.4 * f(i, 11), 0.7 + 0.3 * f(i, 5)]).collect();
        let got = super::Tone::default().fit(&lin);
        for (i, want) in [(0, [40.1, 19.4, 67.1]), (1, [120.0, 38.5, 89.0]), (2, [246.3, 62.9, 111.4]), (3, [112.8, 94.0, 118.5]), (40, [175.2, 58.9, 154.4]), (41, [59.9, 84.1, 161.2]), (83, [216.4, 233.5, 255.0])] {
            for k in 0..3 { assert!((255. * got[i * 3 + k] - want[k]).abs() < 1.5, "key {i}: {:?} {:?}", &got[i * 3..i * 3 + 3], want); }
        }
        assert!(super::Tone::default().fit(&[0.; 252]).iter().all(|v| *v < 0.001));
    }
    #[test]
    fn strong_colours_stay() {
        let c = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.], [1., 0.58, 0.], [0.58, 0., 1.]];
        let lin: Vec<f32> = (0..50).flat_map(|i| c[i / 10]).collect();
        let v = super::Tone::default().fit(&lin);
        let v: Vec<_> = (0..5).map(|i| [0, 1, 2].map(|k| (255. * v[i * 30 + k]).round())).collect();
        assert!(v[1][1] > 240. && v[1][0] < 20. && v[1][2] < 20., "green {:?}", v[1]);
        assert!(v[3][0] > 240. && v[3][2] < 20., "yellow {:?}", v[3]);
    }
}
