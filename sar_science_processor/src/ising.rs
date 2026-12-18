//! Flood map as an Ising problem, solved with ballistic simulated bifurcation (a quantum-inspired
//! Ising solver: Goto, Tatsumura & Dixon, Sci. Adv. 5, eaav2372, 2019; ballistic variant: Goto et al.,
//! Sci. Adv. 7, eabe7953, 2021). Runs on ordinary CPUs; nothing here uses a quantum computer.
//!
//! Each eligible pixel i (valid, not stable water) has a spin s_i = +1 (new water) or -1 (not).
//! Energy:  E(s) = - sum_i h_i s_i  - J sum_<ij> s_i s_j   (4-neighbour pairs, both eligible)
//! The field h_i comes from the change in dB: +1 at the seed threshold, -1 at the growth threshold,
//! linear in between and clamped to +-H_MAX. J > 0 makes neighbours prefer the same answer.
//! Lower E = a map that fits the radar change and is spatially smoother. The same E written with
//! x = (1 + s) / 2 is a QUBO, the form a quantum annealer or QAOA takes (see `nisar_hydro qaoa`).

use ndarray::Array2;
use rayon::prelude::*;

/// Field clamp: very strong darkening or brightening counts as at most this much evidence.
pub const H_MAX: f32 = 3.0;

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct IsingParams {
    /// Neighbour coupling J (same units as the field).
    pub coupling: f32,
    /// Simulated-bifurcation time steps.
    pub steps: usize,
    /// Time step.
    pub dt: f32,
    /// Coupling scale c0 in the SB equations.
    pub c0: f32,
}

impl Default for IsingParams {
    fn default() -> Self {
        Self { coupling: 0.5, steps: 300, dt: 0.5, c0: 0.3 }
    }
}

/// Field per pixel from the change image. Not eligible -> 0 (and never coupled).
pub fn fields(delta_db: &Array2<f32>, eligible: &Array2<bool>, seed_db: f32, growth_db: f32) -> Array2<f32> {
    let mid = 0.5 * (seed_db + growth_db);
    let half = (0.5 * (growth_db - seed_db)).max(1e-3);
    let mut h = Array2::<f32>::zeros(delta_db.dim());
    for ((o, &d), &e) in h.iter_mut().zip(delta_db.iter()).zip(eligible.iter()) {
        if e && d.is_finite() {
            *o = ((mid - d) / half).clamp(-H_MAX, H_MAX);
        }
    }
    h
}

/// E(s) for a mask (true = +1). Ineligible pixels do not count.
pub fn energy(mask: &Array2<bool>, h: &Array2<f32>, eligible: &Array2<bool>, j: f32) -> f64 {
    let (rows, cols) = mask.dim();
    let s = |r: usize, c: usize| if mask[[r, c]] { 1.0f64 } else { -1.0 };
    (0..rows)
        .into_par_iter()
        .map(|r| {
            let mut e = 0.0f64;
            for c in 0..cols {
                if !eligible[[r, c]] {
                    continue;
                }
                let si = s(r, c);
                e -= h[[r, c]] as f64 * si;
                if c + 1 < cols && eligible[[r, c + 1]] {
                    e -= j as f64 * si * s(r, c + 1);
                }
                if r + 1 < rows && eligible[[r + 1, c]] {
                    e -= j as f64 * si * s(r + 1, c);
                }
            }
            e
        })
        .sum()
}

