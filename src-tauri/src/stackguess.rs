//! A colour stack's type read from its stars when its header doesn't say (Chris, 15 Dec: "can we analyse the stack
//! and determine what it is if it doesn't have a header?" … "so it only shows the default if it's certain, otherwise
//! a question").
//!
//! Through a dual-band (Ha + OIII) filter a colour sensor's green and blue pixels both see only OIII, so every star
//! has nearly the same green / blue ratio; through a broadband filter that ratio follows each star's colour. The
//! spread of ln(green / blue) between up to 400 unsaturated stars (background taken off each channel) was measured on
//! 49 real colour stacks of known type (15 Dec, `Dwarflab samples/RapidOne test files - colour features 15 Dec`):
//! HO 0.010–0.051, broadband 0.075–0.29, with a few exceptions that the extra checks below send to the question.

use std::path::Path;

/// What the stars say, and the numbers behind it.
#[derive(Debug, Clone, serde::Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TypeGuess {
    /// "ho" or "broadband" when certain; None: ask.
    pub pick: Option<String>,
    /// Why it's asked (or picked), in plain words.
    pub reason: String,
    /// Spread of ln(green / blue) between the stars measured (None: too few stars).
    pub star_gb_spread: Option<f32>,
    /// Spread of ln(green / blue) across bright nebula pixels (None: too little nebula).
    pub nebula_gb_spread: Option<f32>,
    pub stars: usize,
    /// Red / blue correlation of the whole picture (≈1: the colour channels look like copies).
    pub corr_rb: f32,
    pub frames: Option<u32>,
}

/// Below this star spread: HO (the highest real HO stack measured 0.051; the highest real broadband one below
/// 0.075 was the Stellina "LP" M34 at 0.042, which the nebula check sends to the question).
const HO_BELOW: f32 = 0.055;
/// Above this: broadband (the highest real HO stack measured 0.051; one Seestar single frame read 0.161, which the
/// frame count sends to the question).
const BROADBAND_ABOVE: f32 = 0.095;
/// HO also needs its bright nebula's green / blue to be steady (real HO 0.077–0.148; the Stellina "LP" stacks 0.35
/// and 0.57).
const HO_NEBULA_BELOW: f32 = 0.2;
/// Fewer stars than this: ask (the fewest in a correctly read stack was 83).
const MIN_STARS: usize = 60;
/// Fewer frames than this (header STACKCNT / NCOMBINE): ask, too noisy to read.
const MIN_FRAMES: u32 = 10;
/// Red and blue this alike: the colour looks wrong (a Nikon stack measured 0.9996; real ones ≤ 0.99).
const MAX_CORR_RB: f32 = 0.999;

fn median(v: &mut [f32]) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let m = v.len() / 2;
    v.select_nth_unstable_by(m, |a, b| a.total_cmp(b));
    v[m]
}

fn mad_sigma(v: &[f32]) -> f32 {
    let mut a = v.to_vec();
    let m = median(&mut a);
    let mut d: Vec<f32> = v.iter().map(|x| (x - m).abs()).collect();
    1.4826 * median(&mut d)
}

/// The background of one plane: 64 px block medians (smoothed by their 3 × 3 median), bilinear between block centres.
fn background(c: &[f32], w: usize, h: usize) -> Vec<f32> {
    const B: usize = 64;
    let (bw, bh) = ((w / B).max(1), (h / B).max(1));
    let mut grid = vec![0f32; bw * bh];
    for by in 0..bh {
        for bx in 0..bw {
            let mut v = Vec::with_capacity(B * B / 4);
            for y in (by * B..((by + 1) * B).min(h)).step_by(2) {
                for x in (bx * B..((bx + 1) * B).min(w)).step_by(2) {
                    v.push(c[y * w + x]);
                }
            }
            grid[by * bw + bx] = median(&mut v);
        }
    }
    let mut sm = grid.clone();
    for by in 0..bh {
        for bx in 0..bw {
            let mut v = Vec::with_capacity(9);
            for yy in by.saturating_sub(1)..=(by + 1).min(bh - 1) {
                for xx in bx.saturating_sub(1)..=(bx + 1).min(bw - 1) {
                    v.push(grid[yy * bw + xx]);
                }
            }
            sm[by * bw + bx] = median(&mut v);
        }
    }
    let mut out = vec![0f32; w * h];
    for y in 0..h {
        let gy = ((y as f32 + 0.5) / B as f32 - 0.5).clamp(0.0, (bh - 1) as f32);
        let (y0, fy) = (gy.floor() as usize, gy.fract());
        let y1 = (y0 + 1).min(bh - 1);
        for x in 0..w {
            let gx = ((x as f32 + 0.5) / B as f32 - 0.5).clamp(0.0, (bw - 1) as f32);
            let (x0, fx) = (gx.floor() as usize, gx.fract());
            let x1 = (x0 + 1).min(bw - 1);
            let a = sm[y0 * bw + x0] * (1.0 - fx) + sm[y0 * bw + x1] * fx;
            let b = sm[y1 * bw + x0] * (1.0 - fx) + sm[y1 * bw + x1] * fx;
            out[y * w + x] = a * (1.0 - fy) + b * fy;
        }
    }
    out
}

