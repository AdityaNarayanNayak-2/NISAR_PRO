//! QAOA on a tiny flood patch (n <= 20 pixels), simulated exactly in Rust, plus brute force and
//! simulated bifurcation on the same problem, and an OpenQASM 2.0 circuit for IBM Quantum.
//!
//! Problem (same model as `ising.rs`): spins s_i = +1 new water, -1 not;
//!   E(s) = - sum_i h_i s_i - J sum_<ij> s_i s_j.
//! Qubit convention: measured bit 1 = water (s = +1), so s_i = -Z_i and
//!   H = sum_i h_i Z_i - J sum_<ij> Z_i Z_j    (diagonal; E(z) is its value on basis state z).
//! QAOA (Farhi, Goldstone & Gutmann 2014): |+>^n, then p times exp(-i g H) and exp(-i b sum X).
//! The angles are chosen by minimising <H> with Nelder-Mead on the exact statevector.
//! Bit i of a basis index = qubit i = pixel i (row-major in the patch).

use num_complex::Complex64;

pub const MAX_QUBITS: usize = 20;

#[derive(Debug, Clone, serde::Serialize)]
pub struct Problem {
    pub n: usize,
    pub h: Vec<f64>,
    /// (i, j, coupling J) for neighbour pairs.
    pub pairs: Vec<(usize, usize, f64)>,
}

impl Problem {
    /// 4-neighbour patch of `rows x cols` pixels (row-major) with fields `h` and coupling `j`.
    pub fn grid(rows: usize, cols: usize, h: Vec<f64>, j: f64) -> Problem {
        let mut pairs = Vec::new();
        for r in 0..rows {
            for c in 0..cols {
                let i = r * cols + c;
                if c + 1 < cols {
                    pairs.push((i, i + 1, j));
                }
                if r + 1 < rows {
                    pairs.push((i, i + cols, j));
                }
            }
        }
        Problem { n: rows * cols, h, pairs }
    }

    /// Ising form of a QUBO  sum_i Q_ii x_i + sum_{i<j} Q_ij x_i x_j + c  (x = 1 <=> bit 1 <=> s = +1).
    /// Returns the problem and the constant to add to its energies to get the QUBO value back.
    pub fn from_qubo(q: &[Vec<f64>], c: f64) -> (Problem, f64) {
        let n = q.len();
        let mut lin = vec![0.0; n];
        let mut pairs = Vec::new();
        let mut k = c;
        for i in 0..n {
            lin[i] += q[i][i] / 2.0;
            k += q[i][i] / 2.0;
            for j in i + 1..n {
                let v = q[i][j] + q[j][i];
                if v != 0.0 {
                    lin[i] += v / 4.0;
                    lin[j] += v / 4.0;
                    k += v / 4.0;
                    pairs.push((i, j, -v / 4.0));
                }
            }
        }
        (Problem { n, h: lin.iter().map(|v| -v).collect(), pairs }, k)
    }

    /// E for one basis state (bit set = water).
    pub fn energy_of(&self, z: usize) -> f64 {
        let s = |i: usize| if z >> i & 1 == 1 { 1.0 } else { -1.0 };
        let mut e = 0.0;
        for (i, &hi) in self.h.iter().enumerate() {
            e -= hi * s(i);
        }
        for &(i, j, jj) in &self.pairs {
            e -= jj * s(i) * s(j);
        }
        e
    }

    pub fn energies(&self) -> Vec<f64> {
        (0..1usize << self.n).map(|z| self.energy_of(z)).collect()
    }

    /// QUBO with x_i = (1 + s_i) / 2: E = const + sum_i Q_ii x_i + sum_{i<j} Q_ij x_i x_j.
    pub fn qubo(&self) -> (Vec<Vec<f64>>, f64) {
        let n = self.n;
        let mut q = vec![vec![0.0; n]; n];
        let mut c = 0.0;
        // -h s = -h (2x - 1) = -2h x + h
        for (i, &hi) in self.h.iter().enumerate() {
            q[i][i] += -2.0 * hi;
            c += hi;
        }
        // -J s_i s_j = -J (2x_i - 1)(2x_j - 1) = -4J x_i x_j + 2J x_i + 2J x_j - J
        for &(i, j, jj) in &self.pairs {
            let (a, b) = (i.min(j), i.max(j));
            q[a][b] += -4.0 * jj;
            q[i][i] += 2.0 * jj;
            q[j][j] += 2.0 * jj;
            c -= jj;
        }
        (q, c)
    }
}

