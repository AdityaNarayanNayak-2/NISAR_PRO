// /app/viewer: open any NISAR HDF5 file on this computer and look at its pixels, from the whole
// scene down to one pixel, with the real values under the cursor. Export any view as PNG, JPEG or
// GeoTIFF at any level. Data: gateway /viewer/* -> nisar_hydro view-* (see hydro/view.rs).
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Link } from 'react-router-dom'
import Menu from '../ui/Menu'
import Icon from '../ui/Icon'
import TileView from './tileView'
import { api, CMAPS, cssGradient, fmtBytes, fmtNum, utmToLatLon } from '../lib/viewer'
import '../workspace.css'
import './viewer.css'

const MAX_EXPORT_PX = 64 * 1024 * 1024
const PARTS = ['power', 'abs', 'phase', 're', 'im']

function shortName(name = '') {
  return name.replace(/\.h5$/i, '').replace(/^NISAR_/, '').replace(/_\d{8}T\d{6}_\d{8}T\d{6}_.*/, '')
}
function prettyDate(d) {
  if (!d) return ''
  const s = String(d).replace(/-/g, '')
  if (!/^\d{8}$/.test(s)) return d
  const dt = new Date(`${s.slice(0, 4)}-${s.slice(4, 6)}-${s.slice(6, 8)}T00:00:00Z`)
  return dt.toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' })
}
function groupLayers(layers = []) {
  const g = new Map()
  for (const l of layers) {
    const m = l.path.match(/\/(frequency[AB])\//)
    const k = m ? `Frequency ${m[1].slice(-1)}` : l.path.split('/').slice(0, -1).pop() || 'Layers'
    if (!g.has(k)) g.set(k, [])
    g.get(k).push(l)
  }
  return [...g.entries()]
}
const isComplex = (dtype = '') => /compound|complex/i.test(dtype)

export default function ViewerPage() {
  const canvasRef = useRef(null)
  const viewRef = useRef(null)
  const [online, setOnline] = useState(null)
  const [files, setFiles] = useState([])
  const [file, setFile] = useState(null) // {path, name, ...}
  const [info, setInfo] = useState(null) // view-layers
  const [dataset, setDataset] = useState(null)
  const [part, setPart] = useState('power')
  const [meta, setMeta] = useState(null)
  const [busy, setBusy] = useState(null) // text
  const [error, setError] = useState(null)
  const [display, setDisplay] = useState({ db: true, lo: -25, hi: 0, cmap: 'grey' })
  const [readout, setReadout] = useState(null)
  const [vs, setVs] = useState({ level: 0, pending: 0, scale: 1, win: null })
  const [upload, setUpload] = useState(null)
  const [drag, setDrag] = useState(false)
  const [sheet, setSheet] = useState(null) // mobile: 'files' | 'display'
  const [exp, setExp] = useState({ scope: 'view', level: null, format: 'png', busy: false, results: [] })

  const refreshFiles = useCallback(() => api.files().then((d) => { setFiles(d.files || []); setOnline(true); return d.files || [] }).catch(() => setOnline(false)), [])

  // Canvas engine.
  useEffect(() => {
    const tv = new TileView(canvasRef.current, {
      onChange: () => setVs({ level: tv.level(), pending: tv.pending(), scale: tv.view.scale, win: tv.layer ? tv.window() : null }),
    })
    viewRef.current = tv
    return () => tv.destroy()
  }, [])

  // Prepare a layer (overview + statistics; the first time per layer takes a few seconds).
  const reqId = useRef(0)
  const prepare = useCallback(async (f, ds, p, layers) => {
    const id = ++reqId.current
    setDataset(ds); setPart(p); setError(null)
    const layer = layers?.find((l) => l.path === ds)
    const big = layer ? layer.rows * layer.cols > 4e6 : false
    setBusy(big ? `Preparing ${ds.split('/').pop()}: one pass over ${(layer.rows * layer.cols / 1e9).toFixed(2)} billion pixels, only the first time` : 'Preparing layer')
    try {
      const m = await api.prep(f.path, ds, p)
      if (id !== reqId.current) return
      setMeta(m)
      const d = { db: !!m.display?.db, lo: round(m.display?.lo ?? 0), hi: round(m.display?.hi ?? 1), cmap: m.display?.cmap || 'grey' }
      setDisplay(d)
      viewRef.current?.setLayer({ ...m, file: f.path, dataset: ds, part: p, tileUrl: api.tileUrl }, d)
      setExp((x) => ({ ...x, level: null, results: [] }))
    } catch (e) { if (id === reqId.current) setError(e.message) } finally { if (id === reqId.current) setBusy(null) }
  }, [])

  const openFile = useCallback(async (f) => {
    setFile(f); setInfo(null); setMeta(null); setDataset(null); setError(null); setSheet(null)
    setBusy('Reading the file structure')
    try {
      const d = await api.layers(f.path)
      setInfo(d)
      const def = d.default || d.layers?.[0]?.path
      setBusy(null)
      if (def) prepare(f, def, 'power', d.layers)
      else setError('No 2-D layers found in this file.')
    } catch (e) { setError(e.message); setBusy(null) }
  }, [prepare])

  // Load the list; ?file=<path or name part>&layer=<name> opens a file straight away (bookmarks, links).
  useEffect(() => {
    refreshFiles().then((list) => {
      const q = new URLSearchParams(window.location.search)
      const want = q.get('file')
      if (!want || !list?.length) return
      const hit = list.find((f) => f.path === want) || list.find((f) => f.name.includes(want))
      if (!hit) return
      setFile(hit)
      api.layers(hit.path).then((d) => {
        setInfo(d)
        const lw = q.get('layer')
        const ds = (lw && d.layers.find((l) => l.path === lw || l.name === lw)?.path) || d.default || d.layers?.[0]?.path
        if (!ds) return
        prepare(hit, ds, q.get('part') || 'power', d.layers).then(() => {
          // &r=&c=&z= : centre row/col and screen px per data px
          const r = Number(q.get('r')), c = Number(q.get('c')), z = Number(q.get('z'))
          const tv = viewRef.current
          if (tv?.layer && r && c && z) { tv.view = { cx: c, cy: r, scale: z }; tv.draw() }
        })
      }).catch((e) => setError(e.message))
    })
  }, [refreshFiles, prepare])

  useEffect(() => { viewRef.current?.setDisplay(display) }, [display])

  // Pointer, wheel, keys.
  useEffect(() => {
    const c = canvasRef.current
    const pts = new Map()
    let last = null
    let pinch = null
    const pos = (e) => { const r = c.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top] }
    const down = (e) => { c.setPointerCapture(e.pointerId); pts.set(e.pointerId, pos(e)); last = pos(e); if (pts.size === 2) { const [a, b] = [...pts.values()]; pinch = Math.hypot(a[0] - b[0], a[1] - b[1]) } }
    const move = (e) => {
      const p = pos(e)
      const tv = viewRef.current
      if (pts.has(e.pointerId)) {
        pts.set(e.pointerId, p)
        if (pts.size === 2 && pinch) {
          const [a, b] = [...pts.values()]
          const d = Math.hypot(a[0] - b[0], a[1] - b[1])
          tv.zoomAt(d / pinch, (a[0] + b[0]) / 2, (a[1] + b[1]) / 2)
          pinch = d
        } else if (pts.size === 1 && last) {
          tv.pan(p[0] - last[0], p[1] - last[1])
        }
        last = p
      }
      setReadout(tv.sample(p[0], p[1]))
    }
    const up = (e) => { pts.delete(e.pointerId); if (pts.size < 2) pinch = null; last = pts.size ? [...pts.values()][0] : null }
    const wheel = (e) => { e.preventDefault(); const [x, y] = pos(e); viewRef.current.zoomAt(Math.pow(1.0018, -e.deltaY * (e.deltaMode === 1 ? 30 : 1)), x, y) }
    const dbl = (e) => { const [x, y] = pos(e); viewRef.current.zoomAt(2, x, y) }
    const leave = () => setReadout(null)
    c.addEventListener('pointerdown', down)
    c.addEventListener('pointermove', move)
    c.addEventListener('pointerup', up)
    c.addEventListener('pointercancel', up)
    c.addEventListener('pointerleave', leave)
    c.addEventListener('wheel', wheel, { passive: false })
    c.addEventListener('dblclick', dbl)
    const key = (e) => {
      if (/input|select|textarea/i.test(e.target.tagName)) return
      const tv = viewRef.current
      const k = e.key
      if (k === '+' || k === '=') tv.zoomAt(1.6)
      else if (k === '-' || k === '_') tv.zoomAt(1 / 1.6)
      else if (k === '0') tv.fit()
      else if (k === '1') tv.setScale(1 / (window.devicePixelRatio || 1))
      else if (k === 'ArrowLeft') tv.pan(120, 0)
      else if (k === 'ArrowRight') tv.pan(-120, 0)
      else if (k === 'ArrowUp') tv.pan(0, 120)
      else if (k === 'ArrowDown') tv.pan(0, -120)
      else return
      e.preventDefault()
    }
    window.addEventListener('keydown', key)
    return () => {
      c.removeEventListener('pointerdown', down); c.removeEventListener('pointermove', move); c.removeEventListener('pointerup', up)
      c.removeEventListener('pointercancel', up); c.removeEventListener('pointerleave', leave); c.removeEventListener('wheel', wheel); c.removeEventListener('dblclick', dbl)
      window.removeEventListener('keydown', key)
    }
  }, [])

  const doUpload = async (f) => {
    if (!f) return
    if (!/\.(h5|he5|hdf5)$/i.test(f.name)) { setError('Pick a NISAR HDF5 file (.h5).'); return }
    setUpload({ name: f.name, p: 0 })
    setError(null)
    try {
      const r = await api.upload(f, (p) => setUpload({ name: f.name, p }))
      const list = await refreshFiles()
      const hit = (list || []).find((x) => x.path === r.path) || { path: r.path, name: r.name }
      setUpload(null)
      openFile(hit)
    } catch (e) { setUpload(null); setError(e.message) }
  }

  const level = meta ? vs.level : 0
  const factor = 2 ** level
  const pxM = meta?.grid?.dx
  const grouped = useMemo(() => groupLayers(info?.layers), [info])
  const layerInfo = info?.layers?.find((l) => l.path === dataset)
  const complex = isComplex(layerInfo?.dtype) || meta?.complex

  // Export sizes per level for the chosen scope.
  const win = meta ? (exp.scope === 'view' ? vs.win : [0, meta.rows, 0, meta.cols]) : null
  const sizes = meta && win ? Array.from({ length: meta.max_level + 1 }, (_, L) => {
    const f = 2 ** L
    const w = Math.ceil((win[3] - win[2]) / f), h = Math.ceil((win[1] - win[0]) / f)
    return { L, w, h, ok: w > 0 && h > 0 && w * h <= MAX_EXPORT_PX }
  }) : []
  const expLevel = exp.level ?? (sizes.find((s) => s.L >= level && s.ok)?.L ?? sizes.find((s) => s.ok)?.L ?? 0)

  const runExport = async () => {
    if (!meta) return
    setExp((x) => ({ ...x, busy: true }))
    setError(null)
    try {
      const r = await api.exportImage({
        file: file.path, dataset, part, level: expLevel, window: exp.scope === 'view' ? viewRef.current.window() : null,
        format: exp.format, db: display.db, lo: display.lo, hi: display.hi, cmap: display.cmap,
      })
      setExp((x) => ({ ...x, busy: false, results: [r, ...x.results].slice(0, 4) }))
    } catch (e) { setExp((x) => ({ ...x, busy: false })); setError(e.message) }
  }

  const latlon = readout && meta?.grid ? utmToLatLon(meta.grid.x_ul + (readout.col + 0.5) * meta.grid.dx, meta.grid.y_ul - (readout.row + 0.5) * meta.grid.dy, meta.grid.epsg) : null
  const rv = readout?.value
  const scaleText = !meta ? '' : level === 0
    ? (vs.scale * (window.devicePixelRatio || 1) >= 1 ? `Native pixels${pxM ? ` · ${fmtNum(pxM)} m` : ''}` : 'Native pixels')
    : `Level ${level} · 1 px = mean of ${factor}×${factor}${pxM ? ` (${fmtNum(pxM * factor)} m)` : ''}`

  return (
    <div className="ws vw" data-sheet={sheet || undefined}
      onDragOver={(e) => { e.preventDefault(); setDrag(true) }} onDragLeave={(e) => { if (e.currentTarget === e.target) setDrag(false) }}
      onDrop={(e) => { e.preventDefault(); setDrag(false); doUpload(e.dataTransfer.files?.[0]) }}>
      <canvas ref={canvasRef} className="vw-canvas" aria-label="NISAR layer, drag to pan, scroll to zoom" />

      <header className="ws-nav glass-pill vw-nav">
        <Link to="/" className="wordmark"><span className="slashes">///</span> NISAR <span className="pro">Pro</span></Link>
        <Menu label="Module" className="module-pill vw-module" align="left"
          trigger={<>Viewer <Icon name="down" size={12} /></>}
          items={[
            { label: 'Flood · water change', href: '/app' },
            { label: 'Viewer · any NISAR file', onClick: () => {} },
            { label: 'InSAR · ground and ice motion', href: '/app/insar' },
            { label: 'Infrastructure · dams and ice', href: '/app/infra' },
            '-',
            { label: 'Documentation', href: '/docs' },
          ]} />
        {file && <span className="vw-crumb" title={file.name}>{shortName(file.name)}{meta ? <> · <b>{meta.name}</b></> : null}</span>}
      </header>

      {/* Files and layers */}
      <aside className="vw-panel vw-left glass" aria-label="Files and layers">
        <div className="vw-sec">
          <div className="vw-h">Open a NISAR file</div>
          <label className={`vw-drop${drag ? ' on' : ''}`}>
            <input type="file" accept=".h5,.he5,.hdf5" onChange={(e) => doUpload(e.target.files?.[0])} hidden />
            <Icon name="plus" size={16} />
            <span><b>Upload .h5</b> or drop it anywhere</span>
            <small>GCOV, GSLC, RSLC, GUNW and other products. Copied into NISAR Pro's data folder.</small>
          </label>
          {upload && (
            <div className="vw-progress" role="progressbar" aria-valuenow={Math.round(upload.p * 100)}>
              <div style={{ width: `${upload.p * 100}%` }} /><span>{upload.name.slice(0, 34)} · {Math.round(upload.p * 100)}%</span>
            </div>
          )}
        </div>
        <div className="vw-sec vw-scroll">
          <div className="vw-h">On this computer <span className="vw-count">{files.length || ''}</span></div>
          {online === false && <p className="vw-note">NISAR Pro is not running on this computer. Start it, then reload. The viewer reads files locally; nothing is uploaded to the internet.</p>}
          {online && !files.length && <p className="vw-note">No .h5 files in the data folders yet. Upload one, or download from the NASA catalog in the Flood module (Processing).</p>}
          <ul className="vw-files">
            {files.map((f) => (
              <li key={f.path}>
                <button type="button" className={file?.path === f.path ? 'on' : ''} onClick={() => openFile(f)} title={f.path}>
                  <span className="vw-tag">{f.band || '—'}</span>
                  <span className="vw-fname"><b>{f.product || 'HDF5'}</b> {prettyDate(f.date)}<small>{shortName(f.name)} · {fmtBytes(f.size_bytes)}</small></span>
                </button>
              </li>
            ))}
          </ul>
          {info && (
            <>
              <div className="vw-h vw-h2">Layers <span className="vw-count">{info.layers?.length}</span></div>
              {grouped.map(([g, ls]) => (
                <div key={g} className="vw-group">
                  <div className="vw-gname">{g}</div>
                  {ls.map((l) => (
                    <button key={l.path} type="button" className={`vw-layer${dataset === l.path ? ' on' : ''}`} onClick={() => prepare(file, l.path, 'power', info.layers)} title={l.path}>
                      <span>{l.name}</span><small>{l.cols.toLocaleString()}×{l.rows.toLocaleString()} · {l.dtype}</small>
                    </button>
                  ))}
                </div>
              ))}
            </>
          )}
        </div>
      </aside>

      {/* Display and export */}
      {meta && (
        <aside className="vw-panel vw-right glass" aria-label="Display and export">
          <div className="vw-sec">
            <div className="vw-h">{meta.name} <span className="vw-count">{info?.instrument} {info?.product}</span></div>
            <dl className="vw-facts">
              <div><dt>Date</dt><dd>{prettyDate(meta.date)}</dd></div>
              <div><dt>Size</dt><dd>{meta.cols.toLocaleString()} × {meta.rows.toLocaleString()} px</dd></div>
              <div><dt>Values</dt><dd>{meta.elem}{meta.complex ? ` → ${part}` : ''}</dd></div>
              <div><dt>Grid</dt><dd>{meta.grid ? `EPSG:${meta.grid.epsg} · ${fmtNum(meta.grid.dx)} m` : 'radar geometry'}</dd></div>
              <div><dt>Valid</dt><dd>{Math.round((meta.valid_fraction || 0) * 100)}% of pixels</dd></div>
            </dl>
          </div>
          <div className="vw-sec">
            <div className="vw-h">Display</div>
            {complex && (
              <div className="vw-seg vw-parts" role="group" aria-label="Complex part">
                {PARTS.map((p) => <button key={p} type="button" aria-pressed={part === p} onClick={() => prepare(file, dataset, p, info?.layers)}>{p}</button>)}
              </div>
            )}
            <label className="vw-switch">
              <input type="checkbox" checked={display.db} onChange={(e) => {
                const db = e.target.checked
                const s = meta.stats || {}
                setDisplay((d) => db
                  ? { ...d, db, lo: round(Math.max(s.db_p2 ?? -30, (s.db_p98 ?? 0) - 35)), hi: round(s.db_p98 ?? 0) }
                  : { ...d, db, lo: round(s.p2 ?? 0), hi: round(s.p98 ?? 1) })
              }} />
              <span>Show in dB <small>10·log10, for backscatter power</small></span>
            </label>
            <Stretch display={display} setDisplay={setDisplay} meta={meta} />
            <div className="vw-cmaps" role="radiogroup" aria-label="Colour map">
              {Object.entries(CMAPS).map(([k, c]) => (
                <button key={k} type="button" role="radio" aria-checked={display.cmap === k} onClick={() => setDisplay((d) => ({ ...d, cmap: k }))}>
                  <i style={{ background: cssGradient(k) }} /><span>{c.label}</span>
                </button>
              ))}
            </div>
          </div>
          <div className="vw-sec">
            <div className="vw-h">Export</div>
            <div className="vw-seg" role="group" aria-label="Area">
              <button type="button" aria-pressed={exp.scope === 'view'} onClick={() => setExp((x) => ({ ...x, scope: 'view', level: null }))}>This view</button>
              <button type="button" aria-pressed={exp.scope === 'all'} onClick={() => setExp((x) => ({ ...x, scope: 'all', level: null }))}>Whole layer</button>
            </div>
            <div className="vw-levels" role="radiogroup" aria-label="Level">
              {sizes.map((s) => (
                <button key={s.L} type="button" role="radio" aria-checked={expLevel === s.L} disabled={!s.ok} onClick={() => setExp((x) => ({ ...x, level: s.L }))}
                  title={s.ok ? '' : 'Too big for one file (64 Mpx). Zoom in or pick a coarser level.'}>
                  <b>{s.L === 0 ? 'Native' : `L${s.L}`}{pxM ? <em> {fmtNum(pxM * 2 ** s.L)} m</em> : null}</b><small>{kpx(s.w)} × {kpx(s.h)} px</small>
                </button>
              ))}
            </div>
            <div className="vw-seg" role="group" aria-label="Format">
              {[['png', 'PNG'], ['jpg', 'JPEG'], ['tif', 'GeoTIFF']].map(([k, l]) => (
                <button key={k} type="button" aria-pressed={exp.format === k} onClick={() => setExp((x) => ({ ...x, format: k }))}>{l}</button>
              ))}
            </div>
            <p className="vw-note">{exp.format === 'tif'
              ? `Float32 values${display.db ? ' in dB' : ''}${meta.grid ? `, georeferenced (EPSG:${meta.grid.epsg})` : ''}. Opens in QGIS.`
              : `Picture with the current stretch and colours${meta.grid ? ', plus a world file for GIS' : ''}.`}</p>
            <button type="button" className="btn btn-primary vw-go" disabled={exp.busy || !sizes[expLevel]?.ok} onClick={runExport}>
              {exp.busy ? 'Exporting…' : `Export ${exp.format === 'tif' ? 'GeoTIFF' : exp.format.toUpperCase()}`}
            </button>
            {exp.results.map((r) => (
              <a key={r.name} className="vw-result" href={api.downloadUrl(r.url)} download>
                <Icon name="download" size={14} /><span>{r.format.toUpperCase()} · {r.width.toLocaleString()}×{r.height.toLocaleString()} · {fmtBytes(r.size_bytes)}</span>
              </a>
            ))}
          </div>
        </aside>
      )}

      {/* Empty state */}
      {!file && (
        <div className="vw-empty">
          <div className="vw-kicker">NISAR Pro · Viewer</div>
          <h1>Every pixel of a NISAR file.</h1>
          <p>Open any NISAR HDF5 product and zoom from the whole scene to a single pixel. The values come straight out of the file; nothing is turned into a picture first. Then export any view as PNG, JPEG or GeoTIFF.</p>
          <ul className="vw-points">
            <li><b>Pixel-exact</b><span>Native resolution with the real value under the cursor</span></li>
            <li><b>Built for 8 GB laptops</b><span>A 7 GB scene streams in strips, using about 250 MB</span></li>
            <li><b>Any product</b><span>GCOV, GSLC, RSLC, GUNW: every 2-D layer</span></li>
          </ul>
        </div>
      )}

      {/* Status bar */}
      {meta && (
        <div className="vw-bar glass-pill">
          <div className="vw-zoom">
            <button type="button" className="icon-btn" aria-label="Zoom out" onClick={() => viewRef.current.zoomAt(1 / 1.6)}>−</button>
            <button type="button" className="vw-chip" onClick={() => viewRef.current.fit()} title="Whole layer (0)">Fit</button>
            <button type="button" className="vw-chip" onClick={() => viewRef.current.setScale(1 / (window.devicePixelRatio || 1))} title="One screen pixel per data pixel (1)">1:1</button>
            <button type="button" className="icon-btn" aria-label="Zoom in" onClick={() => viewRef.current.zoomAt(1.6)}>+</button>
          </div>
          <span className="vw-scale">{scaleText}{vs.pending ? <i className="vw-dot" aria-label="loading" /> : null}</span>
          <span className="vw-read" aria-live="off">
            {readout ? (
              <>
                <span>row <b>{readout.row.toLocaleString()}</b> col <b>{readout.col.toLocaleString()}</b></span>
                <span>{rv === undefined ? 'loading…' : rv !== rv ? 'no data' : <>value <b>{fmtNum(rv)}</b>{rv > 0 && display.db ? <> · <b>{(10 * Math.log10(rv)).toFixed(2)}</b> dB</> : null}{readout.factor > 1 ? <small> mean of {readout.factor}×{readout.factor}</small> : <small> exact</small>}</>}</span>
                {latlon && <span>{latlon[0].toFixed(5)}°, {latlon[1].toFixed(5)}°</span>}
              </>
            ) : <span className="vw-hint">Scroll to zoom · drag to pan · 1 = native pixels · 0 = fit</span>}
          </span>
          <span className="vw-mob">
            <button type="button" className="vw-chip" onClick={() => setSheet((s) => (s === 'files' ? null : 'files'))}>Files</button>
            <button type="button" className="vw-chip" onClick={() => setSheet((s) => (s === 'display' ? null : 'display'))}>Display</button>
          </span>
        </div>
      )}
      {!meta && <button type="button" className="vw-chip vw-mob-files" onClick={() => setSheet((s) => (s === 'files' ? null : 'files'))}>Files</button>}

      {busy && <div className="vw-busy glass" role="status"><i className="vw-spin" />{busy}</div>}
      {error && <div className="vw-error glass" role="alert"><b>Could not open</b><span>{error}</span><button type="button" className="icon-btn" aria-label="Dismiss" onClick={() => setError(null)}>×</button></div>}
      {drag && <div className="vw-dropzone">Drop a NISAR .h5 file to open it</div>}
    </div>
  )
}

