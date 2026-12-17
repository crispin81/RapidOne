//! The people in a photo, one by one (Chris, 8 Dec: "like person 1 person 2 person 4"; the People
//! and Parts masks edited everyone together), and their parts looked at person by person (a group
//! photo's heads are ~20 cells of the parts model's 256 when it sees everyone at once: no hair
//! found at all on an 8-person group, P1357901).
//!
//! Our own code on the models the app already has, nothing new to download:
//! - who is a person: the subject mask (BiRefNet), refined against the photo;
//! - where each head is: the parts model (MediaPipe Selfie Multiclass, `parts`) run over the people
//!   in overlapping squares about half their height, its hair + face skin; each joined patch a head;
//! - whose each bit of the subject is: grown out from the heads through the subject mask (a
//!   breadth-first fill, so a person's body goes with the head it hangs from, not a neighbour's
//!   that happens to be nearer in a straight line);
//! - each person's parts: the parts model on a square round that person, and a close-up square
//!   round their head, kept to their own share of the subject.
//!
//! People are numbered left to right (by their head's middle), from 0 here, Person 1 on screen.

use std::sync::{Arc, Mutex};

use crate::gradient::Grid;
use crate::parts::{classes_square, share, Look};
use crate::pipeline::SceneImage;

/// The grid people are worked out on (its long side, cells): ~6 photo pixels a cell at 2400 px.
const GRID: usize = 384;
/// No one.
const NOBODY: u16 = u16::MAX;
/// A square the parts model looks through, as a share of the people's height.
const TILE_OF_HEIGHT: f32 = 0.5;
/// A head's close-up square, as many times the head's own size.
const HEAD_LOOK: f32 = 2.4;
/// A body's square, this much bigger than the person's box.
const BODY_LOOK: f32 = 1.1;
/// A patch smaller than this share of the biggest head isn't a head (a hand, a bit of hair).
const MIN_HEAD_SHARE: f32 = 0.12;

/// The people found on a photo.
pub struct People {
    pub w: usize,
    pub h: usize,
    /// Each cell's person (an index into `heads`), or NOBODY.
    pub label: Vec<u16>,
    /// Each person's head box, fractions of the photo [x0, y0, x1, y1], left to right.
    pub heads: Vec<[f32; 4]>,
    /// Each person's box (their share of the subject), fractions of the photo.
    pub boxes: Vec<[f32; 4]>,
}

impl People {
    /// The people `which` (indices; empty: everyone) as a 0..1 grid over the frame, the line
    /// between two people softened over a cell or so.
    pub fn region(&self, which: &[usize]) -> Grid {
        let raw: Vec<f32> = self
            .label
            .iter()
            .map(|&l| if l != NOBODY && (which.is_empty() || which.contains(&(l as usize))) { 1.0 } else { 0.0 })
            .collect();
        Grid { w: self.w, h: self.h, data: crate::gradient::box_blur(&raw, self.w, self.h, 1) }
    }
}

/// The grid's size for a photo `w` x `h`.
fn grid_of(w: usize, h: usize) -> (usize, usize) {
    if w >= h {
        (GRID, ((GRID * h) as f32 / w.max(1) as f32).round().max(1.0) as usize)
    } else {
        (((GRID * w) as f32 / h.max(1) as f32).round().max(1.0) as usize, GRID)
    }
}

