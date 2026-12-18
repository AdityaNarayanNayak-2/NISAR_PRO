// Validation: agreement with Sentinel-2 from the InGARSS study, only for the dates it covers.
// Labelled as agreement with optical labels on cloud-free pixels, never as accuracy.
import { useEffect, useState } from 'react'
import { useRunStore } from '../stores/useRunStore'
import { loadReference, testsForRun, SERIES, loadDswx, dswxForRun } from '../lib/validation'
import { formatArea, formatNumber } from '../lib/units'
import Icon from '../ui/Icon'
import Compare from './Compare'
import Quantum from './Quantum'

const BAND_DEFAULTS = { L: { seed: -5, growth: -2.5, minChange: -3, floor: -13 }, S: { seed: -4.8, growth: -2.2, minChange: -2.7, floor: -12.5 } }

function sameAsStudy(r) {
  const d = BAND_DEFAULTS[r.band]
  const m = r.method
  if (!d) return false
  const eq = (a, b) => Number.isFinite(a) && Math.abs(a - b) < 1e-3
  return ['v1', 'v2'].includes(m.version) && r.cropPreset === 'full' && m.edgeErosionPx === 40 && eq(m.seedDb, d.seed) && eq(m.growthDb, d.growth) && eq(m.minChangeDb, d.minChange) && eq(m.permanentWaterDb, d.floor) && (r.polarization || 'HH') === 'HH'
}

function Score({ v }) {
  return <td className="num">{Number.isFinite(v) ? v.toFixed(3) : '—'}</td>
}

function Test({ t, ndwi, band }) {
  const res = t.data.results?.[ndwi] || {}
  const scored = formatArea(t.data.scored_km2, null)
  const ref = Number.isFinite(t.data.reference_water_km2_at_primary) ? formatArea(t.data.reference_water_km2_at_primary, null) : null
  const mine = band === 'S' ? 's_only' : 'l_only'
  return (
    <div className="vtest">
      <div className="vt-head">
        <b>{t.label}</b>
        <span className="muted">{t.data.dates}{t.data.time_gap ? ` · gap ${t.data.time_gap}` : ''}</span>
      </div>
      <table className="ctable vt">
        <thead><tr><th>Product</th><th>F1</th><th>IoU</th><th>Precision</th><th>Recall</th></tr></thead>
        <tbody>
          {SERIES.filter((s) => res[s.key]).map((s) => (
            <tr key={s.key} className={s.key === mine ? 'mine' : ''}>
              <td>{s.label}{s.key === mine && <span className="muted"> · this band</span>}</td>
              <Score v={res[s.key].f1} /><Score v={res[s.key].iou} /><Score v={res[s.key].precision} /><Score v={res[s.key].recall} />
            </tr>
          ))}
        </tbody>
      </table>
      <div className="foot">
        Scored on {scored.km2} ({scored.acres}) of cloud-free pixels{ref ? `; Sentinel-2 marks ${ref.km2} (${ref.acres}) of it as water` : ''}.
      </div>
    </div>
  )
}

const DSWX_ROWS = [['L', 'NISAR L-band'], ['S', 'NISAR S-band'], ['C', 'Sentinel-1 (same engine)']]

function Dswx({ d, band }) {
  const any = d.rows[band] || d.rows.L
  const scored = formatArea(any.scored_km2, null), s2 = formatArea(any.s2_scored_km2, null)
  const mine = d.rows[band]
  return (
    <div className="sec">
      <h3>Agreement with NASA OPERA DSWx-S1</h3>
      <p className="note" style={{ marginTop: 0 }}>Water on 12 Sep 2026 against NASA's own Sentinel-1 water product. {d.caution}</p>
      <table className="ctable vt" style={{ marginTop: 10 }}>
        <thead><tr><th>Map</th><th>F1</th><th>IoU</th><th>Precision</th><th>Recall</th></tr></thead>
        <tbody>
          {DSWX_ROWS.filter(([k]) => d.rows[k]).map(([k, label]) => (
            <tr key={k} className={k === band ? 'mine' : ''}>
              <td>{label}{k === band && <span className="muted"> · this band</span>}</td>
              <Score v={d.rows[k].f1} /><Score v={d.rows[k].iou} /><Score v={d.rows[k].precision} /><Score v={d.rows[k].recall} />
            </tr>
          ))}
        </tbody>
      </table>
      <div className="foot">
        Scored on {scored.km2} ({scored.acres}). Recall is high and precision lower: NISAR Pro maps more water than DSWx-S1, mostly in low-lying cropland.
        {mine && <> Where Sentinel-2 could see the ground ({s2.km2}, {s2.acres}, 13 Sep), it also saw water in {formatNumber(100 * mine.only_ours_s2_water_share)}% of the water only this map found; F1 against Sentinel-2 there is {mine.ours_f1_vs_s2.toFixed(3)} for this map and {mine.dswx_f1_vs_s2.toFixed(3)} for DSWx-S1.</>}
        {' '}Reference: {d.reference}.
      </div>
    </div>
  )
}

