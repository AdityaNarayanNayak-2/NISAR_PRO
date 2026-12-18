// /app/infra: Infrastructure monitoring. One place (dam, glacier or your own point), one NASA GUNW
// pair over it, two pipelines on the same file:
//   classical  nisar_hydro insar-deform --probe  -> line-of-sight change map + value at the place
//   quantum    nisar_hydro insar-qaoa --near     -> phase unwrapping of a 3 x 3 patch as a QUBO
// Gateway /insar/* (sar-gateway/src/insar.rs). Results stay in results/insar/<id>/ on this computer.
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Link, useSearchParams } from 'react-router-dom'
import Menu from '../ui/Menu'
import Icon from '../ui/Icon'
import { Connect } from '../form/CatalogSearch'
import { useAuth } from '../lib/earthdata'
import { gatewayBase } from '../lib/gateway'
import { fmtBytes } from '../lib/viewer'
import { formatArea } from '../lib/units'
import { insarApi, OLD_GATEWAY, day, daysBetween, trackLabel, groupByStack, fmtMB, statusText } from '../lib/insar'
import { warpHydroPng } from '../lib/hydroWarp'
import { ASSETS, loadMyAssets, saveMyAssets, losGradient, latestJob, losText, ANSWERS } from '../lib/infra'
import InfraMap from './InfraMap'
import '../workspace.css'
import './infra.css'

const pairText = (g) => (g?.sec_date ? `${day(g.ref_date)} → ${day(g.sec_date)}` : day(g?.ref_date))
const viewerHref = (path) => `/app/viewer?file=${encodeURIComponent(path)}`
const narrow = () => window.matchMedia('(max-width: 760px)').matches

