//! Astro Stretch's Deblur (Chris, 8 Dec): our own sharpening of a linear stack, before the noise reduction
//! and the stretch. Written from the published methods only, with no code from any other program:
//!
//! 1. **The blur, measured from the picture's own stars.** Stars are found on the stack; the unsaturated,
//!    isolated ones are each fitted with an elliptical Moffat profile (Moffat 1969) by
//!    Levenberg-Marquardt, the model averaged over each pixel's area as a sensor sees it. From them a
//!    coarse grid over the frame keeps, per colour, the star's shape and its measured image (the
//!    "effective PSF" of Anderson & King 2000: every star's pixels dropped at their place from its centre
//!    on a grid three times finer than the pixels), so the blur can differ from centre to corners.
//! 2. **Stars, one by one** (the two-part picture of Lucy 1994 and Magain, Courbin & Sohy 1998: point
//!    sources apart from everything else; the taking-off is Stetson 1987's). Each star is measured against
//!    the local star image, brightest first (its place, its light, and per colour its own centre and
//!    length: a red star's red is drawn out more than a white one's), and taken off the picture. It goes
//!    back as that same image squeezed towards a narrow round star (never narrower than two pixels:
//!    Magain's sampling limit), its light kept. A star's faint skirt, past the star image's reach, is
//!    measured too (ring by ring from the frame's brightest clean stars) and is part of what's taken off
//!    and drawn back; a bright star also takes along what its star image didn't explain of it. A star the image doesn't fit (over 6% of its middle's light
//!    missed), one at the frame's edge, and anything still standing out afterwards are left as they are. Nothing is ever sharpened to a point, so there's nothing to ring: a plain
//!    Richardson-Lucy run left dark moats round the stars even on a made-up field whose blur was known
//!    exactly (it can't tell a star's skirt from the sky under it). Saturated stars are left as they are.
//! 3. **The nebula** (the picture less its stars): Richardson-Lucy (Richardson 1972, Lucy 1974) with the
//!    local star image as its blur, in overlapping tiles (Bertero & Prato's sub-images), sped up by
//!    Biggs & Andrews' 1997 extrapolation, on the GPU (wgpu compute; the same steps on the CPU where
//!    there's none). Noise control is White's 1994 damping: where the picture and the re-blurred
//!    estimate agree to within the measured noise, nothing is driven, so the grain isn't sharpened.
//!    An optional total-variation term (Dey et al. 2006) is there too, off by default. Only what
//!    the sharpening adds is used, kept to the two-pixel limit, so the picture's own grain stays.
//! 4. **Two strengths**: how far the stars are squeezed, and how much of the nebula's added detail goes in.
//! 5. **A re-blur check**: the sharpened nebula blurred again by the same blur must give the picture back
//!    to within its noise; how far off it is, is reported.
//!
//! Planes are `w * h` floats each (one per colour), any row order.

use rayon::prelude::*;

// ---------------------------------------------------------------------------------------------
// Small statistics
// ---------------------------------------------------------------------------------------------

fn nth(vals: &mut [f32], at: usize) -> f32 {
    if vals.is_empty() {
        return 0.0;
    }
    let at = at.min(vals.len() - 1);
    *vals.select_nth_unstable_by(at, |a, b| a.total_cmp(b)).1
}

fn median(vals: &mut [f32]) -> f32 {
    let n = vals.len();
    nth(vals, n / 2)
}

/// A plane's background level and noise: the median, and the median over 64 px cells of each cell's
/// spread (1.4826 x the median distance from its own median), so nebulosity and gradients don't count
/// as noise.
pub fn level_noise(p: &[f32], w: usize, h: usize) -> (f32, f32) {
    let step = ((w * h) / 400_000).max(1);
    let mut s: Vec<f32> = p.iter().step_by(step).copied().filter(|x| x.is_finite()).collect();
    let med = median(&mut s);
    let cell = 64usize;
    let mut sig: Vec<f32> = Vec::new();
    let mut buf: Vec<f32> = Vec::with_capacity(cell * cell / 4);
    let mut y = 0;
    while y + cell <= h {
        let mut x = 0;
        while x + cell <= w {
            buf.clear();
            for yy in (y..y + cell).step_by(2) {
                for xx in (x..x + cell).step_by(2) {
                    buf.push(p[yy * w + xx]);
                }
            }
            let m = median(&mut buf);
            buf.iter_mut().for_each(|v| *v = (*v - m).abs());
            sig.push(1.4826 * median(&mut buf));
            x += cell;
        }
        y += cell;
    }
    let noise = if sig.is_empty() {
        s.iter_mut().for_each(|v| *v = (*v - med).abs());
        1.4826 * median(&mut s)
    } else {
        median(&mut sig)
    };
    (med, noise.max(1e-12))
}

/// How a plane's noise grows with its level: (sky, gain) with variance = sky's variance + gain * (level -
/// sky), from 16 px cells (each cell's middle value and spread; per level band the quieter cells, so
/// stars and detail don't count as noise). Gain 0 when it can't be told.
pub fn noise_model(p: &[f32], w: usize, h: usize) -> (f32, f32) {
    let cell = 16usize;
    let mut pts: Vec<(f32, f32)> = Vec::new();
    let mut buf: Vec<f32> = Vec::with_capacity(cell * cell);
    for y in (0..h.saturating_sub(cell)).step_by(cell) {
        for x in (0..w.saturating_sub(cell)).step_by(cell) {
            buf.clear();
            for yy in y..y + cell {
                buf.extend_from_slice(&p[yy * w + x..yy * w + x + cell]);
            }
            let m = median(&mut buf);
            buf.iter_mut().for_each(|v| *v = (*v - m).abs());
            let sd = 1.4826 * median(&mut buf);
            pts.push((m, sd * sd));
        }
    }
    if pts.len() < 200 {
        return (0.0, 0.0);
    }
    let mut levels: Vec<f32> = pts.iter().map(|p| p.0).collect();
    let sky = median(&mut levels);
    let mut at_sky: Vec<f32> = pts.iter().filter(|p| (p.0 - sky).abs() < 3.0).map(|p| p.1).collect();
    if at_sky.len() < 50 {
        return (sky, 0.0);
    }
    let v0 = median(&mut at_sky);
    // Bands above the sky, each twice as far up as the last; a band's point is its lower-quartile variance.
    let (mut sxx, mut sxy) = (0f64, 0f64);
    let mut lo = 4.0f32;
    for _ in 0..12 {
        let hi = lo * 2.0;
        let band: Vec<&(f32, f32)> = pts.iter().filter(|p| p.0 - sky >= lo && p.0 - sky < hi).collect();
        if band.len() >= 30 {
            let mut lv: Vec<f32> = band.iter().map(|p| p.0 - sky).collect();
            let mut vr: Vec<f32> = band.iter().map(|p| p.1).collect();
            let n = vr.len();
            let (x, yv) = (median(&mut lv) as f64, (nth(&mut vr, n / 4) - v0) as f64);
            sxx += x * x;
            sxy += x * yv;
        }
        lo = hi;
    }
    let gain = if sxx > 0.0 { (sxy / sxx).max(0.0) as f32 } else { 0.0 };
    (sky, gain)
}

// ---------------------------------------------------------------------------------------------
// The star profile
// ---------------------------------------------------------------------------------------------

/// An elliptical Moffat profile's shape: full widths at half height along and across (px), the long
/// axis's angle (radians from +x), and beta (the wings: small = broad wings).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moffat {
    pub fa: f32,
    pub fb: f32,
    pub theta: f32,
    pub beta: f32,
}

impl Moffat {
    /// The geometric-mean width.
    pub fn fwhm(&self) -> f32 {
        (self.fa * self.fb).sqrt()
    }
    /// The profile at (dx, dy) from its centre, 1 at the centre.
    pub fn at(&self, dx: f32, dy: f32) -> f32 {
        let k = 2.0 * (2f32.powf(1.0 / self.beta) - 1.0).sqrt();
        let (sa, sb) = (self.fa / k, self.fb / k);
        let (s, c) = self.theta.sin_cos();
        let (u, v) = (c * dx + s * dy, -s * dx + c * dy);
        (1.0 + (u / sa).powi(2) + (v / sb).powi(2)).powf(-self.beta)
    }
}

/// One star's fit in one colour: the sky under it, its height, its centre (picture coordinates), its shape.
#[derive(Debug, Clone, Copy)]
pub struct StarFit {
    pub bg: f32,
    pub amp: f32,
    pub x: f32,
    pub y: f32,
    pub shape: Moffat,
}

/// A found star.
#[derive(Debug, Clone)]
pub struct Star {
    pub x: f32,
    pub y: f32,
    /// Height above its local background and that background, on the luminance (the planes' mean).
    pub amp: f32,
    pub bg: f32,
    /// A rough width (from the area above half height), px.
    pub width: f32,
    /// Its core is at the sensor's ceiling in some colour.
    pub saturated: bool,
    /// The fitted profile in red, green, blue and luminance, for the stars good enough to measure the
    /// blur from.
    pub fit: Option<[StarFit; 4]>,
}

/// Solves the n x n system `a x = b` in place (Gaussian elimination, partial pivoting).
fn solve(a: &mut [f64], b: &mut [f64], n: usize) -> bool {
    for i in 0..n {
        let mut p = i;
        for r in i + 1..n {
            if a[r * n + i].abs() > a[p * n + i].abs() {
                p = r;
            }
        }
        if a[p * n + i].abs() < 1e-14 {
            return false;
        }
        if p != i {
            for c in 0..n {
                a.swap(i * n + c, p * n + c);
            }
            b.swap(i, p);
        }
        for r in i + 1..n {
            let f = a[r * n + i] / a[i * n + i];
            if f != 0.0 {
                for c in i..n {
                    a[r * n + c] -= f * a[i * n + c];
                }
                b[r] -= f * b[i];
            }
        }
    }
    for i in (0..n).rev() {
        let mut s = b[i];
        for c in i + 1..n {
            s -= a[i * n + c] * b[c];
        }
        b[i] = s / a[i * n + i];
    }
    true
}

/// Moffat parameters as fitted: background, height, centre, the two core widths, angle, beta.
type Fit = [f64; 8];

/// The model at pixel (x, y): the profile averaged over the pixel's area (3x3 points), as a sensor sees it.
fn moffat_model(p: &Fit, x: f64, y: f64) -> f64 {
    let (s, c) = p[6].sin_cos();
    let mut sum = 0.0;
    for oy in [-1.0 / 3.0, 0.0, 1.0 / 3.0] {
        for ox in [-1.0 / 3.0, 0.0, 1.0 / 3.0] {
            let (dx, dy) = (x + ox - p[2], y + oy - p[3]);
            let (u, v) = (c * dx + s * dy, -s * dx + c * dy);
            sum += (1.0 + (u / p[4]).powi(2) + (v / p[5]).powi(2)).powf(-p[7]);
        }
    }
    p[0] + p[1] * sum / 9.0
}

fn clamp_fit(p: &mut Fit, r: f64) {
    p[4] = p[4].clamp(0.3, 3.0 * r);
    p[5] = p[5].clamp(0.3, 3.0 * r);
    p[7] = p[7].clamp(1.0, 20.0);
}

/// Levenberg-Marquardt fit of an elliptical Moffat to a square stamp (side 2r+1, centre at (r, r)),
/// from `start`. Returns the parameters and the fit's rms error.
fn fit_moffat(stamp: &[f32], r: usize, start: Fit) -> Option<(Fit, f64)> {
    let side = 2 * r + 1;
    let n = 8;
    let cost = |p: &Fit| -> f64 {
        let mut s = 0.0;
        for y in 0..side {
            for x in 0..side {
                let d = moffat_model(p, x as f64, y as f64) - stamp[y * side + x] as f64;
                s += d * d;
            }
        }
        s
    };
    let mut p = start;
    clamp_fit(&mut p, r as f64);
    let mut best = cost(&p);
    let mut lambda = 1e-3;
    let mut jac = vec![0f64; side * side * n];
    let mut res = vec![0f64; side * side];
    let mut stalls = 0;
    for _ in 0..120 {
        for y in 0..side {
            for x in 0..side {
                res[y * side + x] = moffat_model(&p, x as f64, y as f64) - stamp[y * side + x] as f64;
            }
        }
        for k in 0..n {
            let mut q = p;
            let step = (p[k].abs() * 1e-4).max(1e-5);
            q[k] += step;
            for y in 0..side {
                for x in 0..side {
                    let i = y * side + x;
                    jac[i * n + k] = (moffat_model(&q, x as f64, y as f64) - stamp[i] as f64 - res[i]) / step;
                }
            }
        }
        let mut jtj = vec![0f64; n * n];
        let mut jtr = vec![0f64; n];
        for i in 0..side * side {
            let row = &jac[i * n..i * n + n];
            for a in 0..n {
                jtr[a] += row[a] * res[i];
                for b in a..n {
                    jtj[a * n + b] += row[a] * row[b];
                }
            }
        }
        for a in 0..n {
            for b in 0..a {
                jtj[a * n + b] = jtj[b * n + a];
            }
        }
        let mut improved = false;
        for _ in 0..12 {
            let mut a = jtj.clone();
            for d in 0..n {
                a[d * n + d] += lambda * jtj[d * n + d].max(1e-12);
            }
            let mut b: Vec<f64> = jtr.iter().map(|v| -v).collect();
            if !solve(&mut a, &mut b, n) {
                lambda *= 10.0;
                continue;
            }
            let mut q = p;
            for k in 0..n {
                q[k] += b[k];
            }
            clamp_fit(&mut q, r as f64);
            let c = cost(&q);
            if c.is_finite() && c < best {
                let gain = (best - c) / best.max(1e-30);
                p = q;
                best = c;
                lambda = (lambda * 0.3).max(1e-9);
                improved = true;
                stalls = if gain > 1e-9 { 0 } else { stalls + 1 };
                break;
            }
            lambda *= 10.0;
        }
        if !improved || stalls >= 3 {
            break;
        }
    }
    Some((p, (best / (side * side) as f64).sqrt()))
}

fn to_moffat(p: &Fit) -> Moffat {
    let k = 2.0 * (2f64.powf(1.0 / p[7]) - 1.0).sqrt();
    let (mut fa, mut fb, mut th) = (p[4] * k, p[5] * k, p[6]);
    if fb > fa {
        std::mem::swap(&mut fa, &mut fb);
        th += std::f64::consts::FRAC_PI_2;
    }
    let th = th.rem_euclid(std::f64::consts::PI);
    Moffat { fa: fa as f32, fb: fb as f32, theta: th as f32, beta: p[7] as f32 }
}

fn cut(p: &[f32], w: usize, cx: usize, cy: usize, r: usize) -> Vec<f32> {
    let side = 2 * r + 1;
    let mut s = vec![0f32; side * side];
    for y in 0..side {
        let from = (cy + y - r) * w + cx - r;
        s[y * side..(y + 1) * side].copy_from_slice(&p[from..from + side]);
    }
    s
}

/// The level a plane's stars flatten out at, if any do: its highest value, when enough pixels crowd
/// just under it (flat tops); otherwise none.
fn ceiling(p: &[f32]) -> Option<f32> {
    let max = p.par_iter().copied().filter(|x| x.is_finite()).reduce(|| f32::MIN, f32::max);
    let near = p.par_iter().filter(|&&x| x >= 0.85 * max).count();
    (near >= 24).then_some(0.85 * max)
}

/// Star candidates on a luminance plane: (x, y, height above the local sky, that sky), for local maxima
/// well above the ring of sky 8 to 10 px out.
fn candidates(lum: &[f32], w: usize, h: usize, med: f32, noise: f32) -> Vec<(usize, usize, f32, f32)> {
    // 3x3 means: steadier peaks.
    let border = 12usize;
    if w < 4 * border || h < 4 * border {
        return Vec::new();
    }
    let smooth: Vec<f32> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (x, y) = (i % w, i / w);
            if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                return lum[i];
            }
            let mut s = 0f32;
            for dy in 0..3 {
                for dx in 0..3 {
                    s += lum[(y + dy - 1) * w + x + dx - 1];
                }
            }
            s / 9.0
        })
        .collect();
    // Candidates: local maxima (7x7) well above the ring of sky 8 to 10 px out.
    let ring: Vec<(i32, i32)> = (-10i32..=10).flat_map(|dy| (-10i32..=10).map(move |dx| (dx, dy))).filter(|(dx, dy)| (64..=100).contains(&(dx * dx + dy * dy))).collect();
    let cand: Vec<(usize, usize, f32, f32)> = (border..h - border)
        .into_par_iter()
        .flat_map_iter(|y| {
            let mut out = Vec::new();
            let mut buf = Vec::with_capacity(ring.len());
            for x in border..w - border {
                let v = smooth[y * w + x];
                if v < med + 2.0 * noise {
                    continue;
                }
                let mut top = true;
                'n: for dy in 0..7 {
                    for dx in 0..7 {
                        let o = smooth[(y + dy - 3) * w + x + dx - 3];
                        if o > v || (o == v && (dy, dx) < (3, 3)) {
                            top = false;
                            break 'n;
                        }
                    }
                }
                if !top {
                    continue;
                }
                buf.clear();
                buf.extend(ring.iter().map(|(dx, dy)| lum[(y as i32 + dy) as usize * w + (x as i32 + dx) as usize]));
                // The lower quartile: a neighbour star in the ring doesn't lift it.
                let n = buf.len();
                let bg = nth(&mut buf, n / 4);
                if v - bg > 4.0 * noise {
                    out.push((x, y, lum[y * w + x].max(v) - bg, bg));
                }
            }
            out
        })
        .collect();
    cand
}

/// The stars still standing out of a picture: (x, y, height above the local sky).
fn find_candidates(planes: [&[f32]; 3], w: usize, h: usize) -> Vec<(usize, usize, f32)> {
    let lum: Vec<f32> = (0..w * h).into_par_iter().map(|i| (planes[0][i] + planes[1][i] + planes[2][i]) / 3.0).collect();
    let (med, noise) = level_noise(&lum, w, h);
    candidates(&lum, w, h, med, noise).into_iter().map(|c| (c.0, c.1, c.2)).collect()
}

/// Finds the stars of a picture (three planes) and fits the good ones (`Star::fit`).
pub fn find_stars(planes: [&[f32]; 3], w: usize, h: usize) -> Vec<Star> {
    find_stars_with(planes, w, h, None)
}

