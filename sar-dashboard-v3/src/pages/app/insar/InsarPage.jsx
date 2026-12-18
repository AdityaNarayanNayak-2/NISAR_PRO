// /app/insar: interferometry on a laptop. Pick a workflow, pick files on this computer (or find
// and download them from NASA), run, read the report, open every output in the Viewer.
// Gateway: /insar/* (sar-gateway/src/insar.rs) -> nisar_hydro insar-* (hydro/gunw.rs, hydro/ifg.rs).
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Link, useSearchParams } from 'react-router-dom'
import Menu from '../ui/Menu'
import Icon from '../ui/Icon'
import { Connect } from '../form/CatalogSearch'
import { useAuth } from '../lib/earthdata'
import { gatewayBase } from '../lib/gateway'
import { fmtBytes } from '../lib/viewer'
import { formatArea, formatNumber } from '../lib/units'
import { insarApi, OLD_GATEWAY, WORKFLOWS, PRODUCT_NOTES, PLACES, day, daysBetween, trackLabel, groupByStack, fmtMB, statusText } from '../lib/insar'
import '../workspace.css'
import './insar.css'

const WF = Object.fromEntries(WORKFLOWS.map((w) => [w.id, w]))
const viewerHref = (path, layer) => `/app/viewer?file=${encodeURIComponent(path)}${layer ? `&layer=${encodeURIComponent(layer)}` : ''}`
const pairText = (g) => (g?.sec_date ? `${day(g.ref_date)} → ${day(g.sec_date)}` : day(g?.ref_date))
const pairDays = (g) => daysBetween(g?.ref_date, g?.sec_date)
const nameOf = (p = '') => p.split(/[\\/]/).pop()
const timeAgo = (t) => {
  if (!t) return ''
  const s = Date.now() / 1000 - t
  if (s < 60) return 'just now'
  if (s < 3600) return `${Math.round(s / 60)} min ago`
  if (s < 86400) return `${Math.round(s / 3600)} h ago`
  return new Date(t * 1000).toLocaleDateString('en-GB', { day: 'numeric', month: 'short' })
}