export default function InfraPage() {
  const [params, setParams] = useSearchParams()
  const [mine, setMine] = useState(loadMyAssets)
  const assets = useMemo(() => [...ASSETS, ...mine], [mine])
  const sel = assets.find((a) => a.id === params.get('a')) || assets[0]
  const select = useCallback((id) => setParams((p) => { const n = new URLSearchParams(p); n.set('a', id); return n }, { replace: true }), [setParams])

  const [online, setOnline] = useState(null)
  const [offMsg, setOffMsg] = useState(null)
  const [hydro, setHydro] = useState(true)
  const [files, setFiles] = useState([])
  const [jobs, setJobs] = useState([])
  const loadFiles = useCallback(() => insarApi.files().then((d) => { setFiles(d.files || []); setHydro(d.hydro !== false); setOnline(true) }).catch((e) => { setOnline(false); setOffMsg(e.message) }), [])
  const loadJobs = useCallback(() => insarApi.jobs().then(setJobs).catch(() => {}), [])
  useEffect(() => { loadFiles(); loadJobs() }, [loadFiles, loadJobs])

  const [terrain, setTerrain] = useState(true)
  const [exag, setExag] = useState(1.5)
  const [losView, setLosView] = useState({ visible: true, opacity: 0.8 })
  const [open, setOpen] = useState(true) // mobile sheet
  const [mobile, setMobile] = useState(narrow)
  useEffect(() => {
    const mq = window.matchMedia('(max-width: 760px)')
    const on = () => setMobile(mq.matches)
    mq.addEventListener('change', on)
    return () => mq.removeEventListener('change', on)
  }, [])

  // GUNW chosen per place; default: the newest on disk that NASA lists for this point.
  const [chosen, setChosen] = useState({})
  const deformJob = latestJob(jobs, sel.id, 'deform')
  const quantumJob = latestJob(jobs, sel.id, 'quantum')
  const deform = useJob(deformJob?.id, loadJobs)
  const quantum = useJob(quantumJob?.id, loadJobs)

  // LOS picture on the map, re-gridded to Web Mercator in the browser.
  const [losMade, setLos] = useState(null)
  const losPng = deform?.status === 'completed' ? deform.outputs?.find((o) => o.name === 'los_mm.png') : null
  const grid = deform?.report?.map_grid
  useEffect(() => {
    let alive = true
    let made = null
    if (!losPng || !grid) return
    warpHydroPng(`${gatewayBase()}${losPng.url}`, grid).then((r) => { made = r.exact ? r.url : null; if (alive) setLos({ ...r, key: losPng.url }) }).catch(() => {})
    return () => { alive = false; if (made) URL.revokeObjectURL(made) }
  }, [losPng?.url, grid]) // eslint-disable-line react-hooks/exhaustive-deps

  const los = losMade && losMade.key === losPng?.url ? losMade : null
  const refPoint = deform?.report?.reference?.lat != null ? { lat: deform.report.reference.lat, lon: deform.report.reference.lon } : null
  const patch = quantum?.status === 'completed' ? quantum.quantum?.patch?.pixel_centres_latlon : null
  const padding = mobile ? { top: 90, bottom: open ? 360 : 150, left: 20, right: 20 } : { top: 80, bottom: 150, left: 470, right: 90 }

  const addPlace = (a) => { const next = [...mine, a]; setMine(next); saveMyAssets(next); select(a.id) }
  const removePlace = (id) => { const next = mine.filter((x) => x.id !== id); setMine(next); saveMyAssets(next); if (sel.id === id) select(ASSETS[0].id) }

  return (
    <div className="ws inf" data-open={open || undefined}>
      <InfraMap assets={assets} selected={sel.id} onSelect={select} terrain={terrain} exaggeration={exag}
        los={los ? { url: los.url, bbox: los.bbox, opacity: losView.opacity, visible: losView.visible } : null}
        patch={patch} refPoint={refPoint} padding={padding} />

      <header className="ws-nav glass-pill inf-nav">
        <Link to="/" className="wordmark"><span className="slashes">///</span> NISAR <span className="pro">Pro</span></Link>
        <Menu label="Module" className="module-pill" align="left"
          trigger={<>Infrastructure <Icon name="down" size={12} /></>}
          items={[
            { label: 'Flood · water change', href: '/app' },
            { label: 'Viewer · any NISAR file', href: '/app/viewer' },
            { label: 'InSAR · ground and ice motion', href: '/app/insar' },
            { label: 'Infrastructure · dams and ice', onClick: () => {} },
            '-',
            { label: 'Documentation', href: '/docs' },
          ]} />
      </header>

      <div className="inf-tools glass-pill" role="group" aria-label="Map view">
        <span className={`dot ${online ? 'ok' : online === false ? 'err' : ''}`} title={online ? 'NISAR Pro is running' : 'NISAR Pro is not running'} />
        <div className="seg" role="group" aria-label="2D or 3D">
          <button type="button" aria-pressed={!terrain} onClick={() => setTerrain(false)}>2D</button>
          <button type="button" aria-pressed={terrain} onClick={() => setTerrain(true)}>3D</button>
        </div>
        {terrain && (
          <div className="seg" role="group" aria-label="Terrain height">
            {[1, 1.5, 3].map((x) => <button key={x} type="button" aria-pressed={exag === x} onClick={() => setExag(x)}>×{x}</button>)}
          </div>
        )}
      </div>

      {los && losView.visible && <Legend report={deform.report} view={losView} setView={setLosView} />}

      <aside className="inf-dossier glass" aria-label={`${sel.name}: data and results`}>
        <button type="button" className="inf-grab" aria-expanded={open} onClick={() => setOpen(!open)}>
          <span />{open ? 'Hide details' : 'Show details'}
        </button>
        <div className="inf-head">
          <div className="inf-kind">{sel.kind}{sel.place ? ` · ${sel.place}` : ''}</div>
          <h1>{sel.name}</h1>
          <div className="inf-coord mono">{sel.lat.toFixed(4)}°, {sel.lon.toFixed(4)}°</div>
          <p className="inf-honest">One NASA pair shows how the ground moved between two passes, often 12 days apart. It is not a safety check of the structure.</p>
        </div>
        <div className="inf-body">
          {online === false && <div className="inf-warn">{offMsg === OLD_GATEWAY ? <><b>NISAR Pro needs a restart.</b> {OLD_GATEWAY}</> : <><b>NISAR Pro is not running on this computer.</b> Start it, then reload. Everything runs locally.</>}</div>}
          {online && !hydro && <div className="inf-warn"><b>nisar_hydro was not found.</b> It does this work; reinstall NISAR Pro or build it with cargo.</div>}
          <StepData asset={sel} files={files} chosen={chosen[sel.id]} setChosen={(p) => setChosen((c) => ({ ...c, [sel.id]: p }))} onDownloaded={loadFiles} />
          <StepClassical asset={sel} gunw={chosen[sel.id]} job={deform} online={online} onStart={loadJobs} los={los} losView={losView} setLosView={setLosView} />
          <StepQuantum asset={sel} gunw={chosen[sel.id]} job={quantum} online={online} onStart={loadJobs} />
        </div>
      </aside>

      <nav className="inf-rail" aria-label="Places">
        <ol>
          {assets.map((a, i) => (
            <li key={a.id}>
              <button type="button" className={a.id === sel.id ? 'on' : ''} aria-current={a.id === sel.id ? 'true' : undefined} onClick={() => { select(a.id); setOpen(true) }}>
                <span className="inf-num">{String(i + 1).padStart(2, '0')}</span>
                <b>{a.name}</b>
                <small>{a.kind}{a.place ? ` · ${a.place}` : ''}</small>
                <RailStatus jobs={jobs} id={a.id} />
              </button>
              {a.mine && <button type="button" className="inf-x" aria-label={`Remove ${a.name}`} onClick={() => removePlace(a.id)}><Icon name="close" size={12} /></button>}
            </li>
          ))}
          <li><AddPlace onAdd={addPlace} /></li>
        </ol>
      </nav>
    </div>
  )
}