/// As `find_stars`, with the sky level and noise given (a stars-only layer has no sky or grain of its own
/// to measure them from: the picture's are given).
pub fn find_stars_with(planes: [&[f32]; 3], w: usize, h: usize, sky: Option<(f32, f32)>) -> Vec<Star> {
    let lum: Vec<f32> = (0..w * h).into_par_iter().map(|i| (planes[0][i] + planes[1][i] + planes[2][i]) / 3.0).collect();
    let (med, noise) = sky.unwrap_or_else(|| level_noise(&lum, w, h));
    let ceil = [ceiling(planes[0]), ceiling(planes[1]), ceiling(planes[2])];
    let mut cand = candidates(&lum, w, h, med, noise);
    cand.sort_by(|a, b| b.2.total_cmp(&a.2));
    cand.truncate(20_000);
    // A coarse grid of the candidates, for the "nothing close by" test.
    let cell = 32usize;
    let (gw, gh) = (w / cell + 1, h / cell + 1);
    let mut grid: Vec<Vec<usize>> = vec![Vec::new(); gw * gh];
    for (i, c) in cand.iter().enumerate() {
        grid[(c.1 / cell) * gw + c.0 / cell].push(i);
    }
    let stars: Vec<Star> = cand
        .par_iter()
        .enumerate()
        .map(|(i, &(x, y, amp, bg))| {
            // Width from the area above half height (within 12 px).
            let half = bg + 0.5 * amp;
            let mut area = 0usize;
            for dy in 0..25 {
                for dx in 0..25 {
                    let (px, py) = (x + dx - 12, y + dy - 12);
                    let d2 = (dx as i32 - 12).pow(2) + (dy as i32 - 12).pow(2);
                    if d2 <= 144 && lum[py * w + px] > half {
                        area += 1;
                    }
                }
            }
            let width = 2.0 * (area.max(1) as f32 / std::f32::consts::PI).sqrt();
            let mut saturated = false;
            for (c, ce) in ceil.iter().enumerate() {
                if let Some(ce) = ce {
                    for dy in 0..3 {
                        for dx in 0..3 {
                            saturated |= planes[c][(y + dy - 1) * w + x + dx - 1] >= *ce;
                        }
                    }
                }
            }
            let mut star = Star { x: x as f32, y: y as f32, amp, bg, width, saturated, fit: None };
            // Good enough to measure the blur from: bright but not saturated, nothing of note close by.
            let r = ((3.0 * width).ceil() as usize).clamp(6, 16);
            if saturated || amp < 25.0 * noise || x < r + 1 || y < r + 1 || x + r + 1 >= w || y + r + 1 >= h {
                return star;
            }
            let reach = (r as f32 * 1.6) as i32;
            let (gx, gy) = ((x / cell) as i32, (y / cell) as i32);
            let span = reach / cell as i32 + 1;
            for cy in (gy - span).max(0)..=(gy + span).min(gh as i32 - 1) {
                for cx in (gx - span).max(0)..=(gx + span).min(gw as i32 - 1) {
                    for &j in &grid[cy as usize * gw + cx as usize] {
                        if j == i {
                            continue;
                        }
                        let o = &cand[j];
                        let d2 = (o.0 as i32 - x as i32).pow(2) + (o.1 as i32 - y as i32).pow(2);
                        if d2 <= reach * reach && o.2 > 0.05 * amp {
                            return star;
                        }
                    }
                }
            }
            let stamp = cut(&lum, w, x, y, r);
            // Where to start: the spot's own long axis and elongation, from its second moments.
            let (mut mxx, mut myy, mut mxy, mut m0) = (0f64, 0f64, 0f64, 0f64);
            let side = 2 * r + 1;
            for yy in 0..side {
                for xx in 0..side {
                    let v = (stamp[yy * side + xx] - bg - 0.1 * amp).max(0.0) as f64;
                    let (dx, dy) = (xx as f64 - r as f64, yy as f64 - r as f64);
                    m0 += v;
                    mxx += v * dx * dx;
                    myy += v * dy * dy;
                    mxy += v * dx * dy;
                }
            }
            let (mxx, myy, mxy) = (mxx / m0.max(1e-12), myy / m0.max(1e-12), mxy / m0.max(1e-12));
            let th0 = 0.5 * (2.0 * mxy).atan2(mxx - myy);
            let common = ((mxx - myy).powi(2) + 4.0 * mxy * mxy).sqrt();
            let elong = (((mxx + myy + common) / (mxx + myy - common).max(1e-6)).sqrt()).clamp(1.0, 2.0);
            let a0 = (width as f64 / 2.0 / (2f64.powf(1.0 / 3.0) - 1.0).sqrt()).max(0.6);
            let start: Fit = [bg as f64, amp as f64, r as f64, r as f64, a0 * elong.sqrt(), a0 / elong.sqrt(), th0, 3.0];
            let Some((lf, rms)) = fit_moffat(&stamp, r, start) else { return star };
            let m = to_moffat(&lf);
            let ok = |m: &Moffat, f: &Fit, rms: f64| {
                m.fa.is_finite() && m.fb > 0.8 && m.fa < 2.0 * r as f32 * 0.6 && m.fb / m.fa > 0.45 && f[7] > 1.2 && f[7] < 19.9 && f[1] > 0.0 && rms < 0.06 * f[1] && (f[2] - r as f64).abs() < 2.0 && (f[3] - r as f64).abs() < 2.0
            };
            if !ok(&m, &lf, rms) {
                return star;
            }
            let as_fit = |f: &Fit| StarFit { bg: f[0] as f32, amp: f[1] as f32, x: (x as f64 + f[2] - r as f64) as f32, y: (y as f64 + f[3] - r as f64) as f32, shape: to_moffat(f) };
            let mut per = [as_fit(&lf); 4];
            for c in 0..3 {
                let st = cut(planes[c], w, x, y, r);
                let mut s0 = lf;
                // This colour's own background and height to start from.
                let mut edge: Vec<f32> = (0..2 * r + 1).flat_map(|k| [st[k], st[(2 * r) * (2 * r + 1) + k], st[k * (2 * r + 1)], st[k * (2 * r + 1) + 2 * r]]).collect();
                s0[0] = median(&mut edge) as f64;
                s0[1] = (st[r * (2 * r + 1) + r] as f64 - s0[0]).max(1e-6);
                match fit_moffat(&st, r, s0) {
                    Some((f, rms)) if ok(&to_moffat(&f), &f, rms * 0.6) => per[c] = as_fit(&f),
                    _ => return star,
                }
            }
            star.x = (x as f64 + lf[2] - r as f64) as f32;
            star.y = (y as f64 + lf[3] - r as f64) as f32;
            star.fit = Some(per);
            star
        })
        .collect();
    stars
}

// ---------------------------------------------------------------------------------------------
// The blur across the frame
// ---------------------------------------------------------------------------------------------

/// How finely a measured star image is kept: this many points per pixel each way.
const OS: usize = 3;

/// A measured star image ("effective PSF", Anderson & King 2000): what a star of total light 1 gives a
/// pixel whose centre sits (dx, dy) from the star's centre, kept on a grid `OS` times finer than the
/// pixels, out to `r` px. The pixel's own area is already in it.
#[derive(Debug, Clone)]
pub struct Epsf {
    pub r: usize,
    v: Vec<f32>,
}

impl Epsf {
    fn side(&self) -> usize {
        (2 * self.r + 1) * OS
    }
    fn centre(&self) -> f32 {
        (self.r * OS + OS / 2) as f32
    }
    fn get(&self, x: i32, y: i32) -> f32 {
        let s = self.side() as i32;
        if x < 0 || y < 0 || x >= s || y >= s {
            0.0
        } else {
            self.v[y as usize * s as usize + x as usize]
        }
    }
    /// The star image at (dx, dy) px from the centre (Catmull-Rom between the kept points).
    pub fn eval(&self, dx: f32, dy: f32) -> f32 {
        let (fx, fy) = (dx * OS as f32 + self.centre(), dy * OS as f32 + self.centre());
        let (x0, y0) = (fx.floor(), fy.floor());
        let s = self.side() as f32;
        if x0 < -2.0 || y0 < -2.0 || x0 > s + 1.0 || y0 > s + 1.0 {
            return 0.0;
        }
        let w = |t: f32| [((-t + 2.0) * t - 1.0) * t / 2.0, ((3.0 * t - 5.0) * t * t + 2.0) / 2.0, ((-3.0 * t + 4.0) * t + 1.0) * t / 2.0, (t - 1.0) * t * t / 2.0];
        let (wx, wy) = (w(fx - x0), w(fy - y0));
        let (ix, iy) = (x0 as i32, y0 as i32);
        let mut sum = 0f32;
        for j in 0..4 {
            let mut row = 0f32;
            for i in 0..4 {
                row += wx[i] * self.get(ix + i as i32 - 1, iy + j as i32 - 1);
            }
            sum += wy[j] * row;
        }
        sum
    }
    /// Faded out over the last fifth of its reach, total light 1. (Its faint edge may dip a hair under
    /// zero, as the stars' noise left it: forcing it up would add light no star has.)
    fn finish(&mut self) {
        let (side, c, r) = (self.side(), self.centre(), self.r as f32 * OS as f32);
        for y in 0..side {
            for x in 0..side {
                let d = ((x as f32 - c).powi(2) + (y as f32 - c).powi(2)).sqrt();
                let fade = image_fade(d, r);
                let v = &mut self.v[y * side + x];
                *v *= fade;
            }
        }
        let total: f32 = self.v.iter().sum::<f32>() / (OS * OS) as f32;
        if total > 0.0 {
            self.v.iter_mut().for_each(|v| *v /= total);
        }
    }
    /// A Moffat profile as a star image (each point the profile averaged over a pixel's area).
    pub fn from_moffat(m: &Moffat, r: usize) -> Epsf {
        let mut e = Epsf { r, v: Vec::new() };
        let (side, c) = (e.side(), e.centre());
        e.v = (0..side * side)
            .map(|i| {
                let (dx, dy) = (((i % side) as f32 - c) / OS as f32, ((i / side) as f32 - c) / OS as f32);
                let mut s = 0f32;
                for sy in 0..5 {
                    for sx in 0..5 {
                        s += m.at(dx + (sx as f32 - 2.0) / 5.0, dy + (sy as f32 - 2.0) / 5.0);
                    }
                }
                s
            })
            .collect();
        e.finish();
        e
    }
    /// From real stars: every pixel of every star dropped at its place from that star's centre, each
    /// kept point the middle value of what landed on it. Points nothing landed on come from `fallback`
    /// (or stay empty: None when that leaves holes).
    fn from_stars(stars: &[&Star], c: usize, plane: &[f32], w: usize, h: usize, r: usize, fallback: Option<&Epsf>, smooth: &Epsf) -> Option<Epsf> {
        let mut e = Epsf { r, v: Vec::new() };
        let (side, centre) = (e.side(), e.centre());
        let mut drops: Vec<Vec<f32>> = vec![Vec::new(); side * side];
        for s in stars {
            let f = &s.fit.as_ref()?[c];
            if f.amp <= 0.0 {
                continue;
            }
            // Every colour about the star's luminance centre: a colour's own shift from it (the air
            // spreads a star into a tiny spectrum) is then part of that colour's star image.
            let (fx, fy) = (s.fit.as_ref()?[3].x, s.fit.as_ref()?[3].y);
            let (cx, cy) = (fx.round() as i32, fy.round() as i32);
            // The sky under this star: the middle value of a ring well past the star image's reach. (The sky
            // a profile fit finds sits too high, in the star's own skirt, which left the star image's faint
            // edge under zero.)
            let mut ring: Vec<f32> = Vec::new();
            let (r0, r1) = (r as i32 + 6, r as i32 + 12);
            for py in (cy - r1).max(0)..=(cy + r1).min(h as i32 - 1) {
                for px in (cx - r1).max(0)..=(cx + r1).min(w as i32 - 1) {
                    let d2 = (px - cx).pow(2) + (py - cy).pow(2);
                    if d2 >= r0 * r0 && d2 <= r1 * r1 {
                        ring.push(plane[py as usize * w + px as usize]);
                    }
                }
            }
            let sky = if ring.len() >= 50 { median(&mut ring) } else { f.bg };
            for py in cy - r as i32..=cy + r as i32 {
                for px in cx - r as i32..=cx + r as i32 {
                    if px < 0 || py < 0 || px >= w as i32 || py >= h as i32 {
                        continue;
                    }
                    let kx = ((px as f32 - fx) * OS as f32).round() + centre;
                    let ky = ((py as f32 - fy) * OS as f32).round() + centre;
                    if kx < 0.0 || ky < 0.0 || kx >= side as f32 || ky >= side as f32 {
                        continue;
                    }
                    drops[ky as usize * side + kx as usize].push((plane[py as usize * w + px as usize] - sky) / f.amp);
                }
            }
        }
        // Scaled so the measured part and the fallback agree where both exist (their totals differ: one
        // is in units of each star's height, the other of its total light).
        let mut mine: Vec<Option<f32>> = drops.iter_mut().map(|d| if d.len() >= 3 { Some(median(d)) } else if !d.is_empty() { Some(d.iter().sum::<f32>() / d.len() as f32) } else { None }).collect();
        let have: f32 = mine.iter().flatten().sum();
        if have <= 0.0 {
            return None;
        }
        if let Some(fb) = fallback {
            let theirs: f32 = mine.iter().zip(&fb.v).filter(|(m, _)| m.is_some()).map(|(_, f)| *f).sum();
            let scale = if theirs > 0.0 { have / theirs } else { 0.0 };
            // A point few stars reached leans on the fallback (as if it were two more stars).
            for (i, m) in mine.iter_mut().enumerate() {
                let n = drops[i].len() as f32;
                *m = Some((m.unwrap_or(0.0) * n + fb.v[i] * scale * 2.0) / (n + 2.0));
            }
        } else if mine.iter().any(|m| m.is_none()) {
            return None;
        }
        e.v = mine.into_iter().map(|m| m.unwrap_or(0.0)).collect();
        // Each kept point is the middle of only a few stars' pixels, so it carries their noise (a percent or
        // two), which a bright star then shows as speckle. Smoothing the star image itself would widen it;
        // so only its difference from the smooth Moffat shape (`smooth`, scaled to fit) is smoothed.
        let (mut num, mut den) = (0f64, 0f64);
        for (a, b) in e.v.iter().zip(&smooth.v) {
            num += *a as f64 * *b as f64;
            den += (*b as f64).powi(2);
        }
        let scale = if den > 0.0 { (num / den) as f32 } else { 0.0 };
        let diff: Vec<f32> = e.v.iter().zip(&smooth.v).map(|(a, b)| a - scale * b).collect();
        let diff = gauss_blur(&diff, side, side, 3.5);
        e.v = diff.iter().zip(&smooth.v).map(|(d, b)| d + scale * b).collect();
        e.finish();
        Some(e)
    }
    /// As a kernel on the pixel grid (the star image at whole-pixel steps), total 1.
    pub fn kernel(&self) -> Kernel {
        let side = 2 * self.r + 1;
        let mut v = vec![0f32; side * side];
        for y in 0..side {
            for x in 0..side {
                v[y * side + x] = self.get((x * OS + OS / 2) as i32, (y * OS + OS / 2) as i32).max(0.0);
            }
        }
        normalise(&mut v);
        Kernel { r: self.r, v }
    }
}

/// How far out the stars' skirt is followed, px.
const FAR: usize = 48;

/// A star left as it is counts as blended with a bright measured star beside it from this share of that
/// star's brightness up (Chris, 8 Dec: a twentieth. On six stacks it fixed a ring on a star with two close
/// neighbours and still tightened 51% to 80% of bright stars; with no limit, 41% on the most crowded field).
const BLEND: f32 = 0.05;

/// The share of a star image still standing `d` px out (it fades over the last fifth of its reach `r`).
fn image_fade(d: f32, r: f32) -> f32 {
    if d <= 0.8 * r {
        1.0
    } else if d >= r {
        0.0
    } else {
        0.5 + 0.5 * (std::f32::consts::PI * (d - 0.8 * r) / (0.2 * r)).cos()
    }
}

/// The stars' skirt past the star image's reach (see `PsfMap::tail`): each of the brightest clean stars'
/// rings (middle values, so neighbours don't count) against its own ring at 0.6 of the reach, the middle
/// of those over the stars, tied to the star image there, never rising outwards. Empty with under 12 stars.
fn measure_tail(stars: &[&Star], _c: usize, plane: &[f32], w: usize, h: usize, image: &Epsf) -> Vec<f32> {
    let reach = image.r;
    let d0 = ((0.6 * reach as f32).round() as usize).max(2);
    let out = FAR + 8;
    let mut list: Vec<&&Star> = stars.iter().filter(|s| s.x > out as f32 + 2.0 && s.y > out as f32 + 2.0 && s.x < (w - out) as f32 - 2.0 && s.y < (h - out) as f32 - 2.0).collect();
    list.sort_by(|a, b| b.amp.total_cmp(&a.amp));
    list.truncate(150);
    if list.len() < 12 {
        return Vec::new();
    }
    let mut ratios: Vec<Vec<f32>> = vec![Vec::new(); FAR + 1];
    for s in list {
        let f = &s.fit.as_ref().unwrap()[3];
        let (cx, cy) = (f.x.round() as i32, f.y.round() as i32);
        let mut rings: Vec<Vec<f32>> = vec![Vec::new(); out + 1];
        for yy in -(out as i32)..=out as i32 {
            for xx in -(out as i32)..=out as i32 {
                let d = ((xx * xx + yy * yy) as f32).sqrt().round() as usize;
                if d <= out {
                    rings[d].push(plane[(cy + yy) as usize * w + (cx + xx) as usize]);
                }
            }
        }
        let mids: Vec<f32> = rings.iter_mut().map(|r| median(r)).collect();
        let mut far: Vec<f32> = mids[FAR..=out].to_vec();
        let sky = median(&mut far);
        let at0 = mids[d0] - sky;
        if at0 <= 0.0 {
            continue;
        }
        for d in 0..=FAR {
            ratios[d].push((mids[d] - sky) / at0);
        }
    }
    if ratios[d0].len() < 12 {
        return Vec::new();
    }
    // The star image's own ring at d0 (its middle value round the ring, as the stars' rings were taken:
    // a drawn-out star's ring is far from even), to tie the skirt to.
    let mut round: Vec<f32> = (0..64)
        .map(|k| {
            let a = k as f32 / 64.0 * std::f32::consts::TAU;
            image.eval(d0 as f32 * a.cos(), d0 as f32 * a.sin())
        })
        .collect();
    let ring0 = median(&mut round);
    let mut tail: Vec<f32> = ratios.iter_mut().map(|r| (median(r) * ring0).max(0.0)).collect();
    for d in d0 + 1..=FAR {
        tail[d] = tail[d].min(tail[d - 1]);
    }
    tail
}

/// The measured blur: a coarse grid over the frame (cell centres spread evenly) of star images and their
/// Moffat shapes, for red, green, blue and luminance.
#[derive(Debug, Clone)]
pub struct PsfMap {
    pub gw: usize,
    pub gh: usize,
    pub w: usize,
    pub h: usize,
    /// Per cell and colour: mean width, the two elongation terms, beta.
    cells: Vec<[[f32; 4]; 4]>,
    images: Vec<[Epsf; 4]>,
    /// The stars' faint skirt past the star images' reach, per colour: what a star of total light 1 gives
    /// a pixel `d` px from its centre (index = d), ring by ring, measured from the frame's brightest clean
    /// stars. Empty when there were too few to measure it.
    tail: [Vec<f32>; 4],
    /// Stars measured in all, and the whole frame's middle profile per colour.
    pub stars: usize,
    pub overall: [Moffat; 4],
}

