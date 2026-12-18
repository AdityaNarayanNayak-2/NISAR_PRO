// Quantum check (Evaluation Hub, under Compare algorithms): one tiny patch of this run's flood change as an
// Ising / QUBO problem, solved by brute force, simulated bifurcation (quantum-inspired) and QAOA (a quantum
// circuit, simulated exactly on this computer). Gateway: POST /hydro {command: 'qaoa'} -> nisar_hydro qaoa
// (sar_science_processor/src/qaoa.rs). The .qasm files run on IBM Quantum. Local app only.
import { useEffect, useMemo, useRef, useState } from 'react'
import { useRunStore } from '../stores/useRunStore'
import { regionList, hotspots } from '../lib/regions'
import { api } from '../lib/hydroApi'
import { gatewayBase } from '../lib/gateway'
import { formatArea } from '../lib/units'

// Area read for the whole-square comparison: 1 km at native 10 m (as the IBM session's 1 km square), or 4 km at 80 m.
const AREAS = [{ id: '1km', km: 1, looks: 1, label: '1 km · 10 m pixels' }, { id: '4km', km: 4, looks: 8, label: '4 km · 80 m pixels' }]
const MODELS = [{ id: 'otsu', label: 'Otsu' }, { id: 'engine', label: 'Flood engine thresholds' }]
const SIZES = [{ id: '3x4', r: 3, c: 4, label: '3 × 4 · 12 qubits' }, { id: '4x4', r: 4, c: 4, label: '4 × 4 · 16 qubits' }]
const f2 = (v) => (Number.isFinite(v) ? v.toFixed(2) : '—')
const pct = (v) => (Number.isFinite(v) ? `${(100 * v).toFixed(1)}%` : '—')
const secs = (v) => (!Number.isFinite(v) ? '—' : v < 0.001 ? `${(v * 1e6).toFixed(0)} µs` : v < 1 ? `${(v * 1000).toFixed(1)} ms` : `${v.toFixed(1)} s`)

function Patch({ title, state, sub, change }) {
  if (!state?.map) return null
  return (
    <figure className="q-card">
      <figcaption>{title}</figcaption>
      <div className="q-grid" style={{ gridTemplateColumns: `repeat(${state.map[0].length}, 1fr)` }}>
        {state.map.flatMap((row, r) => row.map((w, c) => (
          <span key={`${r}-${c}`} className={w ? 'w' : ''} title={`${w ? 'water' : 'not water'}${change ? ` · change ${f2(change[r][c])} dB` : ''}`} />
        )))}
      </div>
      <div className="q-sub">Energy {f2(state.energy)}{state.is_exact_minimum ? ' · lowest' : ''}</div>
      {sub && <div className="q-sub muted">{sub}</div>}
    </figure>
  )
}

const COLORS = { water: [61, 141, 240], land: [58, 61, 68], diff: [224, 164, 58] }

/** One whole-square answer drawn pixel by pixel; pixels that differ from the exact answer in amber. */
function SquareMap({ title, r, exact, patch, sub }) {
  const ref = useRef(null)
  useEffect(() => {
    const cv = ref.current
    if (!cv || !r?.map) return
    const h = r.map.length, w = r.map[0].length
    cv.width = w; cv.height = h
    const ctx = cv.getContext('2d')
    const img = ctx.createImageData(w, h)
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        const ch = r.map[y][x], i = (y * w + x) * 4
        if (ch === '.') continue
        const col = exact && exact.map[y][x] !== ch ? COLORS.diff : ch === '1' ? COLORS.water : COLORS.land
        img.data[i] = col[0]; img.data[i + 1] = col[1]; img.data[i + 2] = col[2]; img.data[i + 3] = 255
      }
    }
    ctx.putImageData(img, 0, 0)
    if (patch) {
      ctx.strokeStyle = '#ffffff'; ctx.lineWidth = Math.max(1, w / 120)
      ctx.strokeRect(patch.c - 0.5, patch.r - 0.5, patch.w + 1, patch.h + 1)
    }
  }, [r, exact, patch])
  if (!r?.map) return null
  const a = formatArea(r.water_km2, r.water_acres)
  return (
    <figure className="q-card q-sq">
      <figcaption>{title}</figcaption>
      <canvas ref={ref} className="q-canvas" role="img" aria-label={`${title}: ${r.water_pixels} water pixels`} />
      <div className="q-sub">{a.km2} · {a.acres}</div>
      <div className="q-sub muted">{r.energy_above_exact > 1e-6 ? `Energy +${f2(r.energy_above_exact)} above the minimum · ${r.pixels_differing_from_exact.toLocaleString()} pixels differ` : 'Lowest energy (proven)'}</div>
      {sub && <div className="q-sub muted">{sub}</div>}
    </figure>
  )
}