export default function InsarPage() {
  const [params, setParams] = useSearchParams()
  const wf = WF[params.get('w')] ? params.get('w') : 'deform'
  const setWf = (id) => setParams((p) => { const n = new URLSearchParams(p); n.set('w', id); n.delete('job'); return n }, { replace: true })
  const [online, setOnline] = useState(null)
  const [offMsg, setOffMsg] = useState(null)
  const [hydro, setHydro] = useState(true)
  const [files, setFiles] = useState([])
  const [jobs, setJobs] = useState([])
  const [dataTab, setDataTab] = useState('disk')
  const [sheet, setSheet] = useState(null) // mobile: 'flows' | 'data'
  const [forms, setForms] = useState({
    deform: { gunw: '', pol: '', min_coherence: 0.3, iono: true, refMode: 'auto', ref_lat: '', ref_lon: '', all_components: false },
    ifg: { reference: '', secondary: '', pol: 'HH', looks: '4x4', crop: false, s: '', w: '', n: '', e: '' },
    compare: { ifg_job: '', gunw: '', pol: '' },
  })
  const setForm = useCallback((id, patch) => setForms((f) => ({ ...f, [id]: { ...f[id], ...patch } })), [])
  const [submit, setSubmit] = useState({ busy: false, error: null })

  const loadFiles = useCallback(() => insarApi.files().then((d) => { setFiles(d.files || []); setHydro(d.hydro !== false); setOnline(true) }).catch((e) => { setOnline(false); setOffMsg(e.message) }), [])
  const loadJobs = useCallback(() => insarApi.jobs().then(setJobs).catch(() => {}), [])
  useEffect(() => { loadFiles(); loadJobs() }, [loadFiles, loadJobs])

  // The run shown in the middle: ?job=, else the newest run of this workflow.
  const jobParam = params.get('job')
  const shownId = jobParam || jobs.find((j) => j.workflow === wf)?.id || null
  const openJob = (j) => setParams((p) => { const n = new URLSearchParams(p); n.set('w', j.workflow); n.set('job', j.id); return n }, { replace: true })

  const run = async () => {
    const f = forms[wf]
    let body
    if (wf === 'deform') {
      body = { workflow: 'deform', gunw: f.gunw, iono: f.iono, min_coherence: Number(f.min_coherence), all_components: f.all_components }
      if (f.pol) body.pol = f.pol
      if (f.refMode === 'point') { body.ref_lat = Number(f.ref_lat); body.ref_lon = Number(f.ref_lon) }
    } else if (wf === 'ifg') {
      body = { workflow: 'ifg', reference: f.reference, secondary: f.secondary, pol: f.pol, looks: f.looks }
      if (f.crop) body.bbox = [f.s, f.w, f.n, f.e].map(Number)
    } else if (wf === 'compare') {
      body = { workflow: 'compare', ifg_job: f.ifg_job, gunw: f.gunw }
      if (f.pol) body.pol = f.pol
    } else return
    setSubmit({ busy: true, error: null })
    try {
      const j = await insarApi.start(body)
      setSubmit({ busy: false, error: null })
      setJobs((list) => [j, ...list])
      openJob(j)
      setSheet(null)
    } catch (e) { setSubmit({ busy: false, error: e.message }) }
  }

  // "Use" buttons in the data panel fill the forms.
  const use = (f, role) => {
    const p = f.granule?.product
    if (p === 'GUNW' && role === 'compare') { setForm('compare', { gunw: f.path }); setWf('compare') }
    else if (p === 'GUNW') { setForm('deform', { gunw: f.path }); setWf('deform') }
    else if (p === 'GSLC') { setForm('ifg', { [role === 'later' ? 'secondary' : 'reference']: f.path }); setWf('ifg') }
    setSheet(null)
  }

  const w = WF[wf]
  return (
    <div className="ws is" data-sheet={sheet || undefined}>
      <header className="ws-nav glass-pill is-nav">
        <Link to="/" className="wordmark"><span className="slashes">///</span> NISAR <span className="pro">Pro</span></Link>
        <Menu label="Module" className="module-pill" align="left"
          trigger={<>InSAR <Icon name="down" size={12} /></>}
          items={[
            { label: 'Flood · water change', href: '/app' },
            { label: 'Viewer · any NISAR file', href: '/app/viewer' },
            { label: 'InSAR · ground and ice motion', onClick: () => {} },
            { label: 'Infrastructure · dams and ice', href: '/app/infra' },
            '-',
            { label: 'Documentation', href: '/docs' },
          ]} />
        <span className="is-crumb">{w.letter} · {w.name}</span>
      </header>

      <aside className="is-col is-left glass" aria-label="Workflows and runs">
        <div className="is-sec">
          <div className="is-h">Workflows</div>
          <ul className="is-flows">
            {WORKFLOWS.map((x) => (
              <li key={x.id}>
                <button type="button" className={wf === x.id ? 'on' : ''} aria-current={wf === x.id ? 'page' : undefined} onClick={() => { setWf(x.id); setSheet(null) }}>
                  <span className="is-letter">{x.letter}</span>
                  <span className="is-fl"><b>{x.name}</b><small>{x.needs}</small></span>
                  {!x.ready && <span className="is-soon">Planned</span>}
                </button>
              </li>
            ))}
          </ul>
        </div>
        <div className="is-sec is-scroll">
          <div className="is-h">Runs <span className="is-count">{jobs.length || ''}</span></div>
          {!jobs.length && <p className="is-note">No runs yet. Results stay in <span className="mono">results/insar</span> on this computer.</p>}
          <ul className="is-runs">
            {jobs.map((j) => (
              <li key={j.id}>
                <button type="button" className={shownId === j.id ? 'on' : ''} onClick={() => { openJob(j); setSheet(null) }}>
                  <span className={`dot ${j.status === 'completed' ? 'ok' : j.status === 'failed' ? 'err' : j.status === 'running' ? 'warn' : ''}`} />
                  <span className="is-fl"><b>{WF[j.workflow]?.name || j.workflow}</b><small>{statusText[j.status] || j.status} · {timeAgo(j.created_at)}{j.seconds != null ? ` · ${j.seconds} s` : ''}</small></span>
                </button>
              </li>
            ))}
          </ul>
        </div>
      </aside>

      <main className="is-main" aria-label={w.name}>
        {online === false && (
          <div className="is-card is-warn-card">
            <b>{offMsg === OLD_GATEWAY ? 'NISAR Pro needs a restart.' : 'NISAR Pro is not running on this computer.'}</b>
            <p>{offMsg === OLD_GATEWAY ? OLD_GATEWAY : 'Start it, then reload this page. InSAR runs locally: files and results never leave this computer.'}</p>
          </div>
        )}
        {online && !hydro && (
          <div className="is-card is-warn-card"><b>nisar_hydro was not found.</b><p>It does the InSAR work. Build it with <span className="mono">cargo build --release --bin nisar_hydro</span> in <span className="mono">sar_science_processor</span>, or reinstall NISAR Pro.</p></div>
        )}

        <section className="is-intro">
          <div className="is-kicker">Workflow {w.letter}{w.ready ? '' : ' · planned'}</div>
          <h1>{w.name}</h1>
          <p className="is-lead">{w.what}</p>
          <p className="is-plus"><span>What this adds</span>{w.nasa}</p>
        </section>

        {wf === 'deform' && <DeformForm f={forms.deform} set={(p) => setForm('deform', p)} files={files} />}
        {wf === 'ifg' && <IfgForm f={forms.ifg} set={(p) => setForm('ifg', p)} files={files} />}
        {wf === 'compare' && <CompareForm f={forms.compare} set={(p) => setForm('compare', p)} files={files} jobs={jobs} />}
        {wf === 'view' && <ViewList files={files} />}
        {!w.ready && <Planned w={w} />}

        {['deform', 'ifg', 'compare'].includes(wf) && (
          <div className="is-run-row">
            <button type="button" className="btn btn-primary is-run" onClick={run} disabled={submit.busy || !ready(wf, forms[wf]) || !online}>
              <Icon name="play" size={14} />{submit.busy ? 'Starting…' : 'Run'}
            </button>
            <span className="is-note">{runHint(wf, forms[wf])}</span>
          </div>
        )}
        {submit.error && <div className="is-err" role="alert">{submit.error}</div>}

        {shownId && (wf === 'view' || w.ready) && <JobView key={shownId} id={shownId} onChange={() => { loadJobs(); loadFiles() }} onGone={() => { setParams((p) => { const n = new URLSearchParams(p); n.delete('job'); return n }, { replace: true }); loadJobs() }} />}
      </main>

      <aside className="is-col is-right glass" aria-label="Data">
        <div className="is-sec is-tabs-sec">
          <div className="is-seg" role="group" aria-label="Data source">
            <button type="button" aria-pressed={dataTab === 'disk'} onClick={() => setDataTab('disk')}>On this computer{files.length ? ` · ${files.length}` : ''}</button>
            <button type="button" aria-pressed={dataTab === 'find'} onClick={() => setDataTab('find')}>Find NISAR data</button>
          </div>
        </div>
        {dataTab === 'disk' ? <DiskList files={files} online={online} use={use} onFind={() => setDataTab('find')} /> : <FindData onDone={loadFiles} />}
      </aside>

      <div className="is-mob">
        <button type="button" className="is-chip" aria-pressed={sheet === 'flows'} onClick={() => setSheet(sheet === 'flows' ? null : 'flows')}>Workflows</button>
        <button type="button" className="is-chip" aria-pressed={sheet === 'data'} onClick={() => setSheet(sheet === 'data' ? null : 'data')}>Data</button>
      </div>
    </div>
  )
}

