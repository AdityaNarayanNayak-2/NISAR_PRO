// Process: every setting the engine reads, with a live threshold ruler and the exact command.
// Thresholds equal to the band default are not sent, so the engine uses its own default
// and identical requests still find the earlier run.
import { useEffect, useMemo, useState } from 'react'
import { useRunStore } from '../stores/useRunStore'
import { useMapStore } from '../stores/useMapStore'
import { DEFAULTS, polsOf, sceneInfo, validateRun } from './validateRun'
import { formatDate, formatNumber } from '../lib/units'
import CatalogSearch from './CatalogSearch'
import { METHODS, methodsForBand } from '../lib/methods'
import { site } from '../../../lib/site.js'
import Area from '../ui/Area'
import DbRuler from '../ui/DbRuler'
import Icon from '../ui/Icon'

const AREAS = [['full', 'Full', null], ['20x20km', '20 km', 20], ['10x10km', '10 km', 10], ['5x5km', '5 km', 5], ['1x1km', '1 km', 1]]
const POLS = ['HH', 'HV', 'VV', 'VH']
const THR = [
  { k: 'seed', label: 'Seed', hint: 'How much darker a pixel must get to START a flood area (high confidence). More negative = stricter: fewer areas start.', min: -10, max: 0, step: 0.1, flag: '--seed-threshold-db' },
  { k: 'growth', label: 'Growth', hint: 'How much darker a neighbour must get for an area to SPREAD into it (medium confidence). Closer to 0 = spreads further.', min: -10, max: 0, step: 0.1, flag: '--growth-threshold-db' },
  { k: 'minChange', label: 'Minimum change', hint: 'Safety limit: the seed is never looser than this, even if Otsu or KI suggest it.', min: -10, max: 0, step: 0.1, flag: '--min-change-db' },
  { k: 'floor', label: 'Permanent-water floor', hint: 'Darker than this on BOTH dates = permanent water (river, pond), not flood.', min: -25, max: -5, step: 0.1, flag: '--permanent-water-thresh-db' },
]

// Measured sensitivity (#10) and algorithm comparison (#9): reference files in public/reference.
let sensCache
const benchCache = {}
const loadRef = (name) => fetch(site(`/reference/${name}`)).then((r) => (r.ok ? r.json() : null)).catch(() => null)
const loadSens = () => (sensCache ||= loadRef('threshold_sensitivity_L_aug31_sep12.json'))
// One bench per band: method_bench.json (L), method_bench_s.json (S).
const loadBench = (name) => (benchCache[name] ||= loadRef(name))
const pct = (x) => `${x > 0 ? '+' : x < 0 ? '−' : ''}${Math.abs(x).toFixed(2)}%`

/** "Seed −4 dB: +0.96% · −6 dB: −2.49%" from the runs that changed only this setting. */
function sensitivityLine(sens, k) {
  if (!sens || (k !== 'seed' && k !== 'growth')) return null
  const base = sens.runs.find((r) => r.change_vs_default_pct === 0)
  if (!base) return null
  const other = k === 'seed' ? 'growth_db' : 'seed_db'
  const rows = sens.runs.filter((r) => r !== base && r[other] === base[other] && r[`${k}_db`] !== base[`${k}_db`])
  if (!rows.length) return null
  const big = rows.some((r) => Math.abs(r.change_vs_default_pct) >= 5)
  return { text: rows.map((r) => `at ${String(r[`${k}_db`]).replace('-', '−')} dB the flood extent was ${pct(r.change_vs_default_pct)}`).join(', '), big }
}

