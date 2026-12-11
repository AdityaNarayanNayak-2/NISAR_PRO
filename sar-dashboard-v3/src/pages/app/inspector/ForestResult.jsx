// Result of `nisar_hydro forest` (forest_summary.json): agreement with the reference map on the
// check squares, then each class with its colour, F1 and mapped area. Every number comes from the
// tool's JSON; areas in km² and acres.
import Area from '../ui/Area'
import { formatNumber } from '../lib/units'

// "S20260902_HV_dB_mean7" -> "S-band HV, 7×7 mean"; "L20260902_HV_minus_HH_dB_std15" -> "L-band HV − HH, 15×15 spread"
const inputName = (f) => {
  const m = /^([LS])\d{8}_(\w\w)_(minus_HH_)?dB(?:_(mean|std)(\d+))?$/.exec(f)
  if (!m) return f.replace(/_/g, ' ')
  const what = `${m[1]}-band ${m[2]}${m[3] ? ' − HH' : ''}`
  return m[4] ? `${what}, ${m[5]}×${m[5]} ${m[4] === 'mean' ? 'mean' : 'spread'}` : `${what}, pixel`
}
const f3 = (v) => (Number.isFinite(v) ? v.toFixed(3) : '—')

export default function ForestResult({ s }) {
  const ag = s.agreement || {}
  const st = s.settings || {}
  const classes = (s.classes || []).slice().sort((a, b) => (b.mapped?.km2 || 0) - (a.mapped?.km2 || 0))
  const imp = (s.feature_importance || []).slice().sort((a, b) => b.importance - a.importance).slice(0, 5)
  return (
    <>
      <div className="sec">
        <div className="forest-score">
          <div>
            <span className="big num">{f3(ag.macro_f1)}</span>
            <span className="lbl">macro-F1 agreement</span>
          </div>
          <dl>
            <div><dt>Overall</dt><dd className="num">{f3(ag.overall)}</dd></div>
            <div><dt>Kappa</dt><dd className="num">{f3(ag.kappa)}</dd></div>
            <div><dt>Check pixels</dt><dd className="num">{formatNumber(ag.check_pixels)}</dd></div>
          </dl>
        </div>
        <div className="hint">Agreement with the reference map on {st.square_km} km squares never used for training. The reference is a map, not a field survey, so this is not accuracy.</div>
      </div>
      <div className="sec">
        <h3>Classes <span className="muted">{classes.length} · largest mapped first</span></h3>
        <table className="ctable forest-classes">
          <thead><tr><th>Type</th><th className="num">F1</th><th>Mapped</th></tr></thead>
          <tbody>
            {classes.map((c) => (
              <tr key={c.code}>
                <td><span className="cell"><span className="sw" style={{ background: c.colour }} aria-hidden /><span className="nm" title={`code ${c.code}: ${c.name}`}>{c.name}</span></span></td>
                <td className="num">{f3(c.f1)}</td>
                <td>{c.mapped ? <Area km2={c.mapped.km2} acres={c.mapped.acres} stacked /> : '—'}</td>
              </tr>
            ))}
          </tbody>
        </table>
        {s.mapped && <div className="foot">Mapped in total: <Area km2={s.mapped.km2} acres={s.mapped.acres} />{st.map_all ? ', every valid pixel' : ', only where the reference map has a forest type'}.</div>}
      </div>
      <div className="sec">
        <h3>How it was made</h3>
        <table className="ctable">
          <tbody>
            <tr><td>Windows</td><td className="num">{(st.scales || []).map((w) => (w <= 1 ? 'pixel' : `${w}×${w}`)).join(', ')}</td></tr>
            <tr><td>Features</td><td className="num">{st.features}</td></tr>
            <tr><td>Random forest</td><td className="num">{st.trees} trees, leaf ≥ {st.min_leaf}</td></tr>
            <tr><td>Training pixels per type</td><td className="num">up to {formatNumber(st.per_class)}</td></tr>
            <tr><td>Smoothing</td><td className="num">{st.smooth_px > 1 ? `${st.smooth_px} px` : 'off'}</td></tr>
          </tbody>
        </table>
        {imp.length > 0 && <div className="foot">Most used inputs: {imp.map((x) => `${inputName(x.feature)} (${(100 * x.importance).toFixed(0)} %)`).join(', ')}.</div>}
      </div>
    </>
  )
}