function ready(wf, f) {
  if (wf === 'deform') return !!f.gunw && (f.refMode === 'auto' || (f.ref_lat !== '' && f.ref_lon !== ''))
  if (wf === 'ifg') return !!f.reference && !!f.secondary && f.reference !== f.secondary && (!f.crop || [f.s, f.w, f.n, f.e].every((v) => v !== '' && Number.isFinite(Number(v))))
  if (wf === 'compare') return !!f.ifg_job && !!f.gunw
  return false
}
function runHint(wf, f) {
  if (wf === 'deform') return f.gunw ? 'Takes seconds: the GUNW layers are 80 m.' : 'Choose a GUNW file first.'
  if (wf === 'ifg') return !f.reference || !f.secondary ? 'Choose the earlier and the later GSLC.' : 'A full 22 GB pair takes minutes; memory stays flat (strips of 512 rows).'
  if (wf === 'compare') return !f.ifg_job ? 'Make an interferogram first (workflow B).' : !f.gunw ? 'Choose the GUNW of the same two dates.' : 'Takes seconds.'
  return ''
}

/* ───────────── forms ───────────── */

function FilePick({ label, value, onChange, options, empty, hint }) {
  return (
    <label className="is-field">
      <span>{label}</span>
      {options.length ? (
        <select className="input" value={value} onChange={(e) => onChange(e.target.value)}>
          <option value="">Choose…</option>
          {groupByStack(options).map((g) => (
            <optgroup key={g.key} label={`${trackLabel(g.granule)} · frame ${g.granule?.frame ?? '?'}`}>
              {g.items.map((f) => (
                <option key={f.path} value={f.path}>{pairText(f.granule)}{pairDays(f.granule) ? ` · ${pairDays(f.granule)} days` : ''} · {fmtBytes(f.size_bytes)}</option>
              ))}
            </optgroup>
          ))}
        </select>
      ) : <div className="is-empty-pick">{empty}</div>}
      {hint && <small>{hint}</small>}
    </label>
  )
}

function Pol({ value, onChange, auto = true }) {
  return (
    <label className="is-field is-field-sm">
      <span>Polarisation</span>
      <select className="input" value={value} onChange={(e) => onChange(e.target.value)}>
        {auto && <option value="">First in the file</option>}
        {['HH', 'HV', 'VV', 'VH'].map((p) => <option key={p} value={p}>{p}</option>)}
      </select>
    </label>
  )
}

function DeformForm({ f, set, files }) {
  const gunws = files.filter((x) => x.granule?.product === 'GUNW')
  return (
    <section className="is-card is-form">
      <FilePick label="NASA interferogram (GUNW)" value={f.gunw} onChange={(v) => set({ gunw: v })} options={gunws}
        empty={<>No GUNW on this computer yet. Use <b>Find NISAR data</b> on the right.</>} />
      <div className="is-row">
        <Pol value={f.pol} onChange={(v) => set({ pol: v })} />
        <label className="is-field">
          <span>Keep pixels with coherence ≥ <b>{Number(f.min_coherence).toFixed(2)}</b></span>
          <input type="range" min="0" max="0.9" step="0.05" value={f.min_coherence} onChange={(e) => set({ min_coherence: Number(e.target.value) })} />
          <small>Lower keeps more ground but more noise. 0.30 is the default.</small>
        </label>
      </div>
      <label className="is-check"><input type="checkbox" checked={f.iono} onChange={(e) => set({ iono: e.target.checked })} />
        <span>Subtract the ionosphere<small>Uses the ionosphere layer NASA puts in the GUNW. L-band needs this; switch off only to compare.</small></span></label>
      <div className="is-field">
        <span>Reference point (zero motion)</span>
        <div className="is-seg is-seg-inline" role="group" aria-label="Reference point">
          <button type="button" aria-pressed={f.refMode === 'auto'} onClick={() => set({ refMode: 'auto' })}>Automatic</button>
          <button type="button" aria-pressed={f.refMode === 'point'} onClick={() => set({ refMode: 'point' })}>My point</button>
        </div>
        {f.refMode === 'auto' ? <small>Most coherent 9 × 9 pixel window of the largest connected area. Motion is relative to it.</small> : (
          <div className="is-row is-row-tight">
            <input className="input mono" inputMode="decimal" placeholder="lat, e.g. 30.92" value={f.ref_lat} onChange={(e) => set({ ref_lat: e.target.value })} aria-label="Reference latitude" />
            <input className="input mono" inputMode="decimal" placeholder="lon, e.g. 79.08" value={f.ref_lon} onChange={(e) => set({ ref_lon: e.target.value })} aria-label="Reference longitude" />
          </div>
        )}
      </div>
      <label className="is-check"><input type="checkbox" checked={f.all_components} onChange={(e) => set({ all_components: e.target.checked })} />
        <span>Keep disconnected areas too<small>Off: only the area joined to the reference point. On: other areas get their own median removed, so they cannot be compared with each other.</small></span></label>
    </section>
  )
}

