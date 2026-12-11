//! Supervised class mapping (forest types or any land classes) from SAR backscatter.
//!
//! - Features: per input, HH dB, HV dB, HV−HH (and VV dB, VV−HH if present), then for every window
//!   size w the w × w mean of each feature and the w × w standard deviation of each dB power
//!   (w = 1 means the pixel values themselves). Window statistics skip invalid pixels.
//! - Classifier: random forest of CART trees (Gini), bootstrap per tree, √F features tried per
//!   split, minimum leaf size, class weights balanced inside each bootstrap sample (like
//!   scikit-learn's `balanced_subsample`). Splits are searched on 255 quantile bins per feature
//!   (histogram method), which is much faster and nearly identical in result.
//! - Optional smoothing of the class probabilities over neighbours (three box passes ≈ Gaussian),
//!   leaving out the pixels used for training so their labels cannot reach a neighbour.
//! - Split for checking: a chessboard of squares; training pixels only from the light squares,
//!   agreement with the reference only on the dark squares.
use rayon::prelude::*;

/// splitmix64: small, fast, reproducible.
#[derive(Clone)]
pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

// ───────────────────────────── window statistics ─────────────────────────────

/// w × w mean and standard deviation of `x` (row-major rows × cols) over valid (finite) pixels.
/// Output is NaN where the centre pixel is invalid. Summed-area tables, O(N) for any w.
pub fn window_mean_std(x: &[f32], rows: usize, cols: usize, w: usize) -> (Vec<f32>, Vec<f32>) {
    let (h, wd) = (rows + 1, cols + 1);
    let mut s1 = vec![0f64; h * wd];
    let mut s2 = vec![0f64; h * wd];
    let mut sn = vec![0f64; h * wd];
    for r in 0..rows {
        let (mut a, mut b, mut c) = (0f64, 0f64, 0f64);
        for cc in 0..cols {
            let v = x[r * cols + cc];
            if v.is_finite() {
                a += v as f64;
                b += (v as f64) * (v as f64);
                c += 1.0;
            }
            let i = (r + 1) * wd + cc + 1;
            s1[i] = s1[i - wd] + a;
            s2[i] = s2[i - wd] + b;
            sn[i] = sn[i - wd] + c;
        }
    }
    let half = w / 2;
    let mut mean = vec![f32::NAN; rows * cols];
    let mut sd = vec![f32::NAN; rows * cols];
    mean.par_chunks_mut(cols).zip(sd.par_chunks_mut(cols)).enumerate().for_each(|(r, (mrow, srow))| {
        let r0 = r.saturating_sub(half);
        let r1 = (r + half + 1).min(rows);
        for cc in 0..cols {
            if !x[r * cols + cc].is_finite() {
                continue;
            }
            let c0 = cc.saturating_sub(half);
            let c1 = (cc + half + 1).min(cols);
            let q = |t: &[f64]| t[r1 * wd + c1] - t[r0 * wd + c1] - t[r1 * wd + c0] + t[r0 * wd + c0];
            let n = q(&sn);
            if n <= 0.0 {
                continue;
            }
            let m = q(&s1) / n;
            mrow[cc] = m as f32;
            srow[cc] = (q(&s2) / n - m * m).max(0.0).sqrt() as f32;
        }
    });
    (mean, sd)
}

/// Box average of each column of `p` (n_valid × k, rows of the valid pixels in `pos`) on the grid,
/// using only sources where `src` is true; three passes of width w approximate a Gaussian of
/// sigma ≈ w/2. Pixels with no source in reach keep their value.
pub fn smooth_probs(p: &mut [f32], k: usize, pos: &[usize], src: &[bool], rows: usize, cols: usize, w: usize) {
    if w <= 1 {
        return;
    }
    let n = rows * cols;
    let mut wt = vec![0f32; n];
    for (i, &g) in pos.iter().enumerate() {
        if src[i] {
            wt[g] = 1.0;
        }
    }
    let box3 = |a: &mut Vec<f32>| {
        for _ in 0..3 {
            let (m, _) = window_mean_std_zero(a, rows, cols, w);
            *a = m;
        }
    };
    let mut den = wt.clone();
    box3(&mut den);
    for c in 0..k {
        let mut num = vec![0f32; n];
        for (i, &g) in pos.iter().enumerate() {
            if src[i] {
                num[g] = p[i * k + c];
            }
        }
        box3(&mut num);
        for (i, &g) in pos.iter().enumerate() {
            if den[g] > 1e-6 {
                p[i * k + c] = num[g] / den[g];
            }
        }
    }
}

