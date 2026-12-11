//! Small Hermitian matrices (1x1 to 3x3, complex f64): the maths the classifiers need.
//! No LAPACK: determinant/inverse by cofactors, eigenvalues in closed form, matrix square root by the
//! Cayley-Hamilton formula (Franca 1989), all checked in the tests at the bottom.
use num_complex::Complex64 as C;

const Z: C = C { re: 0.0, im: 0.0 };

#[derive(Clone, Copy, Debug)]
pub struct H {
    pub d: usize,
    pub a: [[C; 3]; 3],
}

impl H {
    pub fn zero(d: usize) -> H {
        H { d, a: [[Z; 3]; 3] }
    }
    pub fn eye(d: usize) -> H {
        let mut m = H::zero(d);
        for i in 0..d {
            m.a[i][i] = C::new(1.0, 0.0);
        }
        m
    }
    pub fn tr(&self) -> f64 {
        (0..self.d).map(|i| self.a[i][i].re).sum()
    }
    pub fn add(&self, o: &H) -> H {
        let mut m = *self;
        for i in 0..self.d {
            for j in 0..self.d {
                m.a[i][j] += o.a[i][j];
            }
        }
        m
    }
    pub fn sub(&self, o: &H) -> H {
        self.add(&o.scale(-1.0))
    }
    pub fn scale(&self, s: f64) -> H {
        let mut m = *self;
        for i in 0..self.d {
            for j in 0..self.d {
                m.a[i][j] *= s;
            }
        }
        m
    }
    pub fn mul(&self, o: &H) -> H {
        let d = self.d;
        let mut m = H::zero(d);
        for i in 0..d {
            for j in 0..d {
                let mut s = Z;
                for k in 0..d {
                    s += self.a[i][k] * o.a[k][j];
                }
                m.a[i][j] = s;
            }
        }
        m
    }
    /// (A + A^H) / 2: removes rounding asymmetry after products.
    pub fn herm(&self) -> H {
        let d = self.d;
        let mut m = *self;
        for i in 0..d {
            m.a[i][i] = C::new(self.a[i][i].re, 0.0);
            for j in i + 1..d {
                let v = (self.a[i][j] + self.a[j][i].conj()) * 0.5;
                m.a[i][j] = v;
                m.a[j][i] = v.conj();
            }
        }
        m
    }
    pub fn det(&self) -> C {
        let a = &self.a;
        match self.d {
            1 => a[0][0],
            2 => a[0][0] * a[1][1] - a[0][1] * a[1][0],
            _ => {
                a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1]) - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
                    + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0])
            }
        }
    }
    pub fn inv(&self) -> H {
        let d = self.d;
        let a = &self.a;
        let det = self.det();
        let mut m = H::zero(d);
        match d {
            1 => m.a[0][0] = C::new(1.0, 0.0) / a[0][0],
            2 => {
                m.a[0][0] = a[1][1] / det;
                m.a[1][1] = a[0][0] / det;
                m.a[0][1] = -a[0][1] / det;
                m.a[1][0] = -a[1][0] / det;
            }
            _ => {
                let rest = |k: usize| match k {
                    0 => [1, 2],
                    1 => [0, 2],
                    _ => [0, 1],
                };
                for i in 0..3 {
                    for j in 0..3 {
                        let (r, c) = (rest(j), rest(i)); // inv[i][j] = cofactor(j, i) / det
                        let minor = a[r[0]][c[0]] * a[r[1]][c[1]] - a[r[0]][c[1]] * a[r[1]][c[0]];
                        let sign = if (i + j) % 2 == 0 { 1.0 } else { -1.0 };
                        m.a[i][j] = minor * sign / det;
                    }
                }
            }
        }
        m
    }
    /// Re tr(A B)
    pub fn tr_mul(&self, o: &H) -> f64 {
        let d = self.d;
        let mut s = 0.0;
        for i in 0..d {
            for k in 0..d {
                s += (self.a[i][k] * o.a[k][i]).re;
            }
        }
        s
    }
    pub fn fro(&self) -> f64 {
        let mut s = 0.0;
        for i in 0..self.d {
            for j in 0..self.d {
                s += self.a[i][j].norm_sqr();
            }
        }
        s.sqrt()
    }
}

