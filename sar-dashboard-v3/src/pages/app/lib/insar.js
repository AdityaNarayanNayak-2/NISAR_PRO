// InSAR section: gateway calls and small helpers. Gateway: sar-gateway/src/insar.rs,
// engine: nisar_hydro insar-deform | insar-ifg | insar-compare (sar_science_processor/src/hydro/).
import { gatewayBase } from './gateway'

async function j(path, opts) {
  const r = await fetch(`${gatewayBase()}${path}`, opts)
  const body = await r.json().catch(() => ({}))
  if (!r.ok) throw new Error(body.error || `The server answered ${r.status}`)
  return body
}

// An older NISAR Pro (before the InSAR section) answers these paths with the app page, not JSON:
// treat that as "not available" instead of handing a non-list to the pages.
export const OLD_GATEWAY = 'This NISAR Pro is older than the InSAR section. Close it and start it again (or update) to use this page.'
const list = (v) => (Array.isArray(v) ? v : Promise.reject(new Error(OLD_GATEWAY)))

export const insarApi = {
  files: () => j('/insar/files').then((v) => (v && Array.isArray(v.files) ? v : Promise.reject(new Error(OLD_GATEWAY)))),
  catalog: ({ lat, lon, products, start, end }) => {
    const p = new URLSearchParams({ lat: String(lat), lon: String(lon), products: products.join(',') })
    if (start) p.set('start', start)
    if (end) p.set('end', end)
    return j(`/insar/catalog?${p}`)
  },
  jobs: () => j('/insar/jobs').then(list),
  job: (id) => j(`/insar/jobs/${encodeURIComponent(id)}`),
  start: (body) => j('/insar/jobs', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }),
  cancel: (id) => fetch(`${gatewayBase()}/insar/jobs/${encodeURIComponent(id)}/cancel`, { method: 'POST' }),
  remove: (id) => fetch(`${gatewayBase()}/insar/jobs/${encodeURIComponent(id)}`, { method: 'DELETE' }),
  url: (path) => `${gatewayBase()}${path}`,
}

/** The workflows of the section. `ready` ones run here; the others are planned and say so. */
export const WORKFLOWS = [
  {
    id: 'deform', letter: 'A', name: 'Ground movement', ready: true, needs: 'One NASA GUNW file',
    what: 'How far the ground moved toward or away from the satellite between two dates, in millimetres.',
    nasa: 'NASA ships the ionosphere layer inside the GUNW but does not subtract it. This step does, masks unreliable pixels and picks a stated reference point.',
  },
  {
    id: 'ifg', letter: 'B', name: 'Own interferogram', ready: true, needs: 'Two GSLC files, same track and frame',
    what: 'Phase and coherence from two GSLC dates of your choice, streamed strip by strip so a 2 × 22 GB pair runs on a laptop.',
    nasa: 'NASA makes GUNW only for its own pairs (mostly 12 days). Here you choose any two dates and any crop.',
  },
  {
    id: 'compare', letter: 'C', name: 'Check against NASA', ready: true, needs: 'A finished interferogram + the GUNW of the same pair',
    what: 'How close our interferogram is to NASA’s for the same dates: phase difference and coherence difference.',
    nasa: 'An open check of a laptop interferogram against the official product, written to a JSON file.',
  },
  {
    id: 'view', letter: 'D', name: 'Look at any layer', ready: true, needs: 'Any NISAR file',
    what: 'Open every layer of a GUNW, GOFF or GSLC (and our outputs) down to single pixels, export GeoTIFF, PNG or JPEG.',
    nasa: 'No install of QGIS, SNAP or Python needed.',
  },
  { id: 'snow', letter: 'E', name: 'Snow water change', ready: false, needs: 'GUNW pairs over dry snow', what: 'Change in snow water equivalent from dry-snow phase (Leinss 2015 method).', nasa: 'NISAR has no snow product.' },
  { id: 'velocity', letter: 'F', name: 'Glacier speed', ready: false, needs: 'GOFF files, or GSLC pairs 24–36 days apart', what: 'Ice speed from pixel offsets over a season.', nasa: 'GOFF gives single pairs; no season velocity map.' },
  { id: 'coherence', letter: 'G', name: 'Coherence change', ready: false, needs: 'Three dates', what: 'Where the surface changed (damage, landslide, harvest) from a drop in coherence.', nasa: 'No NISAR damage proxy product.' },
  { id: 'python', letter: 'H', name: 'Run my Python script', ready: false, needs: 'Your own Python install', what: 'Run your notebook code on this computer and open its rasters here.', nasa: 'Local app only, never in the public demo.' },
]

export const PRODUCT_NOTES = {
  GUNW: 'Unwrapped interferogram from NASA, 80 m (wrapped 20 m). About 2.3 GB.',
  GOFF: 'Pixel offsets from NASA (ice and landslide motion). About 1.1 GB.',
  GSLC: 'Single date, full resolution complex image. About 22 GB.',
  RSLC: 'Single date in radar geometry (not map geometry). Not used yet.',
  RUNW: 'Unwrapped interferogram in radar geometry. Not used yet.',
  RIFG: 'Wrapped interferogram in radar geometry. Not used yet.',
  ROFF: 'Offsets in radar geometry. Not used yet.',
}

export const PLACES = [
  { id: 'gangotri', label: 'Gangotri glacier', lat: 30.92, lon: 79.08 },
  { id: 'pine', label: 'Pine Island glacier', lat: -75.2, lon: -100.0 },
]

/** '20261121' -> '21 Nov 2026' */
export function day(d) {
  const m = /^(\d{4})(\d{2})(\d{2})$/.exec(String(d || '').replace(/-/g, ''))
  if (!m) return '—'
  const months = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']
  return `${Number(m[3])} ${months[Number(m[2]) - 1]} ${m[1]}`
}

export function daysBetween(a, b) {
  const p = (s) => Date.UTC(Number(s.slice(0, 4)), Number(s.slice(4, 6)) - 1, Number(s.slice(6, 8)))
  if (!/^\d{8}$/.test(a || '') || !/^\d{8}$/.test(b || '')) return null
  return Math.round((p(b) - p(a)) / 86400000)
}

/** Track label: '055 ascending'. */
export function trackLabel(g) {
  if (!g?.track) return 'Unknown track'
  return `Track ${String(g.track).padStart(3, '0')} ${g.direction === 'A' ? 'ascending' : g.direction === 'D' ? 'descending' : ''}`.trim()
}

/** Group granules by track/direction/frame, newest first inside each group. */
export function groupByStack(list, key = (x) => x.granule) {
  const g = new Map()
  for (const x of list) {
    const gr = key(x)
    const k = `${gr?.track ?? '?'}|${gr?.direction ?? '?'}|${gr?.frame ?? '?'}`
    if (!g.has(k)) g.set(k, { key: k, granule: gr, items: [] })
    g.get(k).items.push(x)
  }
  for (const v of g.values()) v.items.sort((a, b) => String(key(b)?.ref_date).localeCompare(String(key(a)?.ref_date)))
  return [...g.values()].sort((a, b) => b.items.length - a.items.length)
}

export const fmtMB = (mb) => (mb >= 1024 ? `${(mb / 1024).toFixed(1)} GB` : `${Math.round(mb)} MB`)

export const statusText = { running: 'Running', completed: 'Done', failed: 'Failed', cancelled: 'Cancelled' }