/** Does the algorithm choice matter? Numbers from method_bench.json (#9). */
function MethodEvidence({ band }) {
  const [b, setB] = useState(null)
  const file = band === 's' ? 'method_bench_s.json' : 'method_bench.json'
  useEffect(() => { let on = true; loadBench(file).then((x) => on && setB(x)); return () => { on = false } }, [file])
  if (!b?.methods?.v1) return null
  const v1 = b.methods.v1
  const rows = METHODS.filter((m) => b.methods[m.id]).map((m) => {
    const r = b.methods[m.id]
    return { m, r, d: (100 * (r.flood_extent_km2 - v1.flood_extent_km2)) / v1.flood_extent_km2 }
  })
  const most = rows.reduce((a, x) => (Math.abs(x.d) > Math.abs(a.d) ? x : a), rows[0])
  const f1s = rows.map((x) => x.r.flood_vs_s2_change?.f1).filter(Number.isFinite)
  const v2 = b.methods.v2
  return (
    <div className="method-evidence">
      <b>Does the choice matter?</b>{' '}
      On the Bihar {b.band}-band pair ({formatDate(b.baseline)} → {formatDate(b.active)}, full scene) the largest change from Standard is
      {' '}<b>{pct(most.d)}</b> ({most.m.name}). Agreement of the flood extent with Sentinel-2 change stays between F1 {Math.min(...f1s).toFixed(4)} and {Math.max(...f1s).toFixed(4)}.
      {v2?.water_12sep_vs_s2 && <> v2 keeps the same flood extent and raises water agreement on 12 Sep from F1 {v1.water_12sep_vs_s2.f1.toFixed(4)} to {v2.water_12sep_vs_s2.f1.toFixed(4)}.</>}
      {' '}So keep Standard unless you are comparing methods.{band !== b.band.toLowerCase() && ` (Measured on ${b.band}-band only.)`}
      <details>
        <summary>See the numbers</summary>
        <table className="ctable">
          <thead><tr><th>Algorithm</th><th>Flood extent</th><th>vs Standard</th><th>F1</th></tr></thead>
          <tbody>{rows.map(({ m, r, d }) => <tr key={m.id}><td>{m.name}</td><td><Area km2={r.flood_extent_km2} acres={r.flood_extent_acres} stacked /></td><td className="num">{pct(d)}</td><td className="num">{r.flood_vs_s2_change?.f1?.toFixed(4) ?? '—'}</td></tr>)}</tbody>
        </table>
        <div className="foot">F1 = agreement of the flood extent with Sentinel-2 change (cloud-free pixels), not accuracy. File: method_bench.json. After your run: Evaluation Hub → Compare algorithms.</div>
      </details>
    </div>
  )
}

function Slider({ label, hint, value, onChange, min, max, step, unit = 'dB', error, dflt, effect, effectNote }) {
  const changed = Number.isFinite(dflt) && Number.isFinite(value) && Math.abs(value - dflt) > 1e-6
  return (
    <div className="slider">
      <div className="sl-head">
        <span>{label}{changed && <button type="button" className="link reset" onClick={() => onChange(dflt)} title="Back to band default">default {dflt}</button>}</span>
        <span className="sl-num"><input className="input mono" type="number" step={step} value={Number.isFinite(value) ? value : ''} onChange={(e) => onChange(e.target.value === '' ? NaN : Number(e.target.value))} aria-label={label} aria-invalid={!!error} /><span className="muted">{unit}</span></span>
      </div>
      <input type="range" min={min} max={max} step={step} value={Number.isFinite(value) ? value : min} onChange={(e) => onChange(Number(e.target.value))} aria-label={`${label} slider`}
        style={{ '--fill': `${Number.isFinite(value) ? Math.min(100, Math.max(0, (100 * (value - min)) / (max - min))) : 0}%` }} />
      {error ? <div className="err-text">{error}</div> : hint && <div className="hint">{hint}</div>}
      {!error && effect && (
        <div className={`hint sens${changed ? ' on' : ''}${effect.big ? ' big' : ''}`}>
          {changed ? 'You changed this. ' : ''}Measured: {effect.text}{effect.big ? ' (big effect)' : ' (small effect)'}. {effectNote}
        </div>
      )}
      {!error && !effect && changed && effectNote === null && <div className="hint sens on">Changed from the default. Its effect has not been measured; compare with a default run.</div>}
    </div>
  )
}

function SceneSelect({ label, value, onChange, scenes, filter, error, allowPath = true }) {
  const info = sceneInfo(value)
  const options = (scenes || []).filter(filter)
  return (
    <div className="field">
      <span>{label}</span>
      <select className="input" value={options.some((s) => s.path === value) ? value : ''} onChange={(e) => onChange(e.target.value)} aria-invalid={!!error}>
        <option value="">{options.length ? 'Choose a scene…' : allowPath ? 'No matching scenes on this computer' : 'No matching scenes'}</option>
        {options.map((s) => <option key={s.path} value={s.path}>{s.band === 'c' ? `C · ${formatDate(s.date)} · Sentinel-1${polsOf(s.name) ? ` ${polsOf(s.name)[0]}` : ''}${s.track ? ` · orbit ${s.track}` : ''}` : `${(s.band || '?').toUpperCase()} · ${formatDate(s.date)} · track ${s.track ?? '?'} · frame ${s.frame ?? '?'}`}</option>)}
      </select>
      {allowPath && <input className="input mono tiny-input" placeholder="or paste a full path (NISAR GCOV .h5 or Sentinel-1 .tif)" value={value} onChange={(e) => onChange(e.target.value.trim())} spellCheck="false" />}
      {value && info.name && !error && <div className="hint">{info.name}</div>}
      {error && <div className="err-text">{error}</div>}
    </div>
  )
}