function RailStatus({ jobs, id }) {
  const d = latestJob(jobs, id, 'deform'), q = latestJob(jobs, id, 'quantum')
  const t = (j) => (j ? (j.status === 'completed' ? 'done' : statusText[j.status]?.toLowerCase() || j.status) : '—')
  return <span className="inf-rs"><span>Motion {t(d)}</span><span>Quantum {t(q)}</span></span>
}

/** Poll one job while it runs; tell the page when it ends. */
function useJob(id, onEnd) {
  const [d, setD] = useState(null)
  const prev = useRef(null)
  useEffect(() => {
    if (!id) return
    let alive = true, timer
    const tick = () => insarApi.job(id).then((v) => {
      if (!alive) return
      setD(v)
      if (v.status === 'running') timer = setTimeout(tick, 1500)
      else if (prev.current === 'running') onEnd()
      prev.current = v.status
    }).catch(() => {})
    tick()
    return () => { alive = false; clearTimeout(timer) }
  }, [id, onEnd])
  return d && d.id === id ? d : null
}

function AddPlace({ onAdd }) {
  const [f, setF] = useState(null)
  if (!f) return <button type="button" className="inf-add" onClick={() => setF({ name: '', lat: '', lon: '' })}><Icon name="plus" size={14} /><b>Add a place</b><small>Bridge, dam, slope, glacier…</small></button>
  const ok = f.name.trim() && Math.abs(Number(f.lat)) <= 90 && Math.abs(Number(f.lon)) <= 180 && f.lat !== '' && f.lon !== ''
  return (
    <form className="inf-addform" onSubmit={(e) => { e.preventDefault(); if (ok) { onAdd({ id: `my-${Date.now().toString(36)}`, name: f.name.trim(), kind: 'My place', lat: Number(f.lat), lon: Number(f.lon), zoom: 13, mine: true }); setF(null) } }}>
      <input className="input" placeholder="Name" aria-label="Name" value={f.name} onChange={(e) => setF({ ...f, name: e.target.value })} autoFocus />
      <div className="inf-row">
        <input className="input mono" inputMode="decimal" placeholder="lat" aria-label="Latitude" value={f.lat} onChange={(e) => setF({ ...f, lat: e.target.value })} />
        <input className="input mono" inputMode="decimal" placeholder="lon" aria-label="Longitude" value={f.lon} onChange={(e) => setF({ ...f, lon: e.target.value })} />
      </div>
      <div className="inf-row">
        <button type="submit" className="btn btn-sm btn-primary" disabled={!ok}>Add</button>
        <button type="button" className="btn btn-sm" onClick={() => setF(null)}>Cancel</button>
      </div>
    </form>
  )
}

/* ───────────── step 1: data ───────────── */

const pieceLabel = (name) => {
  const m = /_CHUNK_([^.]+)\.h5$/i.exec(name || '')
  return m ? `piece ${m[1].replace(/_/g, ' ').toLowerCase().replace(/^./, (c) => c.toUpperCase())}` : 'piece'
}