fn pack(m: &Moffat) -> [f32; 4] {
    let e = (m.fa - m.fb) / (m.fa + m.fb);
    [m.fwhm(), e * (2.0 * m.theta).cos(), e * (2.0 * m.theta).sin(), m.beta]
}

fn unpack(v: &[f32; 4]) -> Moffat {
    let e = (v[1] * v[1] + v[2] * v[2]).sqrt().min(0.4);
    let theta = 0.5 * v[2].atan2(v[1]);
    // fa * fb = g^2 and (fa - fb) / (fa + fb) = e.
    let ratio = (1.0 + e) / (1.0 - e);
    let fa = v[0] * ratio.sqrt();
    Moffat { fa, fb: v[0] / ratio.sqrt(), theta: theta.rem_euclid(std::f32::consts::PI), beta: v[3] }
}

fn middle(list: &[[f32; 4]]) -> [f32; 4] {
    let mut out = [0f32; 4];
    for k in 0..4 {
        let mut v: Vec<f32> = list.iter().map(|p| p[k]).collect();
        out[k] = median(&mut v);
    }
    out
}

impl PsfMap {
    /// From the fitted stars and the picture's planes (red, green, blue, luminance). None with too few
    /// stars to trust (under 12).
    pub fn measure(stars: &[Star], planes: [&[f32]; 4], w: usize, h: usize) -> Option<PsfMap> {
        let fitted: Vec<&Star> = stars.iter().filter(|s| s.fit.is_some()).collect();
        if fitted.len() < 12 {
            return None;
        }
        // Outliers out first (doubles, galaxies): widths far from the frame's middle.
        let mut all: Vec<f32> = fitted.iter().map(|s| s.fit.unwrap()[3].shape.fwhm()).collect();
        let mid = median(&mut all);
        let mut dev: Vec<f32> = all.iter().map(|v| (v - mid).abs()).collect();
        let spread = (1.4826 * median(&mut dev)).max(0.05 * mid);
        let kept: Vec<&Star> = fitted.into_iter().filter(|s| (s.fit.unwrap()[3].shape.fwhm() - mid).abs() < 3.0 * spread).collect();
        // Too few measured to trust as the frame's blur (Chris, 12 Dec, an option): under 100 stars AND under 1% of
        // the stars found (a Canon 40D stack: 36 of 8021, the soft lens stars mostly failing the fit, and the 36 that
        // passed the odd ones out). A small field with few stars, most of them measured, still runs.
        if kept.len() < 12 || (kept.len() < 100 && kept.len() * 100 < stars.len()) {
            return None;
        }
        let shapes = |list: &[&Star], c: usize| middle(&list.iter().map(|s| pack(&s.fit.unwrap()[c].shape)).collect::<Vec<_>>());
        let overall_p: [[f32; 4]; 4] = std::array::from_fn(|c| shapes(&kept, c));
        let overall: [Moffat; 4] = std::array::from_fn(|c| unpack(&overall_p[c]));
        let r = kernel_radius(&overall[3]);
        // The whole frame's star image: measured where enough stars reach, the Moffat shape elsewhere.
        let whole: [Epsf; 4] = std::array::from_fn(|c| {
            let model = Epsf::from_moffat(&overall[c], r);
            Epsf::from_stars(&kept, c, planes[c], w, h, r, Some(&model), &model).unwrap_or(model)
        });
        // Cells of about 540 px; each takes the stars within three quarters of a cell of its centre, so
        // neighbours share stars and the map is smooth. Short of 25 stars, the reach doubles, then the
        // whole frame's stands in.
        let (gw, gh) = ((w as f32 / 540.0).round().max(1.0) as usize, (h as f32 / 540.0).round().max(1.0) as usize);
        let (cw, ch) = (w as f32 / gw as f32, h as f32 / gh as f32);
        let mut cells = vec![overall_p; gw * gh];
        let mut images = vec![whole.clone(); gw * gh];
        for gy in 0..gh {
            for gx in 0..gw {
                let (cx, cy) = ((gx as f32 + 0.5) * cw, (gy as f32 + 0.5) * ch);
                for reach in [0.75f32, 1.5] {
                    let near: Vec<&Star> = kept.iter().copied().filter(|s| (s.x - cx).abs() <= reach * cw && (s.y - cy).abs() <= reach * ch).collect();
                    if near.len() >= 25 {
                        let i = gy * gw + gx;
                        for c in 0..4 {
                            cells[i][c] = shapes(&near, c);
                            if let Some(e) = Epsf::from_stars(&near, c, planes[c], w, h, r, Some(&whole[c]), &Epsf::from_moffat(&unpack(&cells[i][c]), r)) {
                                images[i][c] = e;
                            }
                        }
                        break;
                    }
                }
            }
        }
        let tail: [Vec<f32>; 4] = std::array::from_fn(|c| measure_tail(&kept, c, planes[c], w, h, &whole[c]));
        Some(PsfMap { gw, gh, w, h, cells, images, tail, stars: kept.len(), overall })
    }

    /// One Moffat profile everywhere (tests).
    pub fn uniform(m: Moffat, w: usize, h: usize) -> PsfMap {
        let e = Epsf::from_moffat(&m, kernel_radius(&m));
        PsfMap { gw: 1, gh: 1, w, h, cells: vec![[pack(&m); 4]], images: vec![std::array::from_fn(|_| e.clone())], tail: Default::default(), stars: 0, overall: [m; 4] }
    }

    /// The (up to four) cells around (x, y) and their shares.
    fn around(&self, x: f32, y: f32) -> [(usize, f32); 4] {
        let fx = (x / self.w as f32 * self.gw as f32 - 0.5).clamp(0.0, self.gw as f32 - 1.0);
        let fy = (y / self.h as f32 * self.gh as f32 - 0.5).clamp(0.0, self.gh as f32 - 1.0);
        let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.gw - 1), (y0 + 1).min(self.gh - 1));
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        [(y0 * self.gw + x0, (1.0 - tx) * (1.0 - ty)), (y0 * self.gw + x1, tx * (1.0 - ty)), (y1 * self.gw + x0, (1.0 - tx) * ty), (y1 * self.gw + x1, tx * ty)]
    }

    /// The Moffat shape of colour `c` at (x, y): between the cell centres, bilinear.
    pub fn at(&self, x: f32, y: f32, c: usize) -> Moffat {
        let mut v = [0f32; 4];
        for (i, share) in self.around(x, y) {
            for k in 0..4 {
                v[k] += share * self.cells[i][c][k];
            }
        }
        unpack(&v)
    }

    /// The star image of colour `c` at (x, y): the cells' images mixed the same way.
    pub fn image(&self, x: f32, y: f32, c: usize) -> Epsf {
        let around = self.around(x, y);
        let first = &self.images[around[0].0][c];
        let mut v = vec![0f32; first.v.len()];
        for (i, share) in around {
            if share > 0.0 {
                v.iter_mut().zip(&self.images[i][c].v).for_each(|(a, b)| *a += share * b);
            }
        }
        Epsf { r: first.r, v }
    }

    /// The stars' skirt per colour (see the field).
    fn tails(&self) -> [Vec<f32>; 3] {
        [self.tail[0].clone(), self.tail[1].clone(), self.tail[2].clone()]
    }

    /// How far out the star images reach, px.
    pub fn reach(&self) -> usize {
        self.images[0][0].r
    }
}

// ---------------------------------------------------------------------------------------------
// The blur to take off
// ---------------------------------------------------------------------------------------------

/// A square kernel, side 2r+1, summing to 1.
#[derive(Debug, Clone)]
pub struct Kernel {
    pub r: usize,
    pub v: Vec<f32>,
}

fn normalise(v: &mut [f32]) {
    let s: f32 = v.iter().sum();
    if s > 0.0 {
        v.iter_mut().for_each(|x| *x /= s);
    }
}

/// How far out a kernel for this profile reaches (px): 2.5 widths and a little, at least 3. It follows the stars'
/// own measured width, so it suits any camera and lens; 64 is only a guard against a broken measurement (Chris,
/// 12 Dec). It was capped at 16 (no recorded reason): soft DSLR-lens stars (7.4 px wide on a Canon 40D stack) needed
/// 20, and the glow left outside 16 px came out as a dark ring round the brightest stars.
pub fn kernel_radius(m: &Moffat) -> usize {
    ((2.5 * m.fa).ceil() as usize + 1).clamp(3, 64)
}

/// A plane blurred by a round Gaussian `fwhm` px wide (edges repeated).
fn gauss_blur(src: &[f32], w: usize, h: usize, fwhm: f32) -> Vec<f32> {
    let sd = fwhm / 2.3548;
    let r = (3.0 * sd).ceil() as usize;
    let mut k: Vec<f32> = (0..2 * r + 1).map(|i| (-((i as f32 - r as f32).powi(2)) / (2.0 * sd * sd)).exp()).collect();
    normalise(&mut k);
    let mut tmp = vec![0f32; w * h];
    tmp.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let line = &src[y * w..(y + 1) * w];
        for (x, o) in row.iter_mut().enumerate() {
            let mut s = 0f32;
            for (i, kv) in k.iter().enumerate() {
                s += kv * line[(x as i32 + i as i32 - r as i32).clamp(0, w as i32 - 1) as usize];
            }
            *o = s;
        }
    });
    let mut out = vec![0f32; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            let mut s = 0f32;
            for (i, kv) in k.iter().enumerate() {
                s += kv * tmp[(y as i32 + i as i32 - r as i32).clamp(0, h as i32 - 1) as usize * w + x];
            }
            *o = s;
        }
    });
    out
}

// ---------------------------------------------------------------------------------------------
// Settings and the tiles
// ---------------------------------------------------------------------------------------------

/// How the sharpening runs.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    /// Richardson-Lucy rounds.
    pub iterations: usize,
    /// The total-variation term's weight (0 = off).
    pub tv: f32,
    /// Noise control (White 1994's damping): differences between the stack and the blurred estimate under
    /// this many times the noise don't drive the sharpening (0 = off).
    pub damp: f32,
    /// The square (2b+1 across) the difference is averaged over before it's judged against the noise.
    pub damp_box: usize,
    /// The narrowest a star is squeezed to, and the sharpness the nebula's added detail is kept to: a
    /// width in px (two: the least a pixel grid can carry without rings, Magain, Courbin & Sohy).
    pub target: f32,
    /// Sharpen the nebula too (off: the stars only, which needs no Richardson-Lucy and no GPU).
    pub nebula: bool,
    /// Use the GPU when there is one.
    pub gpu: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { iterations: 20, tv: 0.0, damp: 2.0, damp_box: 1, target: 2.0, nebula: true, gpu: true }
    }
}

/// The smallest value the working picture may take (it's kept positive: the method multiplies).
const EPS: f32 = 1e-3;
const CORE: usize = 512;
const FEATHER: usize = 24;

/// One tile's working data, per colour: the picture in working units (noise = 1, positive), which pixels
/// to leave alone (saturated cores, bright stars' surroundings), the kernel.
struct Tile {
    w: usize,
    h: usize,
    data: [Vec<f32>; 3],
    skip: Vec<bool>,
    kernel: [Kernel; 3],
    /// The noise model in working units, per colour: variance = 1 + gain * (level - sky), never under 1.
    sky: [f32; 3],
    gain: [f32; 3],
}

/// A plane blurred by the kernel (`flip`: a star at a pixel spreads as the kernel shows it), or, not
/// flipped, the reverse gathering Richardson-Lucy's second half needs. Edges repeated.
fn conv_plane(src: &[f32], w: usize, h: usize, k: &Kernel, flip: bool) -> Vec<f32> {
    let ks = 2 * k.r + 1;
    let r = k.r as i32;
    let mut out = vec![0f32; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            let mut s = 0f32;
            for ky in 0..ks {
                let yy = (y as i32 + ky as i32 - r).clamp(0, h as i32 - 1) as usize;
                let krow = if flip { &k.v[(ks - 1 - ky) * ks..(ks - ky) * ks] } else { &k.v[ky * ks..(ky + 1) * ks] };
                let line = &src[yy * w..(yy + 1) * w];
                if x >= k.r && x + k.r < w {
                    let seg = &line[x - k.r..x + k.r + 1];
                    if flip {
                        for i in 0..ks {
                            s += krow[ks - 1 - i] * seg[i];
                        }
                    } else {
                        for i in 0..ks {
                            s += krow[i] * seg[i];
                        }
                    }
                } else {
                    for kx in 0..ks {
                        let xx = (x as i32 + kx as i32 - r).clamp(0, w as i32 - 1) as usize;
                        let kv = if flip { krow[ks - 1 - kx] } else { krow[kx] };
                        s += kv * line[xx];
                    }
                }
            }
            *o = s;
        }
    });
    out
}

/// The total-variation term's divisor at each pixel: 1 - tv * div(grad y / |grad y|), kept above a half.
fn tv_divisor(y: &[f32], w: usize, h: usize, tv: f32) -> Vec<f32> {
    let at = |x: i32, yy: i32| y[yy.clamp(0, h as i32 - 1) as usize * w + x.clamp(0, w as i32 - 1) as usize];
    // The unit gradient's x part at (x, y) (forward differences) and its y part.
    let nx = |x: i32, yy: i32| {
        let (gx, gy) = (at(x + 1, yy) - at(x, yy), at(x, yy + 1) - at(x, yy));
        gx / (gx * gx + gy * gy + 1e-6).sqrt()
    };
    let ny = |x: i32, yy: i32| {
        let (gx, gy) = (at(x + 1, yy) - at(x, yy), at(x, yy + 1) - at(x, yy));
        gy / (gx * gx + gy * gy + 1e-6).sqrt()
    };
    let mut out = vec![1f32; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(yy, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            let (x, yy) = (x as i32, yy as i32);
            let div = nx(x, yy) - nx(x - 1, yy) + ny(x, yy) - ny(x, yy - 1);
            *o = (1.0 - tv * div).max(0.5);
        }
    });
    out
}

/// Richardson-Lucy on one tile, on the CPU: the sharpened tile, per colour.
fn run_tile_cpu(t: &Tile, s: &Settings) -> [Vec<f32>; 3] {
    let (w, h) = (t.w, t.h);
    let n = w * h;
    let mut x_prev: [Vec<f32>; 3] = t.data.clone();
    let mut y: [Vec<f32>; 3] = t.data.clone();
    let mut g_prev: [Vec<f32>; 3] = Default::default();
    let b = s.damp_box as i32;
    let side = (2 * b + 1) as f32;
    for it in 0..s.iterations {
        let est: [Vec<f32>; 3] = std::array::from_fn(|c| conv_plane(&y[c], w, h, &t.kernel[c], true));
        // How far the stack is from the blurred estimate against the noise, the three colours together
        // (one answer per pixel, so no colour fringes): 0 = within the noise, 1 = clearly not.
        let weight: Vec<f32> = (0..n)
            .into_par_iter()
            .map(|i| {
                let damp = s.damp;
                if damp <= 0.0 {
                    return 1.0;
                }
                let (x, yy) = ((i % w) as i32, (i / w) as i32);
                let mut u = 0f32;
                for c in 0..3 {
                    let mut sum = 0f32;
                    for dy in -b..=b {
                        for dx in -b..=b {
                            let j = (yy + dy).clamp(0, h as i32 - 1) as usize * w + (x + dx).clamp(0, w as i32 - 1) as usize;
                            sum += t.data[c][j] - est[c][j];
                        }
                    }
                    let var = 1.0 + t.gain[c] * (est[c][i] - t.sky[c]).max(0.0);
                    u += (sum / (side * side) * side / damp).powi(2) / var;
                }
                let u = (u / 3.0).min(1.0);
                u.powi(9) * (10.0 - 9.0 * u)
            })
            .collect();
        for c in 0..3 {
            let d = &t.data[c];
            let ratio: Vec<f32> = (0..n)
                .map(|i| {
                    let e = est[c][i].max(EPS);
                    if t.skip[i] { 1.0 } else { 1.0 + weight[i] * (d[i] - e) / e }
                })
                .collect();
            let back = conv_plane(&ratio, w, h, &t.kernel[c], false);
            let div = if s.tv > 0.0 { tv_divisor(&y[c], w, h, s.tv) } else { vec![1.0; n] };
            let x: Vec<f32> = (0..n).map(|i| (y[c][i] * back[i] / div[i]).max(EPS)).collect();
            let g: Vec<f32> = x.iter().zip(&y[c]).map(|(a, b)| a - b).collect();
            // Biggs & Andrews: step on along the last change, by how alike the last two changes were.
            let alpha = if it >= 1 && !g_prev[c].is_empty() {
                let (mut num, mut den) = (0f64, 0f64);
                for i in 0..n {
                    num += g[i] as f64 * g_prev[c][i] as f64;
                    den += g_prev[c][i] as f64 * g_prev[c][i] as f64;
                }
                ((num / den.max(1e-30)) as f32).clamp(0.0, 0.95)
            } else {
                0.0
            };
            y[c] = (0..n).map(|i| (x[i] + alpha * (x[i] - x_prev[c][i])).max(EPS)).collect();
            x_prev[c] = x;
            g_prev[c] = g;
        }
    }
    x_prev
}

// ---------------------------------------------------------------------------------------------
// The GPU
// ---------------------------------------------------------------------------------------------

mod gpu {
    use super::{Settings, Tile, EPS};
    use std::sync::Mutex;

    const SHADER: &str = r#"
struct U { w: u32, h: u32, r: i32, first: u32, tv: f32, eps: f32, damp: f32, box: i32, sky: vec4<f32>, gain: vec4<f32> }
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var<storage, read> a: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> b: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> c: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read> k: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read_write> o: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read_write> o2: array<vec4<f32>>;

fn at(x: i32, y: i32) -> vec4<f32> {
    return a[u32(clamp(y, 0, i32(u.h) - 1)) * u.w + u32(clamp(x, 0, i32(u.w) - 1))];
}
fn bt(x: i32, y: i32) -> vec4<f32> {
    return b[u32(clamp(y, 0, i32(u.h) - 1)) * u.w + u32(clamp(x, 0, i32(u.w) - 1))];
}

// a = the estimate -> o = the estimate blurred.
@compute @workgroup_size(16, 16)
fn model(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= u.w || id.y >= u.h) { return; }
    let side = 2 * u.r + 1;
    var s = vec3<f32>(0.0);
    for (var ky = 0; ky < side; ky++) {
        for (var kx = 0; kx < side; kx++) {
            s += k[u32((side - 1 - ky) * side + side - 1 - kx)].xyz * at(i32(id.x) + kx - u.r, i32(id.y) + ky - u.r).xyz;
        }
    }
    o[id.y * u.w + id.x] = vec4<f32>(s, 0.0);
}