/// The people on `img`, `person` its subject mask refined (`gradient::refine_subject`); None
/// without the parts model. No people (an empty subject): `heads` empty.
pub fn find(img: &SceneImage, person: &Grid) -> Option<People> {
    let (gw, gh) = grid_of(img.width, img.height);
    let (w, h) = (img.width as f32, img.height as f32);
    let pm: Vec<f32> = (0..gw * gh).map(|i| person.at(((i % gw) as f32 + 0.5) / gw as f32, ((i / gw) as f32 + 0.5) / gh as f32)).collect();
    let empty = |gw, gh| People { w: gw, h: gh, label: vec![NOBODY; gw * gh], heads: Vec::new(), boxes: Vec::new() };
    let Some([bx0, by0, bx1, by1]) = bbox(&pm, gw, gh, |v| v > 0.5) else { return Some(empty(gw, gh)) };
    // The people's box in photo pixels.
    let (px0, py0) = (bx0 as f32 / gw as f32 * w, by0 as f32 / gh as f32 * h);
    let (px1, py1) = (bx1 as f32 / gw as f32 * w, by1 as f32 / gh as f32 * h);
    let (bw, bh) = (px1 - px0, py1 - py0);

    // Hair + face skin, at most, over squares about half the people's height, half overlapping
    // each way, and one over them all (a close portrait's head can be bigger than half a square).
    let side = (bh * TILE_OF_HEIGHT).max(SIZE_MIN).min(bw.max(bh));
    let mut looks: Vec<(f32, f32, f32)> = vec![((px0 + px1 - bw.max(bh)) / 2.0, (py0 + py1 - bw.max(bh)) / 2.0, bw.max(bh))];
    let steps = |len: f32| (((len - side) / (side / 2.0)).ceil().max(0.0) as usize) + 1;
    let (nx, ny) = (steps(bw), steps(bh));
    for j in 0..ny {
        for i in 0..nx {
            let x = if nx == 1 { (px0 + px1 - side) / 2.0 } else { px0 + (bw - side) * i as f32 / (nx - 1) as f32 };
            let y = if ny == 1 { (py0 + py1 - side) / 2.0 } else { py0 + (bh - side) * j as f32 / (ny - 1) as f32 };
            looks.push((x, y, side));
        }
    }
    let mut head = vec![0.0f32; gw * gh];
    for &(x, y, s) in &looks {
        let look = Look { x0: x, y0: y, side: s, cells: classes_square(img, x, y, s)? };
        for (i, v) in head.iter_mut().enumerate() {
            let (cx, cy) = (((i % gw) as f32 + 0.5) / gw as f32 * w, ((i / gw) as f32 + 0.5) / gh as f32 * h);
            if let Some(p) = look.at(cx, cy) {
                *v = v.max(p[1] + p[3]);
            }
        }
    }
    // The heads: joined patches of hair or face on the person, small ones dropped, ones a few
    // cells apart (hair and face parted by glasses or a hat's band) joined.
    let on: Vec<bool> = (0..gw * gh).map(|i| head[i] > 0.5 && pm[i] > 0.3).collect();
    let (comp, n) = components(&on, gw, gh);
    let mut boxes: Vec<Option<[usize; 4]>> = vec![None; n];
    let mut area = vec![0usize; n];
    for (i, &c) in comp.iter().enumerate() {
        if c == NOBODY {
            continue;
        }
        let (x, y) = (i % gw, i / gw);
        let b = boxes[c as usize].get_or_insert([x, y, x + 1, y + 1]);
        b[0] = b[0].min(x);
        b[1] = b[1].min(y);
        b[2] = b[2].max(x + 1);
        b[3] = b[3].max(y + 1);
        area[c as usize] += 1;
    }
    let biggest = area.iter().copied().max().unwrap_or(0);
    let mut heads: Vec<([usize; 4], Vec<usize>)> = Vec::new();
    for c in 0..n {
        let Some(b) = boxes[c] else { continue };
        if (area[c] as f32) < (biggest as f32 * MIN_HEAD_SHARE).max(4.0) {
            continue;
        }
        // One head's patches (its hair above its face, parted by glasses or a hat's band): one
        // above the other, mostly across the same span, a cell or two apart.
        let near = |a: &[usize; 4], b: &[usize; 4]| {
            let across = a[2].min(b[2]) as isize - a[0].max(b[0]) as isize;
            let narrower = (a[2] - a[0]).min(b[2] - b[0]) as isize;
            let gap = (a[1].max(b[1]) as isize - a[3].min(b[3]) as isize).max(0);
            across * 2 >= narrower && gap <= 2
        };
        match heads.iter_mut().find(|(hb, _)| near(hb, &b)) {
            Some((hb, cs)) => {
                *hb = [hb[0].min(b[0]), hb[1].min(b[1]), hb[2].max(b[2]), hb[3].max(b[3])];
                cs.push(c);
            }
            None => heads.push((b, vec![c])),
        }
    }
    heads.sort_by(|a, b| (a.0[0] + a.0[2]).cmp(&(b.0[0] + b.0[2])));
    // Each bit of the subject to a head: the one it's nearest across (measured in that head's own
    // widths, so a big near head reaches further than a small far one), above it a little dearer
    // (a body hangs below its head). Then each person kept to the part joined to their head; bits
    // cut off go to the person they touch most.
    let geo: Vec<(f32, f32, f32, f32)> = heads
        .iter()
        .map(|(b, _)| ((b[0] + b[2]) as f32 / 2.0, b[1] as f32, ((b[2] - b[0]) as f32).max(1.0), ((b[3] - b[1]) as f32).max(1.0)))
        .collect();
    let mut label = vec![NOBODY; gw * gh];
    if !geo.is_empty() {
        for i in 0..gw * gh {
            if pm[i] <= 0.5 {
                continue;
            }
            let (x, y) = ((i % gw) as f32 + 0.5, (i / gw) as f32 + 0.5);
            let cost = |g: &(f32, f32, f32, f32)| (x - g.0).abs() / g.2 + 0.5 * (g.1 - y).max(0.0) / g.3;
            label[i] = (0..geo.len()).min_by(|&a, &b| cost(&geo[a]).total_cmp(&cost(&geo[b]))).unwrap_or(0) as u16;
        }
        keep_joined(&mut label, gw, gh, &heads.iter().map(|(_, cs)| cs.clone()).collect::<Vec<_>>(), &comp);
    }
    let frac = |b: [usize; 4]| [b[0] as f32 / gw as f32, b[1] as f32 / gh as f32, b[2] as f32 / gw as f32, b[3] as f32 / gh as f32];
    let person_boxes = (0..heads.len()).map(|k| bbox_label(&label, gw, gh, k as u16).map(frac).unwrap_or([0.0; 4])).collect();
    Some(People { w: gw, h: gh, label, heads: heads.iter().map(|(b, _)| frac(*b)).collect(), boxes: person_boxes })
}