function StepData({ asset, files, chosen, setChosen, onDownloaded }) {
  const [auth, setAuth] = useAuth()
  const [catRaw, setCat] = useState({ status: 'idle', items: [], error: null, for: null })
  const { dl, enqueue } = useDownloads(onDownloaded)
  useEffect(() => {
    let alive = true
    insarApi.catalog({ lat: asset.lat, lon: asset.lon, products: ['GUNW'] })
      .then((d) => alive && setCat({ status: 'ok', items: d.items || [], error: null, for: asset.id }))
      .catch((e) => alive && setCat({ status: 'error', items: [], error: e.message, for: asset.id }))
    return () => { alive = false }
  }, [asset.id, asset.lat, asset.lon])
  // A finished download reloads the file list (onDownloaded), which marks the pass as on this computer.
  const cat = catRaw.for === asset.id ? catRaw : { status: 'loading', items: [], error: null }

  const gunwOnDisk = files.filter((f) => f.granule?.product === 'GUNW')
  const pathOf = (name) => gunwOnDisk.find((f) => f.name.replace(/\.h5$/, '') === name)?.path
  const covering = cat.items.map((it) => ({ ...it, path: pathOf(it.name) }))
  const here = covering.filter((x) => x.path)
  // Small pieces cut from a NASA GUNW by scripts/insar_chunk (name ends _CHUNK_<label>.h5).
  const pieces = gunwOnDisk.filter((f) => /_CHUNK_/i.test(f.name))
  // Pick the newest pair already on disk when nothing is chosen, else a piece (works offline).
  const first = here[0]?.path ?? pieces[0]?.path
  useEffect(() => {
    if (!chosen && first) setChosen(first)
  }, [chosen, first]) // eslint-disable-line react-hooks/exhaustive-deps
  const other = gunwOnDisk.filter((f) => !/_CHUNK_/i.test(f.name) && !covering.some((c) => c.path === f.path))
  const canDl = !!auth?.authenticated
  const groups = groupByStack(covering)
  const mb = covering.length ? Math.min(...covering.map((x) => x.size_mb)) : null

  return (
    <section className="inf-step" aria-labelledby="st1">
      <div className="inf-step-h"><span className="inf-badge">1</span><h2 id="st1">NISAR passes over this place</h2></div>
      <p className="inf-p">NASA’s GUNW: an unwrapped interferogram between two passes, 80 m pixels{mb ? `, from ${fmtMB(mb)} each` : ''}.</p>
      {cat.status === 'loading' && <><div className="skel" /><div className="skel" /></>}
      {cat.status === 'error' && <div className="inf-warn">{cat.error}{gunwOnDisk.length ? ' Files on this computer are listed below.' : ''}</div>}
      {cat.status === 'ok' && !covering.length && <p className="inf-p">NASA lists no GUNW over this point yet.</p>}
      {!!pieces.length && (
        <div className="inf-group">
          <div className="inf-gname">Small pieces on this computer <span>{pieces.length}</span></div>
          <ul className="inf-list">
            {pieces.map((f) => (
              <li key={f.path} className={f.path === chosen ? 'on' : ''}>
                <label className="inf-radio"><input type="radio" name="gunw" checked={f.path === chosen} onChange={() => setChosen(f.path)} />
                  <span><b>{pairText(f.granule)} · {pieceLabel(f.name)}</b><small>{trackLabel(f.granule)} · cut from NASA’s GUNW, values unchanged · {fmtMB(f.size_bytes / 1e6)}</small></span></label>
              </li>
            ))}
          </ul>
        </div>
      )}
      {groups.slice(0, 3).map((g) => (
        <div key={g.key} className="inf-group">
          <div className="inf-gname">{trackLabel(g.granule)} · frame {g.granule?.frame ?? '?'} <span>{g.items.length}</span></div>
          <ul className="inf-list">
            {g.items.slice(0, 6).map((it) => {
              const d = dl[it.name]
              const days = daysBetween(it.granule.ref_date, it.granule.sec_date)
              return (
                <li key={it.name} className={it.path && it.path === chosen ? 'on' : ''}>
                  {it.path ? (
                    <label className="inf-radio"><input type="radio" name="gunw" checked={it.path === chosen} onChange={() => setChosen(it.path)} />
                      <span><b>{pairText(it.granule)}</b><small>{days ? `${days} days · ` : ''}on this computer</small></span></label>
                  ) : (
                    <span className="inf-radio off"><span><b>{pairText(it.granule)}</b><small>{days ? `${days} days · ` : ''}{fmtMB(it.size_mb)}</small>
                      {d?.state === 'downloading' && <span className="is-bar"><i style={{ width: `${d.progress || 0}%` }} /><em>{d.done ? `${fmtBytes(d.done)} of ${fmtBytes(d.total)}` : 'Starting…'}</em></span>}
                      {d?.state === 'error' && <span className="inf-err-sm">{d.error}</span>}</span></span>
                  )}
                  {!it.path && (d?.state === 'queued' ? <span className="inf-muted">Queued</span> : d?.state === 'downloading' ? null : d?.state === 'done' ? <span className="inf-muted">Saved</span> :
                    <button type="button" className="btn btn-sm" disabled={!canDl} title={canDl ? `Download ${fmtMB(it.size_mb)}` : 'Connect NASA Earthdata first'} onClick={() => enqueue([it])} aria-label={`Download ${pairText(it.granule)}`}><Icon name="download" size={13} /></button>)}
                </li>
              )
            })}
          </ul>
        </div>
      ))}
      {!!other.length && (
        <details className="inf-more"><summary>Other GUNW on this computer ({other.length})</summary>
          <p className="inf-p">Not listed by NASA for this point (or the search is offline): the run says if the place is outside the frame.</p>
          <ul className="inf-list">
            {other.map((f) => (
              <li key={f.path} className={f.path === chosen ? 'on' : ''}>
                <label className="inf-radio"><input type="radio" name="gunw" checked={f.path === chosen} onChange={() => setChosen(f.path)} />
                  <span><b>{pairText(f.granule)}</b><small>{trackLabel(f.granule)} · frame {f.granule?.frame}</small></span></label>
              </li>
            ))}
          </ul>
        </details>
      )}
      {covering.some((x) => !x.path) && (
        <details className="inf-more" open={auth && !auth.authenticated}>
          <summary><span className={`dot ${canDl ? 'ok' : 'warn'}`} />{canDl ? 'NASA Earthdata connected' : 'Connect NASA Earthdata to download'}</summary>
          <Connect auth={auth} setAuth={setAuth} />
        </details>
      )}
    </section>
  )
}