/// Plain w × w mean with zeros outside the grid (no validity mask), for smoothing.
fn window_mean_std_zero(x: &[f32], rows: usize, cols: usize, w: usize) -> (Vec<f32>, ()) {
    let wd = cols + 1;
    let mut s = vec![0f64; (rows + 1) * wd];
    for r in 0..rows {
        let mut a = 0f64;
        for c in 0..cols {
            a += x[r * cols + c] as f64;
            s[(r + 1) * wd + c + 1] = s[r * wd + c + 1] + a;
        }
    }
    let half = w / 2;
    let area = (w * w) as f64;
    let mut out = vec![0f32; rows * cols];
    out.par_chunks_mut(cols).enumerate().for_each(|(r, row)| {
        let r0 = r.saturating_sub(half);
        let r1 = (r + half + 1).min(rows);
        for (c, o) in row.iter_mut().enumerate() {
            let c0 = c.saturating_sub(half);
            let c1 = (c + half + 1).min(cols);
            *o = ((s[r1 * wd + c1] - s[r0 * wd + c1] - s[r1 * wd + c0] + s[r0 * wd + c0]) / area) as f32;
        }
    });
    (out, ())
}

// ───────────────────────────── random forest ─────────────────────────────

#[derive(Clone, Debug)]
pub struct ForestParams {
    pub trees: usize,
    pub min_leaf: usize,
    pub seed: u64,
}

#[derive(Clone)]
enum Node {
    Split { feat: u32, thr: f32, left: u32, right: u32 },
    Leaf { start: u32 },
}

#[derive(Clone)]
pub struct Tree {
    nodes: Vec<Node>,
    leaf_p: Vec<f32>,
}

pub struct Forest {
    pub k: usize,
    pub nfeat: usize,
    trees: Vec<Tree>,
    /// mean Gini decrease per feature, normalised to sum 1
    pub importance: Vec<f64>,
}

/// Upper bin edges per feature from the training values (at most 255 bins).
fn bin_edges(x: &[f32], n: usize, f: usize) -> Vec<Vec<f32>> {
    (0..f)
        .into_par_iter()
        .map(|j| {
            let mut v: Vec<f32> = (0..n).map(|i| x[i * f + j]).collect();
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            v.dedup();
            if v.len() <= 255 {
                // edge between neighbours, so prediction on new values splits half-way
                return (0..v.len()).map(|i| if i + 1 < v.len() { (v[i] + v[i + 1]) / 2.0 } else { f32::INFINITY }).collect();
            }
            let mut e: Vec<f32> = (1..255).map(|q| v[q * v.len() / 255]).collect();
            e.dedup();
            e.push(f32::INFINITY);
            e
        })
        .collect()
}

fn bin_of(v: f32, edges: &[f32]) -> u8 {
    edges.partition_point(|&e| e < v).min(edges.len() - 1) as u8
}

impl Forest {
    /// `x`: n × f row-major training features (finite), `y`: class index 0..k.
    pub fn fit(x: &[f32], y: &[u8], k: usize, p: &ForestParams) -> Forest {
        let n = y.len();
        let f = x.len() / n.max(1);
        let edges = bin_edges(x, n, f);
        let xb: Vec<u8> = (0..n * f).map(|i| bin_of(x[i], &edges[i % f])).collect();
        let mtry = ((f as f64).sqrt().floor() as usize).max(1);
        let out: Vec<(Tree, Vec<f64>)> = (0..p.trees)
            .into_par_iter()
            .map(|t| {
                let mut rng = Rng(p.seed ^ (t as u64).wrapping_mul(0xA24B_AED4_963E_E407));
                grow(&xb, y, n, f, k, &edges, mtry, p.min_leaf, &mut rng)
            })
            .collect();
        let mut imp = vec![0f64; f];
        let mut trees = Vec::with_capacity(out.len());
        for (t, im) in out {
            for (a, b) in imp.iter_mut().zip(&im) {
                *a += b;
            }
            trees.push(t);
        }
        let s: f64 = imp.iter().sum();
        if s > 0.0 {
            imp.iter_mut().for_each(|v| *v /= s);
        }
        Forest { k, nfeat: f, trees, importance: imp }
    }

    /// Mean of the trees' leaf class probabilities, written into `out` (k values).
    pub fn proba(&self, row: &[f32], out: &mut [f32]) {
        out.iter_mut().for_each(|v| *v = 0.0);
        for t in &self.trees {
            let mut i = 0usize;
            loop {
                match &t.nodes[i] {
                    Node::Split { feat, thr, left, right } => {
                        i = if row[*feat as usize] <= *thr { *left as usize } else { *right as usize };
                    }
                    Node::Leaf { start } => {
                        let s = *start as usize;
                        for c in 0..self.k {
                            out[c] += t.leaf_p[s + c];
                        }
                        break;
                    }
                }
            }
        }
        let m = 1.0 / self.trees.len() as f32;
        out.iter_mut().for_each(|v| *v *= m);
    }
}

