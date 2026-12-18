//! Quantum phase unwrapping on a tiny GUNW patch (after Kelany et al. 2020, D-Wave QUBO, and Glatting et al.,
//! IGARSS 2023, gate-based), next to the classical answers. Nothing runs on quantum hardware here: QAOA is
//! simulated exactly (`crate::qaoa`), and the OpenQASM files can be sent to IBM Quantum.
//!
//! Patch: size x size pixels of the 80 m GUNW layers, all coherent (>= min coherence), one non-zero connected
//! component, NASA's unwrapped phase crossing at least one wrap (+-pi) inside the patch, every neighbour step below pi.
//! Wrapped phase psi = wrap(NASA unwrapped) (the GUNW wrapped layer is on a 20 m grid, so it is not used).
//! Unknowns: integer cycles k_i for every pixel but the first (k_0 = 0), k_i = -1 + b_i0 + 2 b_i1 (2 bits).
//! Cost (weighted least squares over 4-neighbour edges, Ghiglia & Romero 1994 in integer form):
//!   C(k) = sum_(i,j) w_ij (a_ij + k_j - k_i)^2,  a_ij = (psi_j - psi_i - wrap(psi_j - psi_i)) / 2 pi,
//!   w_ij = min(coherence_i, coherence_j).
//! It is a QUBO in the bits; its minimum is the least-squares unwrapping of the patch.

use super::gunw::{gunw_paths, C_LIGHT};
use super::h5::{Part, H5};
use super::raster::h5_grid;
use crate::qaoa::{self, Problem};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::f64::consts::PI;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct QOpts {
    pub freq: String,
    pub pol: Option<String>,
    /// Search near this point (lat, lon) first; whole frame if None or outside.
    pub near: Option<(f64, f64)>,
    pub size: usize,
    pub p_max: usize,
    pub min_coherence: f32,
    pub out: PathBuf,
}

fn wrap(x: f64) -> f64 {
    (x + PI).rem_euclid(2.0 * PI) - PI
}

const K_MIN: i64 = -1;
const BITS: usize = 2;