/** One download at a time through the gateway (same stream as the InSAR page). */
function useDownloads(onDone) {
  const [dl, setDl] = useState({})
  const es = useRef(null)
  const queue = useRef([])
  const urls = useRef({})
  function startNext() {
    if (es.current) return
    const name = queue.current.shift()
    if (!name) return
    const src = new EventSource(`${gatewayBase()}/asf/download-stream?granule_id=${encodeURIComponent(name)}&url=${encodeURIComponent(urls.current[name])}`)
    es.current = src
    setDl((d) => ({ ...d, [name]: { ...d[name], state: 'downloading', progress: 0 } }))
    const end = (patch) => { src.close(); es.current = null; setDl((d) => ({ ...d, [name]: d[name]?.state === 'done' ? d[name] : patch })); startNext() }
    src.onmessage = (ev) => {
      let m
      try { m = JSON.parse(ev.data) } catch { return }
      if (m.status === 'downloading') setDl((d) => ({ ...d, [name]: { ...d[name], progress: m.progress, done: m.downloaded_bytes, total: m.total_bytes || d[name]?.total } }))
      if (m.status === 'download_complete') { end({ state: 'done' }); onDone() }
      if (m.status === 'error') end({ state: 'error', error: m.message || m.error || 'Download failed' })
    }
    src.onerror = () => end({ state: 'error', error: 'Connection to NISAR Pro closed. The download may go on in the background.' })
  }
  useEffect(() => () => es.current?.close(), [])
  const enqueue = (items) => {
    for (const it of items) { urls.current[it.name] = it.url; queue.current.push(it.name) }
    setDl((d) => { const n = { ...d }; for (const it of items) n[it.name] = { state: 'queued', total: it.size_mb * 1048576 }; return n })
    startNext()
  }
  return { dl, enqueue }
}

/* ───────────── step 2: classical ───────────── */

function RunHead({ job }) {
  if (!job) return null
  const s = job.status
  return (
    <div className="inf-runhead">
      <span className={`dot ${s === 'completed' ? 'ok' : s === 'failed' ? 'err' : s === 'running' ? 'warn' : ''}`} />
      <span>{statusText[s] || s}{job.seconds != null ? ` · ${job.seconds} s` : ''}</span>
      <span className="grow" />
      {s === 'running' && <button type="button" className="btn btn-sm" onClick={() => insarApi.cancel(job.id)}>Cancel</button>}
    </div>
  )
}

