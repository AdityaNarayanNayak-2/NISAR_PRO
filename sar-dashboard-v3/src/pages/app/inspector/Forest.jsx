// Forest tab: (1) the Western Ghats study (InGARSS 2026) from public/reference/forest_karnataka.json,
// made by research/forest_type_ingarss2026/scripts/export_dashboard_json.py from the result files;
// (2) make your own forest-type map with `nisar_hydro forest` through the gateway (POST /hydro,
// command "forest"), trained on a reference class map found by GET /hydro/references.
// Scores are agreement with a reference map, never "accuracy".
import { useCallback, useEffect, useMemo, useState } from 'react'
import { useRunStore } from '../stores/useRunStore'
import { formatDate, formatNumber } from '../lib/units'
import { polsOf } from '../form/validateRun'
import Icon from '../ui/Icon'
import { Result, RunList } from './Hydro'
import { api } from '../lib/hydroApi'

const BAR = '#5fa777' // one series; validated against the panel surface (dataviz validate_palette.js, dark)
const f3 = (v) => (Number.isFinite(v) ? v.toFixed(3) : '—')

/** Horizontal bars with the 95 % interval as a thin line; value and interval written on each row. */
function IntervalBars({ rows, max }) {
  const top = max ?? Math.max(...rows.map((r) => r.ci95?.[1] ?? r.macro_f1)) * 1.05
  const x = (v) => `${Math.max(0, Math.min(100, (100 * v) / top))}%`
  return (
    <div className="ibars" role="table">
      {rows.map((r) => (
        <div key={r.key} className="ibar" role="row" title={`${r.label}: ${f3(r.macro_f1)} (95 % ${f3(r.ci95?.[0])}–${f3(r.ci95?.[1])})`}>
          <span className="l" role="rowheader">{r.label}</span>
          <span className="track" aria-hidden>
            <i className="fill" style={{ width: x(r.macro_f1), background: BAR }} />
            {r.ci95 && <i className="ci" style={{ left: x(r.ci95[0]), width: `calc(${x(r.ci95[1])} - ${x(r.ci95[0])})` }} />}
          </span>
          <span className="v num" role="cell"><b>{f3(r.macro_f1)}</b><small>{f3(r.ci95?.[0])}–{f3(r.ci95?.[1])}</small></span>
        </div>
      ))}
    </div>
  )
}