function IfgForm({ f, set, files }) {
  const gslc = files.filter((x) => x.granule?.product === 'GSLC')
  const ref = gslc.find((x) => x.path === f.reference)
  const same = (x) => !ref || (x.granule.track === ref.granule.track && x.granule.frame === ref.granule.frame && x.granule.direction === ref.granule.direction)
  const later = gslc.filter((x) => x.path !== f.reference && same(x) && (!ref || x.granule.ref_date > ref.granule.ref_date))
  const days = ref && f.secondary ? daysBetween(ref.granule.ref_date, gslc.find((x) => x.path === f.secondary)?.granule?.ref_date) : null
  return (
    <section className="is-card is-form">
      <div className="is-row">
        <FilePick label="Earlier date (GSLC)" value={f.reference} onChange={(v) => set({ reference: v, secondary: '' })} options={gslc}
          empty={<>No GSLC on this computer. Each is about 22 GB: <b>Find NISAR data</b>.</>} />
        <FilePick label="Later date, same track and frame" value={f.secondary} onChange={(v) => set({ secondary: v })} options={later}
          empty={ref ? 'No later GSLC of this track and frame.' : 'Choose the earlier date first.'} hint={days ? `${days} days apart` : null} />
      </div>
      <div className="is-row">
        <Pol value={f.pol} onChange={(v) => set({ pol: v })} auto={false} />
        <label className="is-field is-field-sm">
          <span>Looks (rows × columns)</span>
          <select className="input" value={f.looks} onChange={(e) => set({ looks: e.target.value })}>
            {['2x2', '4x4', '8x8', '4x8', '16x16'].map((l) => <option key={l} value={l}>{l.replace('x', ' × ')} pixels</option>)}
          </select>
        </label>
      </div>
      <label className="is-check"><input type="checkbox" checked={f.crop} onChange={(e) => set({ crop: e.target.checked })} />
        <span>Only an area<small>Faster and smaller. Box in degrees: south, west, north, east.</small></span></label>
      {f.crop && (
        <div className="is-row is-row-4">
          {[['s', 'south'], ['w', 'west'], ['n', 'north'], ['e', 'east']].map(([k, l]) => (
            <input key={k} className="input mono" inputMode="decimal" placeholder={l} aria-label={l} value={f[k]} onChange={(e) => set({ [k]: e.target.value })} />
          ))}
        </div>
      )}
      <p className="is-note">No filtering or unwrapping yet: you get wrapped phase and coherence. Unwrapping (Whirlwind, tiled) is the next step.</p>
    </section>
  )
}

function CompareForm({ f, set, files, jobs }) {
  const ifgs = jobs.filter((j) => j.workflow === 'ifg' && j.status === 'completed')
  const job = ifgs.find((j) => j.id === f.ifg_job)
  const dateOf = (p) => files.find((x) => x.path === p)?.granule?.ref_date || /_(\d{8})T\d{6}_/.exec(nameOf(p))?.[1]
  const want = job ? [dateOf(job.request.reference), dateOf(job.request.secondary)] : null
  const gunws = files.filter((x) => x.granule?.product === 'GUNW')
  const match = want ? gunws.filter((g) => g.granule.ref_date === want[0] && g.granule.sec_date === want[1]) : gunws
  return (
    <section className="is-card is-form">
      <label className="is-field">
        <span>Our interferogram (finished run of workflow B)</span>
        {ifgs.length ? (
          <select className="input" value={f.ifg_job} onChange={(e) => set({ ifg_job: e.target.value, gunw: '' })}>
            <option value="">Choose…</option>
            {ifgs.map((j) => <option key={j.id} value={j.id}>{day(dateOf(j.request.reference))} → {day(dateOf(j.request.secondary))} · {j.request.pol || 'HH'} · {j.request.looks || '4x4'} looks</option>)}
          </select>
        ) : <div className="is-empty-pick">No finished interferogram yet. Run workflow B first.</div>}
      </label>
      <FilePick label="NASA GUNW of the same two dates" value={f.gunw} onChange={(v) => set({ gunw: v })} options={match.length ? match : gunws}
        empty="No GUNW on this computer." hint={want && !match.length && gunws.length ? 'No GUNW with exactly these dates; the check needs the same pair.' : null} />
      <Pol value={f.pol} onChange={(v) => set({ pol: v })} />
    </section>
  )
}

function ViewList({ files }) {
  if (!files.length) return <section className="is-card"><p className="is-note">No NISAR InSAR files yet. Find and download some on the right, or open any file in the <Link to="/app/viewer" className="link">Viewer</Link>.</p></section>
  return (
    <section className="is-card">
      <ul className="is-list">
        {files.map((f) => (
          <li key={f.path}>
            <span className="is-ptag">{f.granule.product}</span>
            <span className="is-fl"><b>{pairText(f.granule)}</b><small>{trackLabel(f.granule)} · frame {f.granule.frame} · {fmtBytes(f.size_bytes)}</small></span>
            <Link className="btn btn-sm" to={viewerHref(f.path)}>Open in Viewer</Link>
          </li>
        ))}
      </ul>
    </section>
  )
}

function Planned({ w }) {
  return (
    <section className="is-card is-planned">
      <b>Not in this version.</b>
      <p>{w.name} is planned. It will need: {w.needs.toLowerCase()}. You can already download that data and look at it in workflow D.</p>
    </section>
  )
}

/* ───────────── run view ───────────── */

