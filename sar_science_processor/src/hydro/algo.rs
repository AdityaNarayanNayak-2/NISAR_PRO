//! Algorithms used by `nisar_hydro`: histogram thresholds, cleaning, k-means, temporal
//! statistics, polygon masks. All work on dB or linear arrays with NaN = no data.
use anyhow::{bail, Context, Result};
use ndarray::{Array2, Axis, Zip};
use rayon::prelude::*;

use super::raster::{Grid, M2_PER_ACRE};

// ───────────────────────────── thresholds ─────────────────────────────

/// Histogram of finite values in [lo, hi).
pub fn histogram(values: &[f32], lo: f32, hi: f32, bins: usize) -> Vec<f64> {
    let mut h = vec![0f64; bins];
    let w = (hi - lo) / bins as f32;
    for &v in values {
        if v.is_finite() && v >= lo && v < hi {
            let b = (((v - lo) / w) as usize).min(bins - 1);
            h[b] += 1.0;
        }
    }
    h
}

/// Otsu threshold (maximum between-class variance).
pub fn otsu(values: &[f32], lo: f32, hi: f32, bins: usize) -> Option<f32> {
    let h = histogram(values, lo, hi, bins);
    let total: f64 = h.iter().sum();
    if total < 2.0 {
        return None;
    }
    let w = (hi - lo) as f64 / bins as f64;
    let centre = |i: usize| lo as f64 + (i as f64 + 0.5) * w;
    let sum_all: f64 = h.iter().enumerate().map(|(i, &c)| c * centre(i)).sum();
    let (mut w0, mut s0, mut best, mut best_i) = (0f64, 0f64, -1f64, None);
    for i in 0..bins - 1 {
        w0 += h[i];
        s0 += h[i] * centre(i);
        let w1 = total - w0;
        if w0 == 0.0 || w1 == 0.0 {
            continue;
        }
        let m0 = s0 / w0;
        let m1 = (sum_all - s0) / w1;
        let between = w0 * w1 * (m0 - m1) * (m0 - m1);
        if between > best * (1.0 + 1e-12) {
            best = between;
            best_i = Some((i, i));
        } else if between >= best * (1.0 - 1e-12) {
            // A flat maximum (empty bins between the modes): keep the middle of it.
            if let Some((a, _)) = best_i {
                best_i = Some((a, i));
            }
        }
    }
    best_i.map(|(a, b)| (lo as f64 + ((a + b) as f64 / 2.0 + 1.0) * w) as f32)
}

/// Kittler–Illingworth minimum-error threshold.
pub fn kittler_illingworth(values: &[f32], lo: f32, hi: f32, bins: usize) -> Option<f32> {
    let h = histogram(values, lo, hi, bins);
    let total: f64 = h.iter().sum();
    if total < 2.0 {
        return None;
    }
    let w = (hi - lo) as f64 / bins as f64;
    let centre = |i: usize| lo as f64 + (i as f64 + 0.5) * w;
    let mut best = f64::MAX;
    let mut best_i = None;
    for t in 1..bins - 1 {
        let (mut p0, mut m0, mut p1, mut m1) = (0f64, 0f64, 0f64, 0f64);
        for i in 0..=t {
            p0 += h[i];
            m0 += h[i] * centre(i);
        }
        for i in t + 1..bins {
            p1 += h[i];
            m1 += h[i] * centre(i);
        }
        if p0 < 1.0 || p1 < 1.0 {
            continue;
        }
        m0 /= p0;
        m1 /= p1;
        let (mut v0, mut v1) = (0f64, 0f64);
        for i in 0..=t {
            v0 += h[i] * (centre(i) - m0).powi(2);
        }
        for i in t + 1..bins {
            v1 += h[i] * (centre(i) - m1).powi(2);
        }
        v0 /= p0;
        v1 /= p1;
        if v0 <= 1e-12 || v1 <= 1e-12 {
            continue;
        }
        let (q0, q1) = (p0 / total, p1 / total);
        let j = 1.0 + 2.0 * (q0 * v0.sqrt().ln() + q1 * v1.sqrt().ln()) - 2.0 * (q0 * q0.ln() + q1 * q1.ln());
        if j < best {
            best = j;
            best_i = Some(t);
        }
    }
    best_i.map(|i| (lo as f64 + (i as f64 + 1.0) * w) as f32)
}

/// Finite values without the darkest and brightest `pct` % of them. A few extreme pixels (radar
/// noise floor, zero-filled borders, corner reflectors) can otherwise pull Otsu, KI and Ashman's D
/// to a "class" of a handful of pixels (Sen1Floods11 check: a 45 % water chip got a -36 dB cut).
pub fn trim_tails(values: &[f32], pct: f64) -> Vec<f32> {
    let mut v: Vec<f32> = values.iter().copied().filter(|x| x.is_finite()).collect();
    let n = v.len();
    let k = (n as f64 * pct / 100.0) as usize;
    if n < 100 || k == 0 {
        return v;
    }
    let mut s = v.clone();
    let lo = *s.select_nth_unstable_by(k, f32::total_cmp).1;
    let hi = *s.select_nth_unstable_by(n - 1 - k, f32::total_cmp).1;
    v.retain(|&x| x >= lo && x <= hi);
    v
}

/// Kittler–Illingworth, checked: its criterion can have a minimum in a histogram tail. If the KI cut
/// is not between the two Otsu class means, the Otsu cut is used instead. Returns (cut, used Otsu).
pub fn ki_checked(values: &[f32], lo: f32, hi: f32, bins: usize) -> Option<(f32, bool)> {
    let k = kittler_illingworth(values, lo, hi, bins);
    let o = otsu(values, lo, hi, bins);
    match (k, o.and_then(|o| split_stats(values, o).map(|s| (o, s)))) {
        (Some(k), Some((o, s))) if (k as f64) <= s.mean_below_db || (k as f64) >= s.mean_above_db => Some((o, true)),
        (Some(k), _) => Some((k, false)),
        (None, _) => o.map(|o| (o, true)),
    }
}