/// Ballistic simulated bifurcation for any pair list (same equations as `ising::solve_sb`).
/// Returns the basis state (bit i set = s_i = +1).
pub fn sb_any(pr: &Problem, steps: usize, dt: f64, c0: f64) -> usize {
    let n = pr.n;
    let mut x: Vec<f64> = (0..n).map(|i| (((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) as f64 / (1u64 << 24) as f64 - 0.5) * 0.02).collect();
    let mut y = vec![0.0; n];
    let mut nb: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    for &(i, j, jj) in &pr.pairs {
        nb[i].push((j, jj));
        nb[j].push((i, jj));
    }
    let norm = pr.h.iter().map(|v| v * v).sum::<f64>().max(pr.pairs.iter().map(|p| p.2 * p.2).sum::<f64>()).sqrt().max(1e-12);
    for k in 0..steps {
        let a = k as f64 / steps.max(1) as f64;
        let f: Vec<f64> = (0..n).map(|i| (pr.h[i] + nb[i].iter().map(|&(j, w)| w * x[j]).sum::<f64>()) / norm).collect();
        for i in 0..n {
            y[i] += dt * (-(1.0 - a) * x[i] + c0 * f[i] * (n as f64).sqrt());
        }
        for i in 0..n {
            x[i] += dt * y[i];
            if x[i].abs() > 1.0 {
                x[i] = x[i].signum();
                y[i] = 0.0;
            }
        }
    }
    (0..n).filter(|&i| x[i] > 0.0).map(|i| 1usize << i).sum()
}

/// Exact minimum over all 2^n states: (best state, its energy, number of states with that energy).
pub fn brute_force(e: &[f64]) -> (usize, f64, usize) {
    let (mut best, mut be) = (0usize, f64::INFINITY);
    for (z, &v) in e.iter().enumerate() {
        if v < be - 1e-12 {
            be = v;
            best = z;
        }
    }
    let ties = e.iter().filter(|&&v| (v - be).abs() < 1e-9).count();
    (best, be, ties)
}

/// Statevector after QAOA with angles gammas/betas on diagonal energies `e` (already scaled).
pub fn qaoa_state(n: usize, e: &[f64], gammas: &[f64], betas: &[f64]) -> Vec<Complex64> {
    let dim = 1usize << n;
    let amp = 1.0 / (dim as f64).sqrt();
    let mut psi = vec![Complex64::new(amp, 0.0); dim];
    for (&g, &b) in gammas.iter().zip(betas) {
        for (a, &ez) in psi.iter_mut().zip(e) {
            *a *= Complex64::from_polar(1.0, -g * ez);
        }
        // exp(-i b X) on every qubit: [[cos b, -i sin b], [-i sin b, cos b]]
        let (cb, sb) = (b.cos(), b.sin());
        for q in 0..n {
            let bit = 1usize << q;
            for z in 0..dim {
                if z & bit == 0 {
                    let (a0, a1) = (psi[z], psi[z | bit]);
                    psi[z] = a0 * cb + a1 * Complex64::new(0.0, -sb);
                    psi[z | bit] = a0 * Complex64::new(0.0, -sb) + a1 * cb;
                }
            }
        }
    }
    psi
}

pub fn expectation(psi: &[Complex64], e: &[f64]) -> f64 {
    psi.iter().zip(e).map(|(a, &v)| a.norm_sqr() * v).sum()
}

/// Plain Nelder-Mead (deterministic) minimising f from x0 with initial step `step`.
pub fn nelder_mead(f: &mut dyn FnMut(&[f64]) -> f64, x0: &[f64], step: f64, iters: usize) -> (Vec<f64>, f64, usize) {
    let n = x0.len();
    let mut pts: Vec<Vec<f64>> = vec![x0.to_vec()];
    for i in 0..n {
        let mut p = x0.to_vec();
        p[i] += step;
        pts.push(p);
    }
    let mut vals: Vec<f64> = pts.iter().map(|p| f(p)).collect();
    let mut evals = n + 1;
    for _ in 0..iters {
        let mut idx: Vec<usize> = (0..=n).collect();
        idx.sort_by(|&a, &b| vals[a].total_cmp(&vals[b]));
        pts = idx.iter().map(|&i| pts[i].clone()).collect();
        vals = idx.iter().map(|&i| vals[i]).collect();
        if (vals[n] - vals[0]).abs() < 1e-10 {
            break;
        }
        let cen: Vec<f64> = (0..n).map(|k| pts[..n].iter().map(|p| p[k]).sum::<f64>() / n as f64).collect();
        let at = |t: f64| -> Vec<f64> { (0..n).map(|k| cen[k] + t * (pts[n][k] - cen[k])).collect() };
        let xr = at(-1.0);
        let fr = f(&xr);
        evals += 1;
        if fr < vals[0] {
            let xe = at(-2.0);
            let fe = f(&xe);
            evals += 1;
            if fe < fr {
                pts[n] = xe;
                vals[n] = fe;
            } else {
                pts[n] = xr;
                vals[n] = fr;
            }
        } else if fr < vals[n - 1] {
            pts[n] = xr;
            vals[n] = fr;
        } else {
            let xc = if fr < vals[n] { at(-0.5) } else { at(0.5) };
            let fc = f(&xc);
            evals += 1;
            if fc < vals[n].min(fr) {
                pts[n] = xc;
                vals[n] = fc;
            } else {
                for i in 1..=n {
                    pts[i] = (0..n).map(|k| pts[0][k] + 0.5 * (pts[i][k] - pts[0][k])).collect();
                    vals[i] = f(&pts[i]);
                    evals += 1;
                }
            }
        }
    }
    let b = (0..=n).min_by(|&a, &b| vals[a].total_cmp(&vals[b])).unwrap_or(0);
    (pts[b].clone(), vals[b], evals)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct QaoaResult {
    pub p: usize,
    pub gammas: Vec<f64>,
    pub betas: Vec<f64>,
    /// Scale applied to H before the circuit (angles act on H / scale).
    pub scale: f64,
    pub expected_energy: f64,
    pub prob_ground_state: f64,
    pub approximation_ratio: f64,
    pub most_likely_state: usize,
    pub most_likely_prob: f64,
    pub evaluations: usize,
    pub probs: Vec<f64>,
}

/// QAOA depth 1..=p_max, each depth started from the previous angles (linear interpolation, after
/// Zhou et al. 2020); depth 1 from a small grid of starts. Returns one result per depth.
pub fn run_qaoa(pr: &Problem, p_max: usize) -> Vec<QaoaResult> {
    let e = pr.energies();
    let scale = pr.h.iter().map(|v| v.abs()).sum::<f64>() + pr.pairs.iter().map(|p| p.2.abs()).sum::<f64>();
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let es: Vec<f64> = e.iter().map(|v| v / scale).collect();
    let (emin, emax) = (es.iter().cloned().fold(f64::INFINITY, f64::min), es.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
    let n = pr.n;
    let mut out: Vec<QaoaResult> = Vec::new();
    let mut prev: Option<(Vec<f64>, Vec<f64>)> = None;
    for p in 1..=p_max.max(1) {
        let mut evals = 0usize;
        let mut obj = |x: &[f64]| expectation(&qaoa_state(n, &es, &x[..p], &x[p..]), &es);
        let starts: Vec<Vec<f64>> = match &prev {
            None => {
                let mut s = Vec::new();
                for gi in 1..=6 {
                    for bi in 1..=4 {
                        s.push(vec![gi as f64 * 0.5, bi as f64 * std::f64::consts::PI / 10.0]);
                    }
                }
                s
            }
            Some((g, b)) => {
                let interp = |v: &[f64]| -> Vec<f64> {
                    let q = v.len();
                    (0..=q)
                        .map(|i| {
                            let a = if i >= 1 { v[i - 1] } else { 0.0 };
                            let c = if i < q { v[i] } else { 0.0 };
                            (i as f64 / q as f64) * a + ((q - i) as f64 / q as f64) * c
                        })
                        .collect()
                };
                let mut x = interp(g);
                x.extend(interp(b));
                vec![x]
            }
        };
        let mut best: Option<(Vec<f64>, f64)> = None;
        for x0 in starts {
            let (x, v, k) = nelder_mead(&mut obj, &x0, 0.2, 400 * p);
            evals += k;
            if best.as_ref().map(|b| v < b.1).unwrap_or(true) {
                best = Some((x, v));
            }
        }
        let (x, v) = best.expect("at least one start");
        let psi = qaoa_state(n, &es, &x[..p], &x[p..]);
        let probs: Vec<f64> = psi.iter().map(|a| a.norm_sqr()).collect();
        let ground: f64 = probs.iter().zip(&es).filter(|(_, &ev)| (ev - emin).abs() < 1e-9).map(|(pz, _)| pz).sum();
        let (ml, mlp) = probs.iter().enumerate().fold((0, 0.0), |acc, (z, &pz)| if pz > acc.1 { (z, pz) } else { acc });
        let ratio = if (emax - emin).abs() > 0.0 { (emax - v) / (emax - emin) } else { 1.0 };
        out.push(QaoaResult {
            p,
            gammas: x[..p].to_vec(),
            betas: x[p..].to_vec(),
            scale,
            expected_energy: v * scale,
            prob_ground_state: ground,
            approximation_ratio: ratio,
            most_likely_state: ml,
            most_likely_prob: mlp,
            evaluations: evals,
            probs,
        });
        prev = Some((x[..p].to_vec(), x[p..].to_vec()));
    }
    out
}

/// OpenQASM 2.0 circuit for the QAOA angles (IBM Quantum Composer and Qiskit read it).
/// Cost layer: rz(2 g a_i) for a_i Z_i; cx-rz(2 g b)-cx for b Z_i Z_j; mixer rx(2 b).
pub fn to_qasm(pr: &Problem, r: &QaoaResult) -> String {
    let n = pr.n;
    let mut s = String::new();
    s.push_str("OPENQASM 2.0;\ninclude \"qelib1.inc\";\n");
    s.push_str(&format!("// NISAR Pro flood patch, {} pixels = {} qubits, QAOA p = {}. Bit 1 = new water.\n", n, n, r.p));
    s.push_str("// Measured bit i = pixel i (row-major). Qiskit prints bitstrings as c[n-1]...c[0].\n");
    s.push_str(&format!("qreg q[{n}];\ncreg c[{n}];\n"));
    for i in 0..n {
        s.push_str(&format!("h q[{i}];\n"));
    }
    for (g, b) in r.gammas.iter().zip(&r.betas) {
        let gs = g / r.scale;
        for &(i, j, jj) in &pr.pairs {
            // term -J Z_i Z_j
            s.push_str(&format!("cx q[{i}],q[{j}];\nrz({:.10}) q[{j}];\ncx q[{i}],q[{j}];\n", 2.0 * gs * (-jj)));
        }
        for (i, &hi) in pr.h.iter().enumerate() {
            s.push_str(&format!("rz({:.10}) q[{i}];\n", 2.0 * gs * hi));
        }
        for i in 0..n {
            s.push_str(&format!("rx({:.10}) q[{i}];\n", 2.0 * b));
        }
    }
    s.push_str("barrier q;\n");
    for i in 0..n {
        s.push_str(&format!("measure q[{i}] -> c[{i}];\n"));
    }
    s
}

/// `shots` samples from the probabilities (deterministic generator), as counts per state.
pub fn sample(probs: &[f64], shots: usize, seed: u64) -> Vec<(usize, usize)> {
    let mut cdf = Vec::with_capacity(probs.len());
    let mut acc = 0.0;
    for &p in probs {
        acc += p;
        cdf.push(acc);
    }
    let mut state = seed ^ 0x9E37_79B9_7F4A_7C15;
    let mut counts = std::collections::BTreeMap::new();
    for _ in 0..shots {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let u = (state >> 11) as f64 / (1u64 << 53) as f64 * acc;
        let z = cdf.partition_point(|&c| c < u).min(probs.len() - 1);
        *counts.entry(z).or_insert(0usize) += 1;
    }
    let mut v: Vec<(usize, usize)> = counts.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rz(psi: &mut [Complex64], q: usize, th: f64) {
        for (z, a) in psi.iter_mut().enumerate() {
            *a *= Complex64::from_polar(1.0, if z >> q & 1 == 1 { th / 2.0 } else { -th / 2.0 });
        }
    }
    fn rx(psi: &mut [Complex64], q: usize, th: f64) {
        let (c, s) = ((th / 2.0).cos(), (th / 2.0).sin());
        for z in 0..psi.len() {
            if z >> q & 1 == 0 {
                let (a0, a1) = (psi[z], psi[z | 1 << q]);
                psi[z] = a0 * c + a1 * Complex64::new(0.0, -s);
                psi[z | 1 << q] = a0 * Complex64::new(0.0, -s) + a1 * c;
            }
        }
    }
    fn cx(psi: &mut [Complex64], ctl: usize, tgt: usize) {
        for z in 0..psi.len() {
            if z >> ctl & 1 == 1 && z >> tgt & 1 == 0 {
                psi.swap(z, z | 1 << tgt);
            }
        }
    }

    fn small() -> Problem {
        Problem::grid(2, 3, vec![1.2, -0.4, -2.0, 0.6, 0.1, -1.5], 0.5)
    }

    /// The gate sequence written to QASM must give the same state as the diagonal simulation
    /// (up to a global phase).
    #[test]
    fn qasm_gates_match_simulation() {
        let pr = small();
        let r = &run_qaoa(&pr, 2)[1];
        let es: Vec<f64> = pr.energies().iter().map(|v| v / r.scale).collect();
        let want = qaoa_state(pr.n, &es, &r.gammas, &r.betas);
        let dim = 1 << pr.n;
        let mut psi = vec![Complex64::new(1.0 / (dim as f64).sqrt(), 0.0); dim];
        for (g, b) in r.gammas.iter().zip(&r.betas) {
            let gs = g / r.scale;
            for &(i, j, jj) in &pr.pairs {
                cx(&mut psi, i, j);
                rz(&mut psi, j, 2.0 * gs * (-jj));
                cx(&mut psi, i, j);
            }
            for (i, &hi) in pr.h.iter().enumerate() {
                rz(&mut psi, i, 2.0 * gs * hi);
            }
            for i in 0..pr.n {
                rx(&mut psi, i, 2.0 * b);
            }
        }
        let ov: Complex64 = want.iter().zip(&psi).map(|(a, b)| a.conj() * b).sum();
        assert!((ov.norm() - 1.0).abs() < 1e-9, "overlap {}", ov.norm());
        assert!(to_qasm(&pr, r).contains("measure q[5] -> c[5];"));
    }

    #[test]
    fn from_qubo_round_trip() {
        let q = vec![vec![1.5, -2.0, 0.5], vec![0.0, -1.0, 3.0], vec![0.0, 0.0, 0.25]];
        let (pr, k) = Problem::from_qubo(&q, 0.7);
        for z in 0..8usize {
            let x = |i: usize| (z >> i & 1) as f64;
            let mut v = 0.7;
            for i in 0..3 {
                v += q[i][i] * x(i);
                for j in i + 1..3 {
                    v += q[i][j] * x(i) * x(j);
                }
            }
            assert!((pr.energy_of(z) + k - v).abs() < 1e-9);
        }
    }

    #[test]
    fn qubo_equals_ising() {
        let pr = small();
        let (q, c) = pr.qubo();
        for z in 0..1usize << pr.n {
            let x = |i: usize| (z >> i & 1) as f64;
            let mut e = c;
            for i in 0..pr.n {
                for j in i..pr.n {
                    e += q[i][j] * if i == j { x(i) } else { x(i) * x(j) };
                }
            }
            assert!((e - pr.energy_of(z)).abs() < 1e-9);
        }
    }

    #[test]
    fn qaoa_improves_with_depth_and_beats_random() {
        let pr = small();
        let e = pr.energies();
        let mean = e.iter().sum::<f64>() / e.len() as f64;
        let rs = run_qaoa(&pr, 3);
        assert!(rs[0].expected_energy < mean, "p=1 better than uniform guess");
        assert!(rs[2].expected_energy <= rs[0].expected_energy + 1e-9);
        let (best, _, _) = brute_force(&e);
        assert_eq!(rs[2].most_likely_state, best, "most likely answer = exact answer on this patch");
    }
}