function JobView({ id, onChange, onGone }) {
  const [d, setD] = useState(null)
  const [error, setError] = useState(null)
  const status = d?.status
  useEffect(() => {
    let alive = true
    let timer
    const tick = () => insarApi.job(id).then((v) => {
      if (!alive) return
      setD(v); setError(null)
      if (v.status === 'running') timer = setTimeout(tick, 1500)
    }).catch((e) => { if (alive) setError(e.message) })
    tick()
    return () => { alive = false; clearTimeout(timer) }
  }, [id])
  const prev = useRef(status)
  useEffect(() => { if (status && status !== 'running' && prev.current !== status) onChange(); prev.current = status }, [status, onChange])

  if (error) return <div className="is-err">{error}</div>
  if (!d) return <section className="is-card is-result"><div className="skel" /><div className="skel" /></section>
  const r = d.report
  return (
    <section className="is-card is-result" aria-live="polite">
      <div className="is-res-head">
        <span className={`dot ${status === 'completed' ? 'ok' : status === 'failed' ? 'err' : status === 'running' ? 'warn' : ''}`} />
        <b>{statusText[status] || status}</b>
        <span className="is-muted">{WF[d.workflow]?.name} · {timeAgo(d.created_at)}{d.seconds != null ? ` · ${d.seconds} s` : ''}</span>
        <span className="grow" />
        {status === 'running'
          ? <button type="button" className="btn btn-sm" onClick={() => insarApi.cancel(id)}>Cancel</button>
          : <button type="button" className="btn btn-sm" onClick={async () => { await insarApi.remove(id); onGone() }} title="Delete this run and its files"><Icon name="trash" size={13} />Delete</button>}
      </div>
      <code className="is-cmd" title="The same command runs in a terminal">{d.command_line}</code>
      {d.error && <div className="is-err">{d.error}</div>}
      {status === 'running' && <pre className="is-log">{(d.log_tail || []).join('\n') || 'Starting…'}</pre>}

      {r && d.workflow === 'deform' && <DeformResult r={r} />}
      {r && d.workflow === 'ifg' && <IfgResult r={r} />}
      {d.compare && (d.workflow === 'compare' || d.workflow === 'ifg') && <CompareResult c={d.compare} />}
      {!!d.outputs?.length && status !== 'running' && <Outputs outputs={d.outputs} />}
      {status !== 'running' && status !== 'completed' && !!d.log_tail?.length && (
        <details className="is-details"><summary>Last lines of the log</summary><pre className="is-log">{d.log_tail.join('\n')}</pre></details>
      )}
    </section>
  )
}

function Fact({ k, v, sub }) {
  return <div className="is-fact"><dt>{k}</dt><dd>{v}{sub && <small>{sub}</small>}</dd></div>
}

function DeformResult({ r }) {
  const los = r.los_mm || {}
  const span = Math.max(Math.abs(los.p1 ?? 0), Math.abs(los.p99 ?? 0)) || 1
  const pos = (v) => `${50 + (50 * Math.max(-span, Math.min(span, v))) / span}%`
  const used = formatArea(r.area?.used_reference_component?.km2, r.area?.used_reference_component?.acres)
  const all = formatArea(r.area?.with_data?.km2, r.area?.with_data?.acres)
  const g = r.granule || {}
  const m = r.mask?.pixels || {}
  return (
    <div className="is-rep">
      <p className="is-wording">{r.wording}</p>
      <div className="is-los">
        <div className="is-los-h"><span>Line-of-sight change</span><span className="is-muted">{pairText(g)} · {r.pol}</span></div>
        <div className="is-los-bar" role="img" aria-label={`1st to 99th percentile ${fmtMm(los.p1)} to ${fmtMm(los.p99)}, median ${fmtMm(los.median)}`}>
          <i className="is-los-range" style={{ left: pos(los.p1), right: `calc(100% - ${pos(los.p99)})` }} />
          <i className="is-los-med" style={{ left: pos(los.median) }} />
        </div>
        <div className="is-los-ax"><span>{fmtMm(-span)} away</span><span>0</span><span>{fmtMm(span)} toward</span></div>
        <dl className="is-facts is-facts-3">
          <Fact k="Median" v={fmtMm(los.median)} />
          <Fact k="1st – 99th percentile" v={`${fmtMm(los.p1)} … ${fmtMm(los.p99)}`} />
          <Fact k="Min / max" v={`${fmtMm(los.min)} / ${fmtMm(los.max)}`} />
        </dl>
        <p className="is-small">{r.sign}</p>
      </div>
      <dl className="is-facts">
        <Fact k="Area used (joined to reference)" v={used.km2} sub={used.acres} />
        <Fact k="Area with data" v={all.km2} sub={all.acres} />
        <Fact k="Reference point" v={`${r.reference?.lat?.toFixed(4)}, ${r.reference?.lon?.toFixed(4)}`} sub={r.reference?.auto ? r.reference.rule : 'your point'} />
        <Fact k="Connected areas" v={`${r.components_total ?? '—'} (${(r.components || []).filter((c) => c.kept).length} used)`} />
        <Fact k="Pixels masked" v={formatNumber((m.low_coherence || 0) + (m.component_0 || 0) + (m.ionosphere || 0) + (m.invalid_data_mask || 0))}
          sub={`coherence ${formatNumber(m.low_coherence)} · unconnected ${formatNumber(m.component_0)} · ionosphere ${formatNumber(m.ionosphere)} · invalid ${formatNumber(m.invalid_data_mask)}`} />
        <Fact k="Wavelength" v={`${(r.wavelength_m * 100).toFixed(2)} cm`} sub={`from centerFrequency ${formatNumber(r.center_frequency_hz / 1e6, 2)} MHz`} />
      </dl>
      <div className="is-corr">
        <div className="is-h">Corrections</div>
        {Object.entries(r.corrections || {}).map(([k, v]) => (
          <div key={k} className={`is-corr-row ${/^subtracted|^applied/.test(v) ? 'on' : ''}`}>
            <span className="is-corr-k">{k.replace(/_/g, ' ')}</span><span>{v}</span>
          </div>
        ))}
      </div>
    </div>
  )
}
const fmtMm = (v) => (Number.isFinite(v) ? `${v.toFixed(1)} mm` : '—')