// The illustrated Bihar flood paper (public/research/flood, made by research/flood_paper/make_figures.py)
const PaperLink = () => (
  <div className="sec">
    <a className="btn paper-link" href={`${import.meta.env.BASE_URL}research/flood/index.html`} target="_blank" rel="noreferrer">The whole Bihar flood story, with pictures ↗</a>
  </div>
)

export default function Validation({ run }) {
  const rep = useRunStore((s) => s.reports[run.id])
  const [ref, setRef] = useState(null)
  const [ndwi, setNdwi] = useState('ndwi_0.0')
  const [dswxRef, setDswxRef] = useState(null)
  useEffect(() => { let off = false; loadReference().then((d) => { if (!off) setRef(d || false) }); return () => { off = true } }, [])
  useEffect(() => { let off = false; loadDswx().then((d) => { if (!off) setDswxRef(d || false) }); return () => { off = true } }, [])
  if (!rep || rep.status !== 'ok' || ref === null) return <div className="sec"><div className="skel" /><div className="skel" /></div>
  const r = rep.data
  const tests = testsForRun(ref, r)
  const dswx = dswxForRun(dswxRef, r)
  if (!tests.length && !dswx) {
    return (
      <>
        <div className="empty-state">
          <Icon name="check" size={24} />
          <h3>No Sentinel-2 comparison for these dates.</h3>
          <p>Scores exist only for the study scenes (track 98, frame 14) on 31 Aug, 12 Sep and 18 Oct 2026.</p>
        </div>
        <Compare run={run} />
        <Quantum run={run} />
        <PaperLink />
      </>
    )
  }
  const thresholds = tests.length ? Object.keys(tests[0].data.results || {}) : []
  return (
    <>
      {tests.length > 0 && <>
      <div className="sec">
        <h3>Agreement with Sentinel-2</h3>
        <p className="note" style={{ marginTop: 0 }}>{ref.caution} Reference: {ref.reference}. Scores are from the study run of these scenes (common L/S grid), not recomputed for this run.</p>
        {!sameAsStudy(r) && <div className="warn-row" style={{ marginTop: 8 }}><span style={{ color: 'var(--warn)' }}><Icon name="warn" size={14} /></span>This run's settings differ from the study (full scene, 40 px edge, band default thresholds, HH). The scores may not hold for it.</div>}
        <div className="row-between" style={{ marginTop: 12 }}>
          <span className="muted">Water when Sentinel-2 NDWI is above</span>
          <div className="seg" role="group" aria-label="NDWI threshold">
            {thresholds.map((k) => <button key={k} type="button" aria-pressed={ndwi === k} onClick={() => setNdwi(k)}>{k.replace('ndwi_', '')}</button>)}
          </div>
        </div>
      </div>
      <div className="sec">
        {tests.map((t) => <Test key={t.key} t={t} ndwi={ndwi} band={r.band} />)}
        <div className="foot">F1 and IoU: 1 = same water as Sentinel-2. {formatNumber(Number(ndwi.replace('ndwi_', '')), 1) === '0.0' ? 'NDWI 0.0 is the main threshold of the study.' : ''}</div>
      </div>
      </>}
      {dswx && <Dswx d={dswx} band={r.band} />}
      <Compare run={run} />
      <Quantum run={run} />
      <PaperLink />
    </>
  )
}
