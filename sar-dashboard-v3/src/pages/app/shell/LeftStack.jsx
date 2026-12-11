// Left bento stack: flood extent of the run in focus, system status, and the latest runs as rows.
// Every value comes from the gateway (or the demo manifest); nothing is made up.
import { useEffect, useMemo, useState } from 'react'
import { useRunStore } from '../stores/useRunStore'
import { gatewayBase, runStatus } from '../lib/gateway'
import { granuleTrackFrame } from '../lib/report'
import { periodsFor } from '../lib/regions'
import { runInfo } from '../lib/runInfo'
import { formatArea, formatNumber, formatShortDate } from '../lib/units'
import Icon from '../ui/Icon'
import RunSwitcher from './RunSwitcher'
import { methodById } from '../lib/methods'

function useAuth(mode) {
  const [auth, setAuth] = useState(null)
  useEffect(() => {
    if (mode !== 'local') return
    fetch(`${gatewayBase()}/asf/auth-status`).then((r) => r.json()).then(setAuth).catch(() => {})
  }, [mode])
  return auth
}

/** Flood extent per period on one frame and band, as a line. The run in focus is the white dot. */
function Spark({ periods, focusId }) {
  const pts = periods.filter((p) => p.gain)
  if (pts.length < 2) return null
  const W = 280, H = 56, P = 6
  const max = Math.max(...pts.map((p) => p.gain.km2)) || 1
  const x = (i) => P + (i / (pts.length - 1)) * (W - 2 * P)
  const y = (v) => H - P - (v / max) * (H - 2 * P - 10)
  const line = pts.map((p, i) => `${x(i)},${y(p.gain.km2)}`).join(' ')
  return (
    <svg className="spark" viewBox={`0 0 ${W} ${H}`} width="100%" role="img" aria-label="Flood extent per period on this frame">
      {[0.5, 1].map((f) => <line key={f} x1={P} x2={W - P} y1={y(max * f)} y2={y(max * f)} className="grid" />)}
      <line x1={P} x2={W - P} y1={H - P} y2={H - P} className="base" />
      <polyline points={line} className="ln" />
      {pts.map((p, i) => (
        <g key={p.id}>
          <circle cx={x(i)} cy={y(p.gain.km2)} r={p.id === focusId ? 4 : 2.5} className={p.id === focusId ? 'pt on' : 'pt'} />
          <title>{`${formatShortDate(p.from)} → ${formatShortDate(p.to)}: ${formatArea(p.gain.km2, p.gain.acres).km2}`}</title>
        </g>
      ))}
    </svg>
  )
}

/** The run in focus (open run, else the latest finished one): its flood extent, the change from
 *  the previous period on the same frame and band, and its water loss. All from run summaries. */
export function FloodCard() {
  const { runs, openId, setView, open } = useRunStore()
  const done = runs.filter((r) => runStatus(r).kind === 'completed')
  const focus = runs.find((r) => r.id === openId && runStatus(r).kind === 'completed') || done[0]
  if (!focus?.summary?.new_water) return null
  const periods = periodsFor(runs, focus)
  const i = periods.findIndex((p) => p.id === focus.id)
  const prev = i > 0 ? periods[i - 1] : null
  const nw = focus.summary.new_water
  const loss = focus.summary.water_loss
  const a = formatArea(nw.km2, nw.acres)
  const l = loss ? formatArea(loss.km2, loss.acres) : null
  const info = runInfo(focus)
  const d = prev?.gain ? nw.km2 - prev.gain.km2 : null
  return (
    <section className="bento" aria-label="Flood extent">
      <div className="kpi-head">
        <span>Flood extent{focus.id === openId ? '' : ', latest run'}</span>
        <button type="button" className="arrow-btn" aria-label="Open time series" title="Time series" onClick={() => { if (focus.id !== openId) open(focus.id); setView('timeseries') }}><Icon name="external" size={13} /></button>
      </div>
      <div className="kpi-v num">{a.km2.replace(' km²', '')}<span className="u">km²</span></div>
      <div className="kpi-ac num">{a.acres}</div>
      <div className="kpi-s">
        <span>{info.band}-band · {info.dates}</span>
        {d != null && (
          <span className="kpi-delta num" title={`Compared with ${formatShortDate(prev.from)} → ${formatShortDate(prev.to)} on this frame (${formatArea(prev.gain.km2, prev.gain.acres).km2}). Periods can differ in length. Computed.`}>
            {d >= 0 ? '▲' : '▼'} {formatArea(Math.abs(d), null).km2} vs previous
          </span>
        )}
      </div>
      <p className="kpi-note">Water detected by radar that was not there on the earlier pass. Not confirmed on the ground.</p>
      {l && (
        <div className="kpi-pair">
          <div className="tile"><span className="tile-l">Water loss</span><span className="tile-v num">{l.km2}</span><span className="tile-s num">{l.acres}</span></div>
          <div className="tile"><span className="tile-l">Areas</span><span className="tile-v num">{focus.summary.regions != null ? formatNumber(focus.summary.regions) : '—'}</span><span className="tile-s">connected flood areas</span></div>
        </div>
      )}
      <Spark periods={periods} focusId={focus.id} />
    </section>
  )
}