#[allow(clippy::too_many_arguments)]
fn grow(xb: &[u8], y: &[u8], n: usize, f: usize, k: usize, edges: &[Vec<f32>], mtry: usize, min_leaf: usize, rng: &mut Rng) -> (Tree, Vec<f64>) {
    // bootstrap counts, then class weights balanced inside the bootstrap sample
    let mut cnt = vec![0u32; n];
    for _ in 0..n {
        cnt[rng.below(n)] += 1;
    }
    let mut ccount = vec![0f64; k];
    for i in 0..n {
        ccount[y[i] as usize] += cnt[i] as f64;
    }
    let present = ccount.iter().filter(|&&c| c > 0.0).count().max(1) as f64;
    let total: f64 = ccount.iter().sum();
    let cw: Vec<f64> = ccount.iter().map(|&c| if c > 0.0 { total / (present * c) } else { 0.0 }).collect();
    let idx: Vec<u32> = (0..n as u32).filter(|&i| cnt[i as usize] > 0).collect();
    let wt: Vec<f64> = (0..n).map(|i| cnt[i] as f64 * cw[y[i] as usize]).collect();
    let mut nodes: Vec<Node> = Vec::new();
    let mut leaf_p: Vec<f32> = Vec::new();
    let mut imp = vec![0f64; f];
    // stack of (node id, sample index list)
    nodes.push(Node::Leaf { start: 0 });
    let mut stack: Vec<(usize, Vec<u32>)> = vec![(0, idx)];
    let mut hist = vec![0f64; 256 * k];
    let mut hn = vec![0u32; 256];
    let mut feats: Vec<usize> = (0..f).collect();
    while let Some((id, s)) = stack.pop() {
        let mut tot = vec![0f64; k];
        for &i in &s {
            tot[y[i as usize] as usize] += wt[i as usize];
        }
        let wsum: f64 = tot.iter().sum();
        let pure = tot.iter().filter(|&&v| v > 0.0).count() <= 1;
        let mut best: Option<(f64, usize, usize)> = None; // (score, feat, bin)
        if !pure && s.len() >= 2 * min_leaf {
            let parent = tot.iter().map(|v| v * v).sum::<f64>() / wsum;
            // partial Fisher-Yates for mtry distinct features
            for j in 0..mtry.min(f) {
                let r = j + rng.below(f - j);
                feats.swap(j, r);
            }
            for &fj in feats.iter().take(mtry.min(f)) {
                let nb = edges[fj].len();
                hist[..nb * k].iter_mut().for_each(|v| *v = 0.0);
                hn[..nb].iter_mut().for_each(|v| *v = 0);
                for &i in &s {
                    let b = xb[i as usize * f + fj] as usize;
                    hist[b * k + y[i as usize] as usize] += wt[i as usize];
                    hn[b] += 1;
                }
                let mut left = vec![0f64; k];
                let mut nl = 0usize;
                for b in 0..nb.saturating_sub(1) {
                    for c in 0..k {
                        left[c] += hist[b * k + c];
                    }
                    nl += hn[b] as usize;
                    if nl < min_leaf {
                        continue;
                    }
                    if s.len() - nl < min_leaf {
                        break;
                    }
                    let wl: f64 = left.iter().sum();
                    let wr = wsum - wl;
                    if wl <= 0.0 || wr <= 0.0 {
                        continue;
                    }
                    let sl = left.iter().map(|v| v * v).sum::<f64>() / wl;
                    let sr = (0..k).map(|c| (tot[c] - left[c]).powi(2)).sum::<f64>() / wr;
                    let sc = sl + sr - parent;
                    if sc > 1e-12 && best.is_none_or(|b| sc > b.0) {
                        best = Some((sc, fj, b));
                    }
                }
            }
        }
        match best {
            Some((sc, fj, b)) => {
                imp[fj] += sc;
                let (l, r): (Vec<u32>, Vec<u32>) = s.iter().partition(|&&i| (xb[i as usize * f + fj] as usize) <= b);
                let li = nodes.len();
                nodes.push(Node::Leaf { start: 0 });
                nodes.push(Node::Leaf { start: 0 });
                nodes[id] = Node::Split { feat: fj as u32, thr: edges[fj][b], left: li as u32, right: li as u32 + 1 };
                stack.push((li, l));
                stack.push((li + 1, r));
            }
            None => {
                let start = leaf_p.len();
                leaf_p.extend(tot.iter().map(|v| (v / wsum.max(1e-12)) as f32));
                nodes[id] = Node::Leaf { start: start as u32 };
            }
        }
    }
    (Tree { nodes, leaf_p }, imp)
}