/// Eigenvalues of a Hermitian matrix (descending for d = 2, 3). Closed form: quadratic for 2x2,
/// trigonometric solution of the (real) characteristic cubic for 3x3.
pub fn eigvalsh(m: &H) -> [f64; 3] {
    let a = &m.a;
    match m.d {
        1 => [a[0][0].re, 0.0, 0.0],
        2 => {
            let t = a[0][0].re + a[1][1].re;
            let dt = a[0][0].re * a[1][1].re - a[0][1].norm_sqr();
            let disc = (t * t / 4.0 - dt).max(0.0).sqrt();
            [t / 2.0 + disc, t / 2.0 - disc, 0.0]
        }
        _ => {
            let p1 = a[0][1].norm_sqr() + a[0][2].norm_sqr() + a[1][2].norm_sqr();
            let q = m.tr() / 3.0;
            let (d0, d1, d2) = (a[0][0].re - q, a[1][1].re - q, a[2][2].re - q);
            let p2 = d0 * d0 + d1 * d1 + d2 * d2 + 2.0 * p1;
            if p2 <= 1e-300 {
                return [q, q, q];
            }
            let p = (p2 / 6.0).sqrt();
            let mut b = *m;
            for i in 0..3 {
                b.a[i][i] -= q;
            }
            let r = (b.det().re / (p * p * p) / 2.0).clamp(-1.0, 1.0);
            let phi = r.acos() / 3.0;
            let e1 = q + 2.0 * p * phi.cos();
            let e3 = q + 2.0 * p * (phi + 2.0 * std::f64::consts::PI / 3.0).cos();
            [e1, 3.0 * q - e1 - e3, e3]
        }
    }
}

/// Principal square root of a positive semi-definite Hermitian matrix.
/// 2x2: (A + sqrt(det) I) / sqrt(tr + 2 sqrt(det)). 3x3: Franca (1989),
/// sqrt(A) = [-A^2 + (I1^2 - I2) A + I1 I3 I] / (I1 I2 - I3), with I1, I2, I3 the invariants of sqrt(A).
pub fn sqrtm(m: &H) -> H {
    match m.d {
        1 => {
            let mut r = H::zero(1);
            r.a[0][0] = C::new(m.a[0][0].re.max(0.0).sqrt(), 0.0);
            r
        }
        2 => {
            let s = (m.a[0][0].re * m.a[1][1].re - m.a[0][1].norm_sqr()).max(0.0).sqrt();
            let t = (m.tr() + 2.0 * s).max(0.0).sqrt();
            if t <= 0.0 {
                return H::zero(2);
            }
            m.add(&H::eye(2).scale(s)).scale(1.0 / t).herm()
        }
        _ => {
            let e = eigvalsh(m);
            let mu: Vec<f64> = e.iter().map(|v| v.max(0.0).sqrt()).collect();
            let i1 = mu[0] + mu[1] + mu[2];
            let i2 = mu[0] * mu[1] + mu[0] * mu[2] + mu[1] * mu[2];
            let i3 = mu[0] * mu[1] * mu[2];
            let den = i1 * i2 - i3; // = (mu1+mu2)(mu1+mu3)(mu2+mu3) >= 0
            if den <= 1e-300 {
                // rank <= 1: sqrt(A) = A / sqrt(tr A)
                let t = m.tr();
                return if t > 0.0 { m.scale(1.0 / t.sqrt()).herm() } else { H::zero(3) };
            }
            let a2 = m.mul(m);
            a2.scale(-1.0).add(&m.scale(i1 * i1 - i2)).add(&H::eye(3).scale(i1 * i3)).scale(1.0 / den).herm()
        }
    }
}

/// Squared Bures-Wasserstein distance between C and B, given tr B and B^{1/2}:
/// tr C + tr B - 2 tr (B^{1/2} C B^{1/2})^{1/2}.
pub fn bw2(c: &H, btr: f64, bh: &H) -> f64 {
    let m = bh.mul(c).mul(bh).herm();
    let e = eigvalsh(&m);
    let s: f64 = e[..c.d].iter().map(|v| v.max(0.0).sqrt()).sum();
    (c.tr() + btr - 2.0 * s).max(0.0)
}