/// The smallest square the parts model is run on, photo pixels.
const SIZE_MIN: f32 = 256.0;

/// Each person kept to the cells joined (4 neighbours) to their own head's patches (`seeds`: each
/// person's patch numbers in `comp`); the rest given, a sweep at a time, to whichever person
/// already has most of its neighbours, until none is left that touches anyone.
fn keep_joined(label: &mut [u16], w: usize, h: usize, seeds: &[Vec<usize>], comp: &[u16]) {
    let mut kept = vec![false; w * h];
    let mut stack = Vec::new();
    for (k, cs) in seeds.iter().enumerate() {
        for (i, &c) in comp.iter().enumerate() {
            if c != NOBODY && cs.contains(&(c as usize)) && label[i] == k as u16 && !kept[i] {
                kept[i] = true;
                stack.push(i);
            }
        }
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            for j in [(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)].into_iter().flatten() {
                if !kept[j] && label[j] == k as u16 {
                    kept[j] = true;
                    stack.push(j);
                }
            }
        }
    }
    loop {
        let mut changed = false;
        for i in 0..w * h {
            if label[i] == NOBODY || kept[i] {
                continue;
            }
            let (x, y) = (i % w, i / w);
            let mut votes: Vec<(u16, u8)> = Vec::new();
            for j in [(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)].into_iter().flatten() {
                if kept[j] {
                    match votes.iter_mut().find(|v| v.0 == label[j]) {
                        Some(v) => v.1 += 1,
                        None => votes.push((label[j], 1)),
                    }
                }
            }
            if let Some(&(l, _)) = votes.iter().max_by_key(|v| v.1) {
                label[i] = l;
                kept[i] = true;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
}

/// The box (cells, x0 y0 x1 y1) of the cells where `on` holds.
fn bbox(v: &[f32], w: usize, h: usize, on: impl Fn(f32) -> bool) -> Option<[usize; 4]> {
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for (i, &a) in v.iter().enumerate() {
        if on(a) {
            let (x, y) = (i % w, i / w);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x + 1);
            y1 = y1.max(y + 1);
        }
    }
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1, y1])
}