function useStart(onStart) {
  const [st, setSt] = useState({ busy: false, error: null })
  const start = async (body) => {
    setSt({ busy: true, error: null })
    try { await insarApi.start(body); setSt({ busy: false, error: null }); onStart() } catch (e) { setSt({ busy: false, error: e.message }) }
  }
  return [st, start]
}

function StepClassical({ asset, gunw, job, online, onStart, los, losView, setLosView }) {
  const [st, start] = useStart(onStart)
  const r = job?.status === 'completed' ? job.report : null
  const sameFile = job && job.request?.gunw === gunw
  const pr = r?.probe
  const t = losText(pr?.los_mm_median)
  const area = r?.area?.with_data
  const a = area ? formatArea(area.km2, area.acres) : null
  const tif = job?.outputs?.find((o) => o.name === 'los_mm.tif')
  return (
    <section className="inf-step" aria-labelledby="st2">
      <div className="inf-step-h"><span className="inf-badge">2</span><h2 id="st2">Ground motion <em>classical</em></h2></div>
      <p className="inf-p">Line-of-sight change from the GUNW: ionosphere subtracted, low-coherence pixels masked, zero at a stated reference point.</p>
      <div className="inf-actions">
        <button type="button" className="btn btn-primary" disabled={!gunw || !online || st.busy || job?.status === 'running'}
          onClick={() => start({ workflow: 'deform', gunw, iono: true, min_coherence: 0.3, probe_lat: asset.lat, probe_lon: asset.lon, asset: asset.id })}>
          <Icon name="play" size={14} />{st.busy ? 'Starting…' : job && sameFile ? 'Run again' : 'Run'}
        </button>
        <span className="inf-muted">{gunw ? 'Seconds: the layers are 80 m.' : 'Choose a pass in step 1.'}</span>
      </div>
      {st.error && <div className="inf-warn" role="alert">{st.error}</div>}
      <RunHead job={job} />
      {job?.error && <div className="inf-warn">{job.error}</div>}
      {job?.status === 'running' && <pre className="inf-log">{(job.log_tail || []).join('\n') || 'Starting…'}</pre>}
      {r && (
        <div className="inf-result" aria-live="polite">
          <div className="inf-pair">{pairText(r.granule)} · {trackLabel(r.granule)} · {r.pol}</div>
          {/SYNTHETIC/i.test(r.input || '') && <div className="inf-warn"><b>Synthetic test file.</b> Made by scripts/insar_synthetic, not NISAR data.</div>}
          {/_CHUNK_/i.test(r.input || '') && <p className="inf-muted">A piece cut from NASA’s GUNW. Values are the same as the full file; the zero point is chosen inside the piece, so the numbers match the full file only with the same reference point.</p>}
          {pr?.inside ? (
            <div className="inf-hero">
              <div className="inf-hero-v">{t.value}</div>
              <div className="inf-hero-s">{t.dir} at {asset.name}<br /><small>Median of {pr.usable_pixels} of 9 pixels around the point (240 m), coherence {pr.coherence_mean ?? '—'}, {pr.km_from_reference} km from the reference point.</small></div>
            </div>
          ) : <div className="inf-warn">{asset.name} is outside this GUNW frame. Choose a pass that covers it.</div>}
          <dl className="inf-facts">
            <div><dt>{/_CHUNK_/i.test(r.input || '') ? 'Whole piece' : 'Whole frame'}, 5–95%</dt><dd>{r.los_mm?.p5?.toFixed(1)} to {r.los_mm?.p95?.toFixed(1)} mm</dd></div>
            <div><dt>Area with data</dt><dd>{a?.km2}<small>{a?.acres}</small></dd></div>
            <div><dt>Ionosphere</dt><dd>{r.corrections?.ionosphere?.split(' (')[0]}</dd></div>
            <div><dt>Troposphere, tides</dt><dd>not applied yet</dd></div>
          </dl>
          {los && (
            <div className="inf-maprow">
              <label className="inf-check"><input type="checkbox" checked={losView.visible} onChange={(e) => setLosView({ ...losView, visible: e.target.checked })} /> On the map</label>
              <input type="range" min="0.2" max="1" step="0.05" value={losView.opacity} onChange={(e) => setLosView({ ...losView, opacity: Number(e.target.value) })} aria-label="Map picture opacity" />
            </div>
          )}
          <div className="inf-links">
            {tif && <Link className="btn btn-sm" to={viewerHref(tif.path)}><Icon name="layers" size={13} />Open in Viewer</Link>}
            {tif && <a className="btn btn-sm" href={`${gatewayBase()}${tif.url}`} download><Icon name="download" size={13} />GeoTIFF</a>}
          </div>
          <p className="inf-fine">{r.wording} {r.sign && 'Positive = toward the satellite.'}</p>
        </div>
      )}
    </section>
  )
}