/// A 5 × 5 box mean (edges: the part of the box inside).
fn box5(v: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut tmp = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let (a, b) = (x.saturating_sub(2), (x + 2).min(w - 1));
            tmp[y * w + x] = v[y * w + a..=y * w + b].iter().sum::<f32>() / (b - a + 1) as f32;
        }
    }
    let mut out = vec![0f32; w * h];
    for y in 0..h {
        let (a, b) = (y.saturating_sub(2), (y + 2).min(h - 1));
        for x in 0..w {
            out[y * w + x] = (a..=b).map(|yy| tmp[yy * w + x]).sum::<f32>() / (b - a + 1) as f32;
        }
    }
    out
}

fn corr(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().max(1) as f64;
    let (ma, mb) = (a.iter().map(|&x| x as f64).sum::<f64>() / n, b.iter().map(|&x| x as f64).sum::<f64>() / n);
    let (mut sab, mut saa, mut sbb) = (0f64, 0f64, 0f64);
    for (&x, &y) in a.iter().zip(b) {
        let (dx, dy) = (x as f64 - ma, y as f64 - mb);
        sab += dx * dy;
        saa += dx * dx;
        sbb += dy * dy;
    }
    (sab / (saa.sqrt() * sbb.sqrt()).max(1e-30)) as f32
}

/// The measurements on three planes (planes first, `w` × `h` each); `frames` from the header when it says.
pub fn measure(planes: &[f32], w: usize, h: usize, frames: Option<u32>) -> TypeGuess {
    // 16 px off every edge (stackers' borders).
    let (e, cw, ch) = (16usize, w.saturating_sub(32), h.saturating_sub(32));
    let plane = |k: usize| -> Vec<f32> {
        let mut v = Vec::with_capacity(cw * ch);
        for y in e..e + ch {
            let row = &planes[k * w * h + y * w + e..k * w * h + y * w + e + cw];
            v.extend(row.iter().map(|x| if x.is_finite() { *x } else { 0.0 }));
        }
        v
    };
    let a: Vec<Vec<f32>> = (0..3).map(plane).collect();
    let (w, h) = (cw, ch);
    let sample = |v: &[f32]| -> Vec<f32> { (0..h).step_by(4).flat_map(|y| (0..w).step_by(4).map(move |x| (y, x))).map(|(y, x)| v[y * w + x]).collect() };
    let corr_rb = corr(&sample(&a[0]), &sample(&a[2]));
    let smax: Vec<f32> = a.iter().map(|c| c.iter().cloned().fold(f32::MIN, f32::max)).collect();
    let d: Vec<Vec<f32>> = a.iter().map(|c| {
        let bg = background(c, w, h);
        c.iter().zip(&bg).map(|(x, b)| x - b).collect()
    }).collect();
    let noise: Vec<f32> = d.iter().map(|c| mad_sigma(&sample(c)) + 1e-12).collect();
    let lum: Vec<f32> = (0..w * h).map(|i| (d[0][i] / noise[0] + d[1][i] / noise[1] + d[2][i] / noise[2]) / 3.0).collect();
    let s_l = mad_sigma(&sample(&lum)).max(1e-12);
    // Stars: 9 × 9 local maxima above 15 sigma, away from the edge, under 90 % of each channel's top.
    let mut cand: Vec<(f32, usize, usize)> = Vec::new();
    for y in 8..h.saturating_sub(8) {
        for x in 8..w.saturating_sub(8) {
            let v = lum[y * w + x];
            if v <= 15.0 * s_l {
                continue;
            }
            let mut top = true;
            'n: for yy in y - 4..=y + 4 {
                for xx in x - 4..=x + 4 {
                    if lum[yy * w + xx] > v {
                        top = false;
                        break 'n;
                    }
                }
            }
            if top && (0..3).all(|k| a[k][y * w + x] < 0.9 * smax[k]) {
                cand.push((v, y, x));
            }
        }
    }
    cand.sort_by(|p, q| q.0.total_cmp(&p.0));
    cand.truncate(400);
    let mut gb: Vec<f32> = Vec::new();
    let mut mask = vec![false; w * h];
    for &(_, y, x) in &cand {
        for yy in y.saturating_sub(8)..(y + 9).min(h) {
            for xx in x.saturating_sub(8)..(x + 9).min(w) {
                mask[yy * w + xx] = true;
            }
        }
        if y < 7 || x < 7 || y + 8 > h || x + 8 > w {
            continue;
        }
        let mut f = [0f32; 3];
        for (k, fk) in f.iter_mut().enumerate() {
            let mut sum = 0f32;
            let mut ring = Vec::with_capacity(200);
            for yy in y - 7..=y + 7 {
                for xx in x - 7..=x + 7 {
                    let v = d[k][yy * w + xx];
                    if yy + 2 >= y && yy <= y + 2 && xx + 2 >= x && xx <= x + 2 {
                        sum += v;
                    } else {
                        ring.push(v);
                    }
                }
            }
            *fk = sum - median(&mut ring) * 25.0;
        }
        if f.iter().all(|v| *v > 0.0) {
            gb.push((f[1] / f[2]).ln());
        }
    }
    let stars = gb.len();
    let star_gb_spread = (stars >= 20).then(|| mad_sigma(&gb));
    // Bright nebula (5 × 5 smoothed, stars masked): its green / blue steadiness.
    let ls = box5(&lum, w, h);
    let g5 = box5(&d[1].iter().map(|v| v / noise[1]).collect::<Vec<_>>(), w, h);
    let b5 = box5(&d[2].iter().map(|v| v / noise[2]).collect::<Vec<_>>(), w, h);
    let neb: Vec<f32> = (0..w * h)
        .filter(|&i| !mask[i] && ls[i] > 3.0 * s_l / 2.2 && g5[i] > 3.0 && b5[i] > 3.0)
        .map(|i| (g5[i] / b5[i]).ln())
        .collect();
    let nebula_gb_spread = (neb.len() > 500).then(|| {
        let n = neb.len() as f64;
        let m = neb.iter().map(|&v| v as f64).sum::<f64>() / n;
        (neb.iter().map(|&v| (v as f64 - m).powi(2)).sum::<f64>() / n).sqrt() as f32
    });
    let mut g = TypeGuess { pick: None, reason: String::new(), star_gb_spread, nebula_gb_spread, stars, corr_rb, frames };
    g.reason = decide(&mut g);
    g
}

