// NISAR data viewer: gateway calls, colour maps and pixel maths.
// Tiles are 256 x 256 raw float32 values from `nisar_hydro view-tile` (gateway /viewer/tile).
import { gatewayBase } from './gateway'

export const TILE = 256

// Same stops as `cmap_stops` in sar_science_processor/src/hydro/view.rs: change both together.
export const CMAPS = {
  grey: { label: 'Grey', stops: [[0, [0, 0, 0]], [1, [255, 255, 255]]] },
  heat: { label: 'Heat', stops: [[0, [0, 0, 4]], [0.25, [87, 16, 110]], [0.5, [188, 55, 84]], [0.75, [249, 142, 9]], [1, [252, 255, 164]]] },
  viridis: { label: 'Viridis', stops: [[0, [68, 1, 84]], [0.25, [59, 82, 139]], [0.5, [33, 145, 140]], [0.75, [94, 201, 98]], [1, [253, 231, 37]]] },
  diverging: { label: 'Change', stops: [[0, [178, 24, 43]], [0.25, [239, 138, 98]], [0.5, [232, 232, 232]], [0.75, [103, 169, 207]], [1, [33, 102, 172]]] },
  phase: { label: 'Cyclic', stops: [[0, [226, 217, 226]], [0.25, [94, 108, 180]], [0.5, [47, 20, 55]], [0.75, [176, 82, 58]], [1, [226, 217, 226]]] },
}

/** 256-entry RGB lookup table for a colour map. */
export function lut(name) {
  const stops = (CMAPS[name] || CMAPS.grey).stops
  const out = new Uint8ClampedArray(256 * 3)
  for (let i = 0; i < 256; i++) {
    const t = i / 255
    let k = 0
    while (k < stops.length - 2 && t > stops[k + 1][0]) k++
    const [t0, a] = stops[k]
    const [t1, b] = stops[k + 1]
    const u = t1 > t0 ? Math.min(1, Math.max(0, (t - t0) / (t1 - t0))) : 0
    for (let c = 0; c < 3; c++) out[i * 3 + c] = Math.round(a[c] + (b[c] - a[c]) * u)
  }
  return out
}

export function cssGradient(name) {
  const stops = (CMAPS[name] || CMAPS.grey).stops
  return `linear-gradient(90deg, ${stops.map(([t, c]) => `rgb(${c.join(',')}) ${Math.round(t * 100)}%`).join(', ')})`
}

/** Float tile -> RGBA ImageData-ready bytes. NaN (and non-positive in dB) is transparent. */
export function paint(values, { db, lo, hi, table }) {
  const px = new Uint8ClampedArray(values.length * 4)
  const span = hi - lo || 1e-12
  for (let i = 0; i < values.length; i++) {
    let v = values[i]
    if (v !== v) continue
    if (db) {
      if (v <= 0) continue
      v = 10 * Math.log10(v)
    }
    let k = Math.round(((v - lo) / span) * 255)
    k = k < 0 ? 0 : k > 255 ? 255 : k
    const o = i * 4
    px[o] = table[k * 3]
    px[o + 1] = table[k * 3 + 1]
    px[o + 2] = table[k * 3 + 2]
    px[o + 3] = 255
  }
  return px
}

