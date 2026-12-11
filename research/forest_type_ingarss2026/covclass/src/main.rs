//! covclass: covariance-matrix classifiers on the InGARSS 2026 Phase II forest-type setup (after the hackathon).
//!
//! Question: would a classifier that works on the polarimetric covariance matrix itself (classic Wishart, or the
//! Bures-Wasserstein pipeline Gemini proposed) have beaten our hackathon random forest (RF)?
//!
//! Same setup as the RF, read from ../inputs (exported by scripts/export_inputs.py with the hackathon functions):
//! the same 80 m grid, labels, chessboard, 36,380 training pixels and 434,447 test pixels. Only the classifier changes.
//!
//! Plan, fixed before any result was seen:
//!   Channel sets (as in the hackathon): L_DP_0902 (2x2, HH/HV powers; the product has no HH-HV term),
//!     S_DP_0902 (2x2 with HH-HV), LS_DP_0902 (block-diagonal L + S), L_DPfromFP_0918 (2x2 HH/HV from the FP product,
//!     with its HH-HV term), L_FP_0918 (3x3 reciprocal covariance C3, k = [HH, sqrt2 (HV+VH)/2, VV]).
//!     A ridge of 1e-6 x tr/d is added to each pixel matrix (numerical safety only).
//!   Filters: px (80 m pixel, as multilooked), box7 (7x7 mean of the covariance matrix, the matrix version of the
//!     RF's ctx7 window), gm5 (Gemini stage 2: 5x5 window, 5 reweighting steps, weights 1 / BW distance to the current
//!     estimate, i.e. a geometric-median style IRLS with a Euclidean update).
//!   Classifiers (no tuning, uniform class priors):
//!     wishart  : min over classes of ln|S_c| + tr(S_c^-1 C), S_c = mean training matrix (Lee et al. 1994)
//!     bw       : min Bures-Wasserstein distance to the class BW barycentre
//!     bwgauss  : Gemini stage 4: isotropic Gaussian on the BW distance, (k/2) (d_BW^2 / s_c^2 + ln s_c^2),
//!                s_c^2 = mean training d_BW^2 to the barycentre, k = real dimension (sum of d^2 over blocks)
//!     +mrf     : Gemini stage 5: Potts ICM, 8 neighbours, weights exp(-d_BW(i,j)/tau) (tau = median neighbour
//!                distance), 5 sweeps, 4-colour order. beta = b x median(best-to-second score gap), b chosen from
//!                {0, 0.25, 0.5, 1, 2, 4} on LIGHT squares only (models fit on light squares with even square-row,
//!                scored on light squares with odd square-row). Test squares are never used to choose anything.
//!   Runs: px: wishart, bw, bwgauss. box7: wishart, bw, bwgauss, wishart+mrf. gm5: bwgauss, bwgauss+mrf (= Gemini's
//!     full pipeline at 80 m). 9 per channel set, 45 in total.
//!   Comparison: macro-F1 on the 434,447 test pixels; block bootstrap over the 276 test squares (1000 replicates),
//!     paired differences against the RF with the same channels (px vs RF pixel, box7/gm5 vs RF ctx7).
//!
//! Added 6 Dec 2026 (second plan, fixed before its results; from research/proposals/tc_rcm_review.md step 1):
//!   tsqda    : tangent-space QDA, the proposal's constant model (phi = [1]). Per block, M0 = AIRM Karcher mean of all
//!              36,380 training matrices; v = log(M0^-1/2 C M0^-1/2) as real coordinates (diagonal, sqrt2 Re/Im of the
//!              off-diagonal; L_DP has no off-diagonal term, so only its 2 diagonal coordinates); blocks concatenated.
//!              One Gaussian per class: mean + Ledoit-Wolf shrunk covariance, uniform priors. Runs: px and box7.
//!   Pass test (stated before running): LS_DP_0902 tsqda_box7 minus wishart_box7, paired 95 % interval above 0.
//!
//! Commands: covclass run [--chan NAME] [--filter px|box7|gm5] [--method NAME]   |   covclass bootstrap
use num_complex::Complex64 as C;
use rayon::prelude::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

mod herm;
use herm::{barycentre, bw2, funm, karcher, sqrtm, H};

const ELIG: [u8; 14] = [5, 14, 16, 29, 33, 34, 36, 37, 83, 85, 90, 93, 126, 127];
const K: usize = 14;
const CHANS: [(&str, &[&str]); 5] = [
    ("L_DP_0902", &["L0902"]),
    ("S_DP_0902", &["S0902"]),
    ("LS_DP_0902", &["L0902", "S0902"]),
    ("L_DPfromFP_0918", &["L0918dp"]),
    ("L_FP_0918", &["L0918fp"]),
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Method {
    Wishart,
    Bw,
    BwGauss,
    TsQda,
}
impl Method {
    fn name(&self) -> &'static str {
        match self {
            Method::Wishart => "wishart",
            Method::Bw => "bw",
            Method::BwGauss => "bwgauss",
            Method::TsQda => "tsqda",
        }
    }
}
const PLAN: [(&str, &[(Method, bool)]); 3] = [
    ("px", &[(Method::Wishart, false), (Method::Bw, false), (Method::BwGauss, false), (Method::TsQda, false)]),
    ("box7", &[(Method::Wishart, false), (Method::Bw, false), (Method::BwGauss, false), (Method::Wishart, true), (Method::TsQda, false)]),
    ("gm5", &[(Method::BwGauss, false), (Method::BwGauss, true)]),
];

fn base() -> PathBuf {
    // data folder (inputs/, outputs/): COVCLASS_DIR, else the folder above this crate
    std::env::var("COVCLASS_DIR").map(PathBuf::from).unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join(".."))
}
fn rd(p: &Path) -> Vec<u8> {
    fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}
fn read_f32(p: &Path) -> Vec<f32> {
    rd(p).chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}