function kpx(n) {
  return n >= 10000 ? `${(n / 1000).toFixed(n >= 100000 ? 0 : 1)}k` : n.toLocaleString()
}

function round(v) {
  if (v == null || !Number.isFinite(v)) return 0
  const a = Math.abs(v)
  return a >= 100 ? Math.round(v) : a >= 1 ? Math.round(v * 100) / 100 : Number(v.toPrecision(3))
}

function Stretch({ display, setDisplay, meta }) {
  const s = meta.stats || {}
  const [min, max] = display.db
    ? [Math.floor(Math.min(display.lo, (s.db_p98 ?? 0) - 50)), Math.ceil(Math.max(display.hi, (s.db_p98 ?? 0) + 10))]
    : [Math.min(display.lo, s.min ?? 0), Math.max(display.hi, s.max ?? 1)]
  const step = display.db ? 0.5 : (max - min) / 500 || 0.001
  return (
    <div className="vw-stretch">
      <div className="vw-ramp" style={{ background: cssGradient(display.cmap) }} />
      {[['lo', 'Dark'], ['hi', 'Bright']].map(([k, label]) => (
        <label key={k} className="vw-range">
          <span>{label}</span>
          <input type="range" min={min} max={max} step={step} value={display[k]} onChange={(e) => {
            const v = Number(e.target.value)
            setDisplay((d) => (k === 'lo' ? { ...d, lo: Math.min(v, d.hi - step) } : { ...d, hi: Math.max(v, d.lo + step) }))
          }} />
          <input type="number" step={step} value={display[k]} onChange={(e) => setDisplay((d) => ({ ...d, [k]: Number(e.target.value) }))} aria-label={`${label} value`} />
        </label>
      ))}
      <button type="button" className="vw-link" onClick={() => setDisplay((d) => ({ ...d, lo: round(meta.display.lo), hi: round(meta.display.hi), db: !!meta.display.db }))}>Auto stretch (2–98 %)</button>
    </div>
  )
}