/** UTM (EPSG 326zz north / 327zz south) to lat/lon, WGS84. */
export function utmToLatLon(x, y, epsg) {
  if (epsg === 4326) return [y, x]
  const north = epsg >= 32601 && epsg <= 32660
  const south = epsg >= 32701 && epsg <= 32760
  if (!north && !south) return null
  const zone = epsg - (north ? 32600 : 32700)
  const a = 6378137, f = 1 / 298.257223563, k0 = 0.9996
  const e2 = f * (2 - f), ep2 = e2 / (1 - e2)
  const X = x - 500000, Y = south ? y - 10000000 : y
  const M = Y / k0
  const mu = M / (a * (1 - e2 / 4 - 3 * e2 * e2 / 64 - 5 * e2 ** 3 / 256))
  const e1 = (1 - Math.sqrt(1 - e2)) / (1 + Math.sqrt(1 - e2))
  const p = mu + (3 * e1 / 2 - 27 * e1 ** 3 / 32) * Math.sin(2 * mu) + (21 * e1 * e1 / 16 - 55 * e1 ** 4 / 32) * Math.sin(4 * mu)
    + (151 * e1 ** 3 / 96) * Math.sin(6 * mu) + (1097 * e1 ** 4 / 512) * Math.sin(8 * mu)
  const C1 = ep2 * Math.cos(p) ** 2, T1 = Math.tan(p) ** 2
  const N1 = a / Math.sqrt(1 - e2 * Math.sin(p) ** 2)
  const R1 = a * (1 - e2) / (1 - e2 * Math.sin(p) ** 2) ** 1.5
  const D = X / (N1 * k0)
  const lat = p - (N1 * Math.tan(p) / R1) * (D * D / 2 - (5 + 3 * T1 + 10 * C1 - 4 * C1 * C1 - 9 * ep2) * D ** 4 / 24
    + (61 + 90 * T1 + 298 * C1 + 45 * T1 * T1 - 252 * ep2 - 3 * C1 * C1) * D ** 6 / 720)
  const lon = (D - (1 + 2 * T1 + C1) * D ** 3 / 6 + (5 - 2 * C1 + 28 * T1 - 3 * C1 * C1 + 8 * ep2 + 24 * T1 * T1) * D ** 5 / 120) / Math.cos(p)
  return [lat * 180 / Math.PI, (zone - 1) * 6 - 180 + 3 + lon * 180 / Math.PI]
}

export function fmtBytes(n) {
  if (!n) return '—'
  const u = ['B', 'KB', 'MB', 'GB', 'TB']
  let i = 0
  while (n >= 1024 && i < u.length - 1) { n /= 1024; i++ }
  return `${n.toFixed(n >= 100 || i === 0 ? 0 : 1)} ${u[i]}`
}

export function fmtNum(v) {
  if (v == null || Number.isNaN(v)) return '—'
  const a = Math.abs(v)
  if (a !== 0 && (a < 1e-3 || a >= 1e6)) return v.toExponential(3)
  return v.toLocaleString('en-US', { maximumFractionDigits: a < 1 ? 5 : a < 100 ? 3 : 1 })
}

async function j(path, opts) {
  const r = await fetch(`${gatewayBase()}${path}`, opts)
  const body = await r.json().catch(() => ({}))
  if (!r.ok) throw new Error(body.error || `HTTP ${r.status}`)
  return body
}

export const api = {
  files: () => j('/viewer/files'),
  layers: (file) => j(`/viewer/layers?file=${encodeURIComponent(file)}`),
  prep: (file, dataset, part) => j('/viewer/prep', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ file, dataset, part }) }),
  exportImage: (body) => j('/viewer/export', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }),
  tileUrl: (file, dataset, part, level, tx, ty) =>
    `${gatewayBase()}/viewer/tile?file=${encodeURIComponent(file)}&dataset=${encodeURIComponent(dataset)}&part=${part}&level=${level}&tx=${tx}&ty=${ty}`,
  downloadUrl: (path) => `${gatewayBase()}${path}`,
  /** Upload with progress (0..1). Resolves to {path, name}. */
  upload(file, onProgress) {
    return new Promise((resolve, reject) => {
      const x = new XMLHttpRequest()
      x.open('POST', `${gatewayBase()}/viewer/upload`)
      x.upload.onprogress = (e) => e.lengthComputable && onProgress?.(e.loaded / e.total)
      x.onload = () => {
        let b = {}
        try { b = JSON.parse(x.responseText) } catch { /* not JSON */ }
        x.status < 300 ? resolve(b) : reject(new Error(b.error || `HTTP ${x.status}`))
      }
      x.onerror = () => reject(new Error('Upload failed: is NISAR Pro running?'))
      const fd = new FormData()
      fd.append('file', file)
      x.send(fd)
    })
  },
}