/// The pick, only when certain; else why it's asked.
fn decide(g: &mut TypeGuess) -> String {
    if g.corr_rb >= MAX_CORR_RB {
        return "its red and blue look the same, so its colour can't be read".into();
    }
    if g.frames.is_some_and(|f| f < MIN_FRAMES) {
        return format!("it's only {} frame{}, too noisy to read", g.frames.unwrap_or(0), if g.frames == Some(1) { "" } else { "s" });
    }
    let Some(s) = g.star_gb_spread.filter(|_| g.stars >= MIN_STARS) else {
        return format!("too few stars to read ({})", g.stars);
    };
    if s < HO_BELOW {
        if g.nebula_gb_spread.is_some_and(|n| n < HO_NEBULA_BELOW) {
            g.pick = Some("ho".into());
            return "every star has the same green / blue balance: a dual-band (Ha + OIII) filter".into();
        }
        return "the stars look dual-band but the nebula doesn't agree".into();
    }
    if s > BROADBAND_ABOVE {
        g.pick = Some("broadband".into());
        return "the stars' colours vary as through a broadband filter".into();
    }
    "the stars' colours are in between".into()
}

/// A FITS colour stack's guess (its first image), cached by path, size and time.
pub fn guess(path: &Path) -> Result<TypeGuess, String> {
    use std::sync::Mutex;
    static CACHE: Mutex<Vec<(String, u64, std::time::SystemTime, TypeGuess)>> = Mutex::new(Vec::new());
    let m = std::fs::metadata(path).map_err(|e| e.to_string())?;
    let key = (path.to_string_lossy().to_string(), m.len(), m.modified().unwrap_or(std::time::UNIX_EPOCH));
    if let Some(hit) = CACHE.lock().unwrap().iter().find(|c| c.0 == key.0 && c.1 == key.1 && c.2 == key.2) {
        return Ok(hit.3.clone());
    }
    let h = crate::astro::read_header(path)?;
    let frames = ["STACKCNT", "NCOMBINE"].iter().find_map(|k| h.get(*k).and_then(|v| v.trim().parse::<f64>().ok())).map(|v| v as u32);
    let (v, w, ht, planes) = crate::astro::read_fits_f32(path)?;
    if planes < 3 {
        return Err("not a colour stack".into());
    }
    let g = measure(&v, w as usize, ht as usize, frames);
    let mut c = CACHE.lock().unwrap();
    c.retain(|x| x.0 != key.0);
    if c.len() > 32 {
        c.remove(0);
    }
    c.push((key.0, key.1, key.2, g.clone()));
    Ok(g)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(spread: Option<f32>, neb: Option<f32>, stars: usize, rb: f32, frames: Option<u32>) -> TypeGuess {
        let mut t = TypeGuess { pick: None, reason: String::new(), star_gb_spread: spread, nebula_gb_spread: neb, stars, corr_rb: rb, frames };
        t.reason = decide(&mut t);
        t
    }

    #[test]
    fn picks_only_when_certain() {
        assert_eq!(g(Some(0.02), Some(0.1), 400, 0.9, Some(300)).pick.as_deref(), Some("ho"));
        assert_eq!(g(Some(0.2), Some(0.25), 400, 0.9, None).pick.as_deref(), Some("broadband"));
        // In between, nebula disagreeing, few stars, one frame, red = blue: asked.
        assert_eq!(g(Some(0.075), Some(0.15), 400, 0.9, None).pick, None);
        assert_eq!(g(Some(0.042), Some(0.57), 400, 0.9, Some(63)).pick, None);
        assert_eq!(g(Some(0.02), None, 400, 0.9, None).pick, None);
        assert_eq!(g(Some(0.2), Some(0.25), 30, 0.9, None).pick, None);
        assert_eq!(g(Some(0.16), Some(0.19), 400, 0.9, Some(1)).pick, None);
        assert_eq!(g(Some(0.017), Some(0.1), 400, 0.9996, Some(31)).pick, None);
    }

    /// Synthetic stars: equal green / blue reads HO-like, varied reads broadband-like.
    #[test]
    fn measures_star_colour_spread() {
        let (w, h) = (512usize, 512usize);
        let make = |varied: bool| -> Vec<f32> {
            let mut v = vec![100f32; 3 * w * h];
            let mut n = 1u32;
            let mut rnd = || {
                n = n.wrapping_mul(1664525).wrapping_add(1013904223);
                (n >> 8) as f32 / (1u32 << 24) as f32
            };
            for x in v.iter_mut() {
                *x += rnd() * 2.0;
            }
            for s in 0..150 {
                let (y, x) = (20 + (s * 37) % (h - 40), 20 + (s * 71) % (w - 40));
                let gb = if varied { 0.6 + 1.0 * rnd() } else { 1.0 };
                let amp = 500.0 + 100.0 * s as f32 % 400.0;
                for dy in -3i32..=3 {
                    for dx in -3i32..=3 {
                        let f = (-((dy * dy + dx * dx) as f32) / 2.0).exp() * amp;
                        let i = (y as i32 + dy) as usize * w + (x as i32 + dx) as usize;
                        v[i] += f;
                        v[w * h + i] += f * gb;
                        v[2 * w * h + i] += f;
                    }
                }
            }
            v
        };
        let same = measure(&make(false), w, h, None);
        let varied = measure(&make(true), w, h, None);
        assert!(same.stars > 60 && varied.stars > 60, "{} {}", same.stars, varied.stars);
        assert!(same.star_gb_spread.unwrap() < 0.03, "{:?}", same.star_gb_spread);
        assert!(varied.star_gb_spread.unwrap() > 0.1, "{:?}", varied.star_gb_spread);
    }

    /// Stacks whose header says (FILTER, a line picked in Stack, a Dwarf SHO file, mono): no guess, so Stretch opens
    /// them exactly as before. `GATE_LIST` (one path per line): prints the gate's answer.
    #[test]
    #[ignore]
    fn gate_list_lab() {
        let Ok(list) = std::env::var("GATE_LIST") else { return };
        for p in std::fs::read_to_string(list).unwrap().lines().filter(|l| !l.trim().is_empty()) {
            let g = crate::stretch::type_guess(Path::new(p));
            println!("GATE\t{p}\t{}", match g { Ok(None) => "none".to_string(), Ok(Some(g)) => format!("guess {:?}", g.pick), Err(e) => format!("err {e}") });
        }
    }

    /// Every stack listed in `GUESS_LIST` (path TAB type per line): its numbers and pick, for the 49-stack check.
    #[test]
    #[ignore]
    fn guess_list_lab() {
        let Ok(list) = std::env::var("GUESS_LIST") else { return };
        for line in std::fs::read_to_string(list).unwrap().lines().filter(|l| !l.trim().is_empty()) {
            let mut it = line.split('\t');
            let (p, t) = (it.next().unwrap(), it.next().unwrap_or(""));
            let t0 = std::time::Instant::now();
            match guess(Path::new(p)) {
                Ok(g) => println!(
                    "GUESS\t{p}\t{t}\t{:?}\t{:?}\t{:?}\t{}\t{:.4}\t{:?}\t{}\t{:.2}s",
                    g.pick, g.star_gb_spread, g.nebula_gb_spread, g.stars, g.corr_rb, g.frames, g.reason, t0.elapsed().as_secs_f32()
                ),
                Err(e) => println!("GUESS\t{p}\t{t}\terr {e}"),
            }
        }
    }
}