pub fn run(file: &Path, o: &QOpts) -> Result<Value> {
    let s = o.size;
    if !(2..=3).contains(&s) {
        bail!("--size must be 2 or 3 (3 x 3 = 16 qubits)");
    }
    let n_pix = s * s;
    let nq = (n_pix - 1) * BITS;
    std::fs::create_dir_all(&o.out)?;
    let mut h = H5::open(file)?;
    let p = gunw_paths(&h, &o.freq, o.pol.as_deref())?;
    let g = p.unwrapped.clone();
    let phase_path = format!("{g}/unwrappedPhase");
    let ds = h.dataset2d(&phase_path).with_context(|| format!("{phase_path} missing"))?;
    let (rows, cols) = (ds.rows as usize, ds.cols as usize);
    let grid = h5_grid(&h, &phase_path, rows, cols).context("unwrappedPhase has no map grid")?;
    let wavelength = C_LIGHT / p.center_frequency_hz.context("the file has no centerFrequency")?;
    let mut read = |name: &str| -> Result<Option<Vec<f32>>> {
        let path = format!("{g}/{name}");
        if !h.exists(&path) {
            return Ok(None);
        }
        let d = h.dataset2d(&path)?;
        Ok(Some(h.read_window(&d, 0, d.rows, 0, d.cols, Part::Re)?))
    };
    let unw = read("unwrappedPhase")?.context("no unwrappedPhase")?;
    let coh = read("coherenceMagnitude")?.context("no coherenceMagnitude")?;
    let cc = read("connectedComponents")?;
    let at = |r: usize, c: usize| r * cols + c;

    // Candidate patches.
    let mut cands: Vec<(f64, usize, usize)> = Vec::new();
    for r0 in 0..rows.saturating_sub(s - 1) {
        'next: for c0 in 0..cols.saturating_sub(s - 1) {
            let i0 = at(r0, c0);
            let comp = cc.as_ref().map(|v| v[i0]).unwrap_or(1.0);
            if comp == 0.0 || !comp.is_finite() {
                continue;
            }
            let (mut lo, mut hi, mut cs) = (f64::MAX, f64::MIN, 0.0);
            for dr in 0..s {
                for dc in 0..s {
                    let i = at(r0 + dr, c0 + dc);
                    let (u, w) = (unw[i] as f64, coh[i]);
                    if !u.is_finite() || !w.is_finite() || w < o.min_coherence || cc.as_ref().is_some_and(|v| v[i] != comp) {
                        continue 'next;
                    }
                    if dc + 1 < s && (unw[at(r0 + dr, c0 + dc + 1)] as f64 - u).abs() >= PI {
                        continue 'next;
                    }
                    if dr + 1 < s && (unw[at(r0 + dr + 1, c0 + dc)] as f64 - u).abs() >= PI {
                        continue 'next;
                    }
                    lo = lo.min(u);
                    hi = hi.max(u);
                    cs += w as f64;
                }
            }
            let _ = (lo, hi);
            // NASA's cycles relative to the first pixel: at least one wrap inside the patch, and all in the 2-bit range.
            let k0 = ((unw[i0] as f64 - wrap(unw[i0] as f64)) / (2.0 * PI)).round() as i64;
            let mut wraps = false;
            for dr in 0..s {
                for dc in 0..s {
                    let u = unw[at(r0 + dr, c0 + dc)] as f64;
                    let k = ((u - wrap(u)) / (2.0 * PI)).round() as i64 - k0;
                    if k < K_MIN || k > K_MIN + (1 << BITS) - 1 {
                        continue 'next;
                    }
                    wraps |= k != 0;
                }
            }
            if !wraps {
                continue;
            }
            cands.push((cs / n_pix as f64, r0, c0));
        }
    }
    if cands.is_empty() {
        bail!("no {s} x {s} patch in this GUNW has coherence >= {}, one connected component, a wrap inside the patch and neighbour steps below pi; lower --min-coherence", o.min_coherence);
    }
    let near_rc = o.near.and_then(|(la, lo)| grid.to_xy(la, lo).ok()).map(|(x, y)| ((grid.y_ul - y) / grid.dy, (x - grid.x_ul) / grid.dx));
    let pick = match near_rc {
        Some((rr, rc)) => cands.iter().min_by(|a, b| {
            let d = |c: &(f64, usize, usize)| (c.1 as f64 - rr).powi(2) + (c.2 as f64 - rc).powi(2);
            d(a).total_cmp(&d(b)).then(b.0.total_cmp(&a.0))
        }),
        None => cands.iter().max_by(|a, b| a.0.total_cmp(&b.0)),
    }
    .copied()
    .expect("non-empty");
    let (_, r0, c0) = pick;
    let dist_km = near_rc.map(|(rr, rc)| ((r0 as f64 + 1.0 - rr).powi(2) + (c0 as f64 + 1.0 - rc).powi(2)).sqrt() * grid.dx.abs() / 1000.0);
    let idx: Vec<usize> = (0..n_pix).map(|k| at(r0 + k / s, c0 + k % s)).collect();
    let nasa_unw: Vec<f64> = idx.iter().map(|&i| unw[i] as f64).collect();
    let psi: Vec<f64> = nasa_unw.iter().map(|&u| wrap(u)).collect();
    let w: Vec<f64> = idx.iter().map(|&i| coh[i] as f64).collect();
    let k_nasa: Vec<i64> = {
        let k0 = ((nasa_unw[0] - psi[0]) / (2.0 * PI)).round() as i64;
        nasa_unw.iter().zip(&psi).map(|(u, p)| ((u - p) / (2.0 * PI)).round() as i64 - k0).collect()
    };

    let (edges, q, cst) = build_qubo(&psi, &w, s);
    let var = |pix: usize, b: usize| (pix - 1) * BITS + b;
    let (pr, offset) = Problem::from_qubo(&q, cst);
    let cost = |z: usize| pr.energy_of(z) + offset;
    let k_of = |z: usize| -> Vec<i64> {
        (0..n_pix).map(|pix| if pix == 0 { 0 } else { K_MIN + (0..BITS).map(|b| ((z >> var(pix, b)) & 1) as i64 * (1 << b)).sum::<i64>() }).collect()
    };
    let z_of = |k: &[i64]| -> usize {
        (1..n_pix).map(|pix| { let v = (k[pix] - K_MIN) as usize; (0..BITS).map(|b| ((v >> b) & 1) << var(pix, b)).sum::<usize>() }).sum()
    };
    let cost_k = |k: &[i64]| -> f64 { edges.iter().map(|&(i, j, wt, a)| wt * (a + (k[j] - k[i]) as f64).powi(2)).sum() };

    // Classical path (Itoh): row by row, each pixel from its left neighbour (first column from above).
    let mut k_itoh = vec![0i64; n_pix];
    for pix in 1..n_pix {
        let (r, c) = (pix / s, pix % s);
        let from = if c > 0 { pix - 1 } else { pix - s };
        let _ = r;
        let d = psi[pix] - psi[from];
        k_itoh[pix] = k_itoh[from] - ((d - wrap(d)) / (2.0 * PI)).round() as i64;
    }

    let e: Vec<f64> = pr.energies();
    let t = std::time::Instant::now();
    let (gs, ge, ties) = qaoa::brute_force(&e);
    let t_brute = t.elapsed().as_secs_f64();
    let t = std::time::Instant::now();
    let z_sb = qaoa::sb_any(&pr, 1000, 0.5, 0.5);
    let t_sb = t.elapsed().as_secs_f64();
    let t = std::time::Instant::now();
    let runs = qaoa::run_qaoa(&pr, o.p_max);
    let t_q = t.elapsed().as_secs_f64();
    for r in &runs {
        std::fs::write(o.out.join(format!("unwrap_qaoa_p{}.qasm", r.p)), qaoa::to_qasm(&pr, r))?;
    }
    let last = runs.last().context("no QAOA run")?;
    let counts = qaoa::sample(&last.probs, 1024, 11);
    let shots_exact: usize = counts.iter().filter(|(z, _)| (e[*z] - ge).abs() < 1e-9).map(|(_, c)| c).sum();

    let path_is_min = (cost_k(&k_itoh) - (ge + offset)).abs() < 1e-9;
    let honest = format!(
        "{} Checking all {} answers took {:.0} microseconds. The quantum circuit shows how unwrapping maps to qubits, not a speed-up.",
        if path_is_min {
            "Neighbour steps below pi make this patch easy: the classical path already gives the least-squares answer."
        } else {
            "This patch has a phase inconsistency (residue): the classical path depends on the route, and the least-squares answer differs from it."
        },
        1usize << nq,
        t_brute * 1e6
    );
    let mm = |k: &[i64]| -> Vec<Vec<f64>> {
        let u: Vec<f64> = (0..n_pix).map(|i| psi[i] + 2.0 * PI * k[i as usize] as f64).collect();
        (0..s).map(|r| (0..s).map(|c| { let i = r * s + c; ((-(u[i] - u[0]) * wavelength / (4.0 * PI)) * 1000.0 * 100.0).round() / 100.0 }).collect()).collect()
    };
    let grid2 = |k: &[i64]| -> Vec<Vec<i64>> { (0..s).map(|r| k[r * s..r * s + s].to_vec()).collect() };
    let answer = |label: &str, k: Vec<i64>, z: Option<usize>| {
        let c = z.map(cost).unwrap_or_else(|| cost_k(&k));
        json!({"label": label, "k": grid2(&k), "los_mm_vs_first_pixel": mm(&k), "cost": c,
               "is_least_squares_minimum": (c - (ge + offset)).abs() < 1e-9, "same_as_nasa": k == k_nasa})
    };
    let ll = |r: usize, c: usize| grid.latlon((r0 + r) as f64 + 0.5, (c0 + c) as f64 + 0.5).map(|(a, b)| json!([a, b]));
    let mut top: Vec<(usize, f64)> = last.probs.iter().cloned().enumerate().collect();
    top.sort_by(|a, b| b.1.total_cmp(&a.1));
    let nasa_fits = k_nasa.iter().all(|&k| (K_MIN..K_MIN + (1 << BITS)).contains(&k));
    let out = json!({
        "what": "Phase unwrapping of a tiny GUNW patch as a QUBO: classical path (Itoh), NASA's own unwrapping, exact least squares (every answer checked), simulated bifurcation (quantum-inspired) and QAOA (quantum circuit, simulated exactly on this computer).",
        "file": file, "pol": p.pol, "freq": o.freq, "wavelength_m": wavelength, "pixel_m": grid.dx,
        "patch": {"size": s, "pixels": n_pix, "qubits": nq, "top_left_rc": [r0, c0], "candidates": cands.len(), "km_from_asked_point": dist_km.map(|d| (d * 100.0).round() / 100.0),
                  "how": if near_rc.is_some() { "nearest usable patch to the asked point" } else { "most coherent usable patch in the frame" },
                  "pixel_centres_latlon": (0..s).map(|r| (0..s).map(|c| ll(r, c)).collect::<Vec<_>>()).collect::<Vec<_>>(),
                  "coherence": (0..s).map(|r| w[r * s..r * s + s].to_vec()).collect::<Vec<_>>(),
                  "wrapped_phase_rad": (0..s).map(|r| psi[r * s..r * s + s].to_vec()).collect::<Vec<_>>(),
                  "nasa_unwrapped_rad": (0..s).map(|r| nasa_unw[r * s..r * s + s].to_vec()).collect::<Vec<_>>(),
                  "span_rad": nasa_unw.iter().cloned().fold(f64::MIN, f64::max) - nasa_unw.iter().cloned().fold(f64::MAX, f64::min)},
        "encoding": {"k_first_pixel": 0, "k_range": [K_MIN, K_MIN + (1 << BITS) - 1], "bits_per_pixel": BITS,
                     "cost": "sum over 4-neighbour edges of min(coherence) * (a_ij + k_j - k_i)^2", "edges": edges.len(),
                     "qubo_constant": cst, "ising_offset": offset},
        "answers": {
            "nasa": answer("NASA GUNW unwrapping", k_nasa.clone(), nasa_fits.then(|| z_of(&k_nasa))),
            "classical_path": answer("Classical path (Itoh)", k_itoh.clone(), Some(z_of(&k_itoh)).filter(|_| k_itoh.iter().all(|&k| (K_MIN..K_MIN + (1 << BITS)).contains(&k)))),
            "exact": answer("Exact least squares (every answer)", k_of(gs), Some(gs)),
            "simulated_bifurcation": answer("Simulated bifurcation", k_of(z_sb), Some(z_sb)),
            "qaoa_most_likely": answer(&format!("QAOA most likely (p = {})", last.p), k_of(last.most_likely_state), Some(last.most_likely_state)),
        },
        "timing_s": {"exact": t_brute, "simulated_bifurcation": t_sb, "qaoa_all_depths": t_q},
        "states": 1usize << nq, "states_with_min_cost": ties,
        "qaoa": {"simulator": "exact statevector in Rust (no noise)",
                 "depths": runs.iter().map(|r| json!({"p": r.p, "prob_exact_minimum": r.prob_ground_state, "approximation_ratio": r.approximation_ratio,
                    "most_likely_prob": r.most_likely_prob, "most_likely_is_exact": (e[r.most_likely_state] - ge).abs() < 1e-9,
                    "gammas": r.gammas, "betas": r.betas, "qasm": format!("unwrap_qaoa_p{}.qasm", r.p)})).collect::<Vec<_>>(),
                 "top_states": top.iter().take(6).map(|&(z, pz)| json!({"prob": pz, "k": grid2(&k_of(z)), "cost": cost(z)})).collect::<Vec<_>>(),
                 "shots": 1024, "shots_on_exact": shots_exact},
        "sign": "LOS mm relative to the first pixel, positive = toward the satellite (d = -phase x wavelength / 4 pi).",
        "honest_note": honest,
    });
    std::fs::write(o.out.join("unwrap_quantum.json"), serde_json::to_string_pretty(&out)?)?;
    Ok(out)
}

