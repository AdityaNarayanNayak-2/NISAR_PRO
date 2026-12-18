//! NISAR granule names: product, cycle, track, direction, frame and dates, without opening the file.
//!
//! `NISAR_L2_PR_GUNW_033_106_D_073_034_2000_SH_<ref start>_<ref end>_<sec start>_<sec end>_...`
//! `NISAR_L2_PR_GSLC_037_055_A_017_4005_DHDH_A_<start>_<end>_...`
//! Tokens 4..8 are cycle, track, A/D, frame (L0 frames can carry a letter, e.g. `238S`).
//! Times are every `YYYYMMDDTHHMMSS` token, in order; pair products (GUNW, RUNW, RIFG, GOFF, ROFF)
//! carry reference then secondary start/end.
use serde::Serialize;

/// Products made from two dates.
pub const PAIR_PRODUCTS: [&str; 5] = ["GUNW", "RUNW", "RIFG", "GOFF", "ROFF"];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Granule {
    pub name: String,
    /// L0, L1, L2
    pub level: String,
    /// GUNW, GSLC, GCOV, RSLC, GOFF, RRSD, ...
    pub product: String,
    pub cycle: Option<u32>,
    pub track: Option<u32>,
    /// 'A' ascending or 'D' descending
    pub direction: Option<String>,
    pub frame: Option<String>,
    /// Polarisation / mode token (e.g. SH, DHDH, QPDH), if found.
    pub pol: Option<String>,
    /// First acquisition (YYYYMMDD) and, for pair products, the second.
    pub ref_date: Option<String>,
    pub sec_date: Option<String>,
    pub pair: bool,
}

fn is_time(t: &str) -> bool {
    let b = t.as_bytes();
    b.len() == 15 && b[8] == b'T' && b[..8].iter().chain(&b[9..]).all(u8::is_ascii_digit)
}

/// Parse a NISAR file or granule name (with or without `.h5`). None for other files.
pub fn parse_name(name: &str) -> Option<Granule> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let stem = base.strip_suffix(".h5").or_else(|| base.strip_suffix(".hdf5")).unwrap_or(base);
    let t: Vec<&str> = stem.split('_').collect();
    if t.len() < 5 || t[0] != "NISAR" || !t[1].starts_with('L') {
        return None;
    }
    let product = t[3].to_string();
    let num = |i: usize| t.get(i).and_then(|s| s.parse::<u32>().ok());
    let dir = t.get(6).filter(|s| **s == "A" || **s == "D").map(|s| s.to_string());
    let frame = t.get(7).filter(|s| s.chars().next().is_some_and(|c| c.is_ascii_digit())).map(|s| s.to_string());
    let times: Vec<&str> = t.iter().copied().filter(|s| is_time(s)).collect();
    let pair = PAIR_PRODUCTS.contains(&product.as_str());
    let first_time = t.iter().position(|s| is_time(s)).unwrap_or(t.len());
    // The polarisation token is the last alphabetic token before the times (skip a lone 'A'/'B' band letter).
    let pol = t[..first_time]
        .iter()
        .rev()
        .find(|s| s.len() >= 2 && s.chars().all(|c| c.is_ascii_uppercase()) && !["PR", "NISAR"].contains(s) && **s != product)
        .map(|s| s.to_string());
    Some(Granule {
        name: stem.to_string(),
        level: t[1].to_string(),
        product,
        cycle: num(4),
        track: num(5),
        direction: dir,
        frame,
        pol,
        ref_date: times.first().map(|s| s[..8].to_string()),
        sec_date: if pair { times.get(2).map(|s| s[..8].to_string()) } else { None },
        pair,
    })
}

impl Granule {
    /// Same track, direction and frame: two single-date products that can form a pair.
    pub fn same_stack(&self, o: &Granule) -> bool {
        self.track.is_some() && self.track == o.track && self.direction == o.direction && self.frame == o.frame
    }
    /// Days between the two dates of a pair product (or None).
    pub fn days(&self) -> Option<i64> {
        days_between(self.ref_date.as_deref()?, self.sec_date.as_deref()?)
    }
}

/// Days from `a` to `b` (both YYYYMMDD).
pub fn days_between(a: &str, b: &str) -> Option<i64> {
    let p = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y%m%d").ok();
    Some((p(b)? - p(a)?).num_days())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gunw_name() {
        let g = parse_name("NISAR_L2_PR_GUNW_033_106_D_073_034_2000_SH_20261019T133100_20261019T133134_20261031T133059_20261031T133134_P05036_N_F_J_001.h5").unwrap();
        assert_eq!(g.product, "GUNW");
        assert_eq!((g.cycle, g.track, g.direction.as_deref(), g.frame.as_deref()), (Some(33), Some(106), Some("D"), Some("073")));
        assert_eq!((g.ref_date.as_deref(), g.sec_date.as_deref()), (Some("20261019"), Some("20261031")));
        assert_eq!(g.pol.as_deref(), Some("SH"));
        assert_eq!(g.days(), Some(12));
        assert!(g.pair);
    }

    #[test]
    fn gslc_and_l0_names() {
        let a = parse_name("NISAR_L2_PR_GSLC_036_055_A_017_4005_DHDH_A_20261121T000451_20261121T000526_P05036_N_F_J_001").unwrap();
        let b = parse_name("NISAR_L2_PR_GSLC_037_055_A_017_4005_DHDH_A_20261203T000452_20261203T000526_P05036_N_F_J_001.h5").unwrap();
        assert_eq!((a.product.as_str(), a.pol.as_deref(), a.ref_date.as_deref(), a.sec_date.as_deref()), ("GSLC", Some("DHDH"), Some("20261121"), None));
        assert!(a.same_stack(&b) && !a.pair);
        let l0 = parse_name("NISAR_L0_PR_RRSD_038_055_A_238S_20261215T000105_20261215T000706_P05036_F_J_001").unwrap();
        assert_eq!((l0.level.as_str(), l0.frame.as_deref(), l0.track), ("L0", Some("238S"), Some(55)));
        assert!(parse_name("S1A_IW_GRDH_1SDV_20260101.tif").is_none());
    }
}
