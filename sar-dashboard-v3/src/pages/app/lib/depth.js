// Flood depth (estimate) and local 3D terrain for a run.
//  local: GET/POST /jobs/:id/depth on the gateway (sar-gateway/src/depth.rs)
//  demo:  run.depth, shipped in /demo/runs.json by scripts/build_demo_data.py
// The depth map comes as depth_cm.png on the run's UTM grid: centimetres = R·256 + G, alpha 0 = no
// estimate. It is re-gridded to Web Mercator here (nearest pixel, values stay exact), coloured by
// depth band, and kept as numbers for the cursor readout.
import { gatewayBase, gatewayUrl } from './gateway'
import { warpHydroPng } from './hydroWarp'

// Same bands as nisar_hydro depth (depth_summary.json `area_by_depth`). One hue, light -> deep,
// readable on the dark satellite map: deeper water is darker and more saturated.
export const DEPTH_BANDS = [
  { band: '0-0.5 m', label: 'Under 0.5 m', lo: 0, hi: 0.5, color: '#cfe0f6' },
  { band: '0.5-1 m', label: '0.5 – 1 m', lo: 0.5, hi: 1, color: '#93bbef' },
  { band: '1-2 m', label: '1 – 2 m', lo: 1, hi: 2, color: '#5c92e3' },
  { band: '2-3 m', label: '2 – 3 m', lo: 2, hi: 3, color: '#3767cf' },
  { band: 'over 3 m', label: 'Over 3 m', lo: 3, hi: Infinity, color: '#2a3fa6' },
]
const RGB = DEPTH_BANDS.map((b) => [1, 3, 5].map((i) => parseInt(b.color.slice(i, i + 2), 16)))
export const bandOf = (m) => DEPTH_BANDS.findIndex((b) => m >= b.lo && m < b.hi)

async function json(url, init) {
  const res = await fetch(url, { headers: { Accept: 'application/json' }, ...init })
  const body = await res.json().catch(() => ({}))
  if (!res.ok) throw new Error(body.error || `${res.status} ${res.statusText}`)
  return body
}

/** {status: none|running|completed|failed, summary?, files?, step?, error?} */
export async function fetchDepth(run, mode) {
  if (mode === 'demo') return run.depth || { status: 'unavailable' }
  if (mode !== 'local') return { status: 'unavailable' }
  return json(`${gatewayBase()}/jobs/${encodeURIComponent(run.id)}/depth`)
}

export async function startDepth(run) {
  return json(`${gatewayBase()}/jobs/${encodeURIComponent(run.id)}/depth`, { method: 'POST' })
}

/**
 * Load the value PNG, re-grid it, colour it. Returns
 * {url (coloured blob URL), bbox, at(lon, lat) -> metres | null}.
 */
