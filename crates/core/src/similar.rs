//! Photos that look nearly the same: a series of one moment, or one picture in several sizes. Works on small copies of
//! the photos and only compares; what to do with them is up to the user.
use rayon::prelude::*;
use std::path::PathBuf;

/// A small copy, as red, green, blue and opacity for each point.
#[derive(Clone, Debug, PartialEq)]
pub struct Small { pub w: u32, pub h: u32, pub rgba: Vec<u8> }

#[derive(Clone, Debug)]
pub struct Photo {
    pub path: PathBuf, pub bytes: u64,
    /// The size of the real one, and when it was taken: seconds, by the clock of the camera.
    pub w: u32, pub h: u32, pub taken: Option<i64>,
    /// `None` when there is nothing on it to compare.
    pub look: Option<Look>,
}
#[derive(Clone, Debug)]
pub struct Group {
    pub files: Vec<Photo>,
    /// The one to keep, as a proposal.
    pub best: usize,
}

const N: usize = 32;
/// What two photos are compared by.
#[derive(Clone, Debug)]
pub struct Look {
    /// Brightness, without the overall brightness and contrast: coarse, for a quick look, and fine.
    rough: [i8; 64],
    light: [i8; N * N],
    color: [u8; 4 * 4 * 3],
    shape: f32,
    sharp: f32,
}

/// The mean of each cell when the picture is cut into `x` by `y`.
fn cells(s: &Small, x: usize, y: usize) -> Vec<[f32; 3]> {
    let (w, h) = (s.w as usize, s.h as usize);
    (0..y).flat_map(|j| (0..x).map(move |i| (i, j))).map(|(i, j)| {
        let (x0, x1, y0, y1) = (i * w / x, ((i + 1) * w).div_ceil(x), j * h / y, ((j + 1) * h).div_ceil(y));
        let mut m = [0f32; 3];
        for r in y0..y1 { for p in s.rgba[(r * w + x0) * 4..(r * w + x1) * 4].chunks_exact(4) { for c in 0..3 { m[c] += p[c] as f32; } } }
        m.map(|v| v / ((x1 - x0) * (y1 - y0)) as f32)
    }).collect()
}
fn light(c: &[f32; 3]) -> f32 { 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2] }

impl Look {
    /// `None` for a picture without anything on it to compare, such as an empty page. About 160 points are enough.
    pub fn new(s: &Small) -> Option<Look> {
        if s.w < 32 || s.h < 32 || s.rgba.len() != s.w as usize * s.h as usize * 4 { return None; }
        let l: Vec<f32> = cells(s, N, N).iter().map(light).collect();
        let mean = l.iter().sum::<f32>() / l.len() as f32;
        let spread = (l.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / l.len() as f32).sqrt();
        if spread < 6.0 { return None; }
        let mut color = [0u8; 48];
        for (i, c) in cells(s, 4, 4).iter().enumerate() { for k in 0..3 { color[i * 3 + k] = c[k] as u8; } }
        // how much each point differs from those around it: less when the photo is blurred
        let (w, h) = (s.w as usize, s.h as usize);
        let at = |x: usize, y: usize| { let p = &s.rgba[(y * w + x) * 4..]; light(&[p[0] as f32, p[1] as f32, p[2] as f32]) };
        let mut sharp = 0f32;
        for y in 1..h - 1 { for x in 1..w - 1 { sharp += (4.0 * at(x, y) - at(x - 1, y) - at(x + 1, y) - at(x, y - 1) - at(x, y + 1)).abs(); } }
        let even = |v: &f32| ((v - mean) / spread * 32.0).clamp(-127.0, 127.0) as i8;
        let (mut n, mut rough) = ([0i8; N * N], [0i8; 64]);
        for (n, v) in n.iter_mut().zip(&l) { *n = even(v); }
        for (n, c) in rough.iter_mut().zip(cells(s, 8, 8)) { *n = even(&light(&c)); }
        Some(Look { rough, light: n, color, shape: s.w as f32 / s.h as f32, sharp: sharp / ((w - 2) * (h - 2)) as f32 })
    }
}

