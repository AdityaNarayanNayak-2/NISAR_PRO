// Infrastructure monitoring (/app/infra): places we watch, and the two pipelines run on one NASA GUNW.
// Classical: nisar_hydro insar-deform (line-of-sight change, value at the asset with --probe).
// Quantum: nisar_hydro insar-qaoa (phase unwrapping of a 3 x 3 patch as a QUBO; exact, simulated
// bifurcation, QAOA). Gateway: /insar/jobs (sar-gateway/src/insar.rs). Engine: hydro/gunw.rs, hydro/qunwrap.rs.

/** Built-in places. Coordinates: dams from the gateway asset list (handlers.rs), glaciers from lib/insar.js PLACES. */
export const ASSETS = [
  { id: 'hirakud', name: 'Hirakud Dam', kind: 'Dam', place: 'Mahanadi, Odisha', lat: 21.5339, lon: 83.8751, zoom: 13.2 },
  { id: 'kolab', name: 'Upper Kolab Dam', kind: 'Dam', place: 'Koraput, Odisha', lat: 18.7883, lon: 82.6003, zoom: 13.6 },
  { id: 'gangotri', name: 'Gangotri glacier', kind: 'Glacier', place: 'Uttarakhand', lat: 30.92, lon: 79.08, zoom: 11.6 },
  { id: 'pine', name: 'Pine Island glacier', kind: 'Glacier', place: 'West Antarctica', lat: -75.2, lon: -100.0, zoom: 8 },
]

const KEY = 'nisar.infra.assets'
export function loadMyAssets() {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) || '[]')
    return Array.isArray(v) ? v.filter((a) => a && Number.isFinite(a.lat) && Number.isFinite(a.lon) && a.id && a.name) : []
  } catch { return [] }
}
export function saveMyAssets(list) {
  try { localStorage.setItem(KEY, JSON.stringify(list)) } catch { /* private mode: keep for this visit only */ }
}

/** Colour stops of los_mm.png, copied from gunw.rs LOS_STOPS: change both together. t 0 = away (red), 1 = toward (blue). */
export const LOS_STOPS = [[0, [244, 96, 78]], [0.25, [168, 72, 66]], [0.5, [86, 88, 94]], [0.75, [62, 108, 168]], [1, [104, 160, 240]]]
export const losGradient = () => `linear-gradient(to top, ${LOS_STOPS.map(([t, c]) => `rgb(${c.join(',')}) ${t * 100}%`).join(', ')})`

/** Newest job of a workflow for an asset (completed first, else the newest at all). */
export function latestJob(jobs, asset, workflow) {
  const mine = jobs.filter((j) => j.workflow === workflow && j.request?.asset === asset)
  return mine.find((j) => j.status === 'running') || mine.find((j) => j.status === 'completed') || mine[0] || null
}

/** Signed millimetres with the direction in words. */
export function losText(mm) {
  if (!Number.isFinite(mm)) return { value: '—', dir: '' }
  const v = Math.abs(mm) < 0.05 ? 0 : mm
  return { value: `${v > 0 ? '+' : v < 0 ? '−' : ''}${Math.abs(v).toFixed(1)} mm`, dir: v > 0 ? 'toward the satellite' : v < 0 ? 'away from the satellite' : 'no change' }
}

/** The five answers of the quantum unwrapping report, in reading order. */
export const ANSWERS = [
  { key: 'classical_path', short: 'Classical path', note: 'Itoh: add up wrapped steps along a path' },
  { key: 'nasa', short: 'NASA GUNW', note: 'NASA’s own unwrapping of the whole frame' },
  { key: 'exact', short: 'Exact', note: 'Every one of the 2ⁿ answers checked' },
  { key: 'simulated_bifurcation', short: 'Simulated bifurcation', note: 'Quantum-inspired, on this CPU' },
  { key: 'qaoa_most_likely', short: 'QAOA', note: 'Quantum circuit, simulated exactly' },
]