/// Share of extreme pixels left out of every threshold and of Ashman's D (each end).
pub const TRIM_PCT: f64 = 0.5;

/// Two-class statistics around a threshold: means, standard deviations, Ashman's D
/// (D > 2 means the two classes are clearly separated) and the share below.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Split {
    pub mean_below_db: f64,
    pub mean_above_db: f64,
    pub std_below_db: f64,
    pub std_above_db: f64,
    pub ashman_d: f64,
    pub fraction_below: f64,
}

pub fn split_stats(values: &[f32], thr: f32) -> Option<Split> {
    let (mut n0, mut s0, mut q0, mut n1, mut s1, mut q1) = (0f64, 0f64, 0f64, 0f64, 0f64, 0f64);
    for &v in values {
        if !v.is_finite() {
            continue;
        }
        let v = v as f64;
        if v < thr as f64 {
            n0 += 1.0;
            s0 += v;
            q0 += v * v;
        } else {
            n1 += 1.0;
            s1 += v;
            q1 += v * v;
        }
    }
    if n0 < 2.0 || n1 < 2.0 {
        return None;
    }
    let (m0, m1) = (s0 / n0, s1 / n1);
    let (v0, v1) = ((q0 / n0 - m0 * m0).max(0.0), (q1 / n1 - m1 * m1).max(0.0));
    let d = 2f64.sqrt() * (m1 - m0).abs() / (v0 + v1).sqrt().max(1e-9);
    Some(Split { mean_below_db: m0, mean_above_db: m1, std_below_db: v0.sqrt(), std_above_db: v1.sqrt(), ashman_d: d, fraction_below: n0 / (n0 + n1) })
}

/// Percentiles of finite values (p in 0..100).
pub fn percentiles(a: &Array2<f32>, ps: &[f64]) -> Vec<f64> {
    let mut v: Vec<f32> = a.iter().copied().filter(|x| x.is_finite()).collect();
    if v.is_empty() {
        return vec![f64::NAN; ps.len()];
    }
    v.par_sort_unstable_by(|a, b| a.total_cmp(b));
    ps.iter().map(|p| v[((p / 100.0) * (v.len() - 1) as f64).round() as usize] as f64).collect()
}

// ───────────────────────────── filters / masks ─────────────────────────────

/// 3 × 3 median over valid neighbours (NaN stays NaN).
pub fn median3(a: &Array2<f32>) -> Array2<f32> {
    let (h, w) = a.dim();
    let mut out = Array2::<f32>::from_elem((h, w), f32::NAN);
    out.axis_iter_mut(Axis(0)).into_par_iter().enumerate().for_each(|(r, mut row)| {
        let mut buf = [0f32; 9];
        for c in 0..w {
            if !a[[r, c]].is_finite() {
                continue;
            }
            let mut n = 0;
            for rr in r.saturating_sub(1)..(r + 2).min(h) {
                for cc in c.saturating_sub(1)..(c + 2).min(w) {
                    let v = a[[rr, cc]];
                    if v.is_finite() {
                        buf[n] = v;
                        n += 1;
                    }
                }
            }
            let s = &mut buf[..n];
            s.sort_by(|x, y| x.total_cmp(y));
            row[c] = if n % 2 == 1 { s[n / 2] } else { 0.5 * (s[n / 2 - 1] + s[n / 2]) };
        }
    });
    out
}

/// Remove `true` regions (8-connected) smaller than `min_px`. Returns the regions kept.
pub fn remove_small(mask: &mut Array2<bool>, min_px: usize) -> usize {
    let (h, w) = mask.dim();
    let mut seen = Array2::<bool>::from_elem((h, w), false);
    let mut stack = Vec::new();
    let mut comp = Vec::new();
    let mut kept = 0;
    for r0 in 0..h {
        for c0 in 0..w {
            if !mask[[r0, c0]] || seen[[r0, c0]] {
                continue;
            }
            comp.clear();
            stack.push((r0, c0));
            seen[[r0, c0]] = true;
            while let Some((r, c)) = stack.pop() {
                comp.push((r, c));
                for rr in r.saturating_sub(1)..(r + 2).min(h) {
                    for cc in c.saturating_sub(1)..(c + 2).min(w) {
                        if mask[[rr, cc]] && !seen[[rr, cc]] {
                            seen[[rr, cc]] = true;
                            stack.push((rr, cc));
                        }
                    }
                }
            }
            if comp.len() < min_px {
                for &(r, c) in &comp {
                    mask[[r, c]] = false;
                }
            } else {
                kept += 1;
            }
        }
    }
    kept
}

/// Drop valid pixels within `px` (chessboard distance) of an invalid pixel. The outside of the
/// array counts as valid: a crop border is not a swath edge (same rule as the kit).
pub fn cut_edge(valid: &Array2<bool>, px: usize) -> Array2<bool> {
    if px == 0 || valid.iter().all(|v| *v) || !valid.iter().any(|v| *v) {
        return valid.clone();
    }
    let (h, w) = valid.dim();
    let big = u32::MAX / 2;
    let mut d = Array2::<u32>::from_elem((h, w), big);
    Zip::from(&mut d).and(valid).for_each(|d, &v| {
        if !v {
            *d = 0
        }
    });
    for r in 0..h {
        for c in 0..w {
            let mut m = d[[r, c]];
            if m == 0 {
                continue;
            }
            if r > 0 {
                m = m.min(d[[r - 1, c]] + 1);
                if c > 0 {
                    m = m.min(d[[r - 1, c - 1]] + 1);
                }
                if c + 1 < w {
                    m = m.min(d[[r - 1, c + 1]] + 1);
                }
            }
            if c > 0 {
                m = m.min(d[[r, c - 1]] + 1);
            }
            d[[r, c]] = m;
        }
    }
    for r in (0..h).rev() {
        for c in (0..w).rev() {
            let mut m = d[[r, c]];
            if m == 0 {
                continue;
            }
            if r + 1 < h {
                m = m.min(d[[r + 1, c]] + 1);
                if c > 0 {
                    m = m.min(d[[r + 1, c - 1]] + 1);
                }
                if c + 1 < w {
                    m = m.min(d[[r + 1, c + 1]] + 1);
                }
            }
            if c + 1 < w {
                m = m.min(d[[r, c + 1]] + 1);
            }
            d[[r, c]] = m;
        }
    }
    let mut out = valid.clone();
    Zip::from(&mut out).and(&d).for_each(|o, &dd| *o = *o && dd as usize > px);
    out
}