/* ───────────── step 3: quantum ───────────── */

function StepQuantum({ asset, gunw, job, online, onStart }) {
  const [st, start] = useStart(onStart)
  const [p, setP] = useState(3)
  const [coh, setCoh] = useState(0.6)
  const q = job?.status === 'completed' ? job.quantum : null
  return (
    <section className="inf-step" aria-labelledby="st3">
      <div className="inf-step-h"><span className="inf-badge">3</span><h2 id="st3">Quantum check <em>one 3 × 3 patch</em></h2></div>
      <p className="inf-p">Unwrapping asks how many whole phase cycles each pixel hides. For 9 pixels that is a 16-qubit problem: solved exactly, by simulated bifurcation and by QAOA, then compared with NASA.</p>
      <div className="inf-actions">
        <label className="inf-depth"><span>QAOA depth</span>
          <select className="input" value={p} onChange={(e) => setP(Number(e.target.value))}>
            {[1, 2, 3, 4, 5, 6].map((x) => <option key={x} value={x}>p = {x}</option>)}
          </select>
        </label>
        <label className="inf-depth"><span>Lowest coherence</span>
          <select className="input" value={coh} onChange={(e) => setCoh(Number(e.target.value))}>
            {[0.7, 0.6, 0.5, 0.4].map((x) => <option key={x} value={x}>{x}</option>)}
          </select>
        </label>
        <button type="button" className="btn btn-primary" disabled={!gunw || !online || st.busy || job?.status === 'running'}
          onClick={() => start({ workflow: 'quantum', gunw, q_size: 3, q_p: p, min_coherence: coh, ref_lat: asset.lat, ref_lon: asset.lon, asset: asset.id })}>
          <Icon name="play" size={14} />{st.busy ? 'Starting…' : 'Run'}
        </button>
        <span className="inf-muted">Depths 1 to 3 took 16 s on a 4-core PC. Coherence limit chosen by us: mountains and snow need 0.6 or lower.</span>
      </div>
      {st.error && <div className="inf-warn" role="alert">{st.error}</div>}
      <RunHead job={job} />
      {job?.error && <div className="inf-warn">{job.error}</div>}
      {job?.status === 'running' && <pre className="inf-log">{(job.log_tail || []).join('\n') || 'Starting…'}</pre>}
      {q && <QuantumResult q={q} asset={asset} job={job} />}
    </section>
  )
}

