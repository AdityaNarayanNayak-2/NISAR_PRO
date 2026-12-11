//! Terrain for the dashboard's 3D view: Terrarium-encoded RGB tiles (Web Mercator XYZ, 256 px,
//! the encoding MapLibre's `raster-dem` reads) made from DEM GeoTIFFs such as Copernicus GLO-30.
//! Heights are the DEM's own (Copernicus is a surface model: trees and buildings included).
use super::raster::{dem_on_grid, tif_info, Grid};
use anyhow::{bail, Context, Result};
use ndarray::Array2;
use rayon::prelude::*;
use std::path::{Path, PathBuf};

pub const TILE: usize = 256;

/// Terrarium: height = R·256 + G + B/256 − 32768 (metres).
pub fn terrarium(h: f32) -> [u8; 3] {
    let v = (h as f64 + 32768.0).clamp(0.0, 65535.996);
    let i = v.floor();
    [((i as u32) >> 8) as u8, ((i as u32) & 255) as u8, ((v - i) * 256.0).floor().min(255.0) as u8]
}

pub fn terrarium_decode(p: [u8; 3]) -> f32 {
    (p[0] as f32 * 256.0 + p[1] as f32 + p[2] as f32 / 256.0) - 32768.0
}

/// Longitude of the west edge of tile column `x` (fractional `x` allowed) at zoom `z`.
pub fn tile_lon(x: f64, z: u32) -> f64 {
    x / (1u64 << z) as f64 * 360.0 - 180.0
}

/// Latitude of the north edge of tile row `y` (fractional allowed) at zoom `z`.
pub fn tile_lat(y: f64, z: u32) -> f64 {
    let n = std::f64::consts::PI * (1.0 - 2.0 * y / (1u64 << z) as f64);
    n.sinh().atan().to_degrees()
}

/// Tile column/row holding a lon/lat at zoom `z`.
pub fn tile_of(lat: f64, lon: f64, z: u32) -> (u32, u32) {
    let n = (1u64 << z) as f64;
    let x = ((lon + 180.0) / 360.0 * n).floor().clamp(0.0, n - 1.0);
    let la = lat.clamp(-85.05112878, 85.05112878).to_radians();
    let y = ((1.0 - (la.tan() + 1.0 / la.cos()).ln() / std::f64::consts::PI) / 2.0 * n).floor().clamp(0.0, n - 1.0);
    (x as u32, y as u32)
}

/// One lon/lat grid over all the DEM tiles (their union box), at `res_deg`, filled from them.
/// Pixels no DEM covers (sea in Copernicus, gaps) are NaN.
pub fn mosaic(dems: &[PathBuf], res_deg: f64) -> Result<(Array2<f32>, Grid)> {
    let (mut w, mut s, mut e, mut n) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in dems {
        let g = tif_info(p).with_context(|| format!("DEM {}", p.display()))?.grid;
        if g.epsg != 4326 {
            bail!("DEM {} is EPSG:{}; terrain tiles need EPSG:4326 DEMs (e.g. Copernicus GLO-30)", p.display(), g.epsg);
        }
        w = w.min(g.x_ul);
        n = n.max(g.y_ul);
        e = e.max(g.x_ul + g.cols as f64 * g.dx);
        s = s.min(g.y_ul - g.rows as f64 * g.dy);
    }
    if dems.is_empty() {
        bail!("give at least one --dem");
    }
    let cols = ((e - w) / res_deg).ceil() as usize;
    let rows = ((n - s) / res_deg).ceil() as usize;
    let g = Grid { epsg: 4326, x_ul: w, y_ul: n, dx: res_deg, dy: res_deg, rows, cols };
    Ok((dem_on_grid(dems, &g)?, g))
}

/// Bilinear height at lon/lat from the mosaic. Outside it, the nearest edge value (so tiles that
/// stick out of the DEM do not drop to sea level in a wall); NaN pixels count as 0 m.
pub fn sample(m: &Array2<f32>, g: &Grid, lat: f64, lon: f64) -> f32 {
    let fr = ((g.y_ul - lat) / g.dy - 0.5).clamp(0.0, (g.rows - 1) as f64);
    let fc = ((lon - g.x_ul) / g.dx - 0.5).clamp(0.0, (g.cols - 1) as f64);
    let (r0, c0) = (fr.floor() as usize, fc.floor() as usize);
    let (r1, c1) = ((r0 + 1).min(g.rows - 1), (c0 + 1).min(g.cols - 1));
    let (a, b) = (fr - r0 as f64, fc - c0 as f64);
    let v = |r: usize, c: usize| {
        let x = m[[r, c]];
        if x.is_finite() { x as f64 } else { 0.0 }
    };
    ((1.0 - a) * (1.0 - b) * v(r0, c0) + (1.0 - a) * b * v(r0, c1) + a * (1.0 - b) * v(r1, c0) + a * b * v(r1, c1)) as f32
}