/// Bures-Wasserstein barycentre (equal weights) by the fixed point of Alvarez-Esteban et al. (2016):
/// S <- S^{-1/2} ( mean_i (S^{1/2} C_i S^{1/2})^{1/2} )^2 S^{-1/2}, started at the arithmetic mean.
pub fn barycentre(s: &[H], iters: usize) -> H {
    use rayon::prelude::*;
    let d = s[0].d;
    let n = s.len() as f64;
    let mean = |v: Vec<H>| v.iter().fold(H::zero(d), |acc, x| acc.add(x)).scale(1.0 / n);
    let mut b = mean(s.to_vec());
    for _ in 0..iters {
        let bh = sqrtm(&b);
        let bhi = bh.inv();
        let t = mean(s.par_iter().map(|c| sqrtm(&bh.mul(c).mul(&bh).herm())).collect());
        let nb = bhi.mul(&t).mul(&t).mul(&bhi).herm();
        let rel = nb.sub(&b).fro() / b.fro();
        b = nb;
        if rel < 1e-12 {
            break;
        }
    }
    b
}


/// Eigen-decomposition of a real symmetric n x n matrix (n <= 6) by cyclic Jacobi rotations: A = V diag(e) V^T.
fn jacobi(mut a: [[f64; 6]; 6], n: usize) -> ([f64; 6], [[f64; 6]; 6]) {
    let mut v = [[0f64; 6]; 6];
    for i in 0..n {
        v[i][i] = 1.0;
    }
    for _ in 0..100 {
        let mut off = 0.0;
        let mut dia = 0.0;
        for i in 0..n {
            dia += a[i][i] * a[i][i];
            for j in i + 1..n {
                off += a[i][j] * a[i][j];
            }
        }
        if off <= 1e-32 * dia.max(1e-300) {
            break;
        }
        for p in 0..n {
            for q in p + 1..n {
                if a[p][q] == 0.0 {
                    continue;
                }
                let th = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = th.signum() / (th.abs() + (th * th + 1.0).sqrt());
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..n {
                    let (x, y) = (a[k][p], a[k][q]);
                    a[k][p] = c * x - s * y;
                    a[k][q] = s * x + c * y;
                }
                for k in 0..n {
                    let (x, y) = (a[p][k], a[q][k]);
                    a[p][k] = c * x - s * y;
                    a[q][k] = s * x + c * y;
                }
                for k in 0..n {
                    let (x, y) = (v[k][p], v[k][q]);
                    v[k][p] = c * x - s * y;
                    v[k][q] = s * x + c * y;
                }
            }
        }
    }
    let mut e = [0f64; 6];
    for i in 0..n {
        e[i] = a[i][i];
    }
    (e, v)
}

/// f(A) for a Hermitian matrix A = X + iY, through the real symmetric embedding [[X, -Y], [Y, X]]
/// (an algebra homomorphism, so f of the embedding is the embedding of f(A)).
pub fn funm(m: &H, f: impl Fn(f64) -> f64) -> H {
    let d = m.d;
    let mut r = [[0f64; 6]; 6];
    for i in 0..d {
        for j in 0..d {
            let (x, y) = (m.a[i][j].re, m.a[i][j].im);
            r[i][j] = x;
            r[i + d][j + d] = x;
            r[i][j + d] = -y;
            r[i + d][j] = y;
        }
    }
    let (e, v) = jacobi(r, 2 * d);
    let fe: Vec<f64> = (0..2 * d).map(|k| f(e[k])).collect();
    let mut o = H::zero(d);
    for i in 0..d {
        for j in 0..d {
            let (mut re, mut im) = (0.0, 0.0);
            for k in 0..2 * d {
                re += v[i][k] * fe[k] * v[j][k];
                im += v[i + d][k] * fe[k] * v[j][k];
            }
            o.a[i][j] = C::new(re, im);
        }
    }
    o.herm()
}