function Study() {
  const [d, setD] = useState(null)
  const [cls, setCls] = useState(false)
  useEffect(() => { fetch('/reference/forest_karnataka.json').then((r) => (r.ok ? r.json() : null)).then(setD).catch(() => setD(null)) }, [])
  if (!d) return null
  const ls = d.methods_ls.find((m) => m.key === 'rf')
  const ah = d.after_hackathon
  return (
    <>
      <div className="sec">
        <h3 style={{ marginTop: 0 }}>Western Ghats study <span className="muted">InGARSS 2026 · {d.classes_n} forest types · {d.grid_m} m</span></h3>
        <div className="forest-score">
          <div><span className="big num">{f3(ls.macro_f1)}</span><span className="lbl">macro-F1, L + S, random forest</span></div>
          <dl>
            <div><dt>95 %</dt><dd className="num">{f3(ls.ci95[0])}–{f3(ls.ci95[1])}</dd></div>
            <div><dt>Training pixels</dt><dd className="num">{formatNumber(d.train_pixels)}</dd></div>
            <div><dt>Check pixels</dt><dd className="num">{formatNumber(d.test_pixels)}</dd></div>
          </dl>
        </div>
        <div className="hint">Agreement with the organisers’ forest-type map, not a field survey. Training pixels only from light squares of a ~5 km chessboard; scores only on the dark squares.</div>
        <a className="btn paper-link" href={`${import.meta.env.BASE_URL}research/forest/index.html`} target="_blank" rel="noreferrer">Read the whole story, with pictures ↗</a>
      </div>
      <div className="sec">
        <h3>Which radar <span className="muted">random forest, 7×7 window</span></h3>
        <IntervalBars rows={d.channels_rf} />
        <div className="foot">L and S together score higher than either band alone; full-pol L-band beats dual-pol from the same file.</div>
      </div>
      <div className="sec">
        <h3>Which method <span className="muted">L + S, same pixels</span></h3>
        <IntervalBars rows={d.methods_ls} />
        <div className="foot">The covariance-matrix methods were tested after the hackathon, on exactly the same training and check pixels. The random forest stays best.</div>
      </div>
      {ah?.layouts?.length > 0 && (
        <div className="sec">
          <h3>After the hackathon <span className="muted">leak-proof test</span></h3>
          {ah.layouts.map((l) => {
            const mlp = l.rows.find((r) => r.key === 'mlp')
            return (
              <div key={l.layout} style={{ marginBottom: 12 }}>
                <div className="hint" style={{ marginTop: 0, marginBottom: 6 }}>{l.layout[0].toUpperCase() + l.layout.slice(1)} · {l.test_blocks} test blocks</div>
                <IntervalBars rows={l.rows} />
                <div className="foot">Neural network minus random forest: {mlp.minus_rf > 0 ? '+' : ''}{f3(mlp.minus_rf)} (95 % {f3(mlp.minus_rf_ci95[0])} to {f3(mlp.minus_rf_ci95[1])}).</div>
              </div>
            )
          })}
          <div className="foot">{ah.test}. Scores are lower than above because training is kept far from every test pixel; compare methods within one layout. The neural network is not in the “New forest map” tool yet.</div>
        </div>
      )}
      <div className="sec">
        <button type="button" className="link-btn" aria-expanded={cls} onClick={() => setCls((x) => !x)}>{cls ? 'Hide the 14 types' : 'Show the 14 types and their F1'}</button>
        {cls && (
          <table className="ctable forest-classes" style={{ marginTop: 8 }}>
            <thead><tr><th>Type</th><th className="num">F1</th><th className="num">Check px</th></tr></thead>
            <tbody>{d.classes_rf_ls.slice().sort((a, b) => b.f1 - a.f1).map((c) => (
              <tr key={c.code}><td><span className="cell"><span className="sw" style={{ background: c.colour }} aria-hidden /><span className="nm" title={`code ${c.code}: ${c.name}`}>{c.name}</span></span></td><td className="num">{f3(c.f1)}</td><td className="num">{formatNumber(c.test_pixels)}</td></tr>
            ))}</tbody>
          </table>
        )}
      </div>
    </>
  )
}

const kb = (n) => (n >= 1048576 ? `${(n / 1048576).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1024))} kB`)
// Only the hackathon setting: a random forest with wider windows looked better on the 5 km chessboard but only tied in
// the leak-proof block test (research/forest_type_ingarss2026/beat_rf/README.md), so it is not offered.
const PRESETS = [
  ['hackathon', 'Hackathon', { scales: '7', smooth: 0 }, '7×7 window random forest, as at InGARSS 2026'],
]