type Edge = (usize, usize, f64, f64);

/// 4-neighbour edges (i, j, weight, a_ij) of a size x size patch and the QUBO of
/// sum w (a_ij + k_j - k_i)^2 in the bits of k_i = K_MIN + sum_b 2^b x_(i-1, b), k_0 = 0.
fn build_qubo(psi: &[f64], w: &[f64], s: usize) -> (Vec<Edge>, Vec<Vec<f64>>, f64) {
    let n_pix = s * s;
    let nq = (n_pix - 1) * BITS;
    let mut edges: Vec<Edge> = Vec::new();
    for k in 0..n_pix {
        let (r, c) = (k / s, k % s);
        for (j, ok) in [(k + 1, c + 1 < s), (k + s, r + 1 < s)] {
            if ok {
                let d = psi[j] - psi[k];
                edges.push((k, j, w[k].min(w[j]), ((d - wrap(d)) / (2.0 * PI)).round()));
            }
        }
    }
    let var = |pix: usize, b: usize| (pix - 1) * BITS + b;
    let mut q = vec![vec![0.0f64; nq]; nq];
    let mut cst = 0.0;
    for &(i, j, wt, a) in &edges {
        let mut c0v = a;
        let mut terms: Vec<(usize, f64)> = Vec::new();
        for (pix, sign) in [(j, 1.0), (i, -1.0)] {
            if pix == 0 {
                continue;
            }
            c0v += sign * K_MIN as f64;
            for b in 0..BITS {
                terms.push((var(pix, b), sign * (1 << b) as f64));
            }
        }
        cst += wt * c0v * c0v;
        for (x, &(v, cv)) in terms.iter().enumerate() {
            q[v][v] += wt * (2.0 * c0v * cv + cv * cv);
            for &(u, cu) in &terms[x + 1..] {
                let (lo, hi) = (v.min(u), v.max(u));
                q[lo][hi] += wt * 2.0 * cv * cu;
            }
        }
    }
    (edges, q, cst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_is_in_range() {
        for x in [-10.0, -PI, 0.0, 3.0, 7.5] {
            let w = wrap(x);
            let f = ((x - w) / (2.0 * PI)).rem_euclid(1.0);
            assert!(w >= -PI && w < PI && (f < 1e-9 || f > 1.0 - 1e-9));
        }
    }

    /// The QUBO (through the Ising form) gives the same cost as the edge sum for every k,
    /// and a patch with a residue has a non-zero minimum.
    #[test]
    fn qubo_cost_matches_edges() {
        let s = 3;
        // a ramp that wraps, plus a vortex (residue) around the top-left 2 x 2 loop
        let psi: Vec<f64> = (0..9).map(|i| wrap(1.3 * (i % 3) as f64 + 0.9 * (i / 3) as f64 + if i == 4 { 2.5 } else { 0.0 })).collect();
        let w: Vec<f64> = (0..9).map(|i| 0.6 + 0.04 * i as f64).collect();
        let (edges, q, cst) = build_qubo(&psi, &w, s);
        let (pr, off) = Problem::from_qubo(&q, cst);
        let nq = 16;
        let mut best = f64::MAX;
        for z in 0..1usize << nq {
            let k: Vec<i64> = (0..9).map(|p| if p == 0 { 0 } else { K_MIN + ((z >> ((p - 1) * 2)) & 3) as i64 }).collect();
            let direct: f64 = edges.iter().map(|&(i, j, wt, a)| wt * (a + (k[j] - k[i]) as f64).powi(2)).sum();
            assert!((pr.energy_of(z) + off - direct).abs() < 1e-9, "z {z}");
            best = best.min(direct);
        }
        assert!(best > 0.5, "a residue cannot be unwrapped at zero cost (got {best})");
    }
}