function QuantumResult({ q, asset, job }) {
  const pt = q.patch
  const s = pt.size
  const nasaK = q.answers.nasa.k
  const qasm = (name) => job.outputs?.find((o) => o.name === name)
  return (
    <div className="inf-result" aria-live="polite">
      {/SYNTHETIC/i.test(q.file || '') && <div className="inf-warn"><b>Synthetic test file.</b> Not NISAR data.</div>}
      <div className="inf-pair">{pt.qubits} qubits · {q.states.toLocaleString('en-US')} possible answers · patch {pt.km_from_asked_point != null ? `${pt.km_from_asked_point} km from ${asset.name}` : pt.how}</div>
      <div className="inf-qgrids">
        <figure>
          <PhaseGrid v={pt.wrapped_phase_rad} s={s} />
          <figcaption>Wrapped phase, rad</figcaption>
        </figure>
        <figure>
          <KGrid k={nasaK} s={s} />
          <figcaption>Cycles NASA found</figcaption>
        </figure>
      </div>
      <table className="inf-ans">
        <caption className="sr">Answers compared</caption>
        <thead><tr><th scope="col">Method</th><th scope="col">Cycles</th><th scope="col">Cost</th><th scope="col">Same as NASA</th></tr></thead>
        <tbody>
          {ANSWERS.map((a) => {
            const x = q.answers[a.key]
            return (
              <tr key={a.key}>
                <th scope="row"><b>{a.short}</b><small>{a.note}</small></th>
                <td><KGrid k={x.k} s={s} mini vs={nasaK} /></td>
                <td className="num">{x.cost.toFixed(2)}{x.is_least_squares_minimum ? <small>lowest</small> : null}</td>
                <td>{x.same_as_nasa ? <span className="inf-yes"><Icon name="check" size={13} />Yes</span> : <span className="inf-no">No</span>}</td>
              </tr>
            )
          })}
        </tbody>
      </table>
      <div className="inf-depths">
        <div className="inf-dh"><span>Depth</span><span>Chance of the exact answer</span><span>Circuit</span></div>
        {q.qaoa.depths.map((d) => (
          <div key={d.p} className="inf-dr">
            <span className="num">p = {d.p}</span>
            <span className="inf-bar" title={`${(d.prob_exact_minimum * 100).toFixed(2)} %`}><i style={{ width: `${Math.min(100, d.prob_exact_minimum * 100 / Math.max(...q.qaoa.depths.map((x) => x.prob_exact_minimum)) )}%` }} /><em>{(d.prob_exact_minimum * 100).toFixed(2)} %</em></span>
            {qasm(d.qasm) ? <a className="inf-dl" href={`${gatewayBase()}${qasm(d.qasm).url}`} download>.qasm</a> : <span />}
          </div>
        ))}
      </div>
      <p className="inf-fine">Out of 1,024 simulated shots at p = {q.qaoa.depths.at(-1)?.p}, {q.qaoa.shots_on_exact} gave the exact answer. Random guessing would hit it {(1024 / q.states).toFixed(3)} times in 1,024. Timing: exact {fmtS(q.timing_s.exact)}, simulated bifurcation {fmtS(q.timing_s.simulated_bifurcation)}, QAOA (all depths, simulated) {fmtS(q.timing_s.qaoa_all_depths)}.</p>
      <p className="inf-fine">{q.honest_note} The .qasm files (OpenQASM 2.0) run on IBM Quantum; results there will be noisier.</p>
    </div>
  )
}

const fmtS = (s) => (s < 0.001 ? `${(s * 1e6).toFixed(0)} µs` : s < 1 ? `${(s * 1000).toFixed(1)} ms` : `${s.toFixed(1)} s`)

function PhaseGrid({ v, s }) {
  return (
    <div className="inf-grid" style={{ gridTemplateColumns: `repeat(${s}, 1fr)` }}>
      {v.flat().map((x, i) => {
        // Phase as a dial: grey level by angle, the number printed.
        const t = (x + Math.PI) / (2 * Math.PI)
        return <span key={i} style={{ background: `rgba(255,255,255,${0.04 + 0.22 * t})` }}>{x.toFixed(2)}</span>
      })}
    </div>
  )
}

function KGrid({ k, s, mini, vs }) {
  const flat = k.flat()
  const rf = vs?.flat()
  return (
    <div className={`inf-grid inf-k${mini ? ' mini' : ''}`} style={{ gridTemplateColumns: `repeat(${s}, 1fr)` }} aria-label={`Cycles ${flat.join(', ')}`}>
      {flat.map((x, i) => <span key={i} data-k={x} className={rf && rf[i] !== x ? 'diff' : ''}>{x > 0 ? `+${x}` : x}</span>)}
    </div>
  )
}

function Legend({ report, view, setView }) {
  const lim = report?.png?.limit_mm
  return (
    <div className="inf-legend glass" role="img" aria-label={`Line-of-sight change, red away from the satellite down to minus ${lim} mm, blue toward it up to ${lim} mm`}>
      <div className="inf-lt">LOS change</div>
      <div className="inf-lbar"><i style={{ background: losGradient() }} /><span>+{lim}</span><span>0</span><span>−{lim}</span></div>
      <div className="inf-lu">mm</div>
      <div className="inf-lk"><span>blue toward</span><span>red away</span></div>
      <button type="button" className="icon-btn" aria-label="Hide the motion picture" onClick={() => setView({ ...view, visible: false })}><Icon name="close" size={12} /></button>
    </div>
  )
}