export default function Quantum({ run }) {
  const canAdmin = useRunStore((s) => s.canAdmin())
  const regions = useRunStore((s) => s.regions[run.id])
  const loadRegions = useRunStore((s) => s.loadRegions)
  const [size, setSize] = useState('4x4')
  const [area, setArea] = useState('1km')
  const [model, setModel] = useState('otsu')
  const [depth, setDepth] = useState(3)
  const [id, setId] = useState(null)
  const [res, setRes] = useState(null)
  const [err, setErr] = useState(null)
  const [busy, setBusy] = useState(false)

  const before = run?.request?.slave_file
  const after = run?.request?.input_file
  useEffect(() => { loadRegions(run.id) }, [run.id, loadRegions])
  const spot = useMemo(() => (regions?.status === 'ok' ? hotspots(regionList(regions.data), 1)[0] : null), [regions])

  useEffect(() => {
    if (!id) return undefined
    let stop = false
    let t = null
    const tick = async () => {
      try {
        const r = await api(`/hydro/${id}`)
        if (stop) return
        setRes(r)
        if (r.status === 'running') t = setTimeout(tick, 1000)
        else setBusy(false)
      } catch (e) { if (!stop) { setErr(e.message); setBusy(false) } }
    }
    tick()
    return () => { stop = true; clearTimeout(t) }
  }, [id])

  if (!canAdmin || !before || !after) return null

  const start = async () => {
    const s = SIZES.find((x) => x.id === size)
    const ar = AREAS.find((x) => x.id === area)
    setErr(null); setRes(null); setBusy(true)
    try {
      const r = await api('/hydro', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ command: 'qaoa', files: [before, after], center: [spot.lat, spot.lon], km: ar.km, q_looks: ar.looks, q_model: model, q_rows: s.r, q_cols: s.c, q_p: depth }) })
      setId(r.id)
    } catch (e) { setErr(e.message); setBusy(false) }
  }

  const s = res?.status === 'completed' ? res.summary : null
  const q = s?.qaoa
  const last = q?.depths?.[q.depths.length - 1]
  const qasm = (name) => res?.files?.find((f) => f.name === name)?.url
  return (
    <div className="sec quantum">
      <h3>Quantum check: Otsu, exact optimum, quantum</h3>
      <p className="note" style={{ marginTop: 0 }}>
        A square of this flood written as an Ising / QUBO problem: each pixel's radar change pulls it towards water or land, and its neighbours pull it to agree.
        Otsu alone is the answer without neighbours. The exact optimum comes from a minimum cut, the proven lowest energy that an exact solver such as CPLEX must also reach.
        Simulated bifurcation is quantum-inspired, on the CPU. QAOA, a quantum circuit simulated exactly here, can only take 16 pixels, so it gets one small patch.
      </p>
      <div className="q-controls">
        <div className="seg" role="group" aria-label="Area">
          {AREAS.map((x) => <button key={x.id} type="button" aria-pressed={area === x.id} onClick={() => setArea(x.id)}>{x.label}</button>)}
        </div>
        <div className="seg" role="group" aria-label="Pull from the radar change">
          {MODELS.map((x) => <button key={x.id} type="button" aria-pressed={model === x.id} onClick={() => setModel(x.id)}>{x.label}</button>)}
        </div>
      </div>
      <div className="q-controls">
        <div className="seg" role="group" aria-label="Patch size">
          {SIZES.map((x) => <button key={x.id} type="button" aria-pressed={size === x.id} onClick={() => setSize(x.id)}>{x.label}</button>)}
        </div>
        <label className="q-depth">QAOA depth p
          <select value={depth} onChange={(e) => setDepth(Number(e.target.value))}>{[1, 2, 3, 4, 5, 6].map((p) => <option key={p} value={p}>{p}</option>)}</select>
        </label>
        <button type="button" className="btn btn-accent" onClick={start} disabled={busy || !spot}>{busy ? 'Running…' : 'Run quantum check'}</button>
      </div>
      <div className="foot">Where: the largest flood area of this run{spot ? ` (${spot.lat.toFixed(4)}, ${spot.lon.toFixed(4)})` : ''}; the QAOA patch inside the square is picked where neighbours change the answer most. About 6 s per depth for 16 qubits.</div>
      {err && <div className="err-text">{err}</div>}
      {res && res.status !== 'completed' && res.status !== 'running' && <div className="err-text">{res.error || `Run ${res.status}.`}</div>}
      {res?.status === 'running' && <div className="skel" />}
      {s?.square && (
        <>
          <h4 className="q-h">Whole square · {s.square.rows} × {s.square.cols} pixels of {s.square.pixel_m} m ({s.square.eligible_pixels.toLocaleString()} usable)</h4>
          <div className="q-cards q-cards-3">
            <SquareMap title={s.model.fields_from === 'otsu' ? `Otsu alone (${f2(s.model.otsu_threshold_db)} dB)` : 'Threshold alone'} r={s.square.threshold_alone} exact={s.square.exact_minimum_cut} />
            <SquareMap title="Exact optimum (minimum cut)" r={s.square.exact_minimum_cut} sub={`Solved in ${secs(s.square.exact_minimum_cut.seconds)}`}
              patch={{ r: s.patch.top_left_in_area[0], c: s.patch.top_left_in_area[1], h: s.patch.rows, w: s.patch.cols }} />
            <SquareMap title="Simulated bifurcation" r={s.square.simulated_bifurcation} exact={s.square.exact_minimum_cut} sub={`${secs(s.square.simulated_bifurcation.seconds)}`} />
          </div>
          <div className="foot">Blue: new water. Grey: not. Amber: differs from the exact optimum. White box: the QAOA patch.</div>
        </>
      )}
      {s && (
        <>
          <h4 className="q-h">QAOA patch · {s.patch.rows} × {s.patch.cols} pixels = {s.patch.qubits} qubits</h4>
          <div className="q-cards">
            <Patch title="Threshold only" state={s.threshold_only} change={s.model.change_db} sub="Each pixel on its own" />
            <Patch title="Exact (every answer)" state={s.brute_force.best} change={s.model.change_db} sub={`${s.model.states.toLocaleString()} maps in ${secs(s.brute_force.seconds)}`} />
            <Patch title="Simulated bifurcation" state={s.simulated_bifurcation.best} change={s.model.change_db} sub={`Quantum-inspired · ${secs(s.simulated_bifurcation.seconds)}`} />
            <Patch title={`QAOA, most likely (p = ${last.p})`} state={last.most_likely} change={s.model.change_db} sub={`Comes out ${pct(last.most_likely_prob)} of the time`} />
          </div>
          <table className="ctable" style={{ marginTop: 12 }}>
            <thead><tr><th>Depth p</th><th>Exact answer comes out</th><th>Quality</th><th /></tr></thead>
            <tbody>
              {q.depths.map((d) => (
                <tr key={d.p}>
                  <td className="num">{d.p}</td>
                  <td><div className="q-bar"><i style={{ width: `${Math.max(1, 100 * d.prob_exact_minimum)}%` }} /><span>{pct(d.prob_exact_minimum)}</span></div></td>
                  <td className="num">{f2(d.approximation_ratio)}</td>
                  <td>{qasm(d.qasm) ? <a className="q-dl" href={`${gatewayBase()}${qasm(d.qasm)}`} download title={`QAOA circuit, depth ${d.p}, OpenQASM 2.0 for IBM Quantum`}>.qasm</a> : '—'}</td>
                </tr>
              ))}
            </tbody>
          </table>
          <div className="foot">
            {s.patch.qubits} pixels = {s.patch.qubits} qubits at {s.pixel_m} m. Change in dB per pixel (top-left first): {s.model.change_db.map((r) => r.map(f2).join(' ')).join(' | ')}.
            {s.model.fields_from === 'otsu'
              ? <>Otsu threshold {f2(s.model.otsu_threshold_db)} dB (class means {s.model.otsu_class_means_db?.map(f2).join(' and ')} dB), </>
              : <>Seed {f2(s.model.seed_db)} dB, growth {f2(s.model.growth_db)} dB, </>}coupling J {s.model.coupling_j}. The patch is solved on its own, without its border to the rest of the square. QAOA simulated without noise in {secs(q.seconds_all_depths)} (all depths);
            {' '}{q.shots_on_exact_minimum} of {q.shots} simulated shots of the last circuit gave the exact answer. Quality = approximation ratio (1 = exact). The .qasm files open in IBM Quantum (Composer or Qiskit); bit 1 = water.
            {' '}<b>{s.honest_note}</b>
          </div>
        </>
      )}
    </div>
  )
}