// ───────────────────────────── areas ─────────────────────────────

#[derive(Debug, Clone, Copy, serde::Serialize, Default)]
pub struct AreaKm2 {
    pub pixels: u64,
    pub km2: f64,
    pub acres: f64,
}

impl AreaKm2 {
    pub fn text(&self) -> String {
        format!("{:.2} km² ({:.0} acres)", self.km2, self.acres)
    }
}

pub fn area_of(mask: &Array2<bool>, g: &Grid) -> AreaKm2 {
    let mut m2 = 0f64;
    let mut n = 0u64;
    for (r, row) in mask.axis_iter(Axis(0)).enumerate() {
        let k = row.iter().filter(|v| **v).count() as u64;
        n += k;
        m2 += k as f64 * g.pixel_area_m2(r);
    }
    AreaKm2 { pixels: n, km2: m2 / 1e6, acres: m2 / M2_PER_ACRE }
}

pub fn area_of_class(cls: &Array2<u8>, value: u8, g: &Grid) -> AreaKm2 {
    area_of(&cls.mapv(|v| v == value), g)
}

// ───────────────────────────── water ─────────────────────────────

#[derive(Debug, Clone, serde::Serialize)]
pub struct WaterResult {
    pub threshold_db: f32,
    pub threshold_source: String,
    pub otsu_db: Option<f32>,
    pub ki_db: Option<f32>,
    pub split: Option<Split>,
    pub regions_kept: usize,
    pub valid: AreaKm2,
    pub water: AreaKm2,
}

/// How to pick the single-date water threshold.
#[derive(Debug, Clone, Copy)]
pub enum ThrRule {
    /// Otsu on the pixels of bimodal tiles whose dark class is water-like (default)
    Tiled { dark_mean_max_db: f32 },
    Otsu,
    Ki,
    Fixed(f32),
}

impl ThrRule {
    pub fn parse(s: &str) -> Result<ThrRule> {
        Ok(match s.to_ascii_lowercase().as_str() {
            "auto" | "tiled" => ThrRule::Tiled { dark_mean_max_db: f32::NAN },
            "otsu" => ThrRule::Otsu,
            "ki" | "kittler" => ThrRule::Ki,
            x => ThrRule::Fixed(x.parse::<f32>().with_context(|| format!("--thr must be otsu, ki or a dB number, got {x}"))?),
        })
    }
}

/// Tile-based threshold (after Martinis et al. 2009/2015 and Chini et al. 2017): split the image
/// into `tile` × `tile` pixel tiles, keep tiles whose histogram is clearly two-class
/// (Otsu split with Ashman D >= 2, each class >= 10 % of the tile) and whose dark class mean is
/// below `dark_mean_max_db` (water-like, not just a dark field), then Kittler–Illingworth on
/// all kept pixels.
/// Returns (threshold, tiles kept, tiles with enough data).
pub fn tiled_threshold(db: &Array2<f32>, valid: &Array2<bool>, tile: usize, dark_mean_max_db: f32) -> Option<(f32, usize, usize)> {
    let (h, w) = db.dim();
    let mut tiles = Vec::new();
    for r in (0..h).step_by(tile) {
        for c in (0..w).step_by(tile) {
            tiles.push((r, c));
        }
    }
    let res: Vec<Option<Vec<f32>>> = tiles
        .par_iter()
        .map(|&(r, c)| {
            let mut v = Vec::with_capacity(tile * tile);
            for rr in r..(r + tile).min(h) {
                for cc in c..(c + tile).min(w) {
                    let x = db[[rr, cc]];
                    if valid[[rr, cc]] && x.is_finite() {
                        v.push(x);
                    }
                }
            }
            if v.len() < tile * tile / 2 {
                return None;
            }
            Some(trim_tails(&v, TRIM_PCT))
        })
        .collect();
    let with_data = res.iter().filter(|x| x.is_some()).count();
    let kept: Vec<Vec<f32>> = res
        .into_par_iter()
        .flatten()
        .filter(|v| {
            let Some(t) = otsu(v, -40.0, 10.0, 250) else { return false };
            let Some(s) = split_stats(v, t) else { return false };
            s.ashman_d >= 2.0 && s.fraction_below >= 0.1 && s.fraction_below <= 0.9 && (s.mean_below_db as f32) < dark_mean_max_db
        })
        .collect();
    if kept.is_empty() {
        return None;
    }
    let n = kept.len();
    let all: Vec<f32> = trim_tails(&kept.into_iter().flatten().collect::<Vec<f32>>(), TRIM_PCT);
    // Minimum-error (KI) on the kept pixels: copes with a small water class better than Otsu.
    ki_checked(&all, -40.0, 10.0, 500).map(|(t, _)| (t, n, with_data))
}