function IfgResult({ r }) {
  return (
    <div className="is-rep">
      <dl className="is-facts">
        <Fact k="Dates" v={`${day(r.granules?.[0]?.ref_date)} → ${day(r.granules?.[1]?.ref_date)}`} sub={`${r.days} days · ${r.pol}`} />
        <Fact k="Output grid" v={`${formatNumber(r.grid?.cols)} × ${formatNumber(r.grid?.rows)} px`} sub={`${r.grid?.dx} m · EPSG ${r.grid?.epsg} (input ${r.source_grid?.dx} m)`} />
        <Fact k="Looks" v={`${r.looks?.rows} × ${r.looks?.cols}`} sub={`cell kept if ≥ ${r.looks?.min_valid} of ${r.looks?.count} pixels are valid`} />
        <Fact k="Coherence" v={`median ${r.coherence?.median?.toFixed(2)}`} sub={`5th–95th percentile ${r.coherence?.p5?.toFixed(2)} – ${r.coherence?.p95?.toFixed(2)}`} />
        <Fact k="Later date shifted by" v={`${r.secondary_offset_px?.rows} rows, ${r.secondary_offset_px?.cols} cols`} sub="from the map coordinates of both files" />
        <Fact k="Valid cells" v={`${(100 * (r.valid_fraction ?? 0)).toFixed(1)}%`} sub={`${r.strips} strips of ${r.strip_rows} rows`} />
      </dl>
      <p className="is-small">{r.convention}</p>
      {(r.notes || []).map((n) => <p key={n} className="is-small">{n}</p>)}
    </div>
  )
}

function CompareResult({ c }) {
  const wp = c.wrapped_phase || {}
  const co = c.coherence || {}
  const h = wp.histogram_36_bins_from_minus_pi || []
  const max = Math.max(1, ...h)
  return (
    <div className="is-rep is-cmp">
      <div className="is-h">Against NASA’s GUNW</div>
      <p className="is-wording">{c.wording}</p>
      <div className="is-hist" role="img" aria-label={`Histogram of the phase difference, circular mean ${wp.circular_mean_rad} rad, circular standard deviation ${wp.circular_std_rad} rad`}>
        {h.map((v, i) => <i key={i} style={{ height: `${(100 * v) / max}%` }} title={`${(-Math.PI + (i + 0.5) * (Math.PI / 18)).toFixed(2)} rad: ${formatNumber(v)} px`} />)}
      </div>
      <div className="is-los-ax"><span>−π</span><span>phase difference (ours − NASA)</span><span>+π</span></div>
      <dl className="is-facts">
        <Fact k="Mean difference" v={`${wp.circular_mean_rad} rad`} sub="circular mean; 0 = same phase" />
        <Fact k="Spread" v={`${wp.circular_std_rad} rad`} sub={`circular std · R̄ ${wp.mean_resultant_length} · wrapped RMSE ${wp.wrapped_rmse_rad} rad`} />
        <Fact k="Coherence difference" v={`${co.bias > 0 ? '+' : ''}${co.bias}`} sub={`ours − NASA · RMSE ${co.rmse} · Pearson ${co.pearson ?? '—'}`} />
        <Fact k="Pixels compared" v={formatNumber(c.pixels?.phase_compared)} sub={`NASA coherence ≥ ${Number(c.pixels?.min_coherence).toFixed(2)} · grid shift ${c.offset_px?.rows}, ${c.offset_px?.cols} px`} />
      </dl>
    </div>
  )
}

const OUT_NOTES = {
  'los_mm.tif': 'Line-of-sight change, mm',
  'coherence.tif': 'Coherence 0–1',
  'mask.tif': '0 masked · 1 used · 2 other area · 255 no data',
  'ionosphere_mm.tif': 'Ionosphere that was removed, mm',
  'phase.tif': 'Wrapped phase, radians',
  'power_ref.tif': 'Earlier date power',
  'power_sec.tif': 'Later date power',
}

function Outputs({ outputs }) {
  const tifs = outputs.filter((o) => o.name.endsWith('.tif'))
  const other = outputs.filter((o) => !o.name.endsWith('.tif'))
  return (
    <div className="is-outs">
      <div className="is-h">Outputs <span className="is-count">GeoTIFF, float32, georeferenced</span></div>
      <ul className="is-list">
        {tifs.map((o) => (
          <li key={o.name}>
            <span className="is-fl"><b className="mono">{o.name}</b><small>{OUT_NOTES[o.name] || ''} · {fmtBytes(o.size_bytes)}</small></span>
            <Link className="btn btn-sm" to={viewerHref(o.path)}>View</Link>
            <a className="btn btn-sm" href={`${gatewayBase()}${o.url}`} download><Icon name="download" size={13} /></a>
          </li>
        ))}
      </ul>
      {!!other.length && <p className="is-small">{other.map((o, i) => <span key={o.name}>{i ? ' · ' : ''}<a className="link" href={`${gatewayBase()}${o.url}`} target="_blank" rel="noreferrer">{o.name}</a></span>)}</p>}
    </div>
  )
}