function NewForestRun({ onStarted, onCancel }) {
  const { scenes, loadScenes } = useRunStore()
  const [refs, setRefs] = useState(null)
  const [files, setFiles] = useState([])
  const [labels, setLabels] = useState('')
  const [preset, setPreset] = useState('hackathon')
  const [classes, setClasses] = useState('')
  const [smooth, setSmooth] = useState(0)
  const [squareKm, setSquareKm] = useState(5)
  const [perClass, setPerClass] = useState(3000)
  const [trees, setTrees] = useState(300)
  const [mapAll, setMapAll] = useState(false)
  const [more, setMore] = useState(false)
  const [busy, setBusy] = useState(false)
  const [err, setErr] = useState(null)
  useEffect(() => { if (scenes == null) loadScenes() }, [scenes, loadScenes])
  useEffect(() => { api('/hydro/references').then((r) => { const l = r.slice().sort((a, b) => (b.names ? 1 : 0) - (a.names ? 1 : 0) || a.name.localeCompare(b.name)); setRefs(l); if (l.length === 1 || l[0]?.names) setLabels(l[0].path) }).catch(() => setRefs([])) }, [])
  // L and S of one track and frame share a grid, so they can be read together.
  const groups = useMemo(() => {
    const m = new Map()
    for (const s of (scenes || []).filter((x) => x.band === 'l' || x.band === 's')) {
      const k = `${s.track}|${s.frame}`
      if (!m.has(k)) m.set(k, { key: k, label: `Track ${s.track ?? '?'} · frame ${s.frame ?? '?'}`, scenes: [] })
      m.get(k).scenes.push(s)
    }
    return [...m.values()]
  }, [scenes])
  const picked = (scenes || []).filter((s) => files.includes(s.path))
  const lock = picked.length ? `${picked[0].track}|${picked[0].frame}` : null
  const toggle = (s) => setFiles((f) => (f.includes(s.path) ? f.filter((x) => x !== s.path) : f.length >= 4 ? f : [...f, s.path]))
  const p = PRESETS.find((x) => x[0] === preset)[2]
  const error = !files.length ? 'Pick at least one scene.' : !labels ? 'Pick a reference map.' : (classes && !/^\s*\d+(\s*,\s*\d+)*\s*$/.test(classes)) ? 'Classes: codes separated by commas, e.g. 5,14,16.' : null
  const run = async () => {
    if (error) { setErr(error); return }
    setErr(null); setBusy(true)
    const body = { command: 'forest', files, labels, scales: p.scales, edge: 0, square_km: squareKm, per_class: perClass, trees, map_all: mapAll }
    if (smooth > 1) body.smooth = smooth
    if (classes.trim()) body.classes = classes.replace(/\s/g, '')
    try { const r = await api('/hydro', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) }); onStarted(r.id) } catch (e) { setErr(e.message) } finally { setBusy(false) }
  }
  return (
    <div className="process">
      <div className="insp-scroll">
        <div className="sec">
          <button type="button" className="link-btn" onClick={onCancel}><Icon name="back" size={13} /> Forest</button>
          <div className="form-step" style={{ marginTop: 10 }}><span className="n">1</span>Radar scenes <span className="muted" style={{ fontWeight: 400 }}>{files.length} of up to 4</span></div>
          {scenes == null && <div className="skel" style={{ width: '80%' }} />}
          {scenes && !groups.length && <div className="hint">No NISAR scenes in the <span className="mono">nisar_data</span> folders. Download them in Processing → NASA catalog.</div>}
          {groups.map((g) => {
            const locked = !!lock && lock !== g.key
            return (
              <div key={g.key} className={`hydro-group${locked ? ' locked' : ''}`}>
                <div className="g-head">{g.label}</div>
                {g.scenes.map((s) => {
                  const on = files.includes(s.path)
                  return (
                    <label key={s.path} className={`hydro-scene ${on ? 'on' : ''}`} title={s.name}>
                      <input type="checkbox" checked={on} disabled={locked && !on} onChange={() => toggle(s)} />
                      <span className="t1">{(s.band || '?').toUpperCase()}-band · {formatDate(s.date)}{polsOf(s.name) ? ` · ${polsOf(s.name).join(' + ')}` : ''}</span>
                      <span className="muted num">{kb(s.size_bytes)}</span>
                    </label>
                  )
                })}
              </div>
            )
          })}
          <div className="hint">L-band and S-band of the same date together gave the best map in the Western Ghats study.</div>
        </div>
        <div className="sec">
          <div className="form-step"><span className="n">2</span>Reference map</div>
          {refs == null && <div className="skel" style={{ width: '70%' }} />}
          {refs && !refs.length && <div className="hint">No reference maps found. Put your class-map GeoTIFF (one code per forest type) in a folder named <span className="mono">ref</span> or <span className="mono">labels</span> inside <span className="mono">nisar_data</span>, with an optional CSV of names next to it.</div>}
          {refs && refs.length > 0 && (
            <div className="hydro-group">
              {refs.map((r) => (
                <label key={r.path} className={`hydro-scene ${labels === r.path ? 'on' : ''}`} title={r.path}>
                  <input type="radio" name="forest-ref" checked={labels === r.path} onChange={() => setLabels(r.path)} />
                  <span className="t1">{r.name}</span>
                  <span className="muted">{r.names ? 'with names · ' : ''}{kb(r.size_bytes)}</span>
                </label>
              ))}
            </div>
          )}
          <div className="hint">The model learns from this map on half of the area and is checked on the other half.</div>
        </div>
        <div className="sec">
          <div className="form-step"><span className="n">3</span>Settings</div>
          <div className="methods" role="radiogroup" aria-label="Preset">
            {PRESETS.map(([k, name, , what]) => (
              <button key={k} type="button" role="radio" aria-checked={preset === k} className="method" onClick={() => setPreset(k)}>
                <span className="m-body"><span className="m-name">{name}</span><span className="m-what">{what}</span></span>
              </button>
            ))}
          </div>
          <button type="button" className="link-btn" aria-expanded={more} onClick={() => setMore((x) => !x)} style={{ marginTop: 10 }}>{more ? 'Hide more options' : 'More options'}</button>
          {more && (
            <>
              <label className="field" style={{ marginTop: 8 }}><span>Classes (blank = every type with enough pixels)</span><input className="input mono" placeholder="5,14,16" value={classes} onChange={(e) => setClasses(e.target.value)} /></label>
              <div className="row2">
                <label className="field"><span>Check squares (km)</span><input className="input mono" type="number" min="1" max="50" value={squareKm} onChange={(e) => setSquareKm(Number(e.target.value))} /></label>
                <label className="field"><span>Training px per type</span><input className="input mono" type="number" min="50" max="50000" step="100" value={perClass} onChange={(e) => setPerClass(Number(e.target.value))} /></label>
              </div>
              <div className="row2">
                <label className="field"><span>Trees</span><input className="input mono" type="number" min="10" max="1000" step="10" value={trees} onChange={(e) => setTrees(Number(e.target.value))} /></label>
                <label className="field"><span>Smoothing (px, 0 = off)</span><input className="input mono" type="number" min="0" max="121" value={smooth} onChange={(e) => setSmooth(Number(e.target.value))} /></label>
              </div>
              <label className="check"><input type="checkbox" checked={mapAll} onChange={(e) => setMapAll(e.target.checked)} /> Map every pixel, not only where the reference has a forest type</label>
            </>
          )}
        </div>
      </div>
      <div className="form-foot">
        <div className="why">{err || error || 'Runs on this computer, about 5 to 10 minutes for a 20,000 km² area.'}</div>
        <button type="button" className="btn btn-accent btn-run" onClick={run} disabled={busy || !!error}>{busy ? 'Starting…' : 'Make map'}</button>
      </div>
    </div>
  )
}

