// Compare algorithms (Evaluation Hub): runs of the same scene pair made with different methods,
// side by side and as a difference picture, plus the scores of every method on the study pair
// (public/reference/method_bench.json; agreement with other products, not accuracy).
import { useEffect, useMemo, useState } from 'react'
import { useRunStore } from '../stores/useRunStore'
import { gatewayUrl } from '../lib/gateway'
import { paintClasses, diffFlood } from '../lib/classRaster'
import { methodById, METHODS } from '../lib/methods'
import { granuleTrackFrame } from '../lib/report'
import { formatArea } from '../lib/units'
import { site } from '../../../lib/site.js'

// One bench per band: method_bench.json (L), method_bench_s.json (S).
const benchCache = {}
const loadBench = (name) => (benchCache[name] ||= fetch(site(`/reference/${name}`)).then((r) => (r.ok ? r.json() : null)).catch(() => null))
const loadBenches = () => Promise.all(['method_bench.json', 'method_bench_s.json'].map(loadBench)).then((l) => l.filter(Boolean))

const methodOf = (run) => run?.request?.method || run?.summary?.method || 'v1'
const samePair = (a, b) => a?.summary?.active_id && a.summary.active_id === b?.summary?.active_id && a.summary.baseline_id === b.summary.baseline_id
const sc = (km2) => { const a = formatArea(km2, null); return `${a.km2}, ${a.acres}` }
const f3 = (v) => (Number.isFinite(v) ? v.toFixed(3) : '—')

function useImage(fn, deps) {
  const [img, setImg] = useState(null)
  useEffect(() => {
    let off = false, made = null
    fn().then((r) => { if (off) { if (r?.url) URL.revokeObjectURL(r.url); return } made = r; setImg(r) }).catch(() => setImg(false))
    return () => { off = true; if (made?.url) URL.revokeObjectURL(made.url) }
  }, deps) // eslint-disable-line react-hooks/exhaustive-deps
  return img
}

function Pair({ a, b, mode }) {
  const all = { 1: true, 2: true, 3: true, 4: true, 5: true }
  const ua = a.artifacts?.overlay && gatewayUrl(a.artifacts.overlay, mode)
  const ub = b.artifacts?.overlay && gatewayUrl(b.artifacts.overlay, mode)
  const imgA = useImage(() => paintClasses(ua, all).then((url) => ({ url })), [ua])
  const imgB = useImage(() => paintClasses(ub, all).then((url) => ({ url })), [ub])
  const diff = useImage(() => diffFlood(ua, ub), [ua, ub])
  const ma = methodById(methodOf(a)), mb = methodById(methodOf(b))
  const area = (r) => formatArea(r.summary?.new_water?.km2, r.summary?.new_water?.acres)
  return (
    <>
      <div className="cmp-grid">
        {[[a, ma, imgA], [b, mb, imgB]].map(([r, m, img]) => (
          <figure key={r.id} className="cmp-fig">
            <div className="cmp-img">{img?.url ? <img src={img.url} alt={`Classes, ${m.name}`} /> : <div className="skel" />}</div>
            <figcaption><b>{m.name}</b><span className="muted">{area(r).km2} · {area(r).acres}</span></figcaption>
          </figure>
        ))}
      </div>
      <figure className="cmp-fig wide">
        <div className="cmp-img">{diff?.url ? <img src={diff.url} alt="Difference of the flood extent" /> : diff === null ? <div className="hint">The two maps are on different grids.</div> : <div className="skel" />}</div>
        <figcaption className="cmp-legend">
          <span><i style={{ background: 'rgb(61,141,240)' }} />{ma.short} only</span>
          <span><i style={{ background: 'rgb(180,140,240)' }} />{mb.short} only</span>
          <span><i style={{ background: 'rgb(200,203,210)' }} />both</span>
        </figcaption>
      </figure>
    </>
  )
}