fn bbox_label(label: &[u16], w: usize, h: usize, k: u16) -> Option<[usize; 4]> {
    let v: Vec<f32> = label.iter().map(|&l| if l == k { 1.0 } else { 0.0 }).collect();
    bbox(&v, w, h, |a| a > 0.5)
}

/// The joined patches of `on` (8 neighbours): each cell's patch (NOBODY off), and how many.
fn components(on: &[bool], w: usize, h: usize) -> (Vec<u16>, usize) {
    let mut comp = vec![NOBODY; w * h];
    let mut n = 0usize;
    let mut stack = Vec::new();
    for start in 0..w * h {
        if !on[start] || comp[start] != NOBODY || n >= (NOBODY - 1) as usize {
            continue;
        }
        comp[start] = n as u16;
        stack.push(start);
        while let Some(i) = stack.pop() {
            let (x, y) = ((i % w) as isize, (i / w) as isize);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    if on[j] && comp[j] == NOBODY {
                        comp[j] = n as u16;
                        stack.push(j);
                    }
                }
            }
        }
        n += 1;
    }
    (comp, n)
}

/// The people parts `wanted` (`parts::CLASSES` names; "person": the whole person) of the people
/// `which` (empty: everyone): each person's parts from a look at them and a close-up of their head,
/// kept to their share of the subject, its edge from the subject mask; None without the model.
pub fn parts_of(img: &SceneImage, people: &People, person: &Grid, wanted: &[String], which: &[usize]) -> Option<Grid> {
    let (gw, gh) = (people.w, people.h);
    let (w, h) = (img.width as f32, img.height as f32);
    let whole = wanted.iter().any(|p| p == "person");
    let mut shares = vec![0.0f32; gw * gh];
    if !whole {
        for k in 0..people.heads.len() {
            if !which.is_empty() && !which.contains(&k) {
                continue;
            }
            let [hx0, hy0, hx1, hy1] = people.heads[k];
            let hs = ((hx1 - hx0) * w).max((hy1 - hy0) * h) * HEAD_LOOK;
            let (hcx, hcy) = ((hx0 + hx1) / 2.0 * w, (hy0 + hy1) / 2.0 * h);
            let head = Look { x0: hcx - hs / 2.0, y0: hcy - hs / 2.0, side: hs, cells: classes_square(img, hcx - hs / 2.0, hcy - hs / 2.0, hs)? };
            let [bx0, by0, bx1, by1] = people.boxes[k];
            let bs = ((bx1 - bx0) * w).max((by1 - by0) * h) * BODY_LOOK;
            let (bcx, bcy) = ((bx0 + bx1) / 2.0 * w, (by0 + by1) / 2.0 * h);
            let body = Look { x0: bcx - bs / 2.0, y0: bcy - bs / 2.0, side: bs, cells: classes_square(img, bcx - bs / 2.0, bcy - bs / 2.0, bs)? };
            for i in 0..gw * gh {
                if people.label[i] != k as u16 {
                    continue;
                }
                let (px, py) = (((i % gw) as f32 + 0.5) / gw as f32 * w, ((i / gw) as f32 + 0.5) / gh as f32 * h);
                let b = body.at(px, py);
                // The head's look wins in its middle, fading to the body's at its edge.
                let p = match head.at(px, py) {
                    Some(p) => {
                        let (u, v) = ((px - head.x0) / head.side, (py - head.y0) / head.side);
                        let t = (u.min(1.0 - u).min(v).min(1.0 - v) / 0.12).clamp(0.0, 1.0);
                        match b {
                            Some(b) => std::array::from_fn(|c| p[c] * t + b[c] * (1.0 - t)),
                            None => p,
                        }
                    }
                    None => match b {
                        Some(b) => b,
                        None => continue,
                    },
                };
                // Among the person's parts (not background): the subject mask says it's person.
                let fg = (1.0 - p[0]).max(1e-3);
                shares[i] = (share(&p, wanted) / fg).clamp(0.0, 1.0);
            }
        }
    }
    let region = people.region(which);
    let grid = Grid { w: gw, h: gh, data: if whole { region.data.clone() } else { shares } };
    let rough = crate::gradient::refine_rough(|x, y| grid.at(x, y), img);
    // Inside the people picked, as the subject mask has them.
    let data = rough
        .data
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let (x, y) = (((i % rough.w) as f32 + 0.5) / rough.w as f32, ((i / rough.w) as f32 + 0.5) / rough.h as f32);
            let r = if whole { 1.0 } else { region.at(x, y) };
            v.clamp(0.0, 1.0) * r * person.at(x, y).clamp(0.0, 1.0)
        })
        .collect();
    Some(Grid { w: rough.w, h: rough.h, data })
}