fn likeness(v: impl Iterator<Item = (i8, i8)>) -> f32 {
    let (mut ab, mut aa, mut bb) = (0i32, 0i32, 0i32);
    for (a, b) in v { let (a, b) = (a as i32, b as i32); ab += a * b; aa += a * a; bb += b * b; }
    ab as f32 / ((aa as f32) * (bb as f32)).sqrt().max(1.0)
}
/// The camera moves a little between two photos, so try the one over the other with a step to each side. 1 is the same.
fn overlay(a: &Look, b: &Look) -> f32 {
    const STEP: isize = 3;
    let mut top = -1f32;
    for dy in -STEP..=STEP { for dx in -STEP..=STEP {
        let (n, w) = (N as isize, N - dx.unsigned_abs());
        let rows = (dy.max(0)..n + dy.min(0)).flat_map(|y| {
            let (p, q) = ((y * n + dx.max(0)) as usize, ((y - dy) * n + (-dx).max(0)) as usize);
            a.light[p..p + w].iter().copied().zip(b.light[q..q + w].iter().copied())
        });
        top = top.max(likeness(rows));
    } }
    top
}
/// How far the colours are apart.
fn colors(a: &Look, b: &Look) -> f32 { a.color.iter().zip(&b.color).map(|(x, y)| x.abs_diff(*y) as u32).sum::<u32>() as f32 / a.color.len() as f32 }

/// "2026:01:31 09:30:00", as cameras write it, in seconds. Only good to tell how far two photos are apart.
pub fn moment(s: &str) -> Option<i64> {
    let n: Vec<i64> = s.trim_end_matches('\0').trim().split([' ', ':']).map(|x| x.parse().ok()).collect::<Option<_>>()?;
    let [y, m, d, h, min, sec] = n[..] else { return None };
    if !(1970..3000).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) { return None; }
    Some(crate::fmt::days(y, m, d) * 86400 + h * 3600 + min * 60 + sec)
}

/// Photos of one moment may differ more than others do.
const MOMENT: i64 = 20;
/// The limits were tried on 3,925 photos of different things: of all their 7.7 million pairs none passes the strict ones,
/// and 58 the others, which only count for photos of one moment.
fn alike(a: &Look, b: &Look, together: bool) -> bool {
    let (rough, same, far) = if together { (0.4, 0.85, 28.0) } else { (0.7, 0.92, 18.0) };
    (a.shape / b.shape).ln().abs() <= 0.04 && colors(a, b) < far && likeness(a.rough.iter().copied().zip(b.rough.iter().copied())) > rough && overlay(a, b) > same
}

/// The best of a group: the largest, then the sharpest, then the one with the most in it.
fn best(v: &[(&Photo, &Look)]) -> usize {
    let points = |p: &Photo| p.w as u64 * p.h as u64;
    let most = v.iter().map(|(p, _)| points(p)).max().unwrap_or(0);
    let sharp = v.iter().filter(|(p, _)| points(p) * 10 >= most * 9).map(|(_, l)| l.sharp).fold(0f32, f32::max);
    let score = |(p, l): &(&Photo, &Look)| { let large = points(p) * 10 >= most * 9; (large, large && l.sharp >= sharp * 0.95, p.bytes) };
    // the first of equals, which is the oldest
    (0..v.len()).rev().max_by_key(|i| score(&v[*i])).unwrap_or(0)
}