export default function Compare({ run }) {
  const { runs, mode, open } = useRunStore()
  const rep = useRunStore((s) => s.reports[run.id])
  const [benches, setBenches] = useState(null)
  const [other, setOther] = useState(null)
  useEffect(() => { let off = false; loadBenches().then((d) => { if (!off) setBenches(d) }); return () => { off = true } }, [])

  const siblings = useMemo(() => runs.filter((r) => r.id !== run.id && r.artifacts?.overlay && samePair(r, run) && methodOf(r) !== methodOf(run)), [runs, run])
  const pick = siblings.find((r) => r.id === other) || siblings[0]

  const r = rep?.status === 'ok' ? rep.data : null
  const tf = r && (r.trackFrame || granuleTrackFrame(r.activeId))
  const bench = (r && tf && (benches || []).find((b) => tf.track === b.track && tf.frame === b.frame && r.band === b.band && r.baselineDate === b.baseline && r.activeDate === b.active)) || null
  const benchFits = !!bench
  const mine = methodOf(run)

  if (!benchFits && !siblings.length) {
    return (
      <div className="sec">
        <h3>Compare algorithms</h3>
        <p className="note" style={{ marginTop: 0 }}>Run the same two scenes again with another algorithm (Processing &gt; Detection &gt; Algorithm). Both runs then appear here side by side, with a picture of where they differ.</p>
      </div>
    )
  }
  const rows = benchFits ? METHODS.filter((m) => bench.methods[m.id]) : []
  const best = (k) => Math.max(...rows.map((m) => bench.methods[m.id][k]?.f1 ?? -1))
  return (
    <div className="sec">
      <h3>Compare algorithms</h3>
      <p className="note" style={{ marginTop: 0 }}>Same two scenes, different algorithm. This run: <b>{methodById(mine).name}</b>.</p>
      {siblings.length > 0 && <>
        {siblings.length > 1 && (
          <div className="seg wide" role="group" aria-label="Compare with" style={{ margin: '10px 0' }}>
            {siblings.map((s) => <button key={s.id} type="button" aria-pressed={pick?.id === s.id} onClick={() => setOther(s.id)}>{methodById(methodOf(s)).short}</button>)}
          </div>
        )}
        <Pair a={run} b={pick} mode={mode} />
        <button type="button" className="link" onClick={() => open(pick.id)}>Open the {methodById(methodOf(pick)).name} run</button>
      </>}
      {rows.length > 0 && <>
        <table className="ctable vt mtable" style={{ marginTop: 14 }}>
          <thead><tr><th>Algorithm</th><th>Flood extent</th><th>Water 12 Sep vs S-2</th><th>Flood vs S-2 change</th><th>Water vs DSWx-S1</th></tr></thead>
          <tbody>
            {rows.map((m) => {
              const x = bench.methods[m.id], a = formatArea(x.flood_extent_km2, x.flood_extent_acres)
              return (
                <tr key={m.id} className={m.id === mine ? 'mine' : ''}>
                  <td>{m.short}{m.id === mine && <span className="muted"> · this run</span>}</td>
                  <td className="num">{a.km2}<div className="muted tiny">{a.acres}</div></td>
                  {['water_12sep_vs_s2', 'flood_vs_s2_change', 'water_12sep_vs_dswx'].map((k) => <td key={k} className={`num ${x[k]?.f1 === best(k) ? 'best' : ''}`}>{f3(x[k]?.f1)}</td>)}
                </tr>
              )
            })}
          </tbody>
        </table>
        <div className="foot">
          F1 (1 = same as the reference), all methods on the same pixels: water on 12 Sep vs Sentinel-2 ({sc(bench.scored_km2.water_12sep_s2)} scored), flood extent vs Sentinel-2 change ({sc(bench.scored_km2.gain_s2)}), water vs NASA DSWx-S1 ({sc(bench.scored_km2.water_12sep_dswx)}). {bench.summary || 'On this pair the seed algorithms change the flood extent by at most 1.2% and every F1 by less than 0.001: region growing decides most of the map. Only v2 moves the water scores. Agreement with other products, not accuracy.'}
        </div>
      </>}
    </div>
  )
}