// a = the blurred estimate, b = the stack (w: 1 = leave this pixel out) -> o = the (damped) ratio.
@compute @workgroup_size(16, 16)
fn ratio(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= u.w || id.y >= u.h) { return; }
    let i = id.y * u.w + id.x;
    let d = b[i];
    let raw = a[i].xyz;
    let est = max(raw, vec3<f32>(u.eps));
    var q = d.xyz / est;
    let damp = u.damp;
    if (damp > 0.0) {
        var sum = vec3<f32>(0.0);
        for (var dy = -u.box; dy <= u.box; dy++) {
            for (var dx = -u.box; dx <= u.box; dx++) {
                sum += bt(i32(id.x) + dx, i32(id.y) + dy).xyz - at(i32(id.x) + dx, i32(id.y) + dy).xyz;
            }
        }
        let n = f32(2 * u.box + 1);
        let va = vec3<f32>(1.0) + u.gain.xyz * max(raw - u.sky.xyz, vec3<f32>(0.0));
        let t = sum / (n * n) * n / damp;
        let t2 = t * t / va;
        let uu = min((t2.x + t2.y + t2.z) / 3.0, 1.0);
        let u4 = uu * uu * uu * uu;
        q = vec3<f32>(1.0) + u4 * u4 * uu * (10.0 - 9.0 * uu) * (d.xyz - est) / est;
    }
    if (d.w > 0.5) { q = vec3<f32>(1.0); }
    o[i] = vec4<f32>(q, 0.0);
}

fn unit(x: i32, y: i32) -> array<vec3<f32>, 2> {
    let p = at(x, y).xyz;
    let gx = at(x + 1, y).xyz - p;
    let gy = at(x, y + 1).xyz - p;
    let n = inverseSqrt(gx * gx + gy * gy + vec3<f32>(1e-6));
    return array<vec3<f32>, 2>(gx * n, gy * n);
}

// a = the estimate, b = the ratio -> o = the new picture, o2 = its change.
@compute @workgroup_size(16, 16)
fn update(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= u.w || id.y >= u.h) { return; }
    let side = 2 * u.r + 1;
    var s = vec3<f32>(0.0);
    for (var ky = 0; ky < side; ky++) {
        for (var kx = 0; kx < side; kx++) {
            s += k[u32(ky * side + kx)].xyz * bt(i32(id.x) + kx - u.r, i32(id.y) + ky - u.r).xyz;
        }
    }
    let x = i32(id.x);
    let y = i32(id.y);
    let i = id.y * u.w + id.x;
    let est = a[i].xyz;
    var div = vec3<f32>(1.0);
    if (u.tv > 0.0) {
        let here = unit(x, y);
        let left = unit(x - 1, y);
        let up = unit(x, y - 1);
        div = max(vec3<f32>(1.0) - u.tv * (here[0] - left[0] + here[1] - up[1]), vec3<f32>(0.5));
    }
    let v = max(est * s / div, vec3<f32>(u.eps));
    o[i] = vec4<f32>(v, 0.0);
    o2[i] = vec4<f32>(v - est, 0.0);
}

// a = this change, b = the last change -> o[2y] = the row's sum of their product, o[2y+1] = of the last squared.
@compute @workgroup_size(1, 64)
fn rows(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.y >= u.h) { return; }
    var num = vec3<f32>(0.0);
    var den = vec3<f32>(0.0);
    for (var x = 0u; x < u.w; x++) {
        let g = a[id.y * u.w + x].xyz;
        let p = b[id.y * u.w + x].xyz;
        num += g * p;
        den += p * p;
    }
    o[2u * id.y] = vec4<f32>(num, 0.0);
    o[2u * id.y + 1u] = vec4<f32>(den, 0.0);
}

// a = the row sums -> o[0] = how far to step on (0 in the first rounds).
@compute @workgroup_size(1)
fn step_size() {
    var num = vec3<f32>(0.0);
    var den = vec3<f32>(0.0);
    for (var y = 0u; y < u.h; y++) {
        num += a[2u * y].xyz;
        den += a[2u * y + 1u].xyz;
    }
    var al = clamp(num / max(den, vec3<f32>(1e-30)), vec3<f32>(0.0), vec3<f32>(0.95));
    if (u.first == 1u) { al = vec3<f32>(0.0); }
    o[0] = vec4<f32>(al, 0.0);
}

// a = the new picture, b = the one before, c[0] = the step -> o = the next estimate.
@compute @workgroup_size(16, 16)
fn predict(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= u.w || id.y >= u.h) { return; }
    let i = id.y * u.w + id.x;
    let v = a[i].xyz;
    o[i] = vec4<f32>(max(v + c[0].xyz * (v - b[i].xyz), vec3<f32>(u.eps)), 0.0);
}
"#;

    struct Engine {
        device: wgpu::Device,
        queue: wgpu::Queue,
        layout: wgpu::BindGroupLayout,
        pipes: [wgpu::ComputePipeline; 6],
        name: String,
    }

    static ENGINE: Mutex<Option<Result<std::sync::Arc<Engine>, String>>> = Mutex::new(None);

    fn start() -> Result<Engine, String> {
        let mut found = Err("no usable GPU".to_string());
        let order: Vec<wgpu::Backends> = if cfg!(windows) { vec![wgpu::Backends::VULKAN, wgpu::Backends::DX12] } else { vec![wgpu::Backends::PRIMARY] };
        for backends in order {
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor { backends, ..wgpu::InstanceDescriptor::new_without_display_handle() });
            match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() })) {
                Ok(a) if a.get_info().device_type == wgpu::DeviceType::Cpu => found = Err(format!("no usable GPU (only {}, a software one)", a.get_info().name)),
                Ok(a) => {
                    found = Ok(a);
                    break;
                }
                Err(e) => found = Err(format!("no usable GPU ({e})")),
            }
        }
        let adapter = found?;
        let info = adapter.get_info();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor { label: Some("RapidOne deblur"), required_limits: wgpu::Limits::default(), ..Default::default() }))
            .map_err(|e| format!("the GPU wouldn't start ({e})"))?;
        let buf = |binding: u32, ty: wgpu::BufferBindingType| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let ro = wgpu::BufferBindingType::Storage { read_only: true };
        let rw = wgpu::BufferBindingType::Storage { read_only: false };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("deblur"),
            entries: &[buf(0, wgpu::BufferBindingType::Uniform), buf(1, ro), buf(2, ro), buf(3, ro), buf(4, ro), buf(5, rw), buf(6, rw)],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("deblur"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("deblur"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipe = |entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pl),
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let pipes = [pipe("ratio"), pipe("update"), pipe("rows"), pipe("step_size"), pipe("predict"), pipe("model")];
        Ok(Engine { device, queue, layout, pipes, name: format!("{} ({:?})", info.name, info.backend) })
    }

    fn engine() -> Result<std::sync::Arc<Engine>, String> {
        let mut g = ENGINE.lock().map_err(|e| e.to_string())?;
        if g.is_none() {
            *g = Some(start().map(std::sync::Arc::new));
        }
        g.as_ref().unwrap().clone()
    }

    /// The GPU's name, if deblur can run on one.
    pub fn name() -> Result<String, String> {
        engine().map(|e| e.name.clone())
    }

    /// The engine let go (after an error: the next run starts afresh).
    pub fn reset() {
        if let Ok(mut g) = ENGINE.lock() {
            *g = None;
        }
    }

    /// Richardson-Lucy on one tile, on the GPU: the same steps as `run_tile_cpu`.
    pub fn run_tile(t: &Tile, s: &Settings) -> Result<[Vec<f32>; 3], String> {
        use wgpu::util::DeviceExt;
        let e = engine()?;
        let scope = e.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let n = t.w * t.h;
        let r = t.kernel.iter().map(|k| k.r).max().unwrap_or(1);
        let side = 2 * r + 1;
        // The three colours' kernels in one, each centred in the largest's square.
        let mut kern = vec![0f32; side * side * 4];
        for (c, k) in t.kernel.iter().enumerate() {
            let ks = 2 * k.r + 1;
            let off = r - k.r;
            for y in 0..ks {
                for x in 0..ks {
                    kern[((y + off) * side + x + off) * 4 + c] = k.v[y * ks + x];
                }
            }
        }
        let mut data = vec![0f32; n * 4];
        for i in 0..n {
            for c in 0..3 {
                data[i * 4 + c] = t.data[c][i];
            }
            data[i * 4 + 3] = if t.skip[i] { 1.0 } else { 0.0 };
        }
        let st = wgpu::BufferUsages::STORAGE;
        let init = |label: &str, v: &[f32], usage: wgpu::BufferUsages| e.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents: bytemuck::cast_slice(v), usage });
        let blank = |label: &str, len: usize, usage: wgpu::BufferUsages| e.device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: (len * 16) as u64, usage, mapped_at_creation: false });
        let d = init("stack", &data, st);
        let kb = init("kernel", &kern, st);
        // The estimate starts as the stack; "before" too.
        let rgb: Vec<f32> = data.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2], 0.0]).collect();
        let mut y = init("estimate", &rgb, st);
        let mut y_next = blank("estimate 2", n, st);
        let mut x_prev = init("before", &rgb, st | wgpu::BufferUsages::COPY_SRC);
        let mut x_new = blank("new", n, st | wgpu::BufferUsages::COPY_SRC);
        let mut g_prev = blank("last change", n, st);
        let mut g_new = blank("change", n, st);
        let ratio = blank("ratio", n, st);
        let blurred = blank("blurred", n, st);
        let rows = blank("rows", t.h * 2, st);
        let step = blank("step", 1, st);
        let spare: Vec<wgpu::Buffer> = (0..4).map(|_| blank("spare", 1, st)).collect();
        let uniform = |first: bool| {
            let mut w: Vec<u8> = Vec::with_capacity(64);
            w.extend_from_slice(bytemuck::bytes_of(&(t.w as u32)));
            w.extend_from_slice(bytemuck::bytes_of(&(t.h as u32)));
            w.extend_from_slice(bytemuck::bytes_of(&(r as i32)));
            w.extend_from_slice(bytemuck::bytes_of(&(first as u32)));
            w.extend_from_slice(bytemuck::bytes_of(&s.tv));
            w.extend_from_slice(bytemuck::bytes_of(&EPS));
            w.extend_from_slice(bytemuck::bytes_of(&s.damp));
            w.extend_from_slice(bytemuck::bytes_of(&(s.damp_box as i32)));
            w.extend_from_slice(bytemuck::cast_slice(&[t.sky[0], t.sky[1], t.sky[2], 0.0, t.gain[0], t.gain[1], t.gain[2], 0.0]));
            e.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("u"), contents: &w, usage: wgpu::BufferUsages::UNIFORM })
        };
        let (u_first, u_later) = (uniform(true), uniform(false));
        let run = |cp: &mut wgpu::ComputePass, pipe: usize, u: &wgpu::Buffer, ins: [Option<&wgpu::Buffer>; 3], k: Option<&wgpu::Buffer>, outs: [Option<&wgpu::Buffer>; 2], groups: (u32, u32)| {
            fn pick_buf<'a>(b: Option<&'a wgpu::Buffer>, spare: &'a wgpu::Buffer) -> wgpu::BindingResource<'a> {
                b.unwrap_or(spare).as_entire_binding()
            }
            let pick = |b, i: usize| pick_buf(b, &spare[i]);
            let group = e.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &e.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: u.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: ins[0].unwrap().as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: pick(ins[1], 0) },
                    wgpu::BindGroupEntry { binding: 3, resource: pick(ins[2], 1) },
                    wgpu::BindGroupEntry { binding: 4, resource: pick(k, 2) },
                    wgpu::BindGroupEntry { binding: 5, resource: outs[0].unwrap().as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 6, resource: pick(outs[1], 3) },
                ],
            });
            cp.set_pipeline(&e.pipes[pipe]);
            cp.set_bind_group(0, &group, &[]);
            cp.dispatch_workgroups(groups.0, groups.1, 1);
        };
        let grid = ((t.w as u32).div_ceil(16), (t.h as u32).div_ceil(16));
        for it in 0..s.iterations {
            let mut enc = e.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("deblur") });
            {
                let u = if it == 0 { &u_first } else { &u_later };
                let mut cp = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("deblur"), timestamp_writes: None });
                run(&mut cp, 5, u, [Some(&y), None, None], Some(&kb), [Some(&blurred), None], grid);
                run(&mut cp, 0, u, [Some(&blurred), Some(&d), None], None, [Some(&ratio), None], grid);
                run(&mut cp, 1, u, [Some(&y), Some(&ratio), None], Some(&kb), [Some(&x_new), Some(&g_new)], grid);
                run(&mut cp, 2, u, [Some(&g_new), Some(&g_prev), None], None, [Some(&rows), None], (1, (t.h as u32).div_ceil(64)));
                run(&mut cp, 3, u, [Some(&rows), None, None], None, [Some(&step), None], (1, 1));
                run(&mut cp, 4, u, [Some(&x_new), Some(&x_prev), Some(&step)], None, [Some(&y_next), None], grid);
            }
            e.queue.submit([enc.finish()]);
            std::mem::swap(&mut y, &mut y_next);
            std::mem::swap(&mut x_prev, &mut x_new);
            std::mem::swap(&mut g_prev, &mut g_new);
        }
        // The last new picture (now "before").
        let read = e.device.create_buffer(&wgpu::BufferDescriptor { label: Some("read"), size: (n * 16) as u64, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let mut enc = e.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("deblur read") });
        enc.copy_buffer_to_buffer(&x_prev, 0, &read, 0, (n * 16) as u64);
        e.queue.submit([enc.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        e.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| format!("GPU wait failed: {e}"))?;
        rx.recv().map_err(|_| "GPU readback never came".to_string())?.map_err(|e| format!("GPU readback failed: {e}"))?;
        if let Some(err) = pollster::block_on(scope.pop()) {
            return Err(format!("GPU error: {err}"));
        }
        let bytes = read.slice(..).get_mapped_range().map_err(|e| format!("GPU readback failed: {e}"))?;
        let all: &[f32] = bytemuck::cast_slice(&bytes[..]);
        let out: [Vec<f32>; 3] = std::array::from_fn(|c| all.chunks_exact(4).map(|p| p[c]).collect());
        Ok(out)
    }
}

pub use gpu::name as gpu_name;

// ---------------------------------------------------------------------------------------------
// The stars, one by one
// ---------------------------------------------------------------------------------------------

/// A star measured against the local star image: where it is and its total light per colour.
#[derive(Debug, Clone)]
pub struct Placed {
    pub x: f32,
    pub y: f32,
    pub light: [f32; 3],
    /// Each colour's own centre, from the star's (the air spreads a star into a tiny spectrum, more or less
    /// with the star's colour): px.
    shift: [(f32, f32); 3],
    /// How much longer (over 1) or shorter each colour of this star is along the stars' long axis than the
    /// local star image (a red star's red is drawn out more than a white star's).
    stretch: [f32; 3],
    /// For a bright star: what the star image didn't explain of it (no two stars are quite alike), so
    /// it's squeezed along with the star and never left behind as marks.
    own: Option<Own>,
}

/// A bright star's own leftover light: a square of side 2r+1 about pixel (cx, cy), per colour.
#[derive(Debug, Clone)]
struct Own {
    r: i32,
    cx: i32,
    cy: i32,
    v: [Vec<f32>; 3],
}

impl Own {
    /// At (dx, dy) px from the square's middle pixel (Catmull-Rom; nothing outside).
    fn eval(&self, c: usize, dx: f32, dy: f32) -> f32 {
        let side = 2 * self.r + 1;
        let (fx, fy) = (dx + self.r as f32, dy + self.r as f32);
        let (x0, y0) = (fx.floor(), fy.floor());
        if x0 < -1.0 || y0 < -1.0 || x0 > side as f32 || y0 > side as f32 {
            return 0.0;
        }
        let w = |t: f32| [((-t + 2.0) * t - 1.0) * t / 2.0, ((3.0 * t - 5.0) * t * t + 2.0) / 2.0, ((-3.0 * t + 4.0) * t + 1.0) * t / 2.0, (t - 1.0) * t * t / 2.0];
        let (wx, wy) = (w(fx - x0), w(fy - y0));
        let mut sum = 0f32;
        for j in 0..4 {
            let yy = y0 as i32 + j as i32 - 1;
            if yy < 0 || yy >= side {
                continue;
            }
            for i in 0..4 {
                let xx = x0 as i32 + i as i32 - 1;
                if xx >= 0 && xx < side {
                    sum += wy[j] * wx[i] * self.v[c][(yy * side + xx) as usize];
                }
            }
        }
        sum
    }
}

/// The star images at the places they're asked for, mixed from the map's cells once per 64 px block.
pub struct Images {
    blocks: std::collections::HashMap<(usize, usize), Local>,
}

/// The star images of one block (red, green, blue, luminance), the stars' long axis there (its sine and
/// cosine), and each image's full width at half height along and across that axis, px.
#[derive(Debug, Clone)]
pub struct Local {
    e: [Epsf; 4],
    /// The stars' skirt past the star images' reach (`PsfMap::tail`), per colour.
    tail: [Vec<f32>; 3],
    axis: (f32, f32),
    widths: [(f32, f32); 4],
    /// Each image's half-widths along and across the axis at 1/2, 1/4, ... 1/1024 of its peak, px: a
    /// star's bright middle is more stretched than its faint outskirts.
    levels: [Vec<(f32, f32)>; 4],
}

impl Local {
    /// The skirt of colour `c` at `d` px from the star, for a star of light 1: nothing inside the star
    /// image's full strength, all of it past the image's reach, taking over as the image fades.
    fn skirt(&self, c: usize, d: f32) -> f32 {
        let t = &self.tail[c];
        if t.is_empty() || d >= (t.len() - 1) as f32 {
            return 0.0;
        }
        let keep = 1.0 - image_fade(d, self.e[c].r as f32);
        if keep <= 0.0 {
            return 0.0;
        }
        let (i, f) = (d.floor() as usize, d - d.floor());
        keep * (t[i] * (1.0 - f) + t[i + 1] * f)
    }
    /// How far out a star of colour `c` and light `light` stands over `level` (its skirt), px; 0 with no skirt.
    fn skirt_reach(&self, c: usize, light: f32, level: f32) -> f32 {
        let t = &self.tail[c];
        let from = (0.8 * self.e[c].r as f32) as usize;
        (from..t.len()).rev().find(|&d| light * t[d] > level).map(|d| d as f32 + 1.0).unwrap_or(0.0)
    }
}

/// A star image's full width at half height along the direction (cs, sn), px.
fn width_along(e: &Epsf, cs: f32, sn: f32) -> f32 {
    let top = e.eval(0.0, 0.0);
    let mut total = 0f32;
    for sign in [-1f32, 1.0] {
        let mut d = 0f32;
        let mut last = top;
        loop {
            d += 0.05;
            let v = e.eval(sign * d * cs, sign * d * sn);
            if v <= 0.5 * top {
                total += d - 0.05 * (0.5 * top - v) / (last - v).max(1e-12);
                break;
            }
            if d > e.r as f32 {
                total += d;
                break;
            }
            last = v;
        }
    }
    total
}

const BLOCK: usize = 64;