/// Water on one date: median 3 × 3 on dB, threshold, drop regions < `min_px`.
pub fn water_mask(db: &Array2<f32>, valid: &Array2<bool>, rule: ThrRule, min_px: usize, g: &Grid) -> (Array2<bool>, WaterResult) {
    let med = median3(db);
    let all: Vec<f32> = med.iter().zip(valid.iter()).filter(|(v, ok)| **ok && v.is_finite()).map(|(v, _)| *v).collect();
    // Thresholds and Ashman's D ignore the darkest / brightest TRIM_PCT % (extreme pixels).
    let vals = trim_tails(&all, TRIM_PCT);
    let (lo, hi, bins) = (-40.0f32, 10.0f32, 500usize);
    let o = otsu(&vals, lo, hi, bins);
    // Plain KI here; the check against the Otsu class means is used only inside the tiled rule
    // (Sen1Floods11 train + valid chips: it helps there, IoU 0.37 -> 0.42 VH, and hurts plain KI, 0.34 -> 0.20).
    let k = kittler_illingworth(&vals, lo, hi, bins);
    let (thr, src) = match rule {
        ThrRule::Tiled { dark_mean_max_db } => match tiled_threshold(&med, valid, 64, dark_mean_max_db) {
            Some((t, k, n)) => (t, format!("tiled KI on {k} of {n} tiles (bimodal, dark class mean < {dark_mean_max_db} dB)")),
            // No tile looks like water next to land: a whole-image cut would split land from land
            // (Sen1Floods11: such chips held 3 % of the water and scored IoU 0.02). Map no water.
            None => (f32::NAN, "no water-like tiles: no reliable threshold, no water mapped (give --thr to force one)".to_string()),
        },
        ThrRule::Otsu => (o.unwrap_or(-15.0), if o.is_some() { "otsu".to_string() } else { "otsu failed, -15 dB".to_string() }),
        ThrRule::Ki => (k.unwrap_or(-15.0), if k.is_some() { "kittler-illingworth".to_string() } else { "ki failed, -15 dB".to_string() }),
        ThrRule::Fixed(t) => (t, "fixed".to_string()),
    };
    let mut m = Array2::<bool>::from_elem(db.dim(), false);
    Zip::from(&mut m).and(&med).and(valid).for_each(|m, &v, &ok| *m = ok && v.is_finite() && v < thr);
    let kept = remove_small(&mut m, min_px);
    let res = WaterResult {
        threshold_db: thr,
        threshold_source: src,
        otsu_db: o,
        ki_db: k,
        split: split_stats(&vals, thr),
        regions_kept: kept,
        valid: area_of(valid, g),
        water: area_of(&m, g),
    };
    (m, res)
}

// ───────────────────────────── k-means ─────────────────────────────

/// Unsupervised classes from per-pixel features (rows = pixels). Deterministic (seeded
/// k-means++ on a sample, then Lloyd iterations on the sample, then every pixel assigned).
/// Classes are renumbered 1..k by the mean of the first feature, darkest first.
pub fn kmeans(features: &[Vec<f32>], k: usize, iters: usize, sample: usize) -> (Vec<u8>, Vec<Vec<f32>>) {
    let n = features.len();
    if n == 0 || k == 0 {
        return (vec![], vec![]);
    }
    let d = features[0].len();
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let step = (n / sample.max(1)).max(1);
    let samp: Vec<&Vec<f32>> = features.iter().step_by(step).collect();
    let dist = |a: &[f32], b: &[f32]| -> f32 { a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum() };
    let mut cents: Vec<Vec<f32>> = vec![samp[(rnd() as usize) % samp.len()].clone()];
    while cents.len() < k.min(samp.len()) {
        let ds: Vec<f32> = samp.par_iter().map(|p| cents.iter().map(|c| dist(p, c)).fold(f32::MAX, f32::min)).collect();
        let tot: f64 = ds.iter().map(|x| *x as f64).sum();
        if tot <= 0.0 {
            break;
        }
        let mut t = (rnd() % 1_000_000) as f64 / 1_000_000.0 * tot;
        let mut pick = 0;
        for (i, &x) in ds.iter().enumerate() {
            t -= x as f64;
            if t <= 0.0 {
                pick = i;
                break;
            }
        }
        cents.push(samp[pick].clone());
    }
    let nearest = |p: &[f32], cs: &[Vec<f32>]| -> usize {
        let mut b = 0;
        let mut bd = f32::MAX;
        for (i, c) in cs.iter().enumerate() {
            let x = dist(p, c);
            if x < bd {
                bd = x;
                b = i;
            }
        }
        b
    };
    for _ in 0..iters {
        let lab: Vec<usize> = samp.par_iter().map(|p| nearest(p, &cents)).collect();
        let mut sums = vec![vec![0f64; d]; cents.len()];
        let mut cnt = vec![0usize; cents.len()];
        for (p, &l) in samp.iter().zip(&lab) {
            cnt[l] += 1;
            for j in 0..d {
                sums[l][j] += p[j] as f64;
            }
        }
        let mut moved = 0f32;
        for i in 0..cents.len() {
            if cnt[i] == 0 {
                continue;
            }
            let nc: Vec<f32> = sums[i].iter().map(|s| (*s / cnt[i] as f64) as f32).collect();
            moved = moved.max(dist(&nc, &cents[i]));
            cents[i] = nc;
        }
        if moved < 1e-6 {
            break;
        }
    }
    let mut order: Vec<usize> = (0..cents.len()).collect();
    order.sort_by(|&a, &b| cents[a][0].total_cmp(&cents[b][0]));
    let mut rank = vec![0u8; cents.len()];
    for (r, &i) in order.iter().enumerate() {
        rank[i] = (r + 1) as u8;
    }
    let labels: Vec<u8> = features.par_iter().map(|p| rank[nearest(p, &cents)]).collect();
    let sorted: Vec<Vec<f32>> = order.iter().map(|&i| cents[i].clone()).collect();
    (labels, sorted)
}

// ───────────────────────────── polygons ─────────────────────────────