// ───────────────────────────── agreement ─────────────────────────────

/// Confusion matrix rows = reference, cols = map (k × k), then macro-F1, overall agreement, kappa,
/// per-class (precision, recall, F1).
pub struct Agreement {
    pub confusion: Vec<Vec<u64>>,
    pub macro_f1: f64,
    pub overall: f64,
    pub kappa: f64,
    pub per_class: Vec<(f64, f64, f64)>,
}

pub fn agreement(refc: &[u8], mapc: &[u8], k: usize) -> Agreement {
    let mut m = vec![vec![0u64; k]; k];
    for (&r, &p) in refc.iter().zip(mapc) {
        m[r as usize][p as usize] += 1;
    }
    let n: u64 = m.iter().flatten().sum();
    let tp: Vec<f64> = (0..k).map(|i| m[i][i] as f64).collect();
    let rs: Vec<f64> = (0..k).map(|i| m[i].iter().sum::<u64>() as f64).collect();
    let cs: Vec<f64> = (0..k).map(|j| (0..k).map(|i| m[i][j]).sum::<u64>() as f64).collect();
    let per: Vec<(f64, f64, f64)> = (0..k)
        .map(|i| {
            let p = if cs[i] > 0.0 { tp[i] / cs[i] } else { 0.0 };
            let r = if rs[i] > 0.0 { tp[i] / rs[i] } else { 0.0 };
            let f = if rs[i] + cs[i] > 0.0 { 2.0 * tp[i] / (rs[i] + cs[i]) } else { 0.0 };
            (p, r, f)
        })
        .collect();
    let nf = n.max(1) as f64;
    let oa = tp.iter().sum::<f64>() / nf;
    let pe = (0..k).map(|i| rs[i] * cs[i]).sum::<f64>() / (nf * nf);
    Agreement {
        macro_f1: per.iter().map(|v| v.2).sum::<f64>() / k as f64,
        overall: oa,
        kappa: if pe < 1.0 { (oa - pe) / (1.0 - pe) } else { 0.0 },
        per_class: per,
        confusion: m,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forest_learns_two_gaussian_blobs() {
        let mut rng = Rng(1);
        let mut x = Vec::new();
        let mut y = Vec::new();
        for i in 0..2000 {
            let c = (i % 2) as u8;
            let u = (rng.below(10_000) as f32 / 10_000.0 - 0.5) * 2.0;
            let v = (rng.below(10_000) as f32 / 10_000.0 - 0.5) * 2.0;
            x.extend([u + 1.5 * c as f32, v, (rng.below(100) as f32)]);
            y.push(c);
        }
        let f = Forest::fit(&x, &y, 2, &ForestParams { trees: 50, min_leaf: 2, seed: 0 });
        let mut ok = 0;
        let mut p = [0f32; 2];
        for i in 0..2000 {
            f.proba(&x[i * 3..i * 3 + 3], &mut p);
            if (p[1] > p[0]) as u8 == y[i] {
                ok += 1;
            }
        }
        assert!(ok > 1700, "train agreement {ok}/2000");
        assert!(f.importance[0] > f.importance[2], "the informative feature must matter most");
    }

    #[test]
    fn window_stats_match_brute_force() {
        let (r, c) = (9, 11);
        let x: Vec<f32> = (0..r * c).map(|i| if i % 7 == 3 { f32::NAN } else { (i as f32 * 0.37).sin() }).collect();
        let (m, s) = window_mean_std(&x, r, c, 5);
        for i in 0..r {
            for j in 0..c {
                if !x[i * c + j].is_finite() {
                    assert!(m[i * c + j].is_nan());
                    continue;
                }
                let mut v = Vec::new();
                for a in i.saturating_sub(2)..(i + 3).min(r) {
                    for b in j.saturating_sub(2)..(j + 3).min(c) {
                        if x[a * c + b].is_finite() {
                            v.push(x[a * c + b] as f64);
                        }
                    }
                }
                let mu = v.iter().sum::<f64>() / v.len() as f64;
                let sd = (v.iter().map(|t| (t - mu).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
                assert!((m[i * c + j] as f64 - mu).abs() < 1e-5);
                assert!((s[i * c + j] as f64 - sd).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn agreement_counts() {
        let a = agreement(&[0, 0, 1, 1], &[0, 1, 1, 1], 2);
        assert_eq!(a.confusion, vec![vec![1, 1], vec![0, 2]]);
        assert!((a.overall - 0.75).abs() < 1e-12);
        assert!((a.per_class[1].2 - 0.8).abs() < 1e-12);
    }
}