/* ───────────── data panel ───────────── */

function DiskList({ files, online, use, onFind }) {
  const groups = useMemo(() => groupByStack(files), [files])
  if (online === false) return <div className="is-sec"><p className="is-note">NISAR Pro is not running.</p></div>
  if (!files.length) return (
    <div className="is-sec">
      <p className="is-note">No NISAR InSAR files (GUNW, GOFF, GSLC…) in the data folders yet.</p>
      <button type="button" className="btn btn-block" onClick={onFind}><Icon name="search" size={14} />Find NISAR data</button>
    </div>
  )
  return (
    <div className="is-sec is-scroll">
      {groups.map((g) => (
        <div key={g.key} className="is-group">
          <div className="is-gname">{trackLabel(g.granule)} · frame {g.granule?.frame ?? '?'}</div>
          <ul className="is-list is-list-tight">
            {g.items.map((f) => {
              const p = f.granule.product
              return (
                <li key={f.path}>
                  <span className="is-ptag">{p}</span>
                  <span className="is-fl"><b>{pairText(f.granule)}</b><small>{pairDays(f.granule) ? `${pairDays(f.granule)} days · ` : ''}{fmtBytes(f.size_bytes)}</small></span>
                  <span className="is-acts">
                    {p === 'GUNW' && <button type="button" className="link" onClick={() => use(f)}>Use</button>}
                    {p === 'GSLC' && <><button type="button" className="link" onClick={() => use(f, 'earlier')}>Earlier</button><button type="button" className="link" onClick={() => use(f, 'later')}>Later</button></>}
                    <Link className="link" to={viewerHref(f.path)}>View</Link>
                  </span>
                </li>
              )
            })}
          </ul>
        </div>
      ))}
      <p className="is-note">Files in <span className="mono">sar-gateway/data</span> and the other data folders. Nothing is uploaded.</p>
    </div>
  )
}

const PRODUCTS = ['GUNW', 'GOFF', 'GSLC', 'RSLC']