/// Rings (in grid projected coordinates) of every polygon in a GeoJSON geometry/feature.
pub fn geojson_polygons(v: &serde_json::Value, g: &Grid) -> Result<Vec<(String, Vec<Vec<(f64, f64)>>)>> {
    let mut out = Vec::new();
    fn ring(g: &Grid, r: &serde_json::Value) -> Result<Vec<(f64, f64)>> {
        r.as_array()
            .context("ring is not an array")?
            .iter()
            .map(|p| {
                let a = p.as_array().context("point is not an array")?;
                let lon = a.first().and_then(|x| x.as_f64()).context("bad lon")?;
                let lat = a.get(1).and_then(|x| x.as_f64()).context("bad lat")?;
                g.to_xy(lat, lon)
            })
            .collect()
    }
    fn geom(g: &Grid, name: String, geo: &serde_json::Value, out: &mut Vec<(String, Vec<Vec<(f64, f64)>>)>) -> Result<()> {
        let t = geo.get("type").and_then(|t| t.as_str()).unwrap_or("");
        let c = geo.get("coordinates");
        match t {
            "Polygon" => {
                let rings = c.and_then(|c| c.as_array()).context("Polygon without coordinates")?.iter().map(|r| ring(g, r)).collect::<Result<_>>()?;
                out.push((name, rings));
            }
            "MultiPolygon" => {
                let mut rings = Vec::new();
                for p in c.and_then(|c| c.as_array()).context("MultiPolygon without coordinates")? {
                    for r in p.as_array().context("bad polygon")? {
                        rings.push(ring(g, r)?);
                    }
                }
                out.push((name, rings));
            }
            "GeometryCollection" => {
                for (i, gg) in geo.get("geometries").and_then(|x| x.as_array()).into_iter().flatten().enumerate() {
                    geom(g, format!("{name}#{i}"), gg, out)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    let props_name = |f: &serde_json::Value, i: usize| -> String {
        let p = f.get("properties");
        for key in ["name", "NAME", "district", "DISTRICT", "dtname", "DIST_NAME", "id", "ID"] {
            if let Some(s) = p.and_then(|p| p.get(key)) {
                if let Some(t) = s.as_str() {
                    return t.to_string();
                }
                if !s.is_null() {
                    return s.to_string();
                }
            }
        }
        format!("feature {}", i + 1)
    };
    match v.get("type").and_then(|t| t.as_str()) {
        Some("FeatureCollection") => {
            for (i, f) in v.get("features").and_then(|f| f.as_array()).context("no features")?.iter().enumerate() {
                if let Some(gm) = f.get("geometry") {
                    geom(g, props_name(f, i), gm, &mut out)?;
                }
            }
        }
        Some("Feature") => geom(g, props_name(v, 0), v.get("geometry").context("Feature without geometry")?, &mut out)?,
        Some(_) => geom(g, "polygon".into(), v, &mut out)?,
        None => bail!("not GeoJSON"),
    }
    if out.is_empty() {
        bail!("no Polygon/MultiPolygon in the GeoJSON");
    }
    Ok(out)
}

/// Pixels whose centre is inside the rings (even-odd rule, so holes work).
pub fn rasterize(rings: &[Vec<(f64, f64)>], g: &Grid) -> Array2<bool> {
    let mut m = Array2::<bool>::from_elem((g.rows, g.cols), false);
    m.axis_iter_mut(Axis(0)).into_par_iter().enumerate().for_each(|(r, mut row)| {
        let y = g.y_ul - (r as f64 + 0.5) * g.dy;
        let mut xs: Vec<f64> = Vec::new();
        for ring in rings {
            let n = ring.len();
            for i in 0..n {
                let (x1, y1) = ring[i];
                let (x2, y2) = ring[(i + 1) % n];
                if (y1 > y) != (y2 > y) {
                    xs.push(x1 + (y - y1) * (x2 - x1) / (y2 - y1));
                }
            }
        }
        xs.sort_by(|a, b| a.total_cmp(b));
        for pair in xs.chunks(2) {
            if pair.len() < 2 {
                break;
            }
            let c0 = ((pair[0] - g.x_ul) / g.dx - 0.5).ceil().max(0.0) as usize;
            let c1 = ((pair[1] - g.x_ul) / g.dx - 0.5).floor();
            if c1 < 0.0 {
                continue;
            }
            for c in c0..=(c1 as usize).min(g.cols.saturating_sub(1)) {
                row[c] = !row[c];
            }
        }
    });
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(n: usize) -> Grid {
        Grid { epsg: 32645, x_ul: 0.0, y_ul: 1000.0, dx: 10.0, dy: 10.0, rows: n, cols: n }
    }

    #[test]
    fn otsu_and_ki_split_two_modes() {
        let mut v = Vec::new();
        for i in 0..2000 {
            v.push(-22.0 + (i % 20) as f32 * 0.1);
            v.push(-8.0 + (i % 30) as f32 * 0.1);
        }
        let o = otsu(&v, -40.0, 10.0, 500).unwrap();
        let k = kittler_illingworth(&v, -40.0, 10.0, 500).unwrap();
        assert!(o > -20.0 && o < -8.0, "otsu {o}");
        assert!(k > -20.05 && k < -8.0, "ki {k}"); // any value in the empty gap separates the modes
        let s = split_stats(&v, o).unwrap();
        assert!(s.ashman_d > 2.0);
        assert!((s.fraction_below - 0.5).abs() < 1e-9);
    }

    #[test]
    fn small_regions_removed() {
        let mut m = Array2::<bool>::from_elem((10, 10), false);
        m[[0, 0]] = true;
        for r in 4..7 {
            for c in 4..7 {
                m[[r, c]] = true;
            }
        }
        let kept = remove_small(&mut m, 8);
        assert_eq!(kept, 1);
        assert!(!m[[0, 0]]);
        assert_eq!(m.iter().filter(|v| **v).count(), 9);
    }

    #[test]
    fn edge_cut_counts_only_real_edges() {
        let mut v = Array2::<bool>::from_elem((20, 20), true);
        assert_eq!(cut_edge(&v, 3).iter().filter(|x| **x).count(), 400);
        for r in 0..20 {
            v[[r, 0]] = false;
        }
        let c = cut_edge(&v, 3);
        // columns 1..=3 are within 3 px of column 0
        assert!(!c[[10, 3]]);
        assert!(c[[10, 4]]);
        assert_eq!(c.iter().filter(|x| **x).count(), 20 * 16);
    }

    #[test]
    fn kmeans_finds_two_groups_ordered() {
        let mut f = Vec::new();
        for i in 0..500 {
            f.push(vec![-20.0 + (i % 5) as f32 * 0.1, -25.0]);
            f.push(vec![-5.0 + (i % 5) as f32 * 0.1, -12.0]);
        }
        let (lab, c) = kmeans(&f, 2, 50, 10_000);
        assert_eq!(c.len(), 2);
        assert!(c[0][0] < c[1][0]);
        assert_eq!(lab[0], 1);
        assert_eq!(lab[1], 2);
    }

    #[test]
    fn polygon_with_hole() {
        let gr = g(100); // 1 km square, 10 m pixels; y from 1000 down to 0
        let outer = vec![(100.0, 100.0), (900.0, 100.0), (900.0, 900.0), (100.0, 900.0)];
        let hole = vec![(400.0, 400.0), (600.0, 400.0), (600.0, 600.0), (400.0, 600.0)];
        let m = rasterize(&[outer, hole], &gr);
        let n = m.iter().filter(|v| **v).count();
        assert_eq!(n, 80 * 80 - 20 * 20);
        let a = area_of(&m, &gr);
        assert!((a.km2 - 0.6).abs() < 1e-9);
        assert!((a.acres - 600_000.0 / M2_PER_ACRE).abs() < 1e-6);
    }

    #[test]
    fn water_mask_on_synthetic_lake() {
        let gr = g(60);
        let mut db = Array2::<f32>::from_elem((60, 60), -8.0);
        for r in 20..40 {
            for c in 20..40 {
                db[[r, c]] = -22.0;
            }
        }
        for (i, v) in db.iter_mut().enumerate() {
            *v += ((i * 7919) % 13) as f32 * 0.1;
        }
        let valid = db.mapv(|v| v.is_finite());
        let (m, res) = water_mask(&db, &valid, ThrRule::Otsu, 8, &gr);
        assert_eq!(m.iter().filter(|v| **v).count(), 396); // median 3x3 rounds the 4 corners
        assert!((res.water.km2 - 0.0396).abs() < 1e-9);
    }

    /// A few extreme dark pixels must not become the "water class" (Sen1Floods11 India_747992).
    #[test]
    fn extreme_pixels_do_not_pull_the_cut() {
        let mut v = Vec::new();
        for i in 0..10_000 {
            let j = (i % 40) as f32 * 0.05;
            v.push(if i % 10 < 4 { -21.0 + j } else { -10.0 + j });
        }
        v.extend(std::iter::repeat(-39.5).take(10));
        let t = trim_tails(&v, TRIM_PCT);
        let o = otsu(&t, -40.0, 10.0, 500).unwrap();
        assert!(o > -20.0 && o < -10.0, "otsu {o}");
        let (k, _) = ki_checked(&t, -40.0, 10.0, 500).unwrap();
        assert!(k > -21.0 && k < -8.0, "ki {k}");
        let s = split_stats(&t, o).unwrap();
        assert!(s.fraction_below > 0.3);
    }

    /// Land only (no water-like tile): the auto rule maps no water instead of splitting land.
    #[test]
    fn no_water_tiles_means_no_water() {
        let n = 128;
        let gr = g(n);
        let mut db = Array2::<f32>::from_elem((n, n), -9.0);
        for (i, v) in db.iter_mut().enumerate() {
            *v += if (i / 7) % 2 == 0 { -3.0 } else { 0.0 } + ((i * 7919) % 13) as f32 * 0.1;
        }
        let valid = db.mapv(|v| v.is_finite());
        let (m, res) = water_mask(&db, &valid, ThrRule::Tiled { dark_mean_max_db: -15.0 }, 8, &gr);
        assert_eq!(m.iter().filter(|v| **v).count(), 0);
        assert!(res.threshold_db.is_nan());
        assert!(res.threshold_source.starts_with("no water-like tiles"));
    }
}

// ───────────────────────────── terrain: slope and flood depth ─────────────────────────────

/// Terrain slope in percent (100 × rise / run) from heights on grid `g` (central differences,
/// one-sided at edges and next to NaN). Pixel size in metres; EPSG:4326 uses 111,320 m per degree
/// with cos(latitude) across.
pub fn slope_pct(dem: &Array2<f32>, g: &Grid) -> Array2<f32> {
    let (h, w) = dem.dim();
    let mut out = Array2::<f32>::from_elem((h, w), f32::NAN);
    out.axis_iter_mut(Axis(0)).into_par_iter().enumerate().for_each(|(r, mut row)| {
        let (mx, my) = if g.geographic() {
            let lat = g.y_ul - (r as f64 + 0.5) * g.dy;
            (g.dx * 111_320.0 * lat.to_radians().cos(), g.dy * 111_320.0)
        } else {
            (g.dx, g.dy)
        };
        let at = |rr: usize, cc: usize| dem[[rr, cc]];
        for c in 0..w {
            let z = at(r, c);
            if !z.is_finite() {
                continue;
            }
            let d = |a: Option<f32>, b: Option<f32>, step: f64| -> Option<f64> {
                match (a.filter(|v| v.is_finite()), b.filter(|v| v.is_finite())) {
                    (Some(p), Some(q)) => Some((q - p) as f64 / (2.0 * step)),
                    (Some(p), None) => Some((z - p) as f64 / step),
                    (None, Some(q)) => Some((q - z) as f64 / step),
                    _ => None,
                }
            };
            let gx = d(c.checked_sub(1).map(|cc| at(r, cc)), (c + 1 < w).then(|| at(r, c + 1)), mx);
            let gy = d(r.checked_sub(1).map(|rr| at(rr, c)), (r + 1 < h).then(|| at(r + 1, c)), my);
            if let (Some(a), Some(b)) = (gx, gy) {
                row[c] = (100.0 * (a * a + b * b).sqrt()) as f32;
            }
        }
    });
    out
}

/// Flood depth from a water map and terrain heights, after FwDET (Cohen et al. 2018, simplified).
/// Edge pixels = water pixels that touch land (8 neighbours); their terrain height is the water
/// level there. Every other water pixel takes the level of the nearest edge pixel (breadth-first
/// through water), then the level is averaged over a (2·smooth+1)² window of water pixels.
/// Depth = level − terrain, at least 0. Water not connected to any edge stays NaN.
/// Returns (depth m, water level m, number of edge pixels).
pub fn flood_depth(water: &Array2<bool>, land: &Array2<bool>, dem: &Array2<f32>, smooth: usize) -> (Array2<f32>, Array2<f32>, usize) {
    use std::collections::VecDeque;
    let (h, w) = water.dim();
    let mut level = Array2::<f32>::from_elem((h, w), f32::NAN);
    let mut q = VecDeque::new();
    for r in 0..h {
        for c in 0..w {
            if !water[[r, c]] || !dem[[r, c]].is_finite() {
                continue;
            }
            let mut edge = false;
            'n: for dr in -1i64..=1 {
                for dc in -1i64..=1 {
                    let (rr, cc) = (r as i64 + dr, c as i64 + dc);
                    if rr >= 0 && cc >= 0 && (rr as usize) < h && (cc as usize) < w && land[[rr as usize, cc as usize]] {
                        edge = true;
                        break 'n;
                    }
                }
            }
            if edge {
                level[[r, c]] = dem[[r, c]];
                q.push_back((r, c));
            }
        }
    }
    let n_edge = q.len();
    while let Some((r, c)) = q.pop_front() {
        let v = level[[r, c]];
        for dr in -1i64..=1 {
            for dc in -1i64..=1 {
                let (rr, cc) = (r as i64 + dr, c as i64 + dc);
                if rr < 0 || cc < 0 || rr as usize >= h || cc as usize >= w {
                    continue;
                }
                let (rr, cc) = (rr as usize, cc as usize);
                if water[[rr, cc]] && level[[rr, cc]].is_nan() {
                    level[[rr, cc]] = v;
                    q.push_back((rr, cc));
                }
            }
        }
    }
    // mean of the level over the window (summed-area tables, water pixels with a level only)
    if smooth > 0 {
        let mut s = vec![0f64; (h + 1) * (w + 1)];
        let mut n = vec![0u32; (h + 1) * (w + 1)];
        for r in 0..h {
            for c in 0..w {
                let v = level[[r, c]];
                let (a, k) = if v.is_finite() { (v as f64, 1) } else { (0.0, 0) };
                let i = (r + 1) * (w + 1) + c + 1;
                s[i] = a + s[i - 1] + s[i - (w + 1)] - s[i - (w + 1) - 1];
                n[i] = k + n[i - 1] + n[i - (w + 1)] - n[i - (w + 1) - 1];
            }
        }
        let raw = level.clone();
        level.axis_iter_mut(Axis(0)).into_par_iter().enumerate().for_each(|(r, mut row)| {
            let (r0, r1) = (r.saturating_sub(smooth), (r + smooth + 1).min(h));
            for c in 0..w {
                if !raw[[r, c]].is_finite() {
                    continue;
                }
                let (c0, c1) = (c.saturating_sub(smooth), (c + smooth + 1).min(w));
                let box_ = |t: &dyn Fn(usize) -> f64| t(r1 * (w + 1) + c1) - t(r0 * (w + 1) + c1) - t(r1 * (w + 1) + c0) + t(r0 * (w + 1) + c0);
                let sum = box_(&|i| s[i]);
                let cnt = box_(&|i| n[i] as f64);
                row[c] = (sum / cnt.max(1.0)) as f32;
            }
        });
    }
    let mut depth = Array2::<f32>::from_elem((h, w), f32::NAN);
    Zip::from(&mut depth).and(&level).and(dem).and(water).for_each(|d, &l, &z, &wt| {
        if wt && l.is_finite() && z.is_finite() {
            *d = (l - z).max(0.0);
        }
    });
    (depth, level, n_edge)
}

#[cfg(test)]
mod terrain_tests {
    use super::*;

    #[test]
    fn slope_of_a_ramp() {
        // 10 m pixels, height rises 1 m per pixel to the east -> 10 % slope
        let g = Grid { epsg: 32645, x_ul: 0.0, y_ul: 0.0, dx: 10.0, dy: 10.0, rows: 5, cols: 6 };
        let dem = Array2::from_shape_fn((5, 6), |(_, c)| c as f32);
        let s = slope_pct(&dem, &g);
        assert!(s.iter().all(|v| (v - 10.0).abs() < 1e-4), "{s:?}");
    }

    #[test]
    fn depth_in_a_bowl() {
        // 9 x 9 bowl: rim at height 10, floor 4 at the centre; water covers the inner 5 x 5
        let dem = Array2::from_shape_fn((9, 9), |(r, c)| {
            let d = (r as i32 - 4).abs().max((c as i32 - 4).abs()) as f32;
            4.0 + 1.5 * d
        });
        let water = Array2::from_shape_fn((9, 9), |(r, c)| (2..=6).contains(&r) && (2..=6).contains(&c));
        let land = water.mapv(|w| !w);
        let (depth, level, edge) = flood_depth(&water, &land, &dem, 0);
        assert_eq!(edge, 16); // the ring of the 5 x 5
        assert!((level[[4, 4]] - 7.0).abs() < 1e-6); // edge height 4 + 1.5 * 2
        assert!((depth[[4, 4]] - 3.0).abs() < 1e-6);
        assert!(depth[[2, 2]].abs() < 1e-6);
        assert!(depth[[0, 0]].is_nan());
    }
}

// ───────────────────────────── HAND (height above nearest drainage) ─────────────────────────────

#[derive(PartialEq)]
struct Low(f32, u32);
impl Eq for Low {}
impl PartialOrd for Low {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Low {
    // reversed: BinaryHeap pops the lowest height first
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        o.0.total_cmp(&self.0).then(o.1.cmp(&self.1))
    }
}

/// HAND result: height above nearest drainage (m), drainage cells, flow accumulation (km²).
pub struct Hand {
    pub hand: Array2<f32>,
    pub streams: Array2<bool>,
    pub upstream_km2: Array2<f32>,
}

/// Height Above Nearest Drainage (after Rennó et al. 2008 / Nobre et al. 2011) on grid `g`:
/// 1. priority-flood fill (Barnes et al. 2014) with a 1 mm step so every cell drains, cells on the
///    border or next to no-data are outlets;
/// 2. D8 flow to the steepest lower neighbour of the filled surface;
/// 3. flow accumulation; drainage = upstream area ≥ `stream_km2`, plus the outlets;
/// 4. HAND = filled height − filled height of the first drainage cell downstream.
/// An area crop cuts rivers at its border: give a margin or the full scene.
pub fn hand(dem: &Array2<f32>, g: &Grid, stream_km2: f64) -> Hand {
    use std::collections::BinaryHeap;
    let (h, w) = dem.dim();
    let n = h * w;
    let z: Vec<f32> = dem.iter().copied().collect();
    let mut fill = z.clone();
    let mut done = vec![false; n];
    let mut parent = vec![u32::MAX; n];
    let mut order: Vec<u32> = Vec::with_capacity(n);
    let mut pq = BinaryHeap::new();
    let nb = |i: usize| -> [Option<usize>; 8] {
        let (r, c) = ((i / w) as i64, (i % w) as i64);
        let mut o = [None; 8];
        let mut k = 0;
        for dr in -1..=1 {
            for dc in -1..=1 {
                if dr == 0 && dc == 0 {
                    continue;
                }
                let (rr, cc) = (r + dr, c + dc);
                if rr >= 0 && cc >= 0 && rr < h as i64 && cc < w as i64 {
                    o[k] = Some(rr as usize * w + cc as usize);
                }
                k += 1;
            }
        }
        o
    };
    for i in 0..n {
        if !z[i].is_finite() {
            done[i] = true;
            continue;
        }
        let edge = nb(i).iter().any(|q| q.map(|j| !z[j].is_finite()).unwrap_or(true));
        if edge {
            done[i] = true;
            pq.push(Low(z[i], i as u32));
        }
    }
    while let Some(Low(v, i)) = pq.pop() {
        let i = i as usize;
        order.push(i as u32);
        for j in nb(i).into_iter().flatten() {
            if done[j] {
                continue;
            }
            done[j] = true;
            fill[j] = z[j].max(v + 1e-3);
            parent[j] = i as u32;
            pq.push(Low(fill[j], j as u32));
        }
    }
    // D8 receiver: steepest drop on the filled surface (parent if none is lower)
    let mut rec = vec![u32::MAX; n];
    for &i in &order {
        let i = i as usize;
        if parent[i] == u32::MAX {
            continue; // outlet
        }
        let r = (i / w) as f64;
        let (mx, my) = if g.geographic() {
            let lat = g.y_ul - (r + 0.5) * g.dy;
            (g.dx * 111_320.0 * lat.to_radians().cos(), g.dy * 111_320.0)
        } else {
            (g.dx, g.dy)
        };
        let mut best = (0.0f64, parent[i]);
        for j in nb(i).into_iter().flatten() {
            if !fill[j].is_finite() || fill[j] >= fill[i] {
                continue;
            }
            let (dr, dc) = ((j / w) as f64 - r, (j % w) as f64 - (i % w) as f64);
            let s = (fill[i] - fill[j]) as f64 / ((dr * my).powi(2) + (dc * mx).powi(2)).sqrt();
            if s > best.0 {
                best = (s, j as u32);
            }
        }
        rec[i] = best.1;
    }
    let mut acc: Vec<f64> = (0..n).map(|i| if z[i].is_finite() { g.pixel_area_m2(i / w) / 1e6 } else { 0.0 }).collect();
    for &i in order.iter().rev() {
        let i = i as usize;
        if rec[i] != u32::MAX {
            acc[rec[i] as usize] += acc[i];
        }
    }
    let stream: Vec<bool> = (0..n).map(|i| z[i].is_finite() && (acc[i] >= stream_km2 || rec[i] == u32::MAX)).collect();
    let mut base = vec![f32::NAN; n];
    for &i in &order {
        let i = i as usize;
        base[i] = if stream[i] { fill[i] } else { base[rec[i] as usize] };
    }
    let hand = Array2::from_shape_fn((h, w), |(r, c)| {
        let i = r * w + c;
        if z[i].is_finite() {
            (fill[i] - base[i]).max(0.0)
        } else {
            f32::NAN
        }
    });
    Hand {
        hand,
        streams: Array2::from_shape_fn((h, w), |(r, c)| stream[r * w + c]),
        upstream_km2: Array2::from_shape_fn((h, w), |(r, c)| acc[r * w + c] as f32),
    }
}

#[cfg(test)]
mod hand_tests {
    use super::*;

    #[test]
    fn hand_in_a_valley() {
        // V valley: river along column 20 sloping south; sides rise 1 m per pixel
        let (h, w) = (60, 41);
        let g = Grid { epsg: 32645, x_ul: 0.0, y_ul: 0.0, dx: 100.0, dy: 100.0, rows: h, cols: w };
        let dem = Array2::from_shape_fn((h, w), |(r, c)| 100.0 - 0.1 * r as f32 + (c as f32 - 20.0).abs());
        let out = hand(&dem, &g, 0.5);
        assert!(out.streams[[30, 20]], "valley floor must be a stream");
        assert!(!out.streams[[30, 10]]);
        assert!(out.hand[[30, 20]].abs() < 0.01);
        let v = out.hand[[30, 25]];
        assert!((v - 5.0).abs() < 0.2, "HAND 5 px from the river = {v}");
    }
}