/// Put what looks alike together. Everything in a group looks like the first one of it, so that a long series that slowly
/// changes does not end up as one group.
pub fn group(mut v: Vec<Photo>) -> Vec<Group> {
    // in the order they were taken, and always the same
    v.sort_by(|a, b| (a.taken.unwrap_or(i64::MAX), &a.path).cmp(&(b.taken.unwrap_or(i64::MAX), &b.path)));
    let mut v: Vec<Option<Photo>> = v.into_iter().map(|p| p.look.is_some().then_some(p)).collect();
    fn at(v: &[Option<Photo>], i: usize) -> Option<(&Photo, &Look)> { let p = v[i].as_ref()?; Some((p, p.look.as_ref()?)) }
    let mut out = vec![];
    for i in 0..v.len() {
        let Some((p, l)) = at(&v, i) else { continue };
        let found: Vec<usize> = (i + 1..v.len()).into_par_iter().filter(|&j| {
            let Some((q, m)) = at(&v, j) else { return false };
            alike(l, m, matches!((p.taken, q.taken), (Some(a), Some(b)) if (a - b).abs() <= MOMENT))
        }).collect();
        if found.is_empty() { continue; }
        let all: Vec<usize> = std::iter::once(i).chain(found).collect();
        let best = best(&all.iter().filter_map(|k| at(&v, *k)).collect::<Vec<_>>());
        out.push(Group { files: all.iter().filter_map(|k| v[*k].take()).collect(), best });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up picture: soft spots of light, the same for the same `seed`, seen from `dx` points further to the right.
    fn small(seed: u32, dx: i32) -> Small {
        let mut x = seed.wrapping_mul(2654435761) | 1;
        let mut next = || { x ^= x << 13; x ^= x >> 17; x ^= x << 5; (x >> 8) as f32 / (1 << 24) as f32 };
        let spots: Vec<[f32; 6]> = (0..14).map(|_| [next() * 200.0 - 20.0, next() * 140.0 - 10.0, 8.0 + next() * 22.0, next() * 255.0, next() * 255.0, next() * 255.0]).collect();
        let mut rgba = vec![];
        for y in 0..120 { for x in 0..160 {
            let mut c = [40f32; 3];
            for s in &spots { let k = (-((x as f32 + dx as f32 - s[0]).powi(2) + (y as f32 - s[1]).powi(2)) / (2.0 * s[2] * s[2])).exp(); for i in 0..3 { c[i] += (s[3 + i] - c[i]) * k; } }
            rgba.extend(c.map(|v| v as u8)); rgba.push(255);
        } }
        Small { w: 160, h: 120, rgba }
    }
    fn photo(name: &str, seed: u32, dx: i32) -> Photo { Photo { path: name.into(), bytes: 1000, w: 4000, h: 3000, taken: None, look: Look::new(&small(seed, dx)) } }
    fn names(g: &[Group]) -> Vec<Vec<&str>> { g.iter().map(|g| g.files.iter().map(|f| f.path.to_str().unwrap()).collect()).collect() }

    #[test]
    fn finds_a_series_and_nothing_else() {
        let g = group(vec![photo("c", 2, 0), photo("a2", 1, 5), photo("b", 3, 0), photo("a1", 1, 0), photo("d", 4, 0)]);
        assert_eq!(names(&g), [["a1", "a2"]]);
        assert!(group((10..60).map(|i| photo(&i.to_string(), i, 0)).collect()).is_empty());
        // too far apart, unless they belong to one moment
        let two = |t: Option<i64>| { let (mut a, mut b, mut s) = (photo("a", 1, 0), photo("b", 1, 0), small(1, 0)); for p in s.rgba.chunks_exact_mut(4) { for c in &mut p[..3] { *c = c.saturating_add(24); } } b.look = Look::new(&s); a.taken = Some(1000); b.taken = t; group(vec![a, b]).len() };
        assert_eq!((two(None), two(Some(1010)), two(Some(1021))), (0, 1, 0));
    }

    #[test]
    fn the_clock_of_a_camera() {
        assert_eq!(moment("2026:01:01 00:00:05").unwrap() - moment("2025:12:31 23:59:50").unwrap(), 15);
        for bad in ["", "0000:00:00 00:00:00", "2026-01-31 09:30:00", "2026:13:01 00:00:00", "    :  :     :  :  "] { assert_eq!(moment(bad), None, "{bad}"); }
    }

    #[test]
    fn proposes_the_best() {
        let with = |f: &dyn Fn(&mut [Photo; 3])| { let mut v = [photo("a", 1, 0), photo("b", 1, 1), photo("c", 1, 2)]; f(&mut v); let g = group(v.into()); assert_eq!(g[0].files.len(), 3); g[0].files[g[0].best].path.to_str().unwrap().to_string() };
        assert_eq!(with(&|_| {}), "a");
        assert_eq!(with(&|v| v[1].bytes = 2000), "b");
        // a small copy never, however large its file is
        assert_eq!(with(&|v| { v[0].w = 1000; v[0].h = 750; v[0].bytes = 9000; }), "b");
        // noise on two of them would look sharp, so blur the first one instead
        assert_eq!(with(&|v| { let old = small(1, 0).rgba; let mut s = small(1, 0); for y in 2..118 { for x in 2..158 { for c in 0..3 { let i = (y * 160 + x) * 4 + c; s.rgba[i] = ((0..5).flat_map(|a| (0..5).map(move |b| (a, b))).map(|(a, b)| old[((y + a - 2) * 160 + x + b - 2) * 4 + c] as u32).sum::<u32>() / 25) as u8; } } } v[0].look = Look::new(&s); v[0].bytes = 1001; }), "a");
    }

    #[test]
    fn empty_or_broken_pictures() {
        let mut s = small(1, 0);
        s.rgba.pop();
        assert!(Look::new(&s).is_none());
        s.rgba = vec![255; 160 * 120 * 4];
        assert!(Look::new(&s).is_none() && Look::new(&Small { w: 1, h: 1, rgba: vec![0; 4] }).is_none());
        assert!(group(vec![Photo { look: None, ..photo("a", 1, 0) }, Photo { look: None, ..photo("b", 1, 0) }, photo("c", 1, 0)]).is_empty());
    }

    #[test]
    fn a_long_series_does_not_become_one_group() {
        let g = group((0..12).map(|i| photo(&format!("{i:02}"), 1, i * 8)).collect());
        assert!(g.len() > 1 && g.iter().all(|g| g.files.len() < 8), "{:?}", names(&g));
    }
}
