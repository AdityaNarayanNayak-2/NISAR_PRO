// Put a nisar_hydro PNG (north-up on its UTM grid) on the web map. MapLibre stretches an image
// linearly between four corners in Web Mercator, so a UTM image placed by its lat/lon box would
// be rotated and bent by up to about a kilometre on a full scene. Instead each output pixel of a
// Web Mercator canvas is looked up in the UTM image (nearest pixel, so class colours stay exact).
// The UTM position is computed exactly every STEP pixels and interpolated in between.
import { utm } from './coords'

const STEP = 16
const MAX_SIDE = 4800

const mercY = (lat) => Math.log(Math.tan(Math.PI / 4 + (lat * Math.PI) / 360))
const latOfMercY = (y) => (360 / Math.PI) * Math.atan(Math.exp(y)) - 90

function loadImage(url) {
  return new Promise((resolve, reject) => {
    const img = new Image()
    img.crossOrigin = 'anonymous'
    img.onload = () => resolve(img)
    img.onerror = () => reject(new Error('Image could not be loaded'))
    img.src = url
  })
}

/**
 * grid: the `grid` block of a nisar_hydro summary JSON
 * ({epsg, x_ul, y_ul, dx_m, dy_m, cols, rows, bounds_s_w_n_e}).
 * `drop`: colours [[r, g, b], …] to leave transparent (e.g. land, so only water shows).
 * Returns {url (blob URL, revoke when done), bbox {west, south, east, north}}.
 */
export async function warpHydroPng(pngUrl, grid, drop = []) {
  const [s, w, n, e] = grid.bounds_s_w_n_e
  const bbox = { west: w, south: s, east: e, north: n }
  const epsg = Number(grid.epsg)
  const img = await loadImage(pngUrl)
  // Geographic grid: already linear in lon/lat; the latitude stretch is small for one scene.
  if (epsg === 4326) return { url: pngUrl, bbox, exact: false }
  const zone = epsg % 100
  const south = epsg >= 32701 && epsg <= 32760
  if (!((epsg >= 32601 && epsg <= 32660) || south)) return { url: pngUrl, bbox, exact: false }

  const sw = img.naturalWidth, sh = img.naturalHeight
  const src = document.createElement('canvas')
  src.width = sw
  src.height = sh
  const sctx = src.getContext('2d', { willReadFrequently: true })
  sctx.drawImage(img, 0, 0)
  const sdata = sctx.getImageData(0, 0, sw, sh).data
  // The PNG may be smaller than the grid (downsampled for slides): scale grid pixels to PNG pixels.
  const fx = sw / grid.cols, fy = sh / grid.rows

  const scale = Math.min(1, MAX_SIDE / Math.max(sw, sh))
  // A power-of-two square (e.g. a 512 x 512 GUNW piece) is drawn solid black by MapLibre's image
  // source (seen 2026-12-18): one extra column makes it non-power-of-two. The lookup below spans
  // the box edge to edge, so the extra column only resamples by a fraction of a pixel.
  const pow2 = (v) => (v & (v - 1)) === 0
  const W0 = Math.max(2, Math.round(sw * scale)), H = Math.max(2, Math.round(sh * scale))
  const W = pow2(W0) && pow2(H) ? W0 + 1 : W0
  const yN = mercY(n), yS = mercY(s)
  // Source column/row for output pixel (i, j), exact.
  const at = (i, j) => {
    const lon = w + ((e - w) * i) / (W - 1)
    const lat = latOfMercY(yN + ((yS - yN) * j) / (H - 1))
    const u = utm(lat, lon, zone, south)
    return [((u.easting - grid.x_ul) / grid.dx_m) * fx, ((grid.y_ul - u.northing) / Math.abs(grid.dy_m)) * fy]
  }
  const gx = Math.ceil((W - 1) / STEP) + 1, gy = Math.ceil((H - 1) / STEP) + 1
  const ctrl = new Float64Array(gx * gy * 2)
  for (let b = 0; b < gy; b++) {
    for (let a = 0; a < gx; a++) {
      const [c, r] = at(Math.min(a * STEP, W - 1), Math.min(b * STEP, H - 1))
      ctrl[(b * gx + a) * 2] = c
      ctrl[(b * gx + a) * 2 + 1] = r
    }
  }
  const out = new ImageData(W, H)
  const od = out.data
  for (let j = 0; j < H; j++) {
    const b = Math.min(Math.floor(j / STEP), gy - 2)
    const j0 = b * STEP, j1 = Math.min((b + 1) * STEP, H - 1)
    const tj = j1 > j0 ? (j - j0) / (j1 - j0) : 0
    for (let i = 0; i < W; i++) {
      const a = Math.min(Math.floor(i / STEP), gx - 2)
      const i0 = a * STEP, i1 = Math.min((a + 1) * STEP, W - 1)
      const ti = i1 > i0 ? (i - i0) / (i1 - i0) : 0
      const k00 = (b * gx + a) * 2, k10 = k00 + 2, k01 = k00 + gx * 2, k11 = k01 + 2
      const c = (1 - tj) * ((1 - ti) * ctrl[k00] + ti * ctrl[k10]) + tj * ((1 - ti) * ctrl[k01] + ti * ctrl[k11])
      const r = (1 - tj) * ((1 - ti) * ctrl[k00 + 1] + ti * ctrl[k10 + 1]) + tj * ((1 - ti) * ctrl[k01 + 1] + ti * ctrl[k11 + 1])
      const sc = Math.floor(c), sr = Math.floor(r)
      if (sc < 0 || sr < 0 || sc >= sw || sr >= sh) continue
      const si = (sr * sw + sc) * 4, oi = (j * W + i) * 4
      // Semi-transparent PNG colours come back from the canvas a little changed: match within 4.
      if (drop.length && drop.some((d) => Math.abs(d[0] - sdata[si]) <= 4 && Math.abs(d[1] - sdata[si + 1]) <= 4 && Math.abs(d[2] - sdata[si + 2]) <= 4)) continue
      od[oi] = sdata[si]; od[oi + 1] = sdata[si + 1]; od[oi + 2] = sdata[si + 2]; od[oi + 3] = sdata[si + 3]
    }
  }
  const canvas = document.createElement('canvas')
  canvas.width = W
  canvas.height = H
  canvas.getContext('2d').putImageData(out, 0, 0)
  const blob = await new Promise((res) => canvas.toBlob(res, 'image/png'))
  return { url: URL.createObjectURL(blob), bbox, exact: true }
}