/** "NISAR L · S", "Sentinel-1 C", or both. C-band runs come from Sentinel-1, not NISAR. */
function sensorLabel(bands) {
  const nisar = bands.filter((b) => b === 'L' || b === 'S')
  const parts = []
  if (nisar.length) parts.push(`NISAR ${nisar.join(' · ')}`)
  if (bands.includes('C')) parts.push('Sentinel-1 C')
  return parts.join(' + ') || 'NISAR'
}

/** Version and updates (local app only). The gateway asks GitHub; the Windows app can download
 *  the new installer, which the launcher installs when NISAR Pro is closed or opened. */
function useUpdate(enabled) {
  const [u, setU] = useState(null)
  useEffect(() => {
    if (!enabled) return
    let off = false
    fetch(`${gatewayBase()}/update/check`).then((r) => (r.ok ? r.json() : null)).then((d) => { if (!off) setU(d) }).catch(() => {})
    return () => { off = true }
  }, [enabled])
  return [u, setU]
}

function UpdateRow({ u, setU }) {
  const [busy, setBusy] = useState(false)
  const [err, setErr] = useState(null)
  if (!u) return <dd>—</dd>
  const download = async () => {
    setBusy(true); setErr(null)
    try {
      const r = await fetch(`${gatewayBase()}/update/download`, { method: 'POST' })
      const d = await r.json().catch(() => ({}))
      if (!r.ok) throw new Error(d.error || `Error ${r.status}`)
      setU({ ...u, pending: d.pending })
    } catch (e) { setErr(e.message) } finally { setBusy(false) }
  }
  const cur = u.current === 'dev' ? 'dev build' : u.current
  if (u.pending) return <dd className="update-row">{cur} · <b>{u.pending} ready</b><span className="muted">Installs when you close NISAR Pro, then it opens again. Your results stay.</span></dd>
  if (!u.newer) return <dd>{cur}{u.latest && u.current !== 'dev' ? <span className="muted"> · up to date</span> : ''}</dd>
  return (
    <dd className="update-row">
      {cur} · <b>{u.latest} available</b>
      {u.can_install
        ? <button type="button" className="btn btn-sm" onClick={download} disabled={busy}>{busy ? 'Downloading…' : `Download update${u.setup_size ? ` (${Math.round(u.setup_size / 1e6)} MB)` : ''}`}</button>
        : <a className="link" href={u.notes_url || u.releases_url} target="_blank" rel="noreferrer">Get it</a>}
      {err && <span className="err-text">{err}</span>}
    </dd>
  )
}

function StatusCard() {
  const { mode, runs, scenes, config } = useRunStore()
  const auth = useAuth(mode)
  const [upd, setUpd] = useUpdate(mode === 'local' && !config.public_mode)
  const done = runs.filter((r) => runStatus(r).kind === 'completed')
  const running = runs.filter((r) => runStatus(r).kind === 'running').length
  const waiting = runs.filter((r) => runStatus(r).kind === 'queued').length
  const bands = [...new Set(done.map((r) => r.summary?.band).filter(Boolean))].sort()
  return (
    <section className="bento compact" aria-label="System status">
      <div className="bento-head">
        <h2>System status</h2>
        <span className="muted">{{ local: config.public_mode ? 'Public demo' : 'This computer', demo: 'Demo data', offline: 'Gateway offline', connecting: 'Connecting' }[mode]}</span>
      </div>
      <dl className="status-list">
        <dt>Sensor</dt><dd>{sensorLabel(bands)}</dd>
        <dt>Finished runs</dt><dd className="num">{formatNumber(done.length)}{running ? ` · ${running} running` : ''}{waiting ? ` · ${waiting} waiting` : ''}</dd>
        <dt>Scenes on disk</dt><dd className="num">{mode === 'local' ? (scenes ? formatNumber(scenes.length) : '—') : 'n/a'}</dd>
        <dt>Earthdata</dt><dd>{mode !== 'local' ? 'n/a' : !auth ? '—' : auth.authenticated ? 'Signed in' : 'Search only'}</dd>
        {mode === 'local' && !config.public_mode && <><dt>Version</dt><UpdateRow u={upd} setU={setUpd} /></>}
      </dl>
    </section>
  )
}