export async function loadDepthLayer(depth, mode) {
  const grid = depth.summary.grid
  const warped = await warpHydroPng(gatewayUrl(depth.files.value_png, mode), grid)
  const img = await new Promise((resolve, reject) => {
    const i = new Image()
    i.onload = () => resolve(i)
    i.onerror = () => reject(new Error('Depth picture could not be loaded'))
    i.src = warped.url
  })
  const W = img.naturalWidth, H = img.naturalHeight
  const c = document.createElement('canvas')
  c.width = W
  c.height = H
  const ctx = c.getContext('2d', { willReadFrequently: true })
  ctx.drawImage(img, 0, 0)
  const d = ctx.getImageData(0, 0, W, H)
  const px = d.data
  const cm = new Uint16Array(W * H).fill(65535) // 65535 = no estimate
  for (let k = 0, i = 0; k < W * H; k++, i += 4) {
    if (px[i + 3] < 255) { px[i + 3] = 0; continue }
    const v = px[i] * 256 + px[i + 1]
    cm[k] = v
    const rgb = RGB[Math.max(0, bandOf(v / 100))]
    px[i] = rgb[0]; px[i + 1] = rgb[1]; px[i + 2] = rgb[2]; px[i + 3] = 255
  }
  ctx.putImageData(d, 0, 0)
  if (warped.exact) URL.revokeObjectURL(warped.url)
  const blob = await new Promise((res) => c.toBlob(res, 'image/png'))
  const { west, east, north, south } = warped.bbox
  const my = (lat) => Math.log(Math.tan(Math.PI / 4 + (lat * Math.PI) / 360))
  const yN = my(north), yS = my(south)
  const at = (lon, lat) => {
    const i = Math.floor(((lon - west) / (east - west)) * W)
    const j = Math.floor(((my(lat) - yN) / (yS - yN)) * H)
    if (i < 0 || j < 0 || i >= W || j >= H) return null
    const v = cm[j * W + i]
    return v === 65535 ? null : v / 100
  }
  // Depth inside one flood area: the pixels whose centres fall inside its polygons
  // (GeoJSON Polygon or MultiPolygon coordinates). Returns {n, median, p90, max} in metres or null.
  const inside = (pt, ring) => {
    let hit = false
    for (let a = 0, b = ring.length - 1; a < ring.length; b = a++) {
      const [xa, ya] = ring[a], [xb, yb] = ring[b]
      if ((ya > pt[1]) !== (yb > pt[1]) && pt[0] < ((xb - xa) * (pt[1] - ya)) / (yb - ya) + xa) hit = !hit
    }
    return hit
  }
  const statsIn = (geometry) => {
    const polys = geometry?.type === 'Polygon' ? [geometry.coordinates] : geometry?.type === 'MultiPolygon' ? geometry.coordinates : []
    const vals = []
    for (const poly of polys) {
      const ring = poly[0]
      let w = Infinity, e = -Infinity, so = Infinity, n = -Infinity
      for (const [x, y] of ring) { w = Math.min(w, x); e = Math.max(e, x); so = Math.min(so, y); n = Math.max(n, y) }
      const i0 = Math.max(0, Math.floor(((w - west) / (east - west)) * W)), i1 = Math.min(W - 1, Math.ceil(((e - west) / (east - west)) * W))
      const j0 = Math.max(0, Math.floor(((my(n) - yN) / (yS - yN)) * H)), j1 = Math.min(H - 1, Math.ceil(((my(so) - yN) / (yS - yN)) * H))
      for (let j = j0; j <= j1; j++) {
        const lat = (360 / Math.PI) * Math.atan(Math.exp(yN + ((yS - yN) * (j + 0.5)) / H)) - 90
        for (let i = i0; i <= i1; i++) {
          const v = cm[j * W + i]
          if (v === 65535) continue
          const lon = west + ((east - west) * (i + 0.5)) / W
          if (inside([lon, lat], ring)) vals.push(v / 100)
        }
      }
    }
    if (!vals.length) return null
    vals.sort((a, b) => a - b)
    const q = (p) => vals[Math.min(vals.length - 1, Math.floor(p * (vals.length - 1)))]
    return { n: vals.length, median: q(0.5), p90: q(0.9), max: vals[vals.length - 1] }
  }
  return { url: URL.createObjectURL(blob), bbox: warped.bbox, at, statsIn }
}

/** Local terrain tiles covering the run, or null (then the map keeps the internet SRTM tiles). */
let metaCache = null
export async function localTerrain(bbox, mode) {
  if (!bbox || (mode !== 'local' && mode !== 'demo')) return null
  const base = mode === 'demo' ? '/demo/terrain' : '/results/terrain'
  if (!metaCache || metaCache.mode !== mode) {
    metaCache = { mode, p: json(gatewayUrl(`${base}/meta.json`, mode)).catch(() => null) }
  }
  const meta = await metaCache.p
  if (!meta?.boxes?.length) return null
  const cx = (bbox.west + bbox.east) / 2, cy = (bbox.south + bbox.north) / 2
  const box = meta.boxes.find(([w, s, e, n]) => cx >= w && cx <= e && cy >= s && cy <= n)
  if (!box) return null
  // Tiles load in web workers, so the URL must be absolute (and braces must not be escaped).
  let tiles = gatewayUrl(`${base}/{z}/{x}/{y}.png`, mode)
  if (tiles.startsWith('/')) tiles = window.location.origin + tiles
  return { tiles, minzoom: meta.minzoom, maxzoom: meta.maxzoom, bounds: box, label: 'Copernicus DEM GLO-30' }
}

/** Forget the cached terrain list (after a new depth run made tiles). */
export function resetTerrainCache() { metaCache = null }