export default function ProcessPanel() {
  const { scenes, startRun, toast, mode, loadScenes, config } = useRunStore()
  // Public demo visitor: only the scenes listed here, no file paths, no NASA downloads.
  const visitor = config.public_mode && !config.admin
  const { picking, startPicking, setPreview } = useMapStore()
  const [tab, setTab] = useState('local')
  const [busy, setBusy] = useState(false)
  const [touched, setTouched] = useState(false)
  const [showMethods, setShowMethods] = useState(false)
  const [sens, setSens] = useState(null)
  useEffect(() => { let on = true; loadSens().then((x) => on && setSens(x)); return () => { on = false } }, [])
  const [v, setV] = useState({ baseline: '', active: '', area: 'full', lat: NaN, lon: NaN, erosion: 40, pol: 'HH', ...DEFAULTS.l, minArea: 8, band: 'l', edited: false, gunw: '', mask: '', advanced: true, method: 'v1' })
  const set = (k) => (val) => setV((o) => ({ ...o, [k]: val, edited: o.edited || ['seed', 'growth', 'minChange', 'floor'].includes(k) }))

  useEffect(() => { if (mode === 'local' && scenes == null) loadScenes() }, [mode, scenes, loadScenes])

  // Pick a scene: the band follows it, and thresholds follow the band until edited.
  const setScene = (role) => (path) => setV((o) => {
    const band = sceneInfo(path).band || o.band
    // Sentinel-1 files hold one polarization: use it.
    const only = polsOf(sceneInfo(path).name)
    // A method the band does not offer (v2 is L-band only) falls back to v1.
    const method = methodsForBand(band).some((m) => m.id === o.method) ? o.method : 'v1'
    const next = { ...o, [role]: path, band, method, pol: only?.length === 1 ? only[0] : o.pol }
    return band !== o.band && !o.edited ? { ...next, ...DEFAULTS[band] } : next
  })

  // Centre picked on the map.
  useEffect(() => useMapStore.subscribe((s, prev) => {
    if (s.picked !== prev.picked && s.picked?.kind === 'centre') setV((o) => ({ ...o, lat: Number(s.picked.lat.toFixed(5)), lon: Number(s.picked.lon.toFixed(5)), area: o.area === 'full' ? '10x10km' : o.area }))
  }), [])

  // Crop box outline on the map.
  const km = AREAS.find((a) => a[0] === v.area)?.[2]
  useEffect(() => {
    if (!km || !Number.isFinite(v.lat) || !Number.isFinite(v.lon)) { setPreview(null); return }
    const dLat = km / 2 / 111.32
    const dLon = km / 2 / (111.32 * Math.cos((v.lat * Math.PI) / 180))
    const [w, e, s, n] = [v.lon - dLon, v.lon + dLon, v.lat - dLat, v.lat + dLat]
    setPreview({ type: 'Polygon', coordinates: [[[w, n], [e, n], [e, s], [w, s], [w, n]]] })
  }, [km, v.lat, v.lon, setPreview])
  useEffect(() => () => setPreview(null), [setPreview])

  const errors = useMemo(() => validateRun(v), [v])
  const valid = Object.keys(errors).length === 0
  const base = sceneInfo(v.baseline)
  const d = DEFAULTS[v.band]
  const pols = polsOf(base.name || sceneInfo(v.active).name)

  const body = useMemo(() => {
    const b = { pipeline: 'flood', input_file: v.active, slave_file: v.baseline, radar_band: v.band, crop_preset: v.area, swath_edge_erosion: v.erosion }
    if (v.area !== 'full') Object.assign(b, { crop_lat: v.lat, crop_lon: v.lon })
    if (v.pol !== 'HH') b.polarization = v.pol
    const diff = (a, x) => Number.isFinite(a) && Math.abs(a - x) > 1e-6
    if (diff(v.seed, d.seed)) b.seed_threshold_db = v.seed
    if (diff(v.growth, d.growth)) b.growth_threshold_db = v.growth
    if (diff(v.minChange, d.minChange)) b.min_change_db = v.minChange
    if (diff(v.floor, d.floor)) b.permanent_water_thresh_db = v.floor
    if (v.minArea !== 8) b.min_area_pixels = v.minArea
    if (v.gunw) b.gunw_file = v.gunw
    if (v.mask) b.water_mask = v.mask
    if (v.method !== 'v1' && methodsForBand(v.band).some((m) => m.id === v.method)) b.method = v.method
    return b
  }, [v, d])

  const command = useMemo(() => {
    const q = (s) => (/[\s'"]/.test(String(s)) ? `'${s}'` : s)
    const a = ['sar_science_processor', '--mode flood', '--output results/jobs/<new-run>/<new-run>', `--input ${q(body.input_file || '<later scene>')}`, `--slave ${q(body.slave_file || '<earlier scene>')}`]
    if (body.crop_lat != null) a.push(`--crop-lat ${body.crop_lat} --crop-lon ${body.crop_lon}`)
    a.push(`--crop-preset ${body.crop_preset}`)
    if (body.gunw_file) a.push(`--gunw ${q(body.gunw_file)}`)
    if (body.water_mask) a.push(`--water-mask ${q(body.water_mask)}`)
    for (const t of THR) { const key = { seed: 'seed_threshold_db', growth: 'growth_threshold_db', minChange: 'min_change_db', floor: 'permanent_water_thresh_db' }[t.k]; if (body[key] != null) a.push(`${t.flag} ${body[key]}`) }
    if (body.min_area_pixels != null) a.push(`--min-area-pixels ${body.min_area_pixels}`)
    a.push(`--radar-band ${body.radar_band}`)
    if (body.polarization) a.push(`--polarization ${body.polarization}`)
    if (body.method) a.push(`--method ${body.method}`)
    a.push(`--swath-edge-erosion ${body.swath_edge_erosion}`)
    return a.join(' \\\n  ')
  }, [body])

  const submit = async () => {
    setTouched(true)
    if (!valid) return
    setBusy(true)
    try { await startRun(body) } catch (err) { toast(err.message, 'error') } finally { setBusy(false) }
  }

  const shown = (k) => (touched || ['seed', 'growth', 'minChange', 'floor', 'erosion', 'minArea'].includes(k) ? errors[k] : null)
  const firstError = Object.values(errors)[0]
  const use = (path, role) => { setScene(role)(path); setTab('local') }

  if (mode !== 'local') {
    return (
      <div className="empty-state">
        <Icon name="sliders" size={24} />
        <h3>Processing runs on your computer</h3>
        <p>This website is a read-only demo. Install NISAR Pro to search the NASA catalog, download scenes and run the Rust engine.</p>
        <a className="btn" href="https://github.com/AdityaNarayanNayak-2/NISAR_PRO#install-and-run" target="_blank" rel="noreferrer">Get the app</a>
      </div>
    )
  }

  return (
    <div className="process">
      <div className="insp-scroll">
        {visitor && (
          <div className="sec public-note">
            <h3>Public demo</h3>
            <p>Your run goes into a queue on the NISAR Pro machine and runs on real NISAR radar scenes. You can have {config.runs_per_visitor === 1 ? 'one run' : `${config.runs_per_visitor} runs`} waiting or running at a time{config.active_runs ? `; ${config.active_runs} ${config.active_runs === 1 ? 'run is' : 'runs are'} in the queue now` : ''}. Pick two scenes from the list, an area and the thresholds. A run with the same settings as a finished one opens straight away.</p>
          </div>
        )}
        <div className="sec">
          <div className="form-step"><span className="n">1</span>Scenes</div>
          {!visitor && <div className="seg wide" role="tablist" aria-label="Scene source" style={{ marginBottom: 12 }}>
            <button type="button" role="tab" aria-pressed={tab === 'local'} onClick={() => setTab('local')}>This computer <span className="muted">{scenes ? scenes.length : ''}</span></button>
            <button type="button" role="tab" aria-pressed={tab === 'catalog'} onClick={() => setTab('catalog')}><Icon name="globe" size={13} />NASA catalog</button>
          </div>}
          {tab === 'catalog' && !visitor ? <CatalogSearch onUse={use} /> : (
            <>
              <SceneSelect label="Earlier scene (baseline)" value={v.baseline} onChange={setScene('baseline')} scenes={scenes} filter={() => true} error={shown('baseline')} allowPath={!visitor} />
              <SceneSelect
                label="Later scene (active)"
                value={v.active}
                onChange={setScene('active')}
                scenes={scenes}
                allowPath={!visitor}
                error={v.active && v.baseline ? errors.active : shown('active')}
                filter={(s) => !v.baseline || (s.path !== v.baseline && (!base.band || s.band === base.band) && (!base.tf || (s.track === base.tf.track && s.frame === base.tf.frame)) && (!base.date || s.date > base.date))}
              />
              {scenes && scenes.length === 0 && <div className="hint">No GCOV files in <span className="mono">~/nisar_data</span>, <span className="mono">~/Downloads</span> or <span className="mono">NISAR_DATA_DIRS</span>. Use the NASA catalog tab.</div>}
            </>
          )}
        </div>

        <div className="sec">
          <div className="form-step"><span className="n">2</span>Area</div>
          <div className="seg wide" role="group" aria-label="Area" style={{ marginBottom: 12 }}>
            {AREAS.map(([k, l]) => <button key={k} type="button" aria-pressed={v.area === k} onClick={() => set('area')(k)}>{l}</button>)}
          </div>
          {v.area !== 'full' && (
            <>
              <div className="row2">
                <label className="field"><span>Centre latitude</span><input className="input mono" type="number" step="0.0001" value={Number.isFinite(v.lat) ? v.lat : ''} onChange={(e) => set('lat')(e.target.value === '' ? NaN : Number(e.target.value))} aria-invalid={!!shown('lat')} /></label>
                <label className="field"><span>Centre longitude</span><input className="input mono" type="number" step="0.0001" value={Number.isFinite(v.lon) ? v.lon : ''} onChange={(e) => set('lon')(e.target.value === '' ? NaN : Number(e.target.value))} aria-invalid={!!shown('lon')} /></label>
              </div>
              <button type="button" className="btn btn-sm" aria-pressed={picking === 'centre'} onClick={() => startPicking(picking === 'centre' ? null : 'centre')}><Icon name="target" size={14} />{picking === 'centre' ? 'Click the map…' : 'Pick centre on map'}</button>
              {(shown('lat') || shown('lon')) && <div className="err-text">{shown('lat') || shown('lon')}</div>}
            </>
          )}
          <Slider label="Scene edge to remove" hint={Number.isFinite(v.erosion) ? `${v.erosion} px = ${formatNumber(v.erosion * 0.08, 1)} km on the 80 m full-scene grid. The Bihar study uses 40.` : ''} value={v.erosion} onChange={set('erosion')} min={0} max={200} step={1} unit="px" error={shown('erosion')} />
        </div>

        <div className="sec">
          <div className="form-step"><span className="n">3</span>Radar</div>
          <div className="row-between">
            <span className="muted">Band</span>
            <span>{v.band === 's' ? 'S-band · 3.2 GHz' : v.band === 'c' ? 'C-band · 5.405 GHz · Sentinel-1' : 'L-band · 1.24 GHz'} <span className="muted">from the scene</span></span>
          </div>
          <div className="row-between" style={{ marginTop: 10 }}>
            <span className="muted">Polarization</span>
            <div className="seg" role="group" aria-label="Polarization">
              {POLS.map((p) => <button key={p} type="button" aria-pressed={v.pol === p} disabled={pols && !pols.includes(p)} onClick={() => set('pol')(p)}>{p}</button>)}
            </div>
          </div>
          {pols && <div className="hint">This scene has {pols.join(' and ')}.</div>}
          {(v.pol === 'HV' || v.pol === 'VH') && v.band !== 'c' && (
            <div className="warn-row" role="note" style={{ marginTop: 8 }}>
              The thresholds below are set for {v.band === 's' ? 'S' : 'L'}-band HH. {v.pol} is much darker than HH, so with the
              stable-water floor of {formatNumber(v.floor, 1)} dB most land counts as stable water and the flood extent comes out
              near zero. Use HH, or set your own floor for {v.pol}.
            </div>
          )}
        </div>

        <div className="sec">
          <div className="form-step"><span className="n">4</span>Detection <span className="muted" style={{ fontWeight: 400 }}>{v.band.toUpperCase()}-band defaults</span></div>
          <div className="field" style={{ marginBottom: 10 }}>
            <span>Algorithm</span>
            <MethodEvidence band={v.band} />
            <div className="methods" role="radiogroup" aria-label="Algorithm" id="method-list">
              {methodsForBand(v.band).filter((m) => showMethods || m.id === 'v1' || m.id === v.method).map((m) => (
                <label key={m.id} className={`method ${v.method === m.id ? 'on' : ''}`}>
                  <input type="radio" name="method" value={m.id} checked={v.method === m.id} onChange={() => set('method')(m.id)} />
                  <span className="m-body">
                    <span className="m-name">{m.name}{m.id === 'v1' && <span className="muted"> · default</span>}</span>
                    <span className="m-what">{m.what}</span>
                    {v.method === m.id && <span className="m-when">{m.when} <span className="muted">Source: {m.source}.</span></span>}
                  </span>
                </label>
              ))}
            </div>
            {v.method === 'v1' && (
              <button type="button" className="link-btn methods-toggle" aria-expanded={showMethods} aria-controls="method-list" onClick={() => setShowMethods((x) => !x)}>
                {showMethods ? 'Hide other algorithms' : `Advanced: other algorithms (${methodsForBand(v.band).length - 1})`}
              </button>
            )}
            {showMethods && v.method === 'v1' && <div className="hint">For comparing methods only. On the Bihar pair they change the flood extent by at most 1.2%; see Compare algorithms in the Evaluation Hub.</div>}
            {(v.method === 'ki' || v.method === 'tiled') && <div className="hint">This algorithm picks its own seed from the data, so the Seed slider below is not used. Growth, minimum change and the stable-water floor still apply. Compare the result with v1 in the Evaluation Hub.</div>}
            {v.method === 'vote' && <div className="hint">All sliders below apply to the standard voter. Compare the result with v1 in the Evaluation Hub.</div>}
          </div>
          <DbRuler seed={v.seed} growth={v.growth} minChange={v.minChange} floor={v.floor} />
          {THR.map((t) => {
            // Sensitivity was measured for Standard (v1) on L-band only.
            const measured = v.band === 'l' && v.method === 'v1'
            const effect = measured ? sensitivityLine(sens, t.k) : null
            return <Slider key={t.k} {...t} value={v[t.k]} onChange={set(t.k)} error={shown(t.k)} dflt={d[t.k]} effect={effect} effectNote={effect ? 'Flood extent change vs default, Bihar L-band 31 Aug → 12 Sep, full scene.' : null} />
          })}
          <Slider label="Smallest area" hint="Areas with fewer pixels are dropped as noise." value={v.minArea} onChange={set('minArea')} min={1} max={200} step={1} unit="px" error={shown('minArea')} dflt={8} />
          <button type="button" className="link" onClick={() => setV((o) => ({ ...o, ...DEFAULTS[o.band], minArea: 8, edited: false }))}>Reset all to {v.band.toUpperCase()}-band defaults</button>
        </div>

        {!visitor && <div className="sec">
          <div className="form-step"><span className="n">5</span>Optional inputs</div>
          <label className="field"><span>GUNW coherence file</span><input className="input mono tiny-input" placeholder="path to NISAR GUNW .h5" value={v.gunw} onChange={(e) => set('gunw')(e.target.value.trim())} spellCheck="false" /></label>
          <label className="field"><span>Reference water mask</span><input className="input mono tiny-input" placeholder="path to a water-mask GeoTIFF" value={v.mask} onChange={(e) => set('mask')(e.target.value.trim())} spellCheck="false" /></label>
        </div>}

        <div className="sec">
          <div className="row-between"><span className="form-step" style={{ margin: 0 }}>Command</span><button type="button" className="icon-btn xs" title="Copy command" aria-label="Copy command" onClick={() => navigator.clipboard?.writeText(command).then(() => toast('Command copied.', 'ok'))}><Icon name="copy" size={13} /></button></div>
          <pre className="cmd">{command}</pre>
        </div>
      </div>
      <div className="form-foot">
        <div className="why">{touched && !valid ? firstError : visitor ? 'A full scene pair takes about 25 seconds once it starts.' : 'A full scene pair takes about 25 seconds on 4 cores.'}</div>
        <button type="button" className="btn btn-accent btn-run" onClick={submit} disabled={busy || (touched && !valid)}>{busy ? 'Starting…' : visitor ? 'Add to queue' : 'Run'}</button>
      </div>
    </div>
  )
}