/// The people `which` of the subject mask (`person`, refined), their line apart softened.
pub fn subject_of(people: &People, person: &Grid, which: &[usize]) -> Grid {
    let region = people.region(which);
    let data = person
        .data
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let (x, y) = (((i % person.w) as f32 + 0.5) / person.w as f32, ((i / person.w) as f32 + 0.5) / person.h as f32);
            v * region.at(x, y)
        })
        .collect();
    Grid { w: person.w, h: person.h, data }
}

/// The last photo's people (its path and size), found once: the masks of one photo ask often.
pub fn cached(path: &str, img: &SceneImage, person: &Grid) -> Option<Arc<People>> {
    static LAST: Mutex<Option<(String, usize, usize, Arc<People>)>> = Mutex::new(None);
    if let Ok(last) = LAST.lock() {
        if let Some((p, w, h, people)) = last.as_ref() {
            if p == path && *w == img.width && *h == img.height {
                return Some(people.clone());
            }
        }
    }
    let people = Arc::new(find(img, person)?);
    if let Ok(mut last) = LAST.lock() {
        *last = Some((path.to_string(), img.width, img.height, people.clone()));
    }
    Some(people)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patches_are_counted() {
        // Two blobs and a lone cell.
        let (w, h) = (8, 4);
        let on: Vec<bool> = (0..w * h).map(|i| { let (x, y) = (i % w, i / w); (x < 2 && y < 2) || (x >= 5 && x < 7 && y >= 1 && y < 3) || (x == 3 && y == 3) }).collect();
        let (comp, n) = components(&on, w, h);
        assert_eq!(n, 3);
        assert_eq!(comp[0], comp[9]);
        assert_ne!(comp[0], comp[13]);
        assert_eq!(comp[2], NOBODY);
    }

    #[test]
    fn a_region_is_the_people_picked() {
        let people = People { w: 4, h: 1, label: vec![0, 0, 1, NOBODY], heads: vec![[0.0; 4]; 2], boxes: vec![[0.0; 4]; 2] };
        let all = people.region(&[]);
        let second = people.region(&[1]);
        assert!(all.data[0] > 0.5 && all.data[2] > 0.3);
        assert!(second.data[0] < 0.01 && second.data[2] > 0.3);
    }
}