/// Deterministic small start values (no RNG crate; same input -> same map).
fn start_value(i: usize) -> f32 {
    let mut z = (i as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    ((z >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * 0.02
}

/// Ballistic simulated bifurcation on the 4-neighbour lattice. Returns the mask (s = +1).
/// Per step (all pixels at once, as in the paper):
///   y_i += dt * ( -(a0 - a(t)) x_i + c0 (h_i + J sum_nbr x_j) ),  x_i += dt * a0 * y_i,
///   |x_i| > 1  ->  x_i = sign(x_i), y_i = 0;   a(t) rises linearly from 0 to a0 = 1.
pub fn solve_sb(h: &Array2<f32>, eligible: &Array2<bool>, p: &IsingParams) -> Array2<bool> {
    let (rows, cols) = h.dim();
    let hs = h.as_slice().expect("standard layout");
    let el = eligible.as_slice().expect("standard layout");
    let mut x: Vec<f32> = (0..rows * cols).map(|i| if el[i] { start_value(i) } else { 0.0 }).collect();
    let mut y = vec![0.0f32; rows * cols];
    let a0 = 1.0f32;
    let (dt, c0, j) = (p.dt, p.c0, p.coupling);
    for k in 0..p.steps {
        let a = a0 * k as f32 / p.steps.max(1) as f32;
        {
            let xr = &x;
            y.par_chunks_mut(cols).enumerate().for_each(|(r, yrow)| {
                for c in 0..cols {
                    let i = r * cols + c;
                    if !el[i] {
                        continue;
                    }
                    let mut nb = 0.0f32;
                    if c > 0 && el[i - 1] { nb += xr[i - 1]; }
                    if c + 1 < cols && el[i + 1] { nb += xr[i + 1]; }
                    if r > 0 && el[i - cols] { nb += xr[i - cols]; }
                    if r + 1 < rows && el[i + cols] { nb += xr[i + cols]; }
                    yrow[c] += dt * (-(a0 - a) * xr[i] + c0 * (hs[i] + j * nb));
                }
            });
        }
        x.par_iter_mut().zip(y.par_iter_mut()).for_each(|(xi, yi)| {
            *xi += dt * a0 * *yi;
            if xi.abs() > 1.0 {
                *xi = xi.signum();
                *yi = 0.0;
            }
        });
    }
    Array2::from_shape_vec((rows, cols), x.iter().zip(el.iter()).map(|(&v, &e)| e && v > 0.0).collect())
        .expect("shape")
}

/// Exact minimum of E by a minimum s-t cut (Greig, Porteous & Seheult 1989; Kolmogorov & Zabih 2004).
/// With J >= 0 the energy is submodular, so the cut gives the proven global minimum: the same
/// energy an exact solver such as CPLEX must reach, in polynomial time. Dinic max-flow on integer
/// capacities (energies times 1e6, rounded). Meant for small areas (a few km); returns the mask.
pub fn solve_exact(h: &Array2<f32>, eligible: &Array2<bool>, j: f32) -> Array2<bool> {
    assert!(j >= 0.0, "the cut is exact only for J >= 0");
    const SCALE: f64 = 1e6;
    let (rows, cols) = h.dim();
    let mut id = vec![usize::MAX; rows * cols];
    let mut n = 0usize;
    for (i, &e) in eligible.iter().enumerate() {
        if e {
            id[i] = n;
            n += 1;
        }
    }
    let (src, snk) = (n, n + 1);
    let mut g = Dinic::new(n + 2);
    let hs = h.as_slice().expect("standard layout");
    let pair = (2.0 * j as f64 * SCALE).round() as i64;
    for r in 0..rows {
        for c in 0..cols {
            let i = r * cols + c;
            if id[i] == usize::MAX {
                continue;
            }
            // x = 1 (water) costs -h, x = 0 costs +h: the dearer side gets 2|h| on its edge.
            let w = (2.0 * (hs[i] as f64).abs() * SCALE).round() as i64;
            if hs[i] > 0.0 {
                g.add(src, id[i], w); // cut when the pixel is not water
            } else if hs[i] < 0.0 {
                g.add(id[i], snk, w); // cut when the pixel is water
            }
            for (rr, cc) in [(r, c + 1), (r + 1, c)] {
                if rr < rows && cc < cols && id[rr * cols + cc] != usize::MAX && pair > 0 {
                    g.add_both(id[i], id[rr * cols + cc], pair); // 2J when the two differ
                }
            }
        }
    }
    g.max_flow(src, snk);
    let side = g.source_side(src);
    Array2::from_shape_fn((rows, cols), |(r, c)| {
        let k = id[r * cols + c];
        k != usize::MAX && side[k]
    })
}

struct Dinic {
    to: Vec<usize>,
    cap: Vec<i64>,
    head: Vec<usize>,
    next: Vec<usize>,
    level: Vec<i32>,
    it: Vec<usize>,
}

impl Dinic {
    const NONE: usize = usize::MAX;
    fn new(n: usize) -> Self {
        Dinic { to: Vec::new(), cap: Vec::new(), head: vec![Self::NONE; n], next: Vec::new(), level: vec![0; n], it: vec![0; n] }
    }
    fn edge(&mut self, a: usize, b: usize, c: i64) {
        self.to.push(b);
        self.cap.push(c);
        self.next.push(self.head[a]);
        self.head[a] = self.to.len() - 1;
    }
    fn add(&mut self, a: usize, b: usize, c: i64) {
        self.edge(a, b, c);
        self.edge(b, a, 0);
    }
    fn add_both(&mut self, a: usize, b: usize, c: i64) {
        self.edge(a, b, c);
        self.edge(b, a, c);
    }
    fn bfs(&mut self, s: usize, t: usize) -> bool {
        self.level.iter_mut().for_each(|l| *l = -1);
        let mut q = std::collections::VecDeque::from([s]);
        self.level[s] = 0;
        while let Some(v) = q.pop_front() {
            let mut e = self.head[v];
            while e != Self::NONE {
                let u = self.to[e];
                if self.cap[e] > 0 && self.level[u] < 0 {
                    self.level[u] = self.level[v] + 1;
                    q.push_back(u);
                }
                e = self.next[e];
            }
        }
        self.level[t] >= 0
    }
    /// Blocking flow with an explicit stack (no recursion: large grids would overflow it).
    fn dfs(&mut self, s: usize, t: usize) -> i64 {
        let mut total = 0;
        loop {
            let mut path: Vec<usize> = Vec::new(); // edges
            let mut v = s;
            loop {
                if v == t {
                    let f = path.iter().map(|&e| self.cap[e]).min().unwrap_or(0);
                    for &e in &path {
                        self.cap[e] -= f;
                        self.cap[e ^ 1] += f;
                    }
                    total += f;
                    break;
                }
                let mut advanced = false;
                while self.it[v] != Self::NONE {
                    let e = self.it[v];
                    let u = self.to[e];
                    if self.cap[e] > 0 && self.level[u] == self.level[v] + 1 {
                        path.push(e);
                        v = u;
                        advanced = true;
                        break;
                    }
                    self.it[v] = self.next[e];
                }
                if !advanced {
                    if v == s {
                        return total;
                    }
                    // dead end: drop it and step back
                    self.level[v] = -1;
                    let e = path.pop().expect("not at the source");
                    v = self.to[e ^ 1];
                    self.it[v] = self.next[self.it[v]];
                }
            }
        }
    }
    fn max_flow(&mut self, s: usize, t: usize) -> i64 {
        let mut f = 0;
        while self.bfs(s, t) {
            self.it.clone_from(&self.head);
            f += self.dfs(s, t);
        }
        f
    }
    /// Nodes reachable from the source in the residual graph (the source side of a minimum cut).
    fn source_side(&self, s: usize) -> Vec<bool> {
        let mut seen = vec![false; self.head.len()];
        let mut st = vec![s];
        seen[s] = true;
        while let Some(v) = st.pop() {
            let mut e = self.head[v];
            while e != Self::NONE {
                let u = self.to[e];
                if self.cap[e] > 0 && !seen[u] {
                    seen[u] = true;
                    st.push(u);
                }
                e = self.next[e];
            }
        }
        seen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Brute force over all 2^n maps of a tiny grid; SB must reach the minimum energy.
    #[test]
    fn sb_finds_ground_state_on_small_grid() {
        let (rows, cols) = (3, 4);
        let delta = Array2::from_shape_vec(
            (rows, cols),
            vec![-8.0, -6.0, -1.0, 0.5, -7.0, -2.0, -4.0, 1.0, -0.5, -5.5, -3.0, 0.0],
        )
        .unwrap();
        let el = Array2::from_elem((rows, cols), true);
        let h = fields(&delta, &el, -5.0, -2.5);
        let p = IsingParams::default();
        let best = (0u32..1 << (rows * cols))
            .map(|bits| {
                let m = Array2::from_shape_fn((rows, cols), |(r, c)| bits >> (r * cols + c) & 1 == 1);
                energy(&m, &h, &el, p.coupling)
            })
            .fold(f64::INFINITY, f64::min);
        let sb = solve_sb(&h, &el, &p);
        assert!((energy(&sb, &h, &el, p.coupling) - best).abs() < 1e-6, "SB should hit the ground state");
    }

    /// One dark speckle pixel in dry land is removed; a pixel just above the growth threshold
    /// inside a flood is filled. This is what the neighbour term adds over a plain threshold.
    #[test]
    fn coupling_removes_speckle_and_fills_holes() {
        let (rows, cols) = (9, 18);
        let mut delta = Array2::from_elem((rows, cols), 0.0f32);
        for r in 0..rows {
            for c in 9..cols {
                delta[[r, c]] = -7.0;
            }
        }
        delta[[4, 3]] = -6.0; // speckle in land
        delta[[4, 13]] = -2.0; // weak pixel inside water
        let el = Array2::from_elem((rows, cols), true);
        let h = fields(&delta, &el, -5.0, -2.5);
        let m = solve_sb(&h, &el, &IsingParams::default());
        assert!(!m[[4, 3]], "isolated speckle removed");
        assert!(m[[4, 13]], "hole inside water filled");
        assert!(m[[0, 15]] && !m[[0, 2]]);
    }

    #[test]
    fn ineligible_pixels_stay_off() {
        let delta = Array2::from_elem((4, 4), -9.0f32);
        let mut el = Array2::from_elem((4, 4), true);
        el[[1, 1]] = false;
        let h = fields(&delta, &el, -5.0, -2.5);
        let m = solve_sb(&h, &el, &IsingParams::default());
        assert!(!m[[1, 1]] && m[[0, 0]]);
    }

    /// The cut must reach the brute-force minimum on many small random grids, and never be beaten by SB.
    #[test]
    fn exact_cut_equals_brute_force() {
        let (rows, cols) = (3, 4);
        let mut z: u64 = 12345;
        let mut rnd = || {
            z = z.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((z >> 33) as f64 / (1u64 << 31) as f64) as f32
        };
        for trial in 0..200 {
            let h = Array2::from_shape_fn((rows, cols), |_| (rnd() - 0.5) * 6.0);
            let el = Array2::from_shape_fn((rows, cols), |_| rnd() > 0.15);
            let j = [0.0, 0.3, 0.5, 1.2][trial % 4];
            let cut = solve_exact(&h, &el, j);
            let e_cut = energy(&cut, &h, &el, j);
            let mut best = f64::INFINITY;
            for m in 0..1usize << (rows * cols) {
                let mask = Array2::from_shape_fn((rows, cols), |(r, c)| el[[r, c]] && m >> (r * cols + c) & 1 == 1);
                best = best.min(energy(&mask, &h, &el, j));
            }
            assert!((e_cut - best).abs() < 1e-4, "trial {trial}: cut {e_cut} vs brute {best}");
            assert!(cut.iter().zip(el.iter()).all(|(&w, &e)| e || !w), "ineligible pixel marked");
            let sb = solve_sb(&h, &el, &IsingParams { coupling: j, ..Default::default() });
            assert!(energy(&sb, &h, &el, j) >= best - 1e-4);
        }
    }
}