impl Images {
    fn new() -> Images {
        Images { blocks: Default::default() }
    }
    fn key(x: f32, y: f32) -> (usize, usize) {
        ((x.max(0.0) as usize) / BLOCK, (y.max(0.0) as usize) / BLOCK)
    }
    fn make(&mut self, psf: &PsfMap, x: f32, y: f32) {
        let k = Self::key(x, y);
        self.blocks.entry(k).or_insert_with(|| {
            let (cx, cy) = ((k.0 * BLOCK + BLOCK / 2) as f32, (k.1 * BLOCK + BLOCK / 2) as f32);
            let e: [Epsf; 4] = std::array::from_fn(|c| psf.image(cx, cy, c));
            let (sn, cs) = psf.at(cx, cy, 3).theta.sin_cos();
            let widths = std::array::from_fn(|c| (width_along(&e[c], cs, sn), width_along(&e[c], -sn, cs)));
            let levels = std::array::from_fn(|c| {
                let e: &Epsf = &e[c];
                let top = e.eval(0.0, 0.0);
                let mut v: Vec<(f32, f32)> = Vec::new();
                for j in 1..=10 {
                    let lv = top * 0.5f32.powi(j);
                    let hw = |dx: f32, dy: f32| -> f32 {
                        let mut d = 0f32;
                        while d < e.r as f32 && (e.eval(d * dx, d * dy) + e.eval(-d * dx, -d * dy)) / 2.0 > lv {
                            d += 0.05;
                        }
                        d
                    };
                    let (a, b) = (hw(cs, sn), hw(-sn, cs));
                    // Stops where the image runs out, or stops widening (its own grain).
                    if a >= e.r as f32 - 0.1 || b >= e.r as f32 - 0.1 || v.last().is_some_and(|l| a <= l.0 || b <= l.1) {
                        break;
                    }
                    v.push((a, b));
                }
                v
            });
            Local { e, tail: psf.tails(), axis: (sn, cs), widths, levels }
        });
    }
    fn at(&self, x: f32, y: f32) -> &Local {
        &self.blocks[&Self::key(x, y)]
    }
}

/// How far from a star (its peak `peak` noise units high) its image stays above `level` noise units: px,
/// from 2 up to `reach`.
fn star_radius(m: &Moffat, peak: f32, level: f32, reach: f32) -> f32 {
    let k = 2.0 * (2f32.powf(1.0 / m.beta) - 1.0).sqrt();
    let r = m.fa / k * ((peak / level).max(1.0).powf(1.0 / m.beta) - 1.0).max(0.0).sqrt();
    r.clamp(2.0, reach.max(2.0))
}

/// A soft disc (1 inside `r`, gone 3 px further out) into `mask`, keeping the larger value.
fn disc(mask: &mut [f32], w: usize, h: usize, x: f32, y: f32, r: f32) {
    let r1 = r + 3.0;
    let (x0, x1) = ((x - r1).floor().max(0.0) as usize, ((x + r1).ceil().max(0.0) as usize).min(w - 1));
    let (y0, y1) = ((y - r1).floor().max(0.0) as usize, ((y + r1).ceil().max(0.0) as usize).min(h - 1));
    for py in y0..=y1 {
        for px in x0..=x1 {
            let d = ((px as f32 - x).powi(2) + (py as f32 - y).powi(2)).sqrt();
            let v = ((r1 - d) / 3.0).clamp(0.0, 1.0);
            let o = &mut mask[py * w + px];
            *o = o.max(v);
        }
    }
}

/// The best height and sky for a star image centred at (x0, y0) against `vals` (pixels `px`): their
/// values and the squared misfit.
fn height_and_sky(e: &Epsf, px: &[(i32, i32)], vals: &[f32], x0: f32, y0: f32) -> (f32, f32, f32) {
    let (mut see, mut se, mut sev, mut sv) = (0f64, 0f64, 0f64, 0f64);
    let n = px.len() as f64;
    let model: Vec<f32> = px.iter().map(|&(x, y)| e.eval(x as f32 - x0, y as f32 - y0)).collect();
    for (m, v) in model.iter().zip(vals) {
        see += (*m as f64).powi(2);
        se += *m as f64;
        sev += *m as f64 * *v as f64;
        sv += *v as f64;
    }
    let det = see * n - se * se;
    if det.abs() < 1e-20 {
        return (0.0, (sv / n) as f32, f32::MAX);
    }
    let a = (sev * n - se * sv) / det;
    let b = (see * sv - se * sev) / det;
    let miss: f64 = model.iter().zip(vals).map(|(m, v)| (a * *m as f64 + b - *v as f64).powi(2)).sum();
    (a as f32, b as f32, miss as f32)
}

/// How far a bright star's glow really reaches (px, up to 90): ring by ring outwards on the picture's
/// luminance, to where the rings stop falling by a noise's worth over the next dozen.
fn glow_radius(rest: &[Vec<f32>; 3], w: usize, h: usize, x: f32, y: f32, noise_l: f32) -> f32 {
    let (cx, cy) = (x.round() as i32, y.round() as i32);
    const OUT: i32 = 102;
    let mut bins: Vec<Vec<f32>> = vec![Vec::new(); OUT as usize + 1];
    for yy in (cy - OUT).max(0)..=(cy + OUT).min(h as i32 - 1) {
        for xx in (cx - OUT).max(0)..=(cx + OUT).min(w as i32 - 1) {
            let d = (((xx - cx).pow(2) + (yy - cy).pow(2)) as f32).sqrt().round() as usize;
            if d <= OUT as usize {
                let i = yy as usize * w + xx as usize;
                bins[d].push((rest[0][i] + rest[1][i] + rest[2][i]) / 3.0);
            }
        }
    }
    let mids: Vec<f32> = bins.iter_mut().map(|b| median(b)).collect();
    for d in 3..90usize {
        let mut ahead: Vec<f32> = mids[d + 6..=d + 12].to_vec();
        if mids[d] - median(&mut ahead) < 1.0 * noise_l {
            return d as f32;
        }
    }
    90.0
}

/// Measures every star it can against the local star image, brightest first, taking each off `rest` (the
/// picture's three planes) as it goes, so `rest` ends as the picture without those stars. Also returns
/// the "leave alone" mask (0..1): saturated stars, bright stars that fit no star image, and the bright
/// middles of the ones taken off (where what little is left of them would be sharpened into rings).
pub fn place_stars(stars: &[Star], psf: &PsfMap, images: &mut Images, rest: &mut [Vec<f32>; 3], w: usize, h: usize, noise: [f32; 3], top: [f32; 3]) -> (Vec<Placed>, Vec<f32>) {
    let noise_l = (noise[0].powi(2) + noise[1].powi(2) + noise[2].powi(2)).sqrt() / 3.0;
    let reach = psf.reach() as f32;
    let mut alone = vec![0f32; w * h];
    // The stars left as they are: where, and how bright.
    let mut left_alone: Vec<(f32, f32, f32, f32)> = Vec::new();
    let mut placed = Vec::new();
    let mut bright: Vec<(usize, f32, Moffat, f32, [f32; 3])> = Vec::new();
    let mut order: Vec<usize> = (0..stars.len()).collect();
    order.sort_by(|&a, &b| stars[b].amp.total_cmp(&stars[a].amp));
    for i in order {
        let s = &stars[i];
        let shape = psf.at(s.x, s.y, 3);
        // Saturated, or over half way there (a sensor stops answering in proportion well before its
        // ceiling, so no star image fits): left as it is.
        let (ix, iy) = ((s.x.round() as usize).clamp(1, w - 2), (s.y.round() as usize).clamp(1, h - 2));
        let near_top = (0..3).any(|c| (0..9).any(|k| rest[c][(iy + k / 3 - 1) * w + ix + k % 3 - 1] >= 0.5 * top[c]));
        if s.saturated || near_top {
            disc(&mut alone, w, h, s.x, s.y, 1.3 * glow_radius(rest, w, h, s.x, s.y, noise_l).max(1.5 * s.width) + 3.0);
            left_alone.push((s.x, s.y, s.amp, s.width));
            continue;
        }
        if s.amp < 5.0 * noise_l {
            continue;
        }
        // At the very edge of the frame (part of the star off it): left as it is.
        let margin = reach + 6.0;
        if s.x < margin || s.y < margin || s.x >= w as f32 - margin || s.y >= h as f32 - margin {
            if s.amp > 20.0 * noise_l {
                disc(&mut alone, w, h, s.x, s.y, 1.3 * glow_radius(rest, w, h, s.x, s.y, noise_l) + 3.0);
                left_alone.push((s.x, s.y, s.amp, s.width));
            }
            continue;
        }
        // On the footprint of a star that's left alone (a saturated one's glow): left alone too, nothing
        // measured against that slope would be right.
        if alone[iy * w + ix] > 0.3 {
            // (And kept out of the nebula's sharpening itself, which would dig a moat round it.)
            if s.amp > 20.0 * noise_l {
                disc(&mut alone, w, h, s.x, s.y, 1.3 * glow_radius(rest, w, h, s.x, s.y, noise_l) + 3.0);
                left_alone.push((s.x, s.y, s.amp, s.width));
            }
            continue;
        }
        images.make(psf, s.x, s.y);
        let e = images.at(s.x, s.y).e.clone();
        let (sx, sy) = s.fit.map(|f| (f[3].x, f[3].y)).unwrap_or((s.x, s.y));
        let rs = ((1.2 * shape.fa).ceil() as i32 + 1).clamp(3, reach as i32);
        let (cx, cy) = (sx.round() as i32, sy.round() as i32);
        if cx - rs < 0 || cy - rs < 0 || cx + rs >= w as i32 || cy + rs >= h as i32 {
            continue;
        }
        let px: Vec<(i32, i32)> = (cy - rs..=cy + rs).flat_map(|y| (cx - rs..=cx + rs).map(move |x| (x, y))).filter(|&(x, y)| (x - cx).pow(2) + (y - cy).pow(2) <= rs * rs).collect();
        let lum: Vec<f32> = px.iter().map(|&(x, y)| (rest[0][y as usize * w + x as usize] + rest[1][y as usize * w + x as usize] + rest[2][y as usize * w + x as usize]) / 3.0).collect();
        // Its centre: a search in ever finer steps for the least misfit.
        let (mut bx, mut by) = (sx, sy);
        let mut best = height_and_sky(&e[3], &px, &lum, bx, by);
        for step in [0.4f32, 0.15, 0.05, 0.02] {
            for _ in 0..4 {
                let mut moved = false;
                for (dx, dy) in [(-1.0f32, 0.0f32), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                    let (tx, ty) = (bx + dx * step, by + dy * step);
                    if (tx - sx).abs() > 1.5 || (ty - sy).abs() > 1.5 {
                        continue;
                    }
                    let t = height_and_sky(&e[3], &px, &lum, tx, ty);
                    if t.2 < best.2 {
                        (bx, by, best, moved) = (tx, ty, t, true);
                    }
                }
                if !moved {
                    break;
                }
            }
        }
        let peak = best.0 * e[3].eval(0.0, 0.0);
        let rms = (best.2 / px.len() as f32).sqrt();
        if !(best.0 > 0.0 && peak >= 4.0 * noise_l && rms <= (2.5 * noise_l).max(0.1 * peak)) {
            if s.amp > 20.0 * noise_l {
                disc(&mut alone, w, h, s.x, s.y, 1.3 * glow_radius(rest, w, h, s.x, s.y, noise_l) + 3.0);
                left_alone.push((s.x, s.y, s.amp, s.width));
            }
            continue;
        }
        let mut light = [0f32; 3];
        let mut sky = [0f32; 3];
        // The sky under it, per colour: the middle value of a ring just past where the star sinks into the
        // noise (a sky fitted along with the height comes out wrong whenever this star is a touch sharper
        // or softer than its neighbours). Then its light against that sky.
        // (Past the star's skirt too, as measured for this frame's stars.)
        let r_in = (star_radius(&shape, peak / noise_l, 0.5, 40.0) + 1.0).max(images.at(s.x, s.y).skirt_reach(1, best.0, 0.5 * noise_l));
        let (rcx, rcy) = (bx.round() as i32, by.round() as i32);
        let reach_px = (r_in + 4.0).ceil() as i32;
        let mut ring: Vec<usize> = Vec::new();
        for yy in (rcy - reach_px).max(0)..=(rcy + reach_px).min(h as i32 - 1) {
            for xx in (rcx - reach_px).max(0)..=(rcx + reach_px).min(w as i32 - 1) {
                let d = (((xx - rcx).pow(2) + (yy - rcy).pow(2)) as f32).sqrt();
                if d >= r_in && d <= r_in + 4.0 {
                    ring.push(yy as usize * w + xx as usize);
                }
            }
        }
        let mut shift = [(0f32, 0f32); 3];
        let mut stretch = [1f32; 3];
        for c in 0..3 {
            let mut vals: Vec<f32> = ring.iter().map(|&i| rest[c][i]).collect();
            let pix: Vec<f32> = px.iter().map(|&(x, y)| rest[c][y as usize * w + x as usize]).collect();
            sky[c] = if vals.len() >= 12 { median(&mut vals) } else { height_and_sky(&e[c], &px, &pix, bx, by).1 };
            // Its light against that sky, with the star image centred at (x0, y0): the light and the misfit.
            let (asn, acs) = shape.theta.sin_cos();
            let against = |x0: f32, y0: f32, q: f32| -> (f32, f64) {
                let (mut num, mut den) = (0f64, 0f64);
                let m: Vec<f32> = px
                    .iter()
                    .map(|&(x, y)| {
                        let (dx, dy) = (x as f32 - x0, y as f32 - y0);
                        let (u, v) = ((acs * dx + asn * dy) / q, -asn * dx + acs * dy);
                        e[c].eval(acs * u - asn * v, asn * u + acs * v) / q
                    })
                    .collect();
                for (mv, v) in m.iter().zip(&pix) {
                    num += *mv as f64 * (*v - sky[c]) as f64;
                    den += (*mv as f64).powi(2);
                }
                let a = if den > 0.0 { (num / den).max(0.0) } else { 0.0 };
                let miss: f64 = m.iter().zip(&pix).map(|(mv, v)| (a * *mv as f64 - (*v - sky[c]) as f64).powi(2)).sum();
                (a as f32, miss)
            };
            let mut best_c = against(bx, by, 1.0);
            let mut q_c = 1f32;
            // A star bright enough in this colour to tell: its own centre, within 0.6 px of the star's.
            if best_c.0 * e[c].eval(0.0, 0.0) > 20.0 * noise[c] {
                let (mut ox, mut oy) = (0f32, 0f32);
                for step in [0.2f32, 0.07, 0.025] {
                    for _ in 0..4 {
                        let mut moved = false;
                        for (dx, dy) in [(-1.0f32, 0.0f32), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                            let (tx, ty) = (ox + dx * step, oy + dy * step);
                            if tx.abs() > 0.6 || ty.abs() > 0.6 {
                                continue;
                            }
                            let t = against(bx + tx, by + ty, 1.0);
                            if t.1 < best_c.1 {
                                (ox, oy, best_c, moved) = (tx, ty, t, true);
                            }
                        }
                        if !moved {
                            break;
                        }
                    }
                }
                shift[c] = (ox, oy);
                // And its own length along the stars' long axis, between three quarters and half as long again.
                for step in [0.08f32, 0.03, 0.01] {
                    for _ in 0..4 {
                        let mut moved = false;
                        for dir in [-1f32, 1.0] {
                            let tq = q_c + dir * step;
                            if !(0.75..=1.5).contains(&tq) {
                                continue;
                            }
                            let t = against(bx + ox, by + oy, tq);
                            if t.1 < best_c.1 {
                                (q_c, best_c, moved) = (tq, t, true);
                            }
                        }
                        if !moved {
                            break;
                        }
                    }
                }
            }
            stretch[c] = q_c;
            light[c] = best_c.0;
        }
        let star = Placed { x: bx, y: by, light, shift, stretch, own: None };
        // Do no harm: if taking this star image off would dig holes (over a twentieth of the star's light
        // gone below the sky by more than the noise explains), or would miss over 6% of the light in the star's
        // middle one way or the other (stars at the very edge of the frame, lopsided there), the star image
        // doesn't fit this star: left as it is.
        images.make(psf, bx, by);
        let mut holes = 0f64;
        let mut total = 0f64;
        stamp(&star, images.at(bx, by), 0.0, 2.0, noise, [f32::MAX; 3], w, h, &mut |c, i, v| {
            total += v as f64;
            holes += ((sky[c] - (rest[c][i] - v)) - 3.0 * noise[c]).max(0.0) as f64;
        });
        // (Both ways, in the star's middle: what would be left standing as well as what would be dug out.)
        let (mut core_miss, mut core_light) = (0f64, 0f64);
        {
            let at = images.at(bx, by);
            let (asn, acs) = at.axis;
            for &(x, y) in &px {
                for c in 0..3 {
                    let (mx, my) = (x as f32 - bx - shift[c].0, y as f32 - by - shift[c].1);
                    let (mu, mv) = ((acs * mx + asn * my) / stretch[c], -asn * mx + acs * my);
                    let m = light[c] / stretch[c] * at.e[c].eval(acs * mu - asn * mv, asn * mu + acs * mv);
                    core_light += m as f64;
                    core_miss += ((rest[c][y as usize * w + x as usize] - m - sky[c]).abs() - 3.0 * noise[c]).max(0.0) as f64;
                }
            }
        }
        // (Half that much within 64 px of the frame's edge, where stars are at their most lopsided.)
        let near_edge = bx < 64.0 || by < 64.0 || bx >= w as f32 - 64.0 || by >= h as f32 - 64.0;
        if holes > 0.05 * total || core_miss > if near_edge { 0.03 } else { 0.06 } * core_light {
            if s.amp > 20.0 * noise_l {
                disc(&mut alone, w, h, s.x, s.y, 1.3 * glow_radius(rest, w, h, s.x, s.y, noise_l) + 3.0);
                left_alone.push((s.x, s.y, s.amp, s.width));
            }
            continue;
        }
        // Taken off with the star image of the block its centre came out in (what `mix` draws it back with).
        stamp(&star, images.at(bx, by), 0.0, 2.0, noise, [f32::MAX; 3], w, h, &mut |c, i, v| rest[c][i] -= v);
        bright.push((placed.len(), peak, shape, s.amp, sky));
        placed.push(star);
        if peak > 30.0 * noise_l {
            disc(&mut alone, w, h, bx, by, star_radius(&shape, peak / noise_l, 30.0, reach));
        }
    }
    // Second round, with every measured star's image (and skirt) now off the picture, so no neighbour's
    // light is mistaken for a star's own: what a bright star's image didn't explain of it, where that image
    // stands well over the noise, is kept with the star (and squeezed with it) instead of left behind as marks.
    let mut dropped = vec![false; placed.len()];
    for (at, peak, shape, amp, sky) in bright {
        if peak <= 40.0 * noise_l {
            continue;
        }
        let star = placed[at].clone();
        let (ocx, ocy) = (star.x.round() as i32, star.y.round() as i32);
        let local = images.at(star.x, star.y);
        let (img, axis) = (&local.e, local.axis);
        let end = (star_radius(&shape, peak / noise_l, 1.0, reach).max(local.skirt_reach(1, star.light[1], noise[1])).ceil() as i32 + 2).min(FAR as i32);
        let r = end + 1;
        if ocx - r < 0 || ocy - r < 0 || ocx + r >= w as i32 || ocy + r >= h as i32 {
            continue;
        }
        // Blended with a star that was left as it is and is no small thing beside this one (a twentieth
        // as bright or more, its middle reaching into this star's own, out to where this star's image stands
        // three times over the noise): the step below would take that neighbour's light along and squeeze it inwards. This
        // star goes back too, and the group stays as it was.
        let core = star_radius(&shape, peak / noise_l, 3.0, reach);
        if left_alone.iter().any(|o| o.2 >= BLEND * amp && ((o.0 - star.x).powi(2) + (o.1 - star.y).powi(2)).sqrt() <= core + 1.5 * o.3 + 1.0) {
            stamp(&star, images.at(star.x, star.y), 0.0, 2.0, noise, [f32::MAX; 3], w, h, &mut |c, i, v| rest[c][i] += v);
            disc(&mut alone, w, h, star.x, star.y, 1.3 * glow_radius(rest, w, h, star.x, star.y, noise_l) + 3.0);
            left_alone.push((star.x, star.y, amp, shape.fa));
            dropped[at] = true;
            continue;
        }
        let side = (2 * r + 1) as usize;
        let v: [Vec<f32>; 3] = std::array::from_fn(|c| {
            let mut o = vec![0f32; side * side];
            for yy in 0..side {
                for xx in 0..side {
                    let (gx, gy) = (ocx - r + xx as i32, ocy - r + yy as i32);
                    let d = (((gx - ocx).pow(2) + (gy - ocy).pow(2)) as f32).sqrt();
                    if d > end as f32 {
                        continue;
                    }
                    let model = {
                        let (mx, my) = (gx as f32 - star.x - star.shift[c].0, gy as f32 - star.y - star.shift[c].1);
                        let (mu, mv) = ((axis.1 * mx + axis.0 * my) / star.stretch[c], -axis.0 * mx + axis.1 * my);
                        star.light[c] / star.stretch[c] * img[c].eval(axis.1 * mu - axis.0 * mv, axis.0 * mu + axis.1 * mv) + star.light[c] * local.skirt(c, (mx * mx + my * my).sqrt())
                    };
                    // All of it where the star stands three times over the noise, none where it has sunk
                    // into it; faded out over the last three pixels (no edge to squeeze into a ring).
                    let share = (model / (3.0 * noise[c])).clamp(0.0, 1.0) * ((end as f32 - d) / 3.0).clamp(0.0, 1.0);
                    let i = gy as usize * w + gx as usize;
                    let left = share * (rest[c][i] - sky[c]);
                    o[yy * side + xx] = left;
                    rest[c][i] -= left;
                }
            }
            o
        });
        placed[at].own = Some(Own { r, cx: ocx, cy: ocy, v });
    }
    let mut at = 0;
    placed.retain(|_| {
        at += 1;
        !dropped[at - 1]
    });
    // Last: whatever still stands out of the picture as a star (the close companion of a double, a star no
    // star image fitted) is left alone too, and kept out of the nebula's sharpening, which would dig a moat
    // round it.
    let left = find_candidates([&rest[0], &rest[1], &rest[2]], w, h);
    for (x, y, amp) in left {
        if amp > 20.0 * noise_l && alone[y * w + x] < 0.99 {
            disc(&mut alone, w, h, x as f32, y as f32, 1.3 * glow_radius(rest, w, h, x as f32, y as f32, noise_l) + 3.0);
        }
    }
    // And the frame's very edge, where stars can't be found (too close to it to tell from the sky around):
    // nothing is touched there.
    let strip = (reach + 6.0) as usize;
    for y in 0..h {
        for x in 0..w {
            // (Fading back in over the next dozen pixels.)
            let from_edge = x.min(y).min(w - 1 - x).min(h - 1 - y);
            if from_edge < strip + 12 {
                let v = 1.0 - (from_edge.saturating_sub(strip)) as f32 / 12.0;
                alone[y * w + x] = alone[y * w + x].max(v);
            }
        }
    }
    (placed, alone)
}