function FindData({ onDone }) {
  const [auth, setAuth] = useAuth()
  const [q, setQ] = useState({ place: 'gangotri', lat: '30.92', lon: '79.08', products: ['GUNW', 'GOFF'], start: '', end: '' })
  const [s, setS] = useState({ status: 'idle', items: [], error: null })
  const [dl, setDl] = useState({}) // name -> {state: queued|downloading|done|error, ...}
  const es = useRef(null)
  const urls = useRef({})

  const search = async () => {
    setS({ status: 'loading', items: [], error: null })
    try {
      const d = await insarApi.catalog({ lat: Number(q.lat), lon: Number(q.lon), products: q.products, start: q.start, end: q.end })
      setS({ status: 'ok', items: d.items || [], error: null })
    } catch (e) { setS({ status: 'error', items: [], error: e.message }) }
  }
  const enqueue = (items) => {
    const fresh = items.filter((it) => !dl[it.name] || dl[it.name].state === 'error')
    for (const it of fresh) { urls.current[it.name] = it.url; queue.current.push(it.name) }
    setDl((d) => {
      const n = { ...d }
      for (const it of fresh) n[it.name] = { state: 'queued', total: it.size_mb * 1048576 }
      return n
    })
    startNext()
  }
  // One download at a time, in the order queued.
  const queue = useRef([])
  function startNext() {
    if (es.current) return
    const name = queue.current.shift()
    if (!name) return
    const src = new EventSource(`${gatewayBase()}/asf/download-stream?granule_id=${encodeURIComponent(name)}&url=${encodeURIComponent(urls.current[name])}`)
    es.current = src
    setDl((d) => ({ ...d, [name]: { ...d[name], state: 'downloading', progress: 0 } }))
    const end = (patch) => {
      src.close(); es.current = null
      setDl((d) => ({ ...d, [name]: d[name]?.state === 'done' ? d[name] : patch }))
      startNext()
    }
    src.onmessage = (ev) => {
      let m
      try { m = JSON.parse(ev.data) } catch { return }
      if (m.status === 'downloading') setDl((d) => ({ ...d, [name]: { ...d[name], progress: m.progress, done: m.downloaded_bytes, total: m.total_bytes || d[name].total, speed: m.speed_mbps } }))
      if (m.status === 'download_complete') { end({ state: 'done' }); onDone() }
      if (m.status === 'error') end({ state: 'error', error: m.message || m.error || 'Download failed' })
    }
    src.onerror = () => end({ state: 'error', error: 'Connection to NISAR Pro closed. The download may go on in the background; search again to see.' })
  }
  useEffect(() => () => es.current?.close(), [])

  const groups = useMemo(() => groupByStack(s.items), [s.items])
  const canDl = !!auth?.authenticated
  const queuedMB = Object.entries(dl).filter(([, v]) => v.state === 'queued' || v.state === 'downloading').reduce((a, [, v]) => a + (v.total || 0) / 1048576, 0)

  return (
    <div className="is-sec is-scroll is-find">
      <details className="is-token" open={auth && !auth.authenticated}>
        <summary><span className={`dot ${canDl ? 'ok' : 'warn'}`} />{canDl ? <>NASA Earthdata connected{auth.username ? <> as <b>{auth.username}</b></> : ''}</> : 'Connect NASA Earthdata to download'}</summary>
        <Connect auth={auth} setAuth={setAuth} />
      </details>

      <div className="is-field">
        <span>Place</span>
        <div className="is-chips">
          {PLACES.map((p) => <button key={p.id} type="button" className="chip sm" aria-pressed={q.place === p.id} onClick={() => setQ({ ...q, place: p.id, lat: String(p.lat), lon: String(p.lon) })}>{p.label}</button>)}
          <button type="button" className="chip sm" aria-pressed={q.place === 'custom'} onClick={() => setQ({ ...q, place: 'custom' })}>Other point</button>
        </div>
        <div className="is-row is-row-tight">
          <input className="input mono" inputMode="decimal" aria-label="Latitude" value={q.lat} onChange={(e) => setQ({ ...q, place: 'custom', lat: e.target.value })} />
          <input className="input mono" inputMode="decimal" aria-label="Longitude" value={q.lon} onChange={(e) => setQ({ ...q, place: 'custom', lon: e.target.value })} />
        </div>
      </div>
      <div className="is-field">
        <span>Products</span>
        <div className="is-chips">
          {PRODUCTS.map((p) => (
            <button key={p} type="button" className="chip sm" aria-pressed={q.products.includes(p)} title={PRODUCT_NOTES[p]}
              onClick={() => setQ({ ...q, products: q.products.includes(p) ? q.products.filter((x) => x !== p) : [...q.products, p] })}>{p}</button>
          ))}
        </div>
        <small>{q.products.map((p) => `${p}: ${PRODUCT_NOTES[p]}`).join(' ')}</small>
      </div>
      <div className="is-row is-row-tight">
        <label className="is-field"><span>From</span><input className="input" type="date" value={q.start} onChange={(e) => setQ({ ...q, start: e.target.value })} /></label>
        <label className="is-field"><span>To</span><input className="input" type="date" value={q.end} onChange={(e) => setQ({ ...q, end: e.target.value })} /></label>
      </div>
      <div className="is-chips">
        <button type="button" className="chip sm" aria-pressed={q.start === '2026-10-16' && q.end === '2026-12-15'} onClick={() => setQ({ ...q, start: '2026-10-16', end: '2026-12-15' })}>Winter 2026: 16 Oct – 15 Dec</button>
        {(q.start || q.end) && <button type="button" className="chip sm" onClick={() => setQ({ ...q, start: '', end: '' })}>Any date</button>}
      </div>
      <button type="button" className="btn btn-block" onClick={search} disabled={s.status === 'loading' || !q.products.length || !Number.isFinite(Number(q.lat)) || !Number.isFinite(Number(q.lon))}>
        <Icon name="search" size={14} />{s.status === 'loading' ? 'Searching ASF…' : 'Search'}
      </button>
      {s.status === 'error' && <div className="is-err">{s.error}</div>}
      {s.status === 'ok' && !s.items.length && <p className="is-note">Nothing found at this point for these products and dates.</p>}
      {queuedMB > 0 && <p className="is-note">Downloading one file at a time · {fmtMB(queuedMB)} left in the queue. The download goes on if you leave this page.</p>}

      {groups.map((g) => {
        const byProd = {}
        for (const it of g.items) (byProd[it.granule.product] ||= []).push(it)
        return (
          <div key={g.key} className="is-group">
            <div className="is-gname">{trackLabel(g.granule)} · frame {g.granule?.frame ?? '?'} <span className="is-count">{g.items.length}</span></div>
            <div className="is-bulk">
              {Object.entries(byProd).map(([p, list]) => {
                const todo = list.filter((x) => !x.on_disk && !dl[x.name])
                const mb = todo.reduce((a, x) => a + x.size_mb, 0)
                return todo.length ? (
                  <button key={p} type="button" className="btn btn-sm" disabled={!canDl} title={canDl ? '' : 'Connect NASA Earthdata first'} onClick={() => enqueue(todo)}>
                    <Icon name="download" size={13} />All {todo.length} {p} · {fmtMB(mb)}
                  </button>
                ) : null
              })}
            </div>
            <ul className="is-list is-list-tight">
              {g.items.map((it) => {
                const d = dl[it.name]
                return (
                  <li key={it.name}>
                    <span className="is-ptag">{it.granule.product}</span>
                    <span className="is-fl">
                      <b>{pairText(it.granule)}</b>
                      <small>{pairDays(it.granule) ? `${pairDays(it.granule)} days · ` : ''}{fmtMB(it.size_mb)}</small>
                      {d?.state === 'downloading' && <span className="is-bar"><i style={{ width: `${d.progress || 0}%` }} /><em>{d.done ? `${fmtBytes(d.done)} of ${fmtBytes(d.total)}` : 'Starting…'}{d.speed ? ` · ${d.speed.toFixed(1)} MB/s` : ''}</em></span>}
                      {d?.state === 'error' && <span className="is-err-sm">{d.error}</span>}
                    </span>
                    <span className="is-acts">
                      {it.on_disk || d?.state === 'done' ? <span className="is-have"><Icon name="check" size={13} />On disk</span>
                        : it.downloading_bytes != null && !d ? <span className="is-muted">Downloading · {fmtBytes(it.downloading_bytes)}</span>
                        : d?.state === 'queued' ? <span className="is-muted">Queued</span>
                        : d?.state === 'downloading' ? null
                        : <button type="button" className="btn btn-sm" disabled={!canDl} title={canDl ? `Download ${fmtMB(it.size_mb)}` : 'Connect NASA Earthdata first'} onClick={() => enqueue([it])}><Icon name="download" size={13} /></button>}
                    </span>
                  </li>
                )
              })}
            </ul>
          </div>
        )
      })}
      {s.status === 'ok' && <p className="is-note">Source: ASF search (Alaska Satellite Facility), no login. Files are saved in <span className="mono">sar-gateway/data</span>.</p>}
    </div>
  )
}