/// Heights of one 256 × 256 tile (pixel centres).
pub fn tile_heights(m: &Array2<f32>, g: &Grid, z: u32, x: u32, y: u32) -> Vec<f32> {
    let mut out = vec![0f32; TILE * TILE];
    for (j, row) in out.chunks_mut(TILE).enumerate() {
        let lat = tile_lat(y as f64 + (j as f64 + 0.5) / TILE as f64, z);
        for (i, o) in row.iter_mut().enumerate() {
            let lon = tile_lon(x as f64 + (i as f64 + 0.5) / TILE as f64, z);
            *o = sample(m, g, lat, lon);
        }
    }
    out
}

/// Write `out/{z}/{x}/{y}.png` for every tile touching `bbox` = [s, w, n, e], zooms `zmin..=zmax`.
/// Returns the number of tiles written.
pub fn write_tiles(m: &Array2<f32>, g: &Grid, bbox: [f64; 4], zmin: u32, zmax: u32, out: &Path) -> Result<usize> {
    let [s, w, n, e] = bbox;
    let mut jobs = Vec::new();
    for z in zmin..=zmax {
        let (x0, y0) = tile_of(n, w, z);
        let (x1, y1) = tile_of(s, e, z);
        for x in x0..=x1 {
            std::fs::create_dir_all(out.join(z.to_string()).join(x.to_string()))?;
            for y in y0..=y1 {
                jobs.push((z, x, y));
            }
        }
    }
    jobs.par_iter().try_for_each(|&(z, x, y)| -> Result<()> {
        let h = tile_heights(m, g, z, x, y);
        let mut img = image::RgbImage::new(TILE as u32, TILE as u32);
        for (k, v) in h.iter().enumerate() {
            img.put_pixel((k % TILE) as u32, (k / TILE) as u32, image::Rgb(terrarium(*v)));
        }
        let p = out.join(z.to_string()).join(x.to_string()).join(format!("{y}.png"));
        img.save(&p).with_context(|| format!("cannot write {}", p.display()))
    })?;
    Ok(jobs.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terrarium_round_trip() {
        for h in [-412.5f32, 0.0, 0.25, 41.7, 8848.86] {
            let d = terrarium_decode(terrarium(h));
            assert!((d - h).abs() < 1.0 / 256.0 + 1e-4, "{h} -> {d}");
        }
    }

    #[test]
    fn tiles_and_edges_agree() {
        // Patna (25.6 N, 85.1 E) at zoom 11 lies in tile 1508, 873 (checked with the slippy-map formula).
        let (x, y) = tile_of(25.6, 85.1, 11);
        assert_eq!((x, y), (1508, 873));
        assert!(tile_lon(x as f64, 11) <= 85.1 && tile_lon(x as f64 + 1.0, 11) > 85.1);
        assert!(tile_lat(y as f64, 11) >= 25.6 && tile_lat(y as f64 + 1.0, 11) < 25.6);
    }

    #[test]
    fn sample_is_bilinear_and_clamped() {
        let g = Grid { epsg: 4326, x_ul: 0.0, y_ul: 2.0, dx: 1.0, dy: 1.0, rows: 2, cols: 2 };
        let m = Array2::from_shape_vec((2, 2), vec![0.0, 10.0, 20.0, f32::NAN]).unwrap();
        assert!((sample(&m, &g, 1.5, 0.5) - 0.0).abs() < 1e-6); // centre of the NW pixel
        assert!((sample(&m, &g, 1.5, 1.0) - 5.0).abs() < 1e-6); // half way to the NE pixel
        assert!((sample(&m, &g, 9.0, -9.0) - 0.0).abs() < 1e-6); // outside: nearest edge
        assert!((sample(&m, &g, 0.5, 1.5) - 0.0).abs() < 1e-6); // NaN counts as 0
    }
}