fn read_i32(p: &Path) -> Vec<i32> {
    rd(p).chunks_exact(4).map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}
fn read_u32(p: &Path) -> Vec<u32> {
    rd(p).chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

struct Data {
    h: usize,
    w: usize,
    lab: Vec<u8>,
    test: Vec<u8>,
    sq: Vec<i32>,
    valid: Vec<u8>,
    train: Vec<usize>,
    raw: HashMap<String, Vec<f32>>,
}

fn load(with_terms: bool) -> Data {
    let inp = base().join("inputs");
    let g: Value = serde_json::from_slice(&rd(&inp.join("grid.json"))).unwrap();
    let (h, w) = (g["height"].as_u64().unwrap() as usize, g["width"].as_u64().unwrap() as usize);
    let mut raw = HashMap::new();
    if with_terms {
        for t in g["terms"].as_array().unwrap() {
            let f = t.as_str().unwrap();
            let v = read_f32(&inp.join(f));
            assert_eq!(v.len(), h * w, "{f}");
            raw.insert(f.trim_end_matches(".f32").to_string(), v);
        }
    }
    Data {
        h,
        w,
        lab: rd(&inp.join("labels.u8")),
        test: rd(&inp.join("test.u8")),
        sq: read_i32(&inp.join("square.i32")),
        valid: rd(&inp.join("valid.u8")),
        train: read_u32(&inp.join("train_idx.u32")).into_iter().map(|x| x as usize).collect(),
        raw,
    }
}

fn cidx() -> [u8; 256] {
    let mut m = [255u8; 256];
    for (i, c) in ELIG.iter().enumerate() {
        m[*c as usize] = i as u8;
    }
    m
}

// ---------- matrix planes of one product on the grid ----------
struct MP {
    d: usize,
    p: Vec<Vec<f32>>,
}
fn npl(d: usize) -> usize {
    if d == 2 { 4 } else { 9 }
}
fn to_arr(m: &H) -> [f32; 9] {
    let a = &m.a;
    let mut o = [f32::NAN; 9];
    if m.d == 2 {
        o[..4].copy_from_slice(&[a[0][0].re as f32, a[1][1].re as f32, a[0][1].re as f32, a[0][1].im as f32]);
    } else {
        o = [a[0][0].re, a[1][1].re, a[2][2].re, a[0][1].re, a[0][1].im, a[0][2].re, a[0][2].im, a[1][2].re, a[1][2].im].map(|v| v as f32);
    }
    o
}
fn from_arr(d: usize, o: &[f32; 9]) -> H {
    let mut m = H::zero(d);
    let c = |re: f32, im: f32| C::new(re as f64, im as f64);
    m.a[0][0] = c(o[0], 0.0);
    m.a[1][1] = c(o[1], 0.0);
    if d == 2 {
        m.a[0][1] = c(o[2], o[3]);
    } else {
        m.a[2][2] = c(o[2], 0.0);
        m.a[0][1] = c(o[3], o[4]);
        m.a[0][2] = c(o[5], o[6]);
        m.a[1][2] = c(o[7], o[8]);
        m.a[2][0] = m.a[0][2].conj();
        m.a[2][1] = m.a[1][2].conj();
    }
    m.a[1][0] = m.a[0][1].conj();
    m
}
impl MP {
    fn get(&self, i: usize) -> Option<H> {
        if !self.p[0][i].is_finite() {
            return None;
        }
        let mut o = [f32::NAN; 9];
        for k in 0..npl(self.d) {
            o[k] = self.p[k][i];
        }
        Some(from_arr(self.d, &o))
    }
    fn from_vec(d: usize, v: Vec<[f32; 9]>) -> MP {
        MP { d, p: (0..npl(d)).map(|k| v.iter().map(|a| a[k]).collect()).collect() }
    }
}

fn build(prod: &str, data: &Data) -> MP {
    let (key, names): (&str, Vec<&str>) = match prod {
        "L0902" => ("L0902", vec!["HHHH_power", "HVHV_power"]),
        "S0902" => ("S0902", vec!["HHHH_power", "HVHV_power", "HHHV_re", "HHHV_im"]),
        "L0918dp" => ("L0918", vec!["HHHH_power", "HVHV_power", "HHHV_re", "HHHV_im"]),
        _ => ("L0918", vec!["HHHH_power", "HVHV_power", "VHVH_power", "VVVV_power", "HHHV_re", "HHHV_im", "HHVH_re", "HHVH_im",
                            "HHVV_re", "HHVV_im", "HVVH_re", "HVVH_im", "HVVV_re", "HVVV_im", "VHVV_re", "VHVV_im"]),
    };
    let s: Vec<&Vec<f32>> = names.iter().map(|n| &data.raw[&format!("{key}_{n}")]).collect();
    let d = if prod == "L0918fp" { 3 } else { 2 };
    let r2 = std::f64::consts::SQRT_2;
    let v: Vec<[f32; 9]> = (0..data.h * data.w)
        .into_par_iter()
        .map(|i| {
            let g = |k: usize| s[k][i] as f64;
            let cx = |k: usize| C::new(g(k), g(k + 1));
            if (0..s.len()).any(|k| !s[k][i].is_finite()) {
                return [f32::NAN; 9];
            }
            let mut m = H::zero(d);
            m.a[0][0] = C::new(g(0), 0.0);
            match prod {
                "L0902" => m.a[1][1] = C::new(g(1), 0.0),
                "S0902" | "L0918dp" => {
                    m.a[1][1] = C::new(g(1), 0.0);
                    m.a[0][1] = cx(2);
                }
                _ => {
                    // C3 with reciprocity: X = (HV + VH)/2, k = [HH, sqrt2 X, VV]
                    m.a[1][1] = C::new((g(1) + g(2) + 2.0 * g(10)) / 2.0, 0.0);
                    m.a[2][2] = C::new(g(3), 0.0);
                    m.a[0][1] = (cx(4) + cx(6)) * (r2 / 2.0);
                    m.a[0][2] = cx(8);
                    m.a[1][2] = (cx(12) + cx(14)) * (r2 / 2.0);
                    m.a[2][0] = m.a[0][2].conj();
                    m.a[2][1] = m.a[1][2].conj();
                }
            }
            m.a[1][0] = m.a[0][1].conj();
            if (0..d).any(|j| m.a[j][j].re <= 0.0) {
                return [f32::NAN; 9];
            }
            let e = 1e-6 * m.tr() / d as f64;
            m = m.add(&H::eye(d).scale(e));
            to_arr(&m)
        })
        .collect();
    MP::from_vec(d, v)
}

/// NaN-aware w x w mean of every matrix element (window clipped at the grid edge, invalid pixels left out).
fn boxf(mp: &MP, w: usize, h: usize, wd: usize) -> MP {
    let r = (w / 2) as isize;
    let ok: Vec<bool> = mp.p[0].iter().map(|v| v.is_finite()).collect();
    let bsum = |x: &[f64]| -> Vec<f64> {
        let mut t = vec![0.0; h * wd];
        t.par_chunks_mut(wd).enumerate().for_each(|(y, row)| {
            for c in 0..wd as isize {
                let mut s = 0.0;
                for dc in -r..=r {
                    let cc = c + dc;
                    if cc >= 0 && cc < wd as isize {
                        s += x[y * wd + cc as usize];
                    }
                }
                row[c as usize] = s;
            }
        });
        let mut o = vec![0.0; h * wd];
        o.par_chunks_mut(wd).enumerate().for_each(|(y, row)| {
            for dy in -r..=r {
                let yy = y as isize + dy;
                if yy >= 0 && yy < h as isize {
                    let src = &t[yy as usize * wd..(yy as usize + 1) * wd];
                    for c in 0..wd {
                        row[c] += src[c];
                    }
                }
            }
        });
        o
    };
    let cnt = bsum(&ok.iter().map(|&b| if b { 1.0 } else { 0.0 }).collect::<Vec<_>>());
    let p = mp
        .p
        .iter()
        .map(|pl| {
            let x: Vec<f64> = pl.iter().map(|v| if v.is_finite() { *v as f64 } else { 0.0 }).collect();
            let s = bsum(&x);
            (0..h * wd).map(|i| if ok[i] { (s[i] / cnt[i]) as f32 } else { f32::NAN }).collect()
        })
        .collect();
    MP { d: mp.d, p }
}

/// Gemini stage 2: geometric-median style filter. Start at the w x w mean, then `iters` reweighted means with
/// weights 1 / max(d_BW(C_k, m), eps), eps = 1e-4 sqrt(tr m).
fn gmf(mp: &MP, w: usize, iters: usize, h: usize, wd: usize) -> MP {
    let r = (w / 2) as isize;
    let v: Vec<[f32; 9]> = (0..h * wd)
        .into_par_iter()
        .map(|i| {
            if mp.get(i).is_none() {
                return [f32::NAN; 9];
            }
            let (y, x) = ((i / wd) as isize, (i % wd) as isize);
            let mut nb: Vec<H> = Vec::with_capacity((w * w) as usize);
            for dy in -r..=r {
                for dx in -r..=r {
                    let (yy, xx) = (y + dy, x + dx);
                    if yy >= 0 && yy < h as isize && xx >= 0 && xx < wd as isize {
                        if let Some(c) = mp.get(yy as usize * wd + xx as usize) {
                            nb.push(c);
                        }
                    }
                }
            }
            let n = nb.len() as f64;
            let mut m = nb.iter().fold(H::zero(mp.d), |a, c| a.add(c)).scale(1.0 / n);
            for _ in 0..iters {
                let mh = sqrtm(&m);
                let mt = m.tr();
                let eps = 1e-4 * mt.sqrt();
                let (mut acc, mut ws) = (H::zero(mp.d), 0.0);
                for c in &nb {
                    let wt = 1.0 / bw2(c, mt, &mh).sqrt().max(eps);
                    acc = acc.add(&c.scale(wt));
                    ws += wt;
                }
                m = acc.scale(1.0 / ws);
            }
            to_arr(&m)
        })
        .collect();
    MP::from_vec(mp.d, v)
}

// ---------- classifiers ----------
struct BM {
    inv: H,
    logdet: f64,
    bh: H,
    btr: f64,
}
struct Model {
    method: Method,
    cls: Vec<(Vec<BM>, f64)>,
    k: f64,
    ts: Option<TsModel>,
}

// ---------- tangent-space QDA ----------
struct TsModel {
    m0_isqrt: Vec<H>,                    // M0^-1/2 per block
    offdiag: Vec<bool>,                  // block has an off-diagonal term
    cls: Vec<(Vec<f64>, Vec<f64>, f64)>, // per class: mean, Cholesky factor L (p x p, row-major), ln det
    p: usize,
}

fn tvec(isq: &[H], offdiag: &[bool], cs: &[H]) -> Vec<f64> {
    let mut v = Vec::with_capacity(9);
    let r2 = std::f64::consts::SQRT_2;
    for ((mi, od), c) in isq.iter().zip(offdiag).zip(cs) {
        let t = funm(&mi.mul(c).mul(mi).herm(), f64::ln);
        for i in 0..c.d {
            v.push(t.a[i][i].re);
        }
        if *od {
            for i in 0..c.d {
                for j in i + 1..c.d {
                    v.push(r2 * t.a[i][j].re);
                    v.push(r2 * t.a[i][j].im);
                }
            }
        }
    }
    v
}

/// Ledoit-Wolf (2004) shrinkage towards (tr S / p) I, then Cholesky. Returns (mean, L, ln det).
fn gauss_fit(x: &[Vec<f64>]) -> (Vec<f64>, Vec<f64>, f64) {
    let (n, p) = (x.len() as f64, x[0].len());
    let mu: Vec<f64> = (0..p).map(|j| x.iter().map(|r| r[j]).sum::<f64>() / n).collect();
    let mut s = vec![0f64; p * p];
    for r in x {
        for i in 0..p {
            for j in 0..p {
                s[i * p + j] += (r[i] - mu[i]) * (r[j] - mu[j]) / n;
            }
        }
    }
    let m = (0..p).map(|i| s[i * p + i]).sum::<f64>() / p as f64;
    let isd = |k: usize| k % (p + 1) == 0;
    let d2 = (0..p * p).map(|k| (s[k] - if isd(k) { m } else { 0.0 }).powi(2)).sum::<f64>() / p as f64;
    let mut b2 = 0.0;
    for r in x {
        for i in 0..p {
            for j in 0..p {
                b2 += ((r[i] - mu[i]) * (r[j] - mu[j]) - s[i * p + j]).powi(2);
            }
        }
    }
    b2 = (b2 / (n * n) / p as f64).min(d2);
    let sh = if d2 > 0.0 { b2 / d2 } else { 1.0 };
    let mut c: Vec<f64> = (0..p * p).map(|k| (1.0 - sh) * s[k] + if isd(k) { sh * m } else { 0.0 }).collect();
    let mut logdet = 0.0;
    for j in 0..p {
        let mut v = c[j * p + j];
        for k in 0..j {
            v -= c[j * p + k] * c[j * p + k];
        }
        let l = v.max(1e-300).sqrt();
        c[j * p + j] = l;
        logdet += 2.0 * l.ln();
        for i in j + 1..p {
            let mut w = c[i * p + j];
            for k in 0..j {
                w -= c[i * p + k] * c[j * p + k];
            }
            c[i * p + j] = w / l;
        }
        for k in j + 1..p {
            c[j * p + k] = 0.0;
        }
    }
    (mu, c, logdet)
}

fn fit_ts(blocks: &[&MP], by_class: &[Vec<usize>]) -> Model {
    let all: Vec<usize> = by_class.iter().flatten().copied().filter(|&i| blocks.iter().all(|b| b.get(i).is_some())).collect();
    let m0_isqrt: Vec<H> = blocks
        .iter()
        .map(|b| {
            let s: Vec<H> = all.iter().map(|&i| b.get(i).unwrap()).collect();
            funm(&karcher(&s, 100), |x| 1.0 / x.sqrt())
        })
        .collect();
    // a block has an off-diagonal term unless it is zero in all training data (L-band DP product)
    let offdiag: Vec<bool> = blocks.iter().map(|b| all.iter().any(|&i| b.get(i).unwrap().a[0][1].norm() > 0.0)).collect();
    let cls = by_class
        .iter()
        .map(|ids| {
            let x: Vec<Vec<f64>> = ids
                .par_iter()
                .filter_map(|&i| blocks.iter().map(|b| b.get(i)).collect::<Option<Vec<H>>>())
                .map(|cs| tvec(&m0_isqrt, &offdiag, &cs))
                .collect();
            gauss_fit(&x)
        })
        .collect::<Vec<_>>();
    let p = cls[0].0.len();
    Model { method: Method::TsQda, cls: Vec::new(), k: 0.0, ts: Some(TsModel { m0_isqrt, offdiag, cls, p }) }
}

/// -log-likelihood up to a constant: 0.5 [(v - mu)^T S^-1 (v - mu) + ln det S]
fn score_ts(t: &TsModel, cs: &[H]) -> [f32; K] {
    let v = tvec(&t.m0_isqrt, &t.offdiag, cs);
    let p = t.p;
    let mut o = [0f32; K];
    let mut z = vec![0f64; p];
    for (c, (mu, l, ld)) in t.cls.iter().enumerate() {
        let mut q = 0.0;
        for i in 0..p {
            let mut w = v[i] - mu[i];
            for k in 0..i {
                w -= l[i * p + k] * z[k];
            }
            z[i] = w / l[i * p + i];
            q += z[i] * z[i];
        }
        o[c] = (0.5 * (q + ld)) as f32;
    }
    o
}


fn fit(method: Method, blocks: &[&MP], by_class: &[Vec<usize>]) -> Model {
    if method == Method::TsQda {
        return fit_ts(blocks, by_class);
    }
    let k: f64 = blocks.iter().map(|b| (b.d * b.d) as f64).sum();
    let cls = by_class
        .iter()
        .map(|ids| {
            let ids: Vec<usize> = ids.iter().copied().filter(|&i| blocks.iter().all(|b| b.get(i).is_some())).collect();
            let samples: Vec<Vec<H>> = blocks.iter().map(|b| ids.iter().map(|&i| b.get(i).unwrap()).collect()).collect();
            let bms: Vec<BM> = samples
                .iter()
                .map(|s| {
                    let d = s[0].d;
                    if method == Method::Wishart {
                        let m = s.iter().fold(H::zero(d), |a, c| a.add(c)).scale(1.0 / s.len() as f64);
                        BM { inv: m.inv(), logdet: m.det().re.ln(), bh: H::zero(d), btr: 0.0 }
                    } else {
                        let b = barycentre(s, 100);
                        BM { inv: H::zero(d), logdet: 0.0, bh: sqrtm(&b), btr: b.tr() }
                    }
                })
                .collect();
            let sigma2 = if method == Method::Wishart {
                0.0
            } else {
                (0..ids.len()).map(|j| bms.iter().zip(&samples).map(|(bm, s)| bw2(&s[j], bm.btr, &bm.bh)).sum::<f64>()).sum::<f64>() / ids.len() as f64
            };
            (bms, sigma2)
        })
        .collect();
    Model { method, cls, k, ts: None }
}

fn score(m: &Model, blocks: &[&MP], i: usize) -> Option<[f32; K]> {
    let cs: Vec<H> = blocks.iter().map(|b| b.get(i)).collect::<Option<Vec<_>>>()?;
    if let Some(t) = &m.ts {
        return Some(score_ts(t, &cs));
    }
    let mut o = [0f32; K];
    for (c, (bms, s2)) in m.cls.iter().enumerate() {
        let v: f64 = match m.method {
            Method::Wishart => bms.iter().zip(&cs).map(|(b, x)| b.logdet + b.inv.tr_mul(x)).sum(),
            Method::Bw => bms.iter().zip(&cs).map(|(b, x)| bw2(x, b.btr, &b.bh)).sum(),
            Method::TsQda => unreachable!(),
            Method::BwGauss => {
                let d2: f64 = bms.iter().zip(&cs).map(|(b, x)| bw2(x, b.btr, &b.bh)).sum();
                // isotropic Gaussian in k real dimensions with per-dimension variance s2/k (s2 = mean total d^2):
                // -log-likelihood = (k/2) (d^2 / s2 + ln s2) + const. (First version used d^2/(2 s2) + (k/2) ln s2,
                // which over-weights the spread term k times; fixed 6 Dec after it sent 94 % of test pixels to class 33.)
                m.k / 2.0 * (d2 / s2 + s2.ln())
            }
        };
        o[c] = v as f32;
    }
    Some(o)
}

fn argmin(s: &[f32]) -> u8 {
    let mut b = 0;
    for c in 1..s.len() {
        if s[c] < s[b] {
            b = c;
        }
    }
    b as u8
}

/// Scores (nv x 14, NaN row if a block is missing) and argmin class index (255 if missing) at the valid pixels.
fn classify(m: &Model, blocks: &[&MP], vpos: &[usize]) -> (Vec<f32>, Vec<u8>) {
    let mut sc = vec![f32::NAN; vpos.len() * K];
    sc.par_chunks_mut(K).zip(vpos.par_iter()).for_each(|(row, &i)| {
        if let Some(s) = score(m, blocks, i) {
            row.copy_from_slice(&s);
        }
    });
    let lab = sc.par_chunks(K).map(|r| if r[0].is_finite() { argmin(r) } else { 255 }).collect();
    (sc, lab)
}

fn median(mut v: Vec<f64>) -> f64 {
    let n = v.len();
    let (_, m, _) = v.select_nth_unstable_by(n / 2, |a, b| a.partial_cmp(b).unwrap());
    *m
}

fn gap_median(sc: &[f32]) -> f64 {
    median(
        sc.par_chunks(K)
            .filter(|r| r[0].is_finite())
            .map(|r| {
                let mut v = r.to_vec();
                v.sort_by(|a, b| a.partial_cmp(b).unwrap());
                (v[1] - v[0]) as f64
            })
            .collect(),
    )
}

// ---------- Potts MRF (Gemini stage 5) ----------
const DIRS: [(isize, isize); 4] = [(0, 1), (1, 0), (1, 1), (1, -1)];

/// Edge weights exp(-d_BW(i, j) / tau) for the 4 forward directions (E, S, SE, SW); tau = median distance.
fn edge_weights(blocks: &[&MP], h: usize, w: usize) -> (Vec<[f32; 4]>, f64) {
    let dist: Vec<[f32; 4]> = (0..h * w)
        .into_par_iter()
        .map(|i| {
            let mut o = [f32::NAN; 4];
            let ci: Option<Vec<H>> = blocks.iter().map(|b| b.get(i)).collect();
            let Some(ci) = ci else { return o };
            let hs: Vec<H> = ci.iter().map(sqrtm).collect();
            let (y, x) = ((i / w) as isize, (i % w) as isize);
            for (k, (dy, dx)) in DIRS.iter().enumerate() {
                let (yy, xx) = (y + dy, x + dx);
                if yy < 0 || yy >= h as isize || xx < 0 || xx >= w as isize {
                    continue;
                }
                let j = yy as usize * w + xx as usize;
                let cj: Option<Vec<H>> = blocks.iter().map(|b| b.get(j)).collect();
                if let Some(cj) = cj {
                    let d2: f64 = (0..ci.len()).map(|b| bw2(&cj[b], ci[b].tr(), &hs[b])).sum();
                    o[k] = d2.sqrt() as f32;
                }
            }
            o
        })
        .collect();
    let all: Vec<f64> = dist.iter().flat_map(|o| o.iter().filter(|v| v.is_finite()).map(|v| *v as f64)).collect();
    let tau = median(all);
    let wts = dist.par_iter().map(|o| o.map(|d| if d.is_finite() { (-(d as f64) / tau).exp() as f32 } else { 0.0 })).collect();
    (wts, tau)
}

fn icm(sc: &[f32], init: &[u8], pos: &[i32], wts: &[[f32; 4]], h: usize, w: usize, beta: f32, sweeps: usize) -> Vec<u8> {
    let mut lab = init.to_vec();
    if beta == 0.0 {
        return lab;
    }
    for _ in 0..sweeps {
        for col in 0..4 {
            let (py, px) = (col / 2, col % 2);
            let lr = &lab;
            let upd: Vec<(usize, u8)> = (0..h)
                .into_par_iter()
                .filter(|y| y % 2 == py)
                .flat_map_iter(|y| {
                    (px..w).step_by(2).filter_map(move |x| {
                        let i = y * w + x;
                        let p = pos[i];
                        if p < 0 || lr[p as usize] == 255 {
                            return None;
                        }
                        let p = p as usize;
                        let mut cost = [0f32; K];
                        cost.copy_from_slice(&sc[p * K..(p + 1) * K]);
                        let (yi, xi) = (y as isize, x as isize);
                        // (dy, dx, index of the pixel holding the weight, direction)
                        let nbs = [(0, 1, i as isize, 0), (0, -1, i as isize - 1, 0), (1, 0, i as isize, 1), (-1, 0, i as isize - w as isize, 1),
                                   (1, 1, i as isize, 2), (-1, -1, i as isize - w as isize - 1, 2), (1, -1, i as isize, 3), (-1, 1, i as isize - w as isize + 1, 3)];
                        for (dy, dx, wi, k) in nbs {
                            let (yy, xx) = (yi + dy, xi + dx);
                            if yy < 0 || yy >= h as isize || xx < 0 || xx >= w as isize {
                                continue;
                            }
                            let q = pos[yy as usize * w + xx as usize];
                            if q < 0 || lr[q as usize] == 255 {
                                continue;
                            }
                            cost[lr[q as usize] as usize] -= beta * wts[wi as usize][k];
                        }
                        Some((p, argmin(&cost)))
                    })
                })
                .collect();
            for (p, l) in upd {
                lab[p] = l;
            }
        }
    }
    lab
}

// ---------- scoring ----------
type Conf = Vec<[i64; K + 1]>; // rows: reference class; cols: map class, last = no prediction

fn confusion(pred: &[u8], idx: &[usize], lab: &[u8], ci: &[u8; 256]) -> Conf {
    let mut m = vec![[0i64; K + 1]; K];
    for &i in idx {
        let r = ci[lab[i] as usize] as usize;
        let c = ci[pred[i] as usize];
        m[r][if c == 255 { K } else { c as usize }] += 1;
    }
    m
}

fn macro_f1(m: &[[f64; K + 1]]) -> f64 {
    (0..K)
        .map(|c| {
            let tp = m[c][c];
            let sup: f64 = m[c].iter().sum();
            let pr: f64 = (0..K).map(|r| m[r][c]).sum();
            if sup + pr > 0.0 { 2.0 * tp / (sup + pr) } else { 0.0 }
        })
        .sum::<f64>()
        / K as f64
}

fn summarize(m: &Conf) -> Value {
    let mf: Vec<[f64; K + 1]> = m.iter().map(|r| r.map(|v| v as f64)).collect();
    let n: f64 = mf.iter().map(|r| r.iter().sum::<f64>()).sum();
    let tp: f64 = (0..K).map(|c| mf[c][c]).sum();
    let sup: Vec<f64> = mf.iter().map(|r| r.iter().sum()).collect();
    let pr: Vec<f64> = (0..K).map(|c| (0..K).map(|r| mf[r][c]).sum()).collect();
    let f1: Vec<f64> = (0..K).map(|c| if sup[c] + pr[c] > 0.0 { 2.0 * mf[c][c] / (sup[c] + pr[c]) } else { 0.0 }).collect();
    let oa = tp / n;
    let pe: f64 = (0..K).map(|c| sup[c] * pr[c]).sum::<f64>() / (n * n);
    json!({
        "test_pixels": n as i64, "no_prediction": m.iter().map(|r| r[K]).sum::<i64>(),
        "macro_f1": macro_f1(&mf), "overall_accuracy": oa, "kappa": (oa - pe) / (1.0 - pe),
        "weighted_f1": (0..K).map(|c| f1[c] * sup[c]).sum::<f64>() / sup.iter().sum::<f64>(),
        "per_class_f1": ELIG.iter().zip(&f1).map(|(c, v)| (c.to_string(), json!((v * 10000.0).round() / 10000.0))).collect::<serde_json::Map<_, _>>(),
        "confusion_rows_ref_cols_map_last_col_none": m.iter().map(|r| r.to_vec()).collect::<Vec<_>>(),
    })
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn arg(name: &str) -> Option<String> {
    let a: Vec<String> = std::env::args().collect();
    a.iter().position(|x| x == name).and_then(|i| a.get(i + 1).cloned())
}

fn cmd_run() {
    let t0 = Instant::now();
    let d = load(true);
    let (h, w, n) = (d.h, d.w, d.h * d.w);
    let ci = cidx();
    let out = base().join("outputs");
    fs::create_dir_all(out.join("metrics")).unwrap();
    fs::create_dir_all(out.join("maps")).unwrap();
    let vpos: Vec<usize> = (0..n).filter(|&i| d.valid[i] == 1).collect();
    let mut pos = vec![-1i32; n];
    for (p, &i) in vpos.iter().enumerate() {
        pos[i] = p as i32;
    }
    let elig = |i: usize| ci[d.lab[i] as usize] != 255 && d.valid[i] == 1;
    let test_idx: Vec<usize> = (0..n).filter(|&i| elig(i) && d.test[i] == 1).collect();
    let mut by_class = vec![Vec::new(); K];
    for &i in &d.train {
        by_class[ci[d.lab[i] as usize] as usize].push(i);
    }
    // light-square halves for choosing beta (never test squares)
    let light_row = |i: usize, par: i32| d.test[i] == 0 && elig(i) && (d.sq[i] / 1000) % 2 == par;
    let mut rng = Rng(1);
    let mut half_a = vec![Vec::new(); K];
    for c in 0..K {
        let mut pool: Vec<usize> = (0..n).filter(|&i| light_row(i, 0) && ci[d.lab[i] as usize] as usize == c).collect();
        let k = pool.len().min(3000);
        for j in 0..k {
            let r = j + rng.below(pool.len() - j);
            pool.swap(j, r);
        }
        let mut s = pool[..k].to_vec();
        s.sort();
        half_a[c] = s;
    }
    let half_b: Vec<usize> = (0..n).filter(|&i| light_row(i, 1)).collect();
    println!("grid {h}x{w}, valid {}, train {}, test {}, beta-choice: fit {} / score {} light pixels",
             vpos.len(), d.train.len(), test_idx.len(), half_a.iter().map(|v| v.len()).sum::<usize>(), half_b.len());
    let only_chan = arg("--chan");
    let only_filter = arg("--filter");
    let only_method = arg("--method");
    let prods = ["L0902", "S0902", "L0918dp", "L0918fp"];
    let base_mp: HashMap<&str, MP> = prods.iter().map(|p| (*p, build(p, &d))).collect();
    println!("matrices built ({:.0} s)", t0.elapsed().as_secs_f64());
    for (filter, methods) in PLAN {
        if only_filter.as_deref().is_some_and(|f| f != filter) {
            continue;
        }
        let tf = Instant::now();
        let filt: HashMap<&str, MP> = match filter {
            "px" => HashMap::new(),
            "box7" => prods.iter().map(|p| (*p, boxf(&base_mp[p], 7, h, w))).collect(),
            _ => prods.iter().map(|p| (*p, gmf(&base_mp[p], 5, 5, h, w))).collect(),
        };
        let mp = |p: &str| -> &MP { if filter == "px" { &base_mp[p] } else { &filt[p] } };
        println!("filter {filter} ready ({:.0} s)", tf.elapsed().as_secs_f64());
        for (chan, ps) in CHANS {
            if only_chan.as_deref().is_some_and(|c| c != chan) {
                continue;
            }
            let blocks: Vec<&MP> = ps.iter().map(|p| mp(p)).collect();
            let mut edges: Option<(Vec<[f32; 4]>, f64)> = None;
            for &(method, mrf) in methods.iter() {
                if only_method.as_deref().is_some_and(|x| x != method.name()) {
                    continue;
                }
                let t = Instant::now();
                let name = format!("{chan}.{}_{filter}{}", method.name(), if mrf { "_mrf" } else { "" });
                let model = fit(method, &blocks, &by_class);
                let (sc, init) = classify(&model, &blocks, &vpos);
                let mut extra = json!({});
                let labels = if mrf {
                    if edges.is_none() {
                        edges = Some(edge_weights(&blocks, h, w));
                    }
                    let (wts, tau) = edges.as_ref().unwrap();
                    let ma = fit(method, &blocks, &half_a);
                    let (sca, inita) = classify(&ma, &blocks, &vpos);
                    let ga = gap_median(&sca);
                    let mut tries = Vec::new();
                    let mut best = (f64::NEG_INFINITY, 0.0);
                    for b in [0.0, 0.25, 0.5, 1.0, 2.0, 4.0] {
                        let la = icm(&sca, &inita, &pos, wts, h, w, (b * ga) as f32, 5);
                        let mut pm = vec![255u8; n];
                        for (p, &i) in vpos.iter().enumerate() {
                            if la[p] != 255 {
                                pm[i] = ELIG[la[p] as usize];
                            }
                        }
                        let f = macro_f1(&confusion(&pm, &half_b, &d.lab, &ci).iter().map(|r| r.map(|v| v as f64)).collect::<Vec<_>>());
                        tries.push(json!({"b": b, "light_half_macro_f1": (f * 10000.0).round() / 10000.0}));
                        if f > best.0 + 1e-12 {
                            best = (f, b);
                        }
                    }
                    let g = gap_median(&sc);
                    extra = json!({"mrf": {"tau_bw": tau, "b_tried": tries, "b_chosen": best.1, "score_gap_median": g, "beta": best.1 * g}});
                    icm(&sc, &init, &pos, wts, h, w, (best.1 * g) as f32, 5)
                } else {
                    init
                };
                let mut pm = vec![255u8; n];
                for (p, &i) in vpos.iter().enumerate() {
                    if labels[p] != 255 {
                        pm[i] = ELIG[labels[p] as usize];
                    }
                }
                fs::write(out.join("maps").join(format!("{name}.u8")), &pm).unwrap();
                let mut res = summarize(&confusion(&pm, &test_idx, &d.lab, &ci));
                let o = res.as_object_mut().unwrap();
                o.insert("run".into(), json!(name));
                o.insert("channels".into(), json!(chan));
                o.insert("filter".into(), json!(filter));
                o.insert("method".into(), json!(method.name()));
                o.insert("mrf".into(), json!(mrf));
                o.insert("class_sigma2_bw".into(), json!(model.cls.iter().map(|c| c.1).collect::<Vec<_>>()));
                if let Some(e) = extra.get("mrf") {
                    o.insert("mrf_detail".into(), e.clone());
                }
                o.insert("seconds".into(), json!((t.elapsed().as_secs_f64() * 10.0).round() / 10.0));
                fs::write(out.join("metrics").join(format!("{name}.json")), serde_json::to_string_pretty(&res).unwrap()).unwrap();
                println!("{name:40} macro-F1 {:.3}  OA {:.3}  kappa {:.3}  ({:.0} s){}", res["macro_f1"].as_f64().unwrap(),
                         res["overall_accuracy"].as_f64().unwrap(), res["kappa"].as_f64().unwrap(), t.elapsed().as_secs_f64(),
                         extra.get("mrf").map(|e| format!("  b={}", e["b_chosen"])).unwrap_or_default());
            }
        }
    }
    println!("done in {:.0} s", t0.elapsed().as_secs_f64());
}

fn cmd_bootstrap() {
    let d = load(false);
    let n = d.h * d.w;
    let ci = cidx();
    let out = base().join("outputs");
    let test_idx: Vec<usize> = (0..n).filter(|&i| ci[d.lab[i] as usize] != 255 && d.valid[i] == 1 && d.test[i] == 1).collect();
    let mut sqs: Vec<i32> = test_idx.iter().map(|&i| d.sq[i]).collect();
    sqs.sort();
    sqs.dedup();
    let sqi: HashMap<i32, usize> = sqs.iter().enumerate().map(|(k, s)| (*s, k)).collect();
    let ns = sqs.len();
    let mut maps: Vec<(String, Vec<u8>)> = Vec::new();
    for e in fs::read_dir(base().join("inputs")).unwrap() {
        let p = e.unwrap().path();
        let f = p.file_name().unwrap().to_string_lossy().to_string();
        if f.starts_with("rf_") && f.ends_with(".u8") {
            maps.push((format!("RF.{}", &f[3..f.len() - 3]), rd(&p)));
        }
    }
    for e in fs::read_dir(out.join("maps")).unwrap() {
        let p = e.unwrap().path();
        let f = p.file_name().unwrap().to_string_lossy().to_string();
        if f.ends_with(".u8") {
            maps.push((f.trim_end_matches(".u8").to_string(), rd(&p)));
        }
    }
    maps.sort_by(|a, b| a.0.cmp(&b.0));
    // per-square confusions
    let sqc: Vec<(String, Vec<[[f64; K + 1]; K]>)> = maps
        .par_iter()
        .map(|(nm, pm)| {
            let mut m = vec![[[0f64; K + 1]; K]; ns];
            for &i in &test_idx {
                let r = ci[d.lab[i] as usize] as usize;
                let c = ci[pm[i] as usize];
                m[sqi[&d.sq[i]]][r][if c == 255 { K } else { c as usize }] += 1.0;
            }
            (nm.clone(), m)
        })
        .collect();
    let mut rng = Rng(0);
    let reps: Vec<Vec<f64>> = (0..1000).map(|_| {
        let mut wv = vec![0f64; ns];
        for _ in 0..ns {
            wv[rng.below(ns)] += 1.0;
        }
        wv
    }).collect();
    let boot: HashMap<String, (f64, Vec<f64>)> = sqc
        .par_iter()
        .map(|(nm, m)| {
            let agg = |wv: &[f64]| {
                let mut a = [[0f64; K + 1]; K];
                for (s, ms) in m.iter().enumerate() {
                    if wv[s] == 0.0 {
                        continue;
                    }
                    for r in 0..K {
                        for c in 0..=K {
                            a[r][c] += wv[s] * ms[r][c];
                        }
                    }
                }
                macro_f1(&a)
            };
            (nm.clone(), (agg(&vec![1.0; ns]), reps.iter().map(|wv| agg(wv)).collect()))
        })
        .collect();
    let pct = |v: &[f64], q: f64| {
        let mut s = v.to_vec();
        s.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let x = q * (s.len() - 1) as f64;
        let (lo, hi) = (x.floor() as usize, x.ceil() as usize);
        s[lo] + (s[hi] - s[lo]) * (x - lo as f64)
    };
    let r4 = |x: f64| (x * 10000.0).round() / 10000.0;
    let mut runs = serde_json::Map::new();
    let mut names: Vec<&String> = boot.keys().collect();
    names.sort();
    for nm in &names {
        let (p, b) = &boot[*nm];
        runs.insert((*nm).clone(), json!({"macro_f1": r4(*p), "ci95": [r4(pct(b, 0.025)), r4(pct(b, 0.975))]}));
    }
    let mut diffs = serde_json::Map::new();
    let mut add = |x: &str, z: &str| {
        if let (Some(bx), Some(bz)) = (boot.get(x), boot.get(z)) {
            let dv: Vec<f64> = bx.1.iter().zip(&bz.1).map(|(a, b)| a - b).collect();
            diffs.insert(format!("{x} minus {z}"), json!({"delta_macro_f1": r4(bx.0 - bz.0), "ci95": [r4(pct(&dv, 0.025)), r4(pct(&dv, 0.975))],
                "share_of_replicates_above_0": (dv.iter().filter(|v| **v > 0.0).count() as f64 / dv.len() as f64 * 1000.0).round() / 1000.0}));
        }
    };
    for nm in &names {
        if nm.starts_with("RF.") {
            continue;
        }
        let (chan, rest) = nm.split_once('.').unwrap();
        let rf = if rest.ends_with("_px") { format!("RF.{chan}") } else { format!("RF.{chan}_ctx7") };
        add(nm, &rf);
        if rest == "bwgauss_gm5_mrf" {
            add(nm, &format!("{chan}.wishart_box7"));
        }
        if rest == "wishart_box7" || rest == "wishart_px" {
            add(nm, &format!("{chan}.{}", rest.replace("wishart", "bw")));
        }
        if rest == "tsqda_box7" || rest == "tsqda_px" {
            add(nm, &format!("{chan}.{}", rest.replace("tsqda", "wishart")));
        }
        if rest == "wishart_box7_mrf" {
            add(nm, &format!("{chan}.wishart_box7"));
        }
    }
    add("RF.LS_DP_0902_ctx7", "RF.L_DP_0902_ctx7"); // check against the hackathon bootstrap
    let res = json!({"method": format!("block bootstrap over {ns} test squares, 1000 replicates, splitmix64 seed 0 (not numpy's: RF intervals differ slightly from the hackathon file, point values are identical)"),
                     "runs": runs, "differences": diffs});
    fs::write(out.join("bootstrap.json"), serde_json::to_string_pretty(&res).unwrap()).unwrap();
    for (k, v) in res["runs"].as_object().unwrap() {
        println!("{k:42} macro-F1 {:.3}  95% CI {:.3}-{:.3}", v["macro_f1"].as_f64().unwrap(), v["ci95"][0].as_f64().unwrap(), v["ci95"][1].as_f64().unwrap());
    }
    for (k, v) in res["differences"].as_object().unwrap() {
        println!("{k:80} {:+.3}  ({:+.3} to {:+.3})", v["delta_macro_f1"].as_f64().unwrap(), v["ci95"][0].as_f64().unwrap(), v["ci95"][1].as_f64().unwrap());
    }
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("run") => cmd_run(),
        Some("bootstrap") => cmd_bootstrap(),
        _ => eprintln!("usage: covclass run [--chan NAME] [--filter px|box7|gm5] | covclass bootstrap"),
    }
}