function RunCard({ run, on }) {
  const open = useRunStore((s) => s.open)
  const st = runStatus(run)
  const info = runInfo(run)
  const tf = granuleTrackFrame(run.summary?.active_id || run.request?.input_file)
  const nw = run.summary?.new_water
  const preset = run.summary?.crop_preset || run.request?.crop_preset
  const q = run.request || {}
  const pol = (q.polarization || '').toUpperCase()
  const custom = ['seed_threshold_db', 'growth_threshold_db', 'min_change_db', 'min_area_pixels', 'permanent_water_thresh_db'].some((k) => q[k] != null)
  return (
    <button type="button" className="run-card" aria-current={on || undefined} onClick={() => open(run.id)} title={run.id}>
      <span className="rc-top">
        <span className="badge sm">{info.band || '?'}</span>
        <span className="rc-arrow" aria-hidden="true"><Icon name="external" size={12} /></span>
      </span>
      <span className="rc-dates">{info.baselineDate && info.activeDate ? `${formatShortDate(info.baselineDate)} → ${formatShortDate(info.activeDate)}` : run.id}</span>
      <span className="rc-sub">{[tf && `T${tf.track} · F${tf.frame}`, preset && preset !== 'full' ? preset.replace('x', ' × ') : null, pol && pol !== 'HH' ? pol : null, q.method && q.method !== 'v1' ? methodById(q.method).short : null, custom ? 'custom thresholds' : null].filter(Boolean).join(' · ') || '—'}</span>
      <span className="rc-foot">
        {st.kind === 'completed' && nw ? <span className="num">{formatNumber(nw.km2, nw.km2 < 10 ? 2 : 0)} km²</span> : <span className="muted">{st.kind === 'failed' ? 'Failed' : st.kind === 'completed' ? '—' : st.kind === 'queued' ? (run.queue_position ? `In queue · ${run.queue_position === 1 ? 'next' : run.queue_position}` : 'Waiting') : 'Processing'}</span>}
        {st.kind === 'running' || st.kind === 'queued' ? <span className="spin" /> : <span className={`dot ${st.kind === 'completed' ? 'ok' : st.kind === 'failed' ? 'err' : ''}`} />}
      </span>
    </button>
  )
}

export function RunsCard() {
  const { runs, openId, loaded, mode, showForm } = useRunStore()
  const list = useMemo(() => {
    const sorted = [...runs].sort((a, b) => (b.created_at || 0) - (a.created_at || 0))
    const shown = sorted.slice(0, 4)
    const open = runs.find((r) => r.id === openId)
    if (open && !shown.includes(open)) shown[3] = open
    return shown
  }, [runs, openId])
  return (
    <section className="bento" aria-label="Runs">
      <div className="bento-head">
        <h2>Runs</h2>
        {runs.length > 0 && <RunSwitcher />}
      </div>
      {!loaded && <div className="skel" />}
      {loaded && !runs.length && (
        <div className="bento-empty">
          <p>No runs yet.</p>
          {mode === 'local' && <button type="button" className="btn btn-accent btn-sm" onClick={showForm}><Icon name="plus" size={13} />New run</button>}
        </div>
      )}
      {list.length > 0 && <div className="run-grid">{list.map((r) => <RunCard key={r.id} run={r} on={r.id === openId} />)}</div>}
    </section>
  )
}

export default function LeftStack({ onHide }) {
  // Machine facts belong to the home view; with a run open the stack is about that run.
  const runOpen = useRunStore((s) => !!s.openId)
  return (
    <div className="ws-left" data-panel="left">
      <FloodCard />
      {!runOpen && <StatusCard />}
      <RunsCard />
      <button type="button" className="hide-left" onClick={onHide}><Icon name="back" size={13} />Hide panel</button>
    </div>
  )
}