/// Affine-invariant (AIRM) Karcher mean: M <- M^1/2 exp(mean log(M^-1/2 C_i M^-1/2)) M^1/2, from the arithmetic mean.
pub fn karcher(s: &[H], iters: usize) -> H {
    use rayon::prelude::*;
    let d = s[0].d;
    let n = s.len() as f64;
    let mut m = s.iter().fold(H::zero(d), |a, c| a.add(c)).scale(1.0 / n);
    for _ in 0..iters {
        let mh = funm(&m, f64::sqrt);
        let mih = funm(&m, |x| 1.0 / x.sqrt());
        let t = s
            .par_iter()
            .map(|c| funm(&mih.mul(c).mul(&mih).herm(), f64::ln))
            .reduce(|| H::zero(d), |a, b| a.add(&b))
            .scale(1.0 / n);
        m = mh.mul(&funm(&t, f64::exp)).mul(&mh).herm();
        if t.fro() < 1e-12 {
            break;
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pd3() -> H {
        // a random-looking Hermitian positive-definite 3x3 (A = G G^H + 0.1 I)
        let g = [[C::new(0.7, 0.1), C::new(-0.2, 0.4), C::new(0.3, -0.5)],
                 [C::new(0.1, 0.0), C::new(0.9, -0.3), C::new(-0.4, 0.2)],
                 [C::new(0.5, 0.6), C::new(0.0, 0.1), C::new(0.2, 0.0)]];
        let mut m = H::zero(3);
        for i in 0..3 {
            for j in 0..3 {
                let mut s = Z;
                for k in 0..3 {
                    s += g[i][k] * g[j][k].conj();
                }
                m.a[i][j] = s;
            }
        }
        m.add(&H::eye(3).scale(0.1))
    }
    fn diag(v: &[f64]) -> H {
        let mut m = H::zero(v.len());
        for (i, x) in v.iter().enumerate() {
            m.a[i][i] = C::new(*x, 0.0);
        }
        m
    }

    #[test]
    fn inverse_and_sqrt() {
        let a = pd3();
        assert!(a.mul(&a.inv()).sub(&H::eye(3)).fro() < 1e-12);
        let r = sqrtm(&a);
        assert!(r.mul(&r).sub(&a).fro() < 1e-10, "sqrt3 err {}", r.mul(&r).sub(&a).fro());
        let mut b = H::zero(2);
        b.a[0][0] = C::new(2.0, 0.0);
        b.a[1][1] = C::new(1.0, 0.0);
        b.a[0][1] = C::new(0.3, 0.4);
        b.a[1][0] = C::new(0.3, -0.4);
        let r2 = sqrtm(&b);
        assert!(r2.mul(&r2).sub(&b).fro() < 1e-12);
        let e = sqrtm(&diag(&[4.0, 4.0, 9.0])); // repeated eigenvalue
        assert!(e.sub(&diag(&[2.0, 2.0, 3.0])).fro() < 1e-12);
    }

    #[test]
    fn eigenvalues() {
        let e = eigvalsh(&diag(&[3.0, 1.0, 2.0]));
        assert!((e[0] - 3.0).abs() < 1e-12 && (e[1] - 2.0).abs() < 1e-12 && (e[2] - 1.0).abs() < 1e-12);
        let a = pd3();
        let e = eigvalsh(&a);
        assert!((e.iter().sum::<f64>() - a.tr()).abs() < 1e-12);
        assert!((e.iter().product::<f64>() - a.det().re).abs() < 1e-12);
    }

    #[test]
    fn bures_wasserstein() {
        let a = pd3();
        assert!(bw2(&a, a.tr(), &sqrtm(&a)) < 1e-12);
        // commuting (diagonal) matrices: sum (sqrt a - sqrt b)^2
        let (x, y) = (diag(&[4.0, 1.0, 0.25]), diag(&[1.0, 9.0, 0.25]));
        assert!((bw2(&x, y.tr(), &sqrtm(&y)) - (1.0 + 4.0)).abs() < 1e-12);
        // barycentre of commuting matrices = ((sqrt D1 + sqrt D2) / 2)^2
        let b = barycentre(&[x, y], 100);
        assert!(b.sub(&diag(&[2.25, 4.0, 0.25])).fro() < 1e-9);
        let b1 = barycentre(&[a, a, a], 20);
        assert!(b1.sub(&a).fro() < 1e-10);
    }

    #[test]
    fn matrix_functions() {
        let a = pd3();
        assert!(funm(&a, f64::sqrt).sub(&sqrtm(&a)).fro() < 1e-10);
        assert!(funm(&funm(&a, f64::ln), f64::exp).sub(&a).fro() < 1e-10);
        assert!(funm(&a, |x| 1.0 / x).sub(&a.inv()).fro() < 1e-10);
        let e = funm(&diag(&[4.0, 4.0, 9.0]), f64::sqrt); // repeated eigenvalue
        assert!(e.sub(&diag(&[2.0, 2.0, 3.0])).fro() < 1e-12);
        // Karcher mean of commuting matrices = geometric mean
        let k = karcher(&[diag(&[4.0, 1.0, 2.0]), diag(&[1.0, 9.0, 8.0])], 50);
        assert!(k.sub(&diag(&[2.0, 3.0, 4.0])).fro() < 1e-9);
        assert!(karcher(&[a, a], 10).sub(&a).fro() < 1e-10);
    }
}