/// One star drawn: its measured image squeezed `squeeze` (0..1) of the way from its own widths to
/// `target` px, its light kept. Across its long axis it's squeezed evenly; along it, more in the middle
/// (where the star is drawn out, by tracking or the optics) and no more than across far out (where a
/// star's faint skirt is round whatever its middle looks like), so it comes out round, skirt and all.
/// `put` gets each (colour, pixel index, value). At 0 it's exactly what `place_stars` took off.
fn stamp(s: &Placed, at: &Local, squeeze: f32, target: f32, noise: [f32; 3], room: [f32; 3], w: usize, h: usize, put: &mut dyn FnMut(usize, usize, f32)) {
    let (sn, cs) = at.axis;
    let e = &at.e;
    // The two squeezes of colour `c` at strength `q`: along the long axis (in the middle) and across.
    let factors = |q: f32, c: usize| {
        let (wa, wb) = (at.widths[c].0 * s.stretch[c], at.widths[c].1);
        (wa / (wa - q * (wa - target.min(wa))), wb / (wb - q * (wb - target.min(wb))))
    };
    // A squeezed star is brighter in the middle: no further than keeps every colour's peak under `room`
    // (or the colours would clip unevenly and the star change colour), so the brightest stars stay bigger.
    let fits = |q: f32| {
        (0..3).all(|c| {
            let (ka, kb) = factors(q, c);
            s.light[c] * e[c].eval(0.0, 0.0) * ka * kb <= room[c]
        })
    };
    let mut squeeze = squeeze;
    if squeeze > 0.0 && !fits(squeeze) {
        let (mut lo, mut hi) = (0f32, squeeze);
        for _ in 0..8 {
            let mid = 0.5 * (lo + hi);
            if fits(mid) {
                lo = mid
            } else {
                hi = mid
            }
        }
        squeeze = lo;
    }
    for c in 0..3 {
        if s.light[c] <= 0.0 {
            continue;
        }
        let (ka, kb) = factors(squeeze, c);
        let r0 = at.widths[c].0;
        let peak = s.light[c] * e[c].eval(0.0, 0.0);
        let shape = Moffat { fa: at.widths[c].0, fb: at.widths[c].1, theta: 0.0, beta: 3.0 };
        // The star image counts out to `rm` px of the star as it was (the same pixels whether it's being
        // taken off or drawn back, so the two cancel exactly when nothing is squeezed).
        let rm = (star_radius(&shape, peak / noise[c], 0.05, e[c].r as f32).ceil() as i32).max(at.skirt_reach(c, s.light[c], 0.05 * noise[c]) as i32);
        let mut r = rm;
        if let Some(o) = &s.own {
            r = r.max(o.r + 1);
        }
        let (cx, cy) = (s.x.round() as i32, s.y.round() as i32);
        for py in (cy - r).max(0)..=(cy + r).min(h as i32 - 1) {
            for px in (cx - r).max(0)..=(cx + r).min(w as i32 - 1) {
                let (dx, dy) = (px as f32 - s.x, py as f32 - s.y);
                let (u, v) = (cs * dx + sn * dy, -sn * dx + cs * dy);
                // Along the long axis: `ka` in the middle easing to `kb` further out; the light per
                // pixel scales by how much the squeeze shrinks area there.
                let x2 = (u * u + v * v) * kb * kb / (r0 * r0);
                let g = 1.0 / (1.0 + x2);
                let k_along = kb + (ka - kb) * g;
                let rho2 = (u * u + v * v).max(1e-12);
                let area = kb * (k_along - (ka - kb) * 2.0 * x2 * g * g * u * u / rho2);
                let (qu, qv) = (u * k_along, v * kb);
                // A pixel of the squeezed star takes in more of the star than a pixel did (k times as much
                // each way): the mean over that much more, not one point of it, or fine structure in the
                // star (its own leftover above all) comes out as speckle. Unsqueezed: the one point.
                let (na, nb) = (if k_along > 1.05 { 3 } else { 1 }, if kb > 1.05 { 3 } else { 1 });
                let mut val = 0f32;
                for ia in 0..na {
                    for ib in 0..nb {
                        let su = qu + (ia as f32 - (na - 1) as f32 / 2.0) * (k_along - 1.0) / 2.0;
                        let sv = qv + (ib as f32 - (nb - 1) as f32 / 2.0) * (kb - 1.0) / 2.0;
                        let (qx, qy) = (cs * su - sn * sv, sn * su + cs * sv);
                        // The star image about this colour's own centre, at this colour's own length.
                        let (mx, my) = (qx - s.shift[c].0, qy - s.shift[c].1);
                        let (mu, mv) = ((cs * mx + sn * my) / s.stretch[c], -sn * mx + cs * my);
                        if (qx + s.x - cx as f32).abs() <= rm as f32 + 0.5 && (qy + s.y - cy as f32).abs() <= rm as f32 + 0.5 {
                            val += s.light[c] / s.stretch[c] * e[c].eval(cs * mu - sn * mv, sn * mu + cs * mv) + s.light[c] * at.skirt(c, (mx * mx + my * my).sqrt());
                        }
                        if let Some(o) = &s.own {
                            val += o.eval(c, qx + s.x - o.cx as f32, qy + s.y - o.cy as f32);
                        }
                    }
                }
                let val = val / (na * nb) as f32 * area;
                if val != 0.0 {
                    put(c, py as usize * w + px as usize, val);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The whole picture
// ---------------------------------------------------------------------------------------------

/// What a run found and did.
#[derive(Debug, Clone)]
pub struct Report {
    /// Stars found, how many the blur was measured from, and how many were tightened one by one.
    pub stars_found: usize,
    pub stars_measured: usize,
    pub stars_placed: usize,
    /// The frame's middle star width per colour before (px), and the narrowest and widest cell (luminance).
    pub fwhm: [f32; 3],
    pub fwhm_range: [f32; 2],
    /// How long the stars are for their width (1 = round), the frame's middle.
    pub elongation: f32,
    /// The re-blur check, per colour: the sharpened nebula blurred again, less the stack (stars taken
    /// off); the typical difference (1.4826 x its median size, on every third pixel) in units of the
    /// stack's noise (about 1 or under: the stack is explained to within its noise).
    pub reblur: [f32; 3],
    /// Ran on the GPU (its name) or the CPU (why).
    pub engine: String,
}

/// Everything worked out for a picture, ready to mix at any strengths.
pub struct Prepared {
    pub w: usize,
    pub h: usize,
    /// The picture as it came, and with the measured stars taken off.
    orig: [Vec<f32>; 3],
    rest: [Vec<f32>; 3],
    /// What sharpening adds to the nebula (at full strength).
    detail: [Vec<f32>; 3],
    placed: Vec<Placed>,
    images: Images,
    noise: [f32; 3],
    top: [f32; 3],
    /// How high above the sky a drawn star's peak may get, per colour (80% of the way to the ceiling).
    room: [f32; 3],
    target: f32,
    pub report: Report,
}

/// Works a linear picture (three planes) out: stars measured and taken off, the nebula sharpened.
/// `progress` hears the share done (0..1).
pub fn prepare(planes: [&[f32]; 3], w: usize, h: usize, s: &Settings, progress: &(dyn Fn(f32) + Sync)) -> Result<Prepared, String> {
    let lum: Vec<f32> = (0..w * h).into_par_iter().map(|i| (planes[0][i] + planes[1][i] + planes[2][i]) / 3.0).collect();
    let stars = find_stars(planes, w, h);
    let psf = PsfMap::measure(&stars, [planes[0], planes[1], planes[2], &lum], w, h)
        .ok_or_else(|| format!("Too few clean stars to measure the blur from ({} found, {} measurable; 12 needed, and 100 or 1% of those found).", stars.len(), stars.iter().filter(|s| s.fit.is_some()).count()))?;
    drop(lum);
    prepare_with(planes, w, h, s, &stars, psf, progress)
}

/// As `prepare`, with the stars and the blur given.
pub fn prepare_with(planes: [&[f32]; 3], w: usize, h: usize, s: &Settings, stars: &[Star], psf: PsfMap, progress: &(dyn Fn(f32) + Sync)) -> Result<Prepared, String> {
    let noise: [f32; 3] = std::array::from_fn(|c| level_noise(planes[c], w, h).1);
    let top: [f32; 3] = std::array::from_fn(|c| planes[c].par_iter().copied().reduce(|| f32::MIN, f32::max));
    let ceil = [ceiling(planes[0]), ceiling(planes[1]), ceiling(planes[2])];
    let mut rest: [Vec<f32>; 3] = std::array::from_fn(|c| planes[c].to_vec());
    let mut images = Images::new();
    let (placed, alone) = place_stars(stars, &psf, &mut images, &mut rest, w, h, noise, top);
    progress(0.1);
    // Working units per colour: noise = 1, and the darkest the picture gets (its 0.1% point less five times
    // the noise) = 0, so it's positive with no more of a pedestal than it needs.
    let mut base = [0f32; 3];
    for c in 0..3 {
        let step = ((w * h) / 400_000).max(1);
        let mut v: Vec<f32> = rest[c].iter().step_by(step).copied().collect();
        let n_v = v.len();
        base[c] = nth(&mut v, n_v / 1000) - 5.0 * noise[c];
    }
    let work: [Vec<f32>; 3] = std::array::from_fn(|c| rest[c].par_iter().map(|&x| ((x - base[c]) / noise[c]).max(EPS)).collect());
    let skip: Vec<bool> = (0..w * h).into_par_iter().map(|i| alone[i] > 0.5 || (0..3).any(|c| ceil[c].is_some_and(|ce| planes[c][i] >= ce))).collect();
    // The noise against the level, measured on the working picture itself.
    let mut sky = [0f32; 3];
    let mut gain = [0f32; 3];
    for c in 0..3 {
        (sky[c], gain[c]) = noise_model(&work[c], w, h);
    }
    // Tiles.
    let (nx, ny) = if s.nebula { (w.div_ceil(CORE), h.div_ceil(CORE)) } else { (0, 0) };
    let mut acc: [Vec<f32>; 3] = std::array::from_fn(|_| vec![0f32; w * h]);
    let mut wsum = vec![0f32; w * h];
    let mut reblur: [Vec<f32>; 3] = Default::default();
    let mut engine = if !s.nebula { "CPU (stars only)".to_string() } else if s.gpu { gpu::name().unwrap_or_else(|e| format!("CPU ({e})")) } else { "CPU".to_string() };
    let mut on_gpu = s.nebula && s.gpu && gpu::name().is_ok();
    let mut fw_range = [f32::MAX, f32::MIN];
    for ty in 0..ny {
        for tx in 0..nx {
            let (cx0, cy0) = (tx * CORE, ty * CORE);
            let (cx1, cy1) = ((cx0 + CORE).min(w), (cy0 + CORE).min(h));
            let centre = ((cx0 + cx1) as f32 / 2.0, (cy0 + cy1) as f32 / 2.0);
            let width = psf.at(centre.0, centre.1, 3).fwhm();
            fw_range = [fw_range[0].min(width), fw_range[1].max(width)];
            let kernel: [Kernel; 3] = std::array::from_fn(|c| psf.image(centre.0, centre.1, c).kernel());
            let r = kernel.iter().map(|k| k.r).max().unwrap();
            let pad = FEATHER + 2 * r;
            let (x0, y0) = (cx0.saturating_sub(pad), cy0.saturating_sub(pad));
            let (x1, y1) = ((cx1 + pad).min(w), (cy1 + pad).min(h));
            let (tw, th) = (x1 - x0, y1 - y0);
            let crop = |src: &[f32]| -> Vec<f32> {
                let mut v = Vec::with_capacity(tw * th);
                for y in y0..y1 {
                    v.extend_from_slice(&src[y * w + x0..y * w + x1]);
                }
                v
            };
            let mut tskip = Vec::with_capacity(tw * th);
            for y in y0..y1 {
                tskip.extend_from_slice(&skip[y * w + x0..y * w + x1]);
            }
            let tile = Tile { w: tw, h: th, data: std::array::from_fn(|c| crop(&work[c])), skip: tskip, kernel, sky, gain };
            let out = if on_gpu {
                match gpu::run_tile(&tile, s) {
                    Ok(o) => o,
                    Err(e) => {
                        // The GPU gave up: this tile and the rest on the CPU.
                        gpu::reset();
                        on_gpu = false;
                        engine = format!("CPU ({e})");
                        run_tile_cpu(&tile, s)
                    }
                }
            } else {
                run_tile_cpu(&tile, s)
            };
            // The re-blur check on the tile's core (not on left-alone pixels).
            for c in 0..3 {
                let again = conv_plane(&out[c], tw, th, &tile.kernel[c], true);
                for y in (cy0..cy1).step_by(3) {
                    for x in (cx0..cx1).step_by(3) {
                        let i = (y - y0) * tw + x - x0;
                        if !tile.skip[i] {
                            reblur[c].push((again[i] - tile.data[c][i]).abs());
                        }
                    }
                }
            }
            // What the sharpening adds, kept to the target sharpness (nothing finer than a pixel grid
            // carries cleanly); the picture's own grain isn't touched.
            let detail: [Vec<f32>; 3] = std::array::from_fn(|c| {
                let diff: Vec<f32> = out[c].iter().zip(&tile.data[c]).map(|(a, b)| a - b).collect();
                gauss_blur(&diff, tw, th, s.target)
            });
            // Into the picture, feathered across the overlaps.
            let ramp = |v: usize, c0: usize, c1: usize, full: usize| -> f32 {
                let mut wgt = 1f32;
                if c0 > 0 {
                    wgt = wgt.min(((v as f32 + 0.5) - (c0 as f32 - FEATHER as f32)) / (2.0 * FEATHER as f32));
                }
                if c1 < full {
                    wgt = wgt.min(((c1 as f32 + FEATHER as f32) - (v as f32 + 0.5)) / (2.0 * FEATHER as f32));
                }
                wgt.clamp(0.0, 1.0)
            };
            for y in y0..y1 {
                let wy = ramp(y, cy0, cy1, h);
                if wy <= 0.0 {
                    continue;
                }
                for x in x0..x1 {
                    let wgt = wy * ramp(x, cx0, cx1, w);
                    if wgt <= 0.0 {
                        continue;
                    }
                    let (i, j) = (y * w + x, (y - y0) * tw + x - x0);
                    for c in 0..3 {
                        acc[c][i] += wgt * detail[c][j];
                    }
                    wsum[i] += wgt;
                }
            }
            progress(0.1 + 0.9 * (ty * nx + tx + 1) as f32 / (nx * ny) as f32);
        }
    }
    // Back to the picture's units; nothing added where stars are left alone.
    let detail: [Vec<f32>; 3] = std::array::from_fn(|c| (0..w * h).into_par_iter().map(|i| if wsum[i] > 0.0 { acc[c][i] / wsum[i] * noise[c] * (1.0 - alone[i]) } else { 0.0 }).collect());
    let report = Report {
        stars_found: stars.len(),
        stars_measured: psf.stars,
        stars_placed: placed.len(),
        fwhm: std::array::from_fn(|c| psf.overall[c].fwhm()),
        fwhm_range: fw_range,
        elongation: psf.overall[3].fa / psf.overall[3].fb,
        reblur: std::array::from_fn(|c| 1.4826 * median(&mut reblur[c])),
        engine,
    };
    let room: [f32; 3] = std::array::from_fn(|c| 0.8 * (top[c] - (base[c] + sky[c] * noise[c])));
    let orig: [Vec<f32>; 3] = std::array::from_fn(|c| planes[c].to_vec());
    Ok(Prepared { w, h, orig, rest, detail, placed, images, noise, top, room, target: s.target, report })
}

impl Prepared {
    /// The picture at these strengths (each 0..1): `stars` squeezes the measured stars that far towards
    /// the target width, `nebula` adds that much of the sharpening's detail to everything else. Never
    /// above the picture's own highest value.
    pub fn mix(&self, stars: f32, nebula: f32) -> [Vec<f32>; 3] {
        let (w, h) = (self.w, self.h);
        let mut out: [Vec<f32>; 3] = std::array::from_fn(|c| (0..w * h).into_par_iter().map(|i| self.rest[c][i] + nebula * self.detail[c][i]).collect());
        // The stars drawn back, a few hundred at a time on all cores.
        for chunk in self.placed.chunks(1024) {
            let drawn: Vec<Vec<(u8, u32, f32)>> = chunk
                .par_iter()
                .map(|s| {
                    let mut v = Vec::new();
                    stamp(s, self.images.at(s.x, s.y), stars, self.target, self.noise, self.room, w, h, &mut |c, i, val| v.push((c as u8, i as u32, val)));
                    v
                })
                .collect();
            for list in drawn {
                for (c, i, val) in list {
                    out[c as usize][i as usize] += val;
                }
            }
        }
        // Never above the picture's own highest value; and no pixel clearly darker than it was both in the
        // picture and in the picture without its stars (a squeezed star may add light or leave the sky,
        // never dig).
        for c in 0..3 {
            let top = self.top[c];
            let (orig, rest, detail) = (&self.orig[c], &self.rest[c], &self.detail[c]);
            // (The star-free picture by the middle value of each 3x3, so a single pixel left low where a
            // star was taken off doesn't set the floor.)
            let floor: Vec<f32> = (0..w * h)
                .into_par_iter()
                .map(|i| {
                    let (x, y) = (i % w, i / w);
                    if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                        return rest[i];
                    }
                    let mut n = [0f32; 9];
                    for k in 0..9 {
                        n[k] = rest[(y + k / 3 - 1) * w + x + k % 3 - 1];
                    }
                    n.sort_by(|a, b| a.total_cmp(b));
                    n[4]
                })
                .collect();
            // Less two and a half times the noise: the grain's own low side is no hole.
            let slack = 2.5 * self.noise[c];
            out[c].par_iter_mut().enumerate().for_each(|(i, v)| *v = v.min(top).max(orig[i].min(floor[i] + nebula * detail[i] - slack)));
        }
        out
    }
}

/// Runs one tile both ways (tests: the GPU must match the CPU).
#[cfg(test)]
fn tile_both_ways(plane: &[f32], w: usize, h: usize, m: &Moffat, s: &Settings) -> Result<(Vec<f32>, Vec<f32>), String> {
    let k = Epsf::from_moffat(m, kernel_radius(m)).kernel();
    let (sky, gain) = noise_model(plane, w, h);
    let tile = Tile { w, h, data: std::array::from_fn(|_| plane.to_vec()), skip: vec![false; w * h], kernel: std::array::from_fn(|_| k.clone()), sky: [sky; 3], gain: [gain; 3] };
    let cpu = run_tile_cpu(&tile, s);
    let g = gpu::run_tile(&tile, s)?;
    Ok((cpu[0].clone(), g[0].clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Steady pseudo-random numbers (no crate): uniform 0..1, and a normal one from twelve of them.
    struct Rng(u64);
    impl Rng {
        fn uniform(&mut self) -> f32 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 40) as f32) / (1u64 << 24) as f32
        }
        fn normal(&mut self) -> f32 {
            (0..12).map(|_| self.uniform()).sum::<f32>() - 6.0
        }
    }

    const TRUE: Moffat = Moffat { fa: 3.4, fb: 2.3, theta: 1.745_329_3, beta: 4.5 };
    const SKY: f32 = 1770.0;
    const NOISE: f32 = 10.0;

    /// A made-up star field: drawn-out Moffat stars (each pixel the profile averaged over its area) of all
    /// brightnesses on a flat sky with a soft glow in one corner, plus noise. One plane (used for all three).
    fn field(w: usize, h: usize, stars: usize, seed: u64) -> Vec<f32> {
        let mut rng = Rng(seed);
        let mut img = vec![SKY; w * h];
        for y in 0..h {
            for x in 0..w {
                let d2 = (x as f32 - 0.7 * w as f32).powi(2) + (y as f32 - 0.3 * h as f32).powi(2);
                img[y * w + x] += 300.0 * (-d2 / (2.0 * 120.0 * 120.0)).exp();
            }
        }
        for _ in 0..stars {
            let (x0, y0) = (30.0 + rng.uniform() * (w as f32 - 60.0), 30.0 + rng.uniform() * (h as f32 - 60.0));
            let amp = 10f32.powf(1.8 + rng.uniform() * 2.6);
            let (ix, iy) = (x0.round() as i32, y0.round() as i32);
            for dy in -20..=20i32 {
                for dx in -20..=20i32 {
                    let mut s = 0f32;
                    for sy in 0..5 {
                        for sx in 0..5 {
                            s += TRUE.at((ix + dx) as f32 - x0 + (sx as f32 - 2.0) / 5.0, (iy + dy) as f32 - y0 + (sy as f32 - 2.0) / 5.0);
                        }
                    }
                    img[(iy + dy) as usize * w + (ix + dx) as usize] += amp * s / 25.0;
                }
            }
        }
        for v in img.iter_mut() {
            *v += rng.normal() * (NOISE * NOISE + 0.5 * (*v - SKY).max(0.0)).sqrt();
        }
        img
    }

    fn measured(p: &[f32], w: usize, h: usize) -> (Vec<Star>, PsfMap) {
        let stars = find_stars([p, p, p], w, h);
        let psf = PsfMap::measure(&stars, [p, p, p, p], w, h).expect("enough stars");
        (stars, psf)
    }

    #[test]
    fn the_blur_is_measured_from_the_stars() {
        let (w, h) = (768, 768);
        let img = field(w, h, 220, 5);
        let (stars, psf) = measured(&img, w, h);
        assert!(psf.stars >= 60, "only {} of {} stars measured", psf.stars, stars.len());
        let m = psf.overall[3];
        assert!((m.fa - TRUE.fa).abs() < 0.1, "long width {} (true {})", m.fa, TRUE.fa);
        assert!((m.fb - TRUE.fb).abs() < 0.1, "short width {} (true {})", m.fb, TRUE.fb);
        let turn = (m.theta - TRUE.theta).abs();
        assert!(turn < 0.06, "angle {} (true {})", m.theta, TRUE.theta);
        assert!((m.beta - TRUE.beta).abs() < 0.6, "beta {} (true {})", m.beta, TRUE.beta);
        // The measured star image is the true one (as a kernel, to a few hundredths of its peak).
        let got = psf.image(w as f32 / 2.0, h as f32 / 2.0, 3).kernel();
        let want = Epsf::from_moffat(&TRUE, got.r).kernel();
        let peak = want.v.iter().copied().fold(0f32, f32::max);
        let worst = got.v.iter().zip(&want.v).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
        assert!(worst < 0.05 * peak, "star image off by {} of its peak", worst / peak);
    }

    #[test]
    fn stars_come_out_round_and_narrow_and_the_grain_stays() {
        let (w, h) = (768, 768);
        let img = field(w, h, 220, 7);
        let s = Settings { gpu: false, ..Default::default() };
        let done = prepare([&img, &img, &img], w, h, &s, &|_| {}).expect("prepare");
        assert!(done.report.stars_placed >= 150, "{} stars tightened", done.report.stars_placed);
        assert!(done.report.reblur[1] < 1.5, "re-blur check {}", done.report.reblur[1]);
        // Nothing asked: the picture as it was (to a hundredth of the noise).
        let same = done.mix(0.0, 0.0);
        let worst = same[1].iter().zip(&img).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
        assert!(worst < 0.01 * NOISE, "at 0 / 0 off by {worst}");
        // Full strength: stars near the two-pixel target and round; the sky's grain and level as before.
        let out = done.mix(1.0, 1.0);
        let (_, after) = measured(&out[1], w, h);
        let m = after.overall[3];
        assert!(m.fa < 2.2 && m.fb > 1.4, "stars after: {} x {}", m.fa, m.fb);
        assert!(m.fa / m.fb < 1.12, "still drawn out: {} x {}", m.fa, m.fb);
        let (level0, noise0) = level_noise(&img, w, h);
        let (level1, noise1) = level_noise(&out[1], w, h);
        assert!((noise1 / noise0 - 1.0).abs() < 0.05, "noise {noise0} -> {noise1}");
        assert!((level1 - level0).abs() < 0.3 * noise0, "level {level0} -> {level1}");
        // No dark rings: round each bright star, no ring's mean sinks more than half the noise under the sky around.
        let (stars, _) = measured(&img, w, h);
        let mut worst_dip = 0f32;
        let mut worst_halo = 0f32;
        for st in stars.iter().filter(|s| s.fit.is_some() && s.amp > 100.0 * NOISE) {
            let (cx, cy) = (st.x.round() as i32, st.y.round() as i32);
            if cx < 22 || cy < 22 || cx + 22 >= w as i32 || cy + 22 >= h as i32 {
                continue;
            }
            // Each ring's middle value (so a neighbouring star doesn't count), after and before.
            let rings_of = |p: &[f32]| -> Vec<f32> {
                let mut rings: Vec<Vec<f32>> = vec![Vec::new(); 21];
                for dy in -20..=20i32 {
                    for dx in -20..=20i32 {
                        let d = ((dx * dx + dy * dy) as f32).sqrt().round() as usize;
                        if d <= 20 {
                            rings[d].push(p[(cy + dy) as usize * w + (cx + dx) as usize]);
                        }
                    }
                }
                rings.iter_mut().map(|r| median(r)).collect()
            };
            let (mut mids, was) = (rings_of(&out[1]), rings_of(&img));
            let far = median(&mut mids[16..=20]);
            let mids = rings_of(&out[1]);
            for d in 4..=12 {
                worst_dip = worst_dip.max(far - mids[d]);
                // And no ring brighter than the one inside it (a skirt left behind), beyond what the
                // picture had there already.
                worst_halo = worst_halo.max((mids[d + 1].max(mids[d + 2]) - mids[d]) - (was[d + 1].max(was[d + 2]) - was[d]).max(0.0));
            }
        }
        assert!(worst_dip < 1.0 * NOISE, "a ring {worst_dip} under the sky (noise {NOISE})");
        assert!(worst_halo < 0.6 * NOISE, "a halo ring {worst_halo} over the ring inside it (noise {NOISE})");
    }

    #[test]
    fn saturated_stars_their_neighbours_and_the_frame_edge_are_left_alone() {
        let (w, h) = (640, 640);
        let mut img = field(w, h, 150, 11);
        // A star clipped at the sensor's ceiling in the middle, and a modest star on its glow.
        let add = |img: &mut Vec<f32>, x0: f32, y0: f32, amp: f32, wide: f32| {
            let m = Moffat { fa: TRUE.fa * wide, fb: TRUE.fb * wide, theta: TRUE.theta, beta: 2.5 };
            for dy in -60..=60i32 {
                for dx in -60..=60i32 {
                    let (x, y) = (x0 as i32 + dx, y0 as i32 + dy);
                    img[y as usize * w + x as usize] += amp * m.at(x as f32 - x0, y as f32 - y0);
                }
            }
        };
        add(&mut img, 320.3, 320.6, 900_000.0, 1.6);
        add(&mut img, 331.0, 327.0, 3_000.0, 1.0);
        for v in img.iter_mut() {
            *v = v.min(60_000.0);
        }
        let s = Settings { gpu: false, ..Default::default() };
        let done = prepare([&img, &img, &img], w, h, &s, &|_| {}).expect("prepare");
        let out = done.mix(1.0, 1.0);
        let mut worst = 0f32;
        for y in 0..h {
            for x in 0..w {
                let near = ((x as f32 - 320.0).powi(2) + (y as f32 - 320.0).powi(2)).sqrt() < 18.0;
                let edge = x < 8 || y < 8 || x >= w - 8 || y >= h - 8;
                if near || edge {
                    worst = worst.max((out[1][y * w + x] - img[y * w + x]).abs());
                }
            }
        }
        assert!(worst < 0.5 * NOISE, "changed by {worst} where nothing should be touched (noise {NOISE})");
        // The rest of the field is still worked on.
        assert!(done.report.stars_placed >= 80, "{} stars tightened", done.report.stars_placed);
    }

    #[test]
    fn the_gpu_does_what_the_cpu_does() {
        if gpu::name().is_err() {
            eprintln!("no GPU here: skipped");
            return;
        }
        let (w, h) = (200, 160);
        let img = field(w, h, 12, 3);
        let plane: Vec<f32> = img.iter().map(|v| (v - SKY) / NOISE + 12.0).map(|v| v.max(EPS)).collect();
        let s = Settings { iterations: 12, tv: 0.002, ..Default::default() };
        let (cpu, gpu) = tile_both_ways(&plane, w, h, &TRUE, &s).expect("GPU run");
        let worst = cpu.iter().zip(&gpu).map(|(a, b)| (a - b).abs() / a.abs().max(1.0)).fold(0f32, f32::max);
        assert!(worst < 2e-3, "GPU and CPU differ by {worst}");
    }
}


// ---------------------------------------------------------------------------------------------
// Deblur on the stars layer (Chris, 9 Dec: after the noise step and the star separation)
// ---------------------------------------------------------------------------------------------

/// One star's own light, cut out of the stars layer: a square of side 2r+1 about pixel (cx, cy), per
/// colour; its centre; how far its peak may be raised before a colour would clip.
struct Light {
    x: f32,
    y: f32,
    stamp: Own,
    /// Its own width (the stars' usual, or wider for a clipped star), px: the squeeze is at full strength
    /// in its middle and fades out over a few of these.
    width: f32,
    /// A clipped star: its flat middle is round whatever the stars' shape, so it is squeezed evenly.
    round: bool,
    /// The most a squeeze may brighten it (1 = not at all: a star already at the layer's ceiling only
    /// gets smaller).
    lift: f32,
}

/// A stars layer worked out, ready to be tightened by any amount.
pub struct LayerWork {
    pub w: usize,
    pub h: usize,
    /// The layer less every star's own light (what belongs to no star, or to none clearly: it stays).
    rest: [Vec<f32>; 3],
    lights: Vec<Light>,
    images: Images,
    top: [f32; 3],
    target: f32,
    pub report: Report,
}

/// The light a star image centred at (x0, y0) holds for the pixels `px` whose values are `vals`
/// (`None`: a pixel at the ceiling, not counted): the least-squares light over a level floor. The layer's
/// own sky is 0, but a star may sit on a brighter star's glow, and that glow isn't its light: `floor`
/// lets the fit find it (never under 0); without it (a clipped star, fitted on its outskirts) the floor is 0.
fn light_of(e: &Epsf, px: &[(i32, i32)], vals: &[Option<f32>], x0: f32, y0: f32, floor: bool) -> f32 {
    let (mut see, mut se, mut sev, mut sv, mut n) = (0f64, 0f64, 0f64, 0f64, 0f64);
    for (&(x, y), v) in px.iter().zip(vals) {
        if let Some(v) = v {
            let m = e.eval(x as f32 - x0, y as f32 - y0) as f64;
            see += m * m;
            se += m;
            sev += m * *v as f64;
            sv += *v as f64;
            n += 1.0;
        }
    }
    let plain = if see > 0.0 { (sev / see).max(0.0) as f32 } else { 0.0 };
    if !floor {
        return plain;
    }
    let det = see * n - se * se;
    if det.abs() < 1e-30 {
        return plain;
    }
    let (a, b) = ((sev * n - se * sv) / det, (see * sv - se * sev) / det);
    if b < 0.0 { plain } else { a.max(0.0) as f32 }
}

/// Works out a stars layer (the picture less its starless copy: star light only, sky 0, no grain):
/// every star found, the star image measured cell by cell, and each star's own light cut out of the
/// layer, shared between overlapping stars by how much of each one's star image falls on a pixel.
/// `noise`: the picture's noise per colour (what a mark must exceed to be seen once the layer goes back).
pub fn prepare_layer(layer: [&[f32]; 3], w: usize, h: usize, noise: [f32; 3], target: f32) -> Result<LayerWork, String> {
    let noise_l = (noise[0].powi(2) + noise[1].powi(2) + noise[2].powi(2)).sqrt() / 3.0;
    let lum: Vec<f32> = (0..w * h).into_par_iter().map(|i| (layer[0][i] + layer[1][i] + layer[2][i]) / 3.0).collect();
    let stars = find_stars_with(layer, w, h, Some((0.0, noise_l)));
    let psf = PsfMap::measure(&stars, [layer[0], layer[1], layer[2], &lum], w, h)
        .ok_or_else(|| format!("Too few clean stars to measure the blur from ({} found, {} measurable; 12 needed, and 100 or 1% of those found).", stars.len(), stars.iter().filter(|s| s.fit.is_some()).count()))?;
    let top: [f32; 3] = std::array::from_fn(|c| layer[c].par_iter().copied().reduce(|| f32::MIN, f32::max));
    let ceil = [ceiling(layer[0]), ceiling(layer[1]), ceiling(layer[2])];
    let reach = psf.reach() as f32;
    let mut images = Images::new();
    // Each star: its centre, its light per colour (from the pixels not at the ceiling), how far it reaches.
    struct Found {
        x: f32,
        y: f32,
        light: [f32; 3],
        /// Its own rings (middle values, luminance share per colour) past the star image, for a star
        /// bright enough that its glow outruns the frame's usual skirt; index = px from the centre.
        glow: Option<[Vec<f32>; 3]>,
        r: i32,
        width: f32,
        round: bool,
        wants_glow: bool,
    }
    let mut found: Vec<Found> = Vec::new();
    for s in &stars {
        let shape = psf.at(s.x, s.y, 3);
        // Not a star: a blob far wider than the frame's stars that isn't a clipped one (a galaxy's middle,
        // a knot of nebula StarNet took for stars). Left where it is.
        if !s.saturated && s.width > 2.5 * shape.fa.max(2.0) {
            continue;
        }
        let (sx, sy) = match &s.fit {
            Some(f) => (f[3].x, f[3].y),
            None => {
                // The light's own centre within 3 px.
                let (cx, cy) = (s.x.round() as i32, s.y.round() as i32);
                let (mut sw, mut swx, mut swy) = (0f64, 0f64, 0f64);
                for yy in (cy - 3).max(0)..=(cy + 3).min(h as i32 - 1) {
                    for xx in (cx - 3).max(0)..=(cx + 3).min(w as i32 - 1) {
                        let v = lum[yy as usize * w + xx as usize].max(0.0) as f64;
                        sw += v;
                        swx += v * xx as f64;
                        swy += v * yy as f64;
                    }
                }
                if sw > 0.0 { ((swx / sw) as f32, (swy / sw) as f32) } else { (s.x, s.y) }
            }
        };
        images.make(&psf, sx, sy);
        let local = images.at(sx, sy);
        let (cx, cy) = (sx.round() as i32, sy.round() as i32);
        // The pixels its light is fitted on: its middle; wider for a clipped star, until enough of them
        // aren't at the ceiling.
        let mut light = [0f32; 3];
        for c in 0..3 {
            let mut rs = (1.2 * shape.fa).ceil() as i32 + 1;
            loop {
                let px: Vec<(i32, i32)> = (cy - rs..=cy + rs).flat_map(|y| (cx - rs..=cx + rs).map(move |x| (x, y))).filter(|&(x, y)| x >= 0 && y >= 0 && x < w as i32 && y < h as i32 && (x - cx).pow(2) + (y - cy).pow(2) <= rs * rs).collect();
                let vals: Vec<Option<f32>> = px.iter().map(|&(x, y)| { let v = layer[c][y as usize * w + x as usize]; if ceil[c].is_some_and(|ce| v >= ce) { None } else { Some(v) } }).collect();
                let ok = vals.iter().filter(|v| v.is_some()).count();
                if ok >= (px.len() / 2).max(8) || rs >= reach as i32 {
                    light[c] = light_of(&local.e[c], &px, &vals, sx, sy, !s.saturated);
                    break;
                }
                rs += 2;
            }
        }
        if light.iter().all(|l| *l <= 0.0) {
            continue;
        }
        // How far its light stands over a twentieth of the noise, by the star image and the frame's skirt.
        let peak_l = (light[0] * local.e[0].eval(0.0, 0.0) + light[1] * local.e[1].eval(0.0, 0.0) + light[2] * local.e[2].eval(0.0, 0.0)) / 3.0;
        let r = (star_radius(&shape, peak_l / noise_l, 0.05, reach).ceil() as i32).max((0..3).map(|c| local.skirt_reach(c, light[c], 0.05 * noise[c]) as i32).max().unwrap_or(0));
        let wants_glow = (s.saturated || peak_l > 1500.0 * noise_l) && cx > 4 && cy > 4 && cx < w as i32 - 4 && cy < h as i32 - 4;
        found.push(Found { x: sx, y: sy, light, glow: None, r: r.max(3), width: s.width.max(shape.fa), round: s.saturated, wants_glow });
    }
    // What each star's image (and skirt, or own glow) gives a pixel at (dx, dy) from it.
    let model = |f: &Found, local: &Local, c: usize, dx: f32, dy: f32| -> f32 {
        let d = (dx * dx + dy * dy).sqrt();
        let core = f.light[c] * local.e[c].eval(dx, dy);
        // A clipped star isn't the frame's star image (flat on top, wider below it): its own rings,
        // wherever they stand over the fitted image.
        if let (true, Some(g)) = (f.round, &f.glow) {
            let (i, t) = (d.floor() as usize, d - d.floor());
            let own = if i + 1 < g[c].len() { g[c][i] * (1.0 - t) + g[c][i + 1] * t } else { 0.0 };
            return core.max(own).max(0.0);
        }
        // Inside the star image's sure part, the image. Past it, the image or the skirt (the star's own
        // rings for a very bright one, the frame's usual skirt otherwise), whichever stands higher: the
        // image's faint edge is grainy and dips to nothing in places, and a star's light has no holes.
        if d < 0.6 * local.e[c].r as f32 {
            return core.max(0.0);
        }
        let (i, t) = (d.floor() as usize, d - d.floor());
        let skirt = match &f.glow {
            Some(g) => if i + 1 < g[c].len() { g[c][i] * (1.0 - t) + g[c][i + 1] * t } else { 0.0 },
            None => {
                let tl = &local.tail[c];
                if i + 1 < tl.len() { f.light[c] * (tl[i] * (1.0 - t) + tl[i + 1] * t) } else { 0.0 }
            }
        };
        core.max(skirt).max(0.0)
    };
    // One clipped star found twice (its flat top has no single peak): the one with less light round it goes.
    {
        let near = |f: &Found| -> f32 {
            let (cx, cy) = (f.x.round() as i32, f.y.round() as i32);
            let mut sum = 0f32;
            for yy in (cy - 10).max(0)..=(cy + 10).min(h as i32 - 1) {
                for xx in (cx - 10).max(0)..=(cx + 10).min(w as i32 - 1) {
                    if (xx - cx).pow(2) + (yy - cy).pow(2) <= 100 {
                        sum += lum[yy as usize * w + xx as usize];
                    }
                }
            }
            sum
        };
        let clipped: Vec<(usize, f32)> = (0..found.len()).filter(|&i| found[i].round).map(|i| (i, near(&found[i]))).collect();
        let mut drop = vec![false; found.len()];
        for &(i, li) in &clipped {
            for &(j, lj) in &clipped {
                let d = ((found[i].x - found[j].x).powi(2) + (found[i].y - found[j].y).powi(2)).sqrt();
                if i != j && d < found[i].width.max(found[j].width) && (li < lj || (li == lj && i > j)) {
                    drop[i] = true;
                }
            }
        }
        let mut k = 0;
        found.retain(|_| { k += 1; !drop[k - 1] });
    }
    // A very bright or clipped star's glow outruns the frame's usual skirt, so it gets its own, ring by
    // ring (each ring's middle value, which leaves fainter neighbours out), to where it sinks under a
    // third of the noise. Brightest first, each one's image and glow taken off before the next is
    // measured: a star beside a brighter one must not count the brighter one's glow as its own.
    {
        const OUT: usize = 160;
        let mut order: Vec<usize> = (0..found.len()).filter(|&i| found[i].wants_glow).collect();
        // Brightest by the light actually within 10 px (a clipped star's fitted light is only a floor).
        let disc = |f: &Found| -> f32 {
            let (cx, cy) = (f.x.round() as i32, f.y.round() as i32);
            let mut sum = 0f32;
            for yy in (cy - 10).max(0)..=(cy + 10).min(h as i32 - 1) {
                for xx in (cx - 10).max(0)..=(cx + 10).min(w as i32 - 1) {
                    if (xx - cx).pow(2) + (yy - cy).pow(2) <= 100 {
                        sum += lum[yy as usize * w + xx as usize];
                    }
                }
            }
            sum
        };
        let rank: std::collections::HashMap<usize, f32> = order.iter().map(|&i| (i, disc(&found[i]))).collect();
        order.sort_by(|a, b| rank[b].total_cmp(&rank[a]));
        let mut taken: [Vec<f32>; 3] = std::array::from_fn(|_| vec![0f32; w * h]);
        for i in order {
            let (cx, cy) = (found[i].x.round() as i32, found[i].y.round() as i32);
            let mut rings: [Vec<Vec<f32>>; 3] = std::array::from_fn(|_| vec![Vec::new(); OUT + 1]);
            for yy in (cy - OUT as i32).max(0)..=(cy + OUT as i32).min(h as i32 - 1) {
                for xx in (cx - OUT as i32).max(0)..=(cx + OUT as i32).min(w as i32 - 1) {
                    let d = (((xx - cx).pow(2) + (yy - cy).pow(2)) as f32).sqrt().round() as usize;
                    if d <= OUT {
                        let k = yy as usize * w + xx as usize;
                        for c in 0..3 {
                            rings[c][d].push(layer[c][k] - taken[c][k]);
                        }
                    }
                }
            }
            let mut prof: [Vec<f32>; 3] = std::array::from_fn(|c| rings[c].iter_mut().map(|v| median(v).max(0.0)).collect());
            let start = (0.8 * reach) as usize;
            // A star that isn't clipped has a known light, and so a known skirt as far as the frame's
            // skirt was measured: its rings count for no more than half as much again (what is over is a
            // neighbour's light the rings' middle values didn't leave out).
            if !found[i].round {
                let tail = &images.at(found[i].x, found[i].y).tail;
                for c in 0..3 {
                    for d in 0..prof[c].len().min(tail[c].len()) {
                        prof[c][d] = prof[c][d].min(1.5 * found[i].light[c] * tail[c][d]);
                    }
                }
            }
            let mut end = start;
            for d in start..OUT {
                if (prof[0][d] + prof[1][d] + prof[2][d]) / 3.0 < 0.3 * noise_l {
                    break;
                }
                end = d;
            }
            for c in 0..3 {
                for d in (if found[i].round { 1 } else { start + 1 })..=OUT {
                    prof[c][d] = prof[c][d].min(prof[c][d - 1]);
                }
                prof[c].truncate(end + 2);
            }
            found[i].r = found[i].r.max(end as i32 + 1);
            found[i].glow = Some(prof);
            let f = &found[i];
            let local = images.at(f.x, f.y);
            for py in (cy - f.r).max(0)..=(cy + f.r).min(h as i32 - 1) {
                for px in (cx - f.r).max(0)..=(cx + f.r).min(w as i32 - 1) {
                    for c in 0..3 {
                        taken[c][py as usize * w + px as usize] += model(f, local, c, px as f32 - f.x, py as f32 - f.y);
                    }
                }
            }
        }
    }
    // All the stars' images together, per colour.
    let mut all: [Vec<f32>; 3] = std::array::from_fn(|_| vec![0f32; w * h]);
    for chunk in found.chunks(1024) {
        let drawn: Vec<Vec<(u8, u32, f32)>> = chunk
            .par_iter()
            .map(|f| {
                let local = images.at(f.x, f.y);
                let (cx, cy) = (f.x.round() as i32, f.y.round() as i32);
                let mut v = Vec::new();
                for py in (cy - f.r).max(0)..=(cy + f.r).min(h as i32 - 1) {
                    for px in (cx - f.r).max(0)..=(cx + f.r).min(w as i32 - 1) {
                        for c in 0..3 {
                            let m = model(f, local, c, px as f32 - f.x, py as f32 - f.y);
                            if m > 0.0 {
                                v.push((c as u8, (py as usize * w + px as usize) as u32, m));
                            }
                        }
                    }
                }
                v
            })
            .collect();
        for list in drawn {
            for (c, i, m) in list {
                all[c as usize][i as usize] += m;
            }
        }
    }
    // Each star's own light: the layer's, shared by the stars' images on each pixel; where all of them
    // together are under a third of the noise the light is nobody's and stays.
    let room: [f32; 3] = std::array::from_fn(|c| 0.9 * top[c]);
    let lights: Vec<Light> = found
        .par_iter()
        .map(|f| {
            let local = images.at(f.x, f.y);
            let (cx, cy) = (f.x.round() as i32, f.y.round() as i32);
            let side = (2 * f.r + 1) as usize;
            let mut lift = f32::MAX;
            let v: [Vec<f32>; 3] = std::array::from_fn(|c| {
                let mut o = vec![0f32; side * side];
                let mut peak = 0f32;
                for yy in 0..side {
                    for xx in 0..side {
                        let (gx, gy) = (cx - f.r + xx as i32, cy - f.r + yy as i32);
                        if gx < 0 || gy < 0 || gx >= w as i32 || gy >= h as i32 {
                            continue;
                        }
                        let i = gy as usize * w + gx as usize;
                        let m = model(f, local, c, gx as f32 - f.x, gy as f32 - f.y);
                        if m > 0.0 {
                            let own = layer[c][i].max(0.0) * m / (all[c][i] + 0.3 * noise[c]);
                            o[yy * side + xx] = own;
                            peak = peak.max(own);
                        }
                    }
                }
                if peak > 0.0 {
                    lift = lift.min((room[c] / peak).max(1.0));
                }
                o
            });
            Light { x: f.x, y: f.y, stamp: Own { r: f.r, cx, cy, v }, width: f.width, round: f.round, lift }
        })
        .collect();
    let mut rest: [Vec<f32>; 3] = std::array::from_fn(|c| layer[c].to_vec());
    for l in &lights {
        let side = (2 * l.stamp.r + 1) as usize;
        for c in 0..3 {
            for yy in 0..side {
                for xx in 0..side {
                    let (gx, gy) = (l.stamp.cx - l.stamp.r + xx as i32, l.stamp.cy - l.stamp.r + yy as i32);
                    if gx >= 0 && gy >= 0 && gx < w as i32 && gy < h as i32 {
                        rest[c][gy as usize * w + gx as usize] -= l.stamp.v[c][yy * side + xx];
                    }
                }
            }
        }
    }
    let report = Report {
        stars_found: stars.len(),
        stars_measured: psf.stars,
        stars_placed: lights.len(),
        fwhm: std::array::from_fn(|c| psf.overall[c].fwhm()),
        fwhm_range: [0.0, 0.0],
        elongation: psf.overall[3].fa / psf.overall[3].fb,
        reblur: [0.0; 3],
        engine: "CPU (stars layer)".into(),
    };
    Ok(LayerWork { w, h, rest, lights, images, top, target, report })
}

impl LayerWork {
    /// The stars layer with every star squeezed `strength` (0..1) of the way from its own widths to the
    /// target width, each about its own centre, its light kept (a star already near the ceiling is
    /// brightened only as far as the ceiling allows, so it gets smaller without clipping). At 0: the layer
    /// as it came.
    pub fn mix(&self, strength: f32) -> [Vec<f32>; 3] {
        let (w, h) = (self.w, self.h);
        let mut out: [Vec<f32>; 3] = std::array::from_fn(|c| self.rest[c].clone());
        for chunk in self.lights.chunks(1024) {
            let drawn: Vec<Vec<(u8, u32, f32)>> = chunk
                .par_iter()
                .map(|l| {
                    let at = self.images.at(l.x, l.y);
                    let (sn, cs) = at.axis;
                    let o = &l.stamp;
                    let mut v = Vec::new();
                    let tables: [Vec<(f32, f32, f32)>; 3] = std::array::from_fn(|c| {
                        // How much to squeeze along and across the stars' long axis, by how far out: the
                        // star image's outline at each brightness (1/2, 1/4, ... of its peak) goes to a
                        // circle, the half-height one of the target width and the others in proportion.
                        // A star's bright middle is more stretched than its outskirts, so the middle is
                        // squeezed more one way than the outskirts are. Listed by where each outline lands.
                        let lv = &at.levels[c];
                        let half = (lv[0].0 * lv[0].1).sqrt();
                        // Every colour's outline goes to the same circle (the outline of all the colours
                        // together, scaled), so a tightened star is one colour from its middle to its edge:
                        // colours whose stars are wider are squeezed more.
                        let lum = &at.levels[3];
                        let half_l = (lum[0].0 * lum[0].1).sqrt();
                        lv
                            .iter()
                            .enumerate()
                            .map(|(j, &(a, b))| {
                                let rel = if j < lum.len() { (lum[j].0 * lum[j].1).sqrt() / half_l } else { (a * b).sqrt() / half };
                                let t = 0.5 * self.target * rel;
                                let (a2, b2) = (a - strength * (a - t.min(a)), b - strength * (b - t.min(b)));
                                let (ka, kb) = (a / a2, b / b2);
                                if l.round { let k = (ka * kb).sqrt(); ((a2 * b2).sqrt(), k, k) } else { ((a2 * b2).sqrt(), ka, kb) }
                            })
                            .collect()
                    });
                    let factors = |c: usize, rho: f32| -> (f32, f32) {
                        let table = &tables[c];
                        if rho <= table[0].0 {
                            return (table[0].1, table[0].2);
                        }
                        for p in table.windows(2) {
                            if rho <= p[1].0 {
                                let t = (rho - p[0].0) / (p[1].0 - p[0].0).max(1e-6);
                                return (p[0].1 + t * (p[1].1 - p[0].1), p[0].2 + t * (p[1].2 - p[0].2));
                            }
                        }
                        let e = table[table.len() - 1];
                        (e.1, e.2)
                    };
                    // Where an output pixel (u along the long axis, v across) takes its light from: squeezed
                    // by those in the star's middle, easing to no squeeze at all a few widths out. A
                    // star's far glow stays where it is (so nothing is pulled off a neighbour's glow,
                    // and no gap opens between a tight middle and its skirt).
                    let r1 = 2.0 * l.width;
                    let from = |c: usize, u: f32, vv: f32| -> (f32, f32) {
                        let d2 = u * u + vv * vv;
                        let (ka, kb) = factors(c, d2.sqrt());
                        let g = 1.0 / (1.0 + d2 / (r1 * r1));
                        (u * (1.0 + (ka - 1.0) * g), vv * (1.0 + (kb - 1.0) * g))
                    };
                    for py in (o.cy - o.r).max(0)..=(o.cy + o.r).min(h as i32 - 1) {
                        for px in (o.cx - o.r).max(0)..=(o.cx + o.r).min(w as i32 - 1) {
                            let (dx, dy) = (px as f32 - l.x, py as f32 - l.y);
                            let (u, vv) = (cs * dx + sn * dy, -sn * dx + cs * dy);
                            let mut vals = [0f32; 3];
                            let mut areas = [1f32; 3];
                            for c in 0..3 {
                                let (qu, qv) = from(c, u, vv);
                                // The light per pixel scales by how much the squeeze shrinks area there.
                                let (au, av) = from(c, u + 0.5, vv);
                                let (bu, bv) = from(c, u - 0.5, vv);
                                let (cu, cv) = from(c, u, vv + 0.5);
                                let (du, dv) = from(c, u, vv - 0.5);
                                areas[c] = ((au - bu) * (cv - dv) - (av - bv) * (cu - du)).max(0.0);
                                let (k_along, kb) = (((au - bu).abs()).max(1.0), ((cv - dv).abs()).max(1.0));
                                // The mean over as much more of the star as the squeezed pixel takes in.
                                let (na, nb) = (if k_along > 1.05 { 3 } else { 1 }, if kb > 1.05 { 3 } else { 1 });
                                let mut val = 0f32;
                                for ia in 0..na {
                                    for ib in 0..nb {
                                        let su = qu + (ia as f32 - (na - 1) as f32 / 2.0) * (k_along - 1.0) / 2.0;
                                        let sv = qv + (ib as f32 - (nb - 1) as f32 / 2.0) * (kb - 1.0) / 2.0;
                                        let (qx, qy) = (cs * su - sn * sv, sn * su + cs * sv);
                                        val += o.eval(c, qx + l.x - o.cx as f32, qy + l.y - o.cy as f32);
                                    }
                                }
                                vals[c] = val / (na * nb) as f32;
                            }
                            // A star near the ceiling is brightened only as far as the ceiling allows, and
                            // every colour by the same share, so the star keeps its colour.
                            let most = areas[0].max(areas[1]).max(areas[2]);
                            let q = if most > l.lift { l.lift / most } else { 1.0 };
                            for c in 0..3 {
                                let val = vals[c] * areas[c] * q;
                                if val != 0.0 {
                                    v.push((c as u8, (py as usize * w + px as usize) as u32, val));
                                }
                            }
                        }
                    }
                    v
                })
                .collect();
            for list in drawn {
                for (c, i, val) in list {
                    out[c as usize][i as usize] += val;
                }
            }
        }
        for c in 0..3 {
            let top = self.top[c];
            out[c].par_iter_mut().for_each(|v| *v = v.min(top));
        }
        out
    }
}