export default function ForestView() {
  const mode = useRunStore((s) => s.mode)
  const canAdmin = useRunStore((s) => s.canAdmin())
  const toast = useRunStore((s) => s.toast)
  const [runs, setRuns] = useState([])
  const [page, setPage] = useState('list')
  const refresh = useCallback(() => api('/hydro').then((r) => setRuns(r.filter((x) => x.command === 'forest'))).catch(() => {}), [])
  useEffect(() => { if (mode === 'local') refresh() }, [mode, refresh])
  useEffect(() => {
    if (page !== 'list' || !runs.some((r) => r.status === 'running')) return
    const t = setTimeout(refresh, 2000)
    return () => clearTimeout(t)
  }, [page, runs, refresh])
  if (page === 'new') return <NewForestRun onStarted={(id) => { refresh(); setPage(id) }} onCancel={() => setPage('list')} />
  if (page !== 'list') return <div className="insp-scroll"><Result id={page} backLabel="Forest" onBack={() => { refresh(); setPage('list') }} /></div>
  const del = async (id) => { try { await api(`/hydro/${id}`, { method: 'DELETE' }); refresh() } catch (e) { toast(e.message, 'err') } }
  return (
    <div className="insp-scroll">
      <Study />
      <div className="sec">
        <h3>Your forest maps <span className="muted">{runs.filter((r) => r.status === 'completed').length}</span></h3>
        {mode === 'local' ? (
          <>
            {canAdmin && <button type="button" className="btn btn-accent btn-block" onClick={() => setPage('new')}><Icon name="plus" size={14} />New forest map</button>}
            <div style={{ marginTop: 8 }}><RunList runs={runs} onOpen={setPage} onDelete={del} canAdmin={canAdmin} empty="None yet. You need NISAR scenes and a reference map of the same area." /></div>
          </>
        ) : (
          <div className="hint">Making your own map runs on your computer with the NISAR Pro app. <a href="https://github.com/AdityaNarayanNayak-2/NISAR_PRO#install-and-run" target="_blank" rel="noreferrer">Get the app</a>.</div>
        )}
      </div>
    </div>
  )
}
