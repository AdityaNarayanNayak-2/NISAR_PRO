// Hydro tools: run nisar_hydro (sar_science_processor/src/bin/nisar_hydro.rs) from the dashboard
// through the gateway (sar-gateway/src/hydro.rs). Separate from the flood engine: these runs never
// change flood runs or their numbers. Every area is shown in km² and acres from the tool's JSON.
//
// Built for someone new to radar: start from a question, only offer scenes and polarisations that
// can work, explain every picture and threshold, show the same command for PowerShell, and turn
// tool errors into advice.
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useRunStore } from '../stores/useRunStore'
import { useMapStore } from '../stores/useMapStore'
import { gatewayBase } from '../lib/gateway'
import { warpHydroPng } from '../lib/hydroWarp'
import { pictureInfo, swatch } from '../lib/hydroLegend'
import { polsOf } from '../form/validateRun'
import { fitBbox } from '../map/mapHandle'
import { formatDate, formatNumber, formatShortDate } from '../lib/units'
import Area from '../ui/Area'
import Icon from '../ui/Icon'
import ForestResult from './ForestResult'
import { api, ago } from '../lib/hydroApi'


// Example answers are real results of these tools on the Bihar L-band scenes (track 98, frame 14).
const TOOLS = [
  { id: 'water', q: 'How much water is there on a date?', name: 'Water', what: 'Open water on each date you pick. With 2+ dates also water on every / some dates and what changed between them.', eg: 'Full scene, 12 Sep: 4,423.40 km² (1,093,046 acres) of water.', min: 1, max: 12 },
  { id: 'change', q: 'What changed between two dates?', name: 'Change', what: 'Before → after: new water, water gone, and land that got brighter or darker.', eg: '20 km square, 31 Aug → 12 Sep: 8.03 km² (1,983 acres) new water.', min: 2, max: 2 },
  { id: 'stack', q: 'What are the fields doing over the season?', name: 'Time series', what: 'Three or more dates: water on every / some dates, fields flooded then growing (paddy-like), relative wetness, classes.', eg: '20 km square, 4 dates: 62.79 km² (15,516 acres) flooded, then growing.', min: 2, max: 12 },
  { id: 'pol', q: 'What kind of surface is this?', name: 'Polarimetry', what: 'One date: HH and HV brightness, their ratio, the Radar Vegetation Index and classes.', eg: '20 km square, 12 Sep: median RVI 0.54.', min: 1, max: 1 },
  { id: 'inspect', q: 'Is this file OK, and what is inside?', name: 'Inspect', what: 'Product, band, dates, layers, grid and size. Text only, takes a second.', eg: '12 Sep file: 6.99 GB, L-band GCOV, track 98, frame 14, frequencies A and B.', min: 1, max: 12 },
]
// Forest runs share the runner but live in their own tab (Forest.jsx), so they are not a question tile here.
const FOREST = { id: 'forest', q: 'Which forest type is where?', name: 'Forest types' }
const toolOf = (id) => (id === 'forest' ? FOREST : TOOLS.find((t) => t.id === id))
const POLS = ['HH', 'HV', 'VV', 'VH']
const AREAS = [['full', 'Full scene'], ['square', 'Square'], ['view', 'Map view']]
const fileName = (p) => p.split(/[\\/]/).pop()
const folderOf = (p) => p.slice(0, Math.max(p.lastIndexOf('/'), p.lastIndexOf('\\')))
const DAY = 86400000
const daysBetween = (a, b) => Math.round((Date.parse(b) - Date.parse(a)) / DAY)
const ymd = (d) => (d && d.length === 8 ? `${d.slice(0, 4)}-${d.slice(4, 6)}-${d.slice(6)}` : d)
const fmtDate = (d) => formatDate(ymd(d))
const db = (v) => (Number.isFinite(v) ? `${v.toFixed(1)} dB` : '—')
const A = ({ a }) => (a ? <Area km2={a.km2} acres={a.acres} stacked /> : '—')

// ─── Scenes that can be read together (#3) ───────────────────────────────────

/** Scenes in one group share sensor, band and grid; only those make sense as dates of one series. */
const groupOf = (s) => (s.band === 'c' ? `c|${(polsOf(s.name) || ['?'])[0]}` : `${s.band}|${s.track}|${s.frame}`)
function groupLabel(s) {
  if (s.band === 'c') return `Sentinel-1 · C-band · ${(polsOf(s.name) || ['?'])[0]}`
  return `NISAR ${(s.band || '?').toUpperCase()}-band · track ${s.track ?? '?'} · frame ${s.frame ?? '?'}`
}
const sceneLabel = (s) => `${formatDate(s.date)}${polsOf(s.name) ? ` · ${polsOf(s.name).join(' + ')}` : ''}`

// ─── Command for PowerShell (#7) ─────────────────────────────────────────────

/** {cd, line, parts}: the command as typed after `Set-Alias nh …`, with each part explained. */
function commandFor(b) {
  if (!b?.command || !b.files?.length) return null
  const q = (s) => (/\s/.test(s) ? `"${s}"` : s)
  const folders = new Set(b.files.map(folderOf))
  const one = folders.size === 1
  const a = ['nh', b.command, ...b.files.map((f) => q(one ? fileName(f) : f))]
  const parts = [['nh', 'nisar_hydro, by its short name (Set-Alias)'], [b.command, toolOf(b.command)?.name ? `the tool: ${toolOf(b.command).name.toLowerCase()}` : 'the tool'], [`${b.files.length} file name${b.files.length > 1 ? 's' : ''}`, b.command === 'change' ? 'before, then after' : 'oldest first']]
  const add = (flag, val, why) => { a.push(flag); if (val != null) a.push(String(val)); parts.push([val != null ? `${flag} ${val}` : flag, why]) }
  if (b.command !== 'inspect') {
    if (b.pol) add('--pol', b.pol, 'polarisation to read (default HH)')
    if (b.freq) add('--freq', b.freq, 'frequency group inside the file (default A)')
    if (b.center) { add('--center', `${b.center[0]},${b.center[1]}`, 'middle of the square: latitude,longitude'); add('--km', b.km, 'side of the square in km') }
    if (b.bbox) add('--bbox', b.bbox.join(','), 'box: south,west,north,east')
    if (b.edge != null) add('--edge', b.edge, 'pixels cut at the scene edge (default 40)')
    if (b.nisar_mask) add('--nisar-mask', null, 'drop pixels NISAR marks invalid')
    if (b.thr) add('--thr', b.thr, 'water threshold rule (default auto)')
    if (b.min_px != null) add('--min-px', b.min_px, 'smallest water area kept, in pixels (default 8)')
    if (b.common_thr) add('--common-thr', null, 'one threshold for all dates')
    if (b.change_db != null) add('--change-db', b.change_db, 'dB change that counts as brighter/darker land (default 3)')
    if (b.pol2) add('--pol2', b.pol2, 'also read this polarisation')
    if (b.k != null) add('--k', b.k, 'number of k-means classes (default 6)')
    add('--out', `${b.command}1`, 'folder for the results (any name)')
  }
  return { cd: one ? [...folders][0] : null, line: a.join(' '), parts }
}

function CommandBox({ body }) {
  const toast = useRunStore((s) => s.toast)
  const [explain, setExplain] = useState(false)
  const c = commandFor(body)
  if (!c) return <pre className="cmd">Pick a tool and scenes first.</pre>
  const text = `${c.cd ? `cd "${c.cd}"\n` : ''}${c.line}`
  return (
    <>
      <div className="row-between">
        <span className="form-step" style={{ margin: 0 }}>Type this in PowerShell</span>
        <button type="button" className="icon-btn xs" title="Copy" aria-label="Copy command" onClick={() => navigator.clipboard?.writeText(text).then(() => toast('Command copied.', 'ok'))}><Icon name="copy" size={13} /></button>
      </div>
      <pre className="cmd wrap">{text}</pre>
      <button type="button" className="link-btn" aria-expanded={explain} onClick={() => setExplain((x) => !x)}>{explain ? 'Hide what each part means' : 'What each part means'}</button>
      {explain && (
        <table className="ctable hydro-parts"><tbody>{c.parts.map(([k, v]) => <tr key={k}><td className="mono">{k}</td><td>{v}</td></tr>)}</tbody></table>
      )}
      <div className="hint wrap">First, once per PowerShell window: <span className="mono">Set-Alias nh "$env:LOCALAPPDATA\Programs\NISAR Pro\sar_science_processor\target\release\nisar_hydro.exe"</span>. On the laptop the folder is where your scenes are, e.g. <span className="mono">D:\nisar_data</span>.</div>
    </>
  )
}

// ─── "This is not the flood number" (#1) ─────────────────────────────────────

function NotFlood({ tool }) {
  const msg = {
    water: 'This is all the water seen on the date: rivers, ponds and flood together. The Flood extent card on the left is different: only water that is new since the earlier date, from the main flood engine. Both are right; they answer different questions.',
    change: 'New water here comes from this tool’s own water maps (one threshold per date). The Flood extent card on the left comes from the main flood engine (change in dB, seeds and growth), so the two numbers will not match. Quote the engine for flood; use this to explain what changed.',
    stack: 'These classes describe how the radar signal behaves over the season. They are not the flood extent, and not checked on the ground.',
  }[tool]
  if (!msg) return null
  return <div className="hydro-note" role="note"><b>Not the flood number.</b> {msg}</div>
}

// ─── Otsu vs KI ruler (#5) ───────────────────────────────────────────────────

const LO = -25, HI = 0
const pos = (v) => `${(100 * (Math.min(HI, Math.max(LO, v)) - LO)) / (HI - LO)}%`

function ThresholdRuler({ d }) {
  if (!d) return null
  const sp = d.two_class_split || {}
  const marks = [
    { v: d.otsu_db, k: 'otsu', label: 'Otsu' },
    { v: d.ki_db, k: 'ki', label: 'KI' },
    { v: d.threshold_db, k: 'used', label: 'Used' },
  ].filter((m) => Number.isFinite(m.v))
  const tiled = /tiled/.test(d.threshold_source || '')
  return (
    <div className="hydro-ruler">
      <div className="bar" aria-hidden>
        {Number.isFinite(sp.mean_below_db) && <span className="mean water" style={{ left: pos(sp.mean_below_db) }} title="Average of the water group" />}
        {Number.isFinite(sp.mean_above_db) && <span className="mean land" style={{ left: pos(sp.mean_above_db) }} title="Average of the land group" />}
        {marks.map((m) => <span key={m.k} className={`mark ${m.k}`} style={{ left: pos(m.v) }}><i>{m.label}</i></span>)}
      </div>
      <div className="scale"><span>−25 dB darker</span><span>0 dB brighter</span></div>
      <dl className="ruler-rows">
        <div><dt><span className="key used" />Used</dt><dd><b>{db(d.threshold_db)}</b><small>{tiled ? d.threshold_source.replace('tiled KI on', 'KI on the') : d.threshold_source}</small></dd></div>
        {Number.isFinite(d.otsu_db) && <div><dt><span className="key otsu" />Otsu</dt><dd>{db(d.otsu_db)}<small>whole image</small></dd></div>}
        {Number.isFinite(d.ki_db) && <div><dt><span className="key ki" />KI</dt><dd>{db(d.ki_db)}<small>whole image</small></dd></div>}
        {Number.isFinite(sp.mean_below_db) && <div><dt><span className="key water" />Water average</dt><dd>{db(sp.mean_below_db)}<small>pixels darker than Used</small></dd></div>}
        {Number.isFinite(sp.mean_above_db) && <div><dt><span className="key land" />Land average</dt><dd>{db(sp.mean_above_db)}<small>pixels brighter than Used</small></dd></div>}
      </dl>
      <div className="foot">
        <b>Otsu</b> picks the cut that pushes the two groups’ averages furthest apart. When most of the image is land it can cut between dark and bright fields instead of water and land.
        {' '}<b>KI</b> (Kittler–Illingworth) fits two bell curves and picks the cut with the least error; it copes better with a small water group.
        {tiled && ' Used = KI on 64-pixel tiles that clearly hold both water and land (Otsu only chooses those tiles).'}
      </div>
    </div>
  )
}

// ─── Progress and errors (#8) ────────────────────────────────────────────────

function progressOf(run) {
  const log = run.log || ''
  const n = run.request?.files?.length || 1
  if (!/^started$/m.test(log)) return { step: 'Waiting: the flood engine or another hydro run is using the processor. It starts by itself when that ends.', waiting: true }
  const read = (log.match(/^\s+read \d{8}/gm) || []).length
  if (run.command === 'inspect') return { step: 'Reading the file headers…' }
  if (run.command === 'forest') {
    const layers = (log.match(/^\s+read \d{8}/gm) || []).length
    if (!/random forest:|features at/.test(log)) return { step: `Reading the radar layers: ${layers} done` }
  } else if (read < n) return { step: `Reading the radar data: ${read} of ${n} date${n > 1 ? 's' : ''} done` }
  if (run.command === 'forest') return { step: /random forest:/.test(log) ? 'Mapping every pixel and writing the pictures…' : 'Making features and training the random forest…' }
  return { step: 'Finding water and writing the pictures and files…' }
}

function Expected({ run }) {
  const r = run.request || {}
  if (run.command === 'inspect') return 'about a second'
  if (run.command === 'forest') return 'about 5 to 10 minutes for a 20,000 km² area (L + S took 6.7 min on this PC)'
  if (r.center && r.km <= 50) return 'a second or two'
  const n = r.files?.length || 1
  // Measured on this PC, full L-band scenes: 1 date 10.2 s, 4 dates 47.6 s.
  return n === 1 ? 'about 10 s for one full-scene date' : `about ${12 * n} s for ${n} full-scene dates (4 dates took 48 s on this PC)`
}

const ADVICE = [
  [/EPSG:\d+ but .*EPSG/i, 'The scenes are in different map zones. Pick scenes from one group (same band, track and frame).'],
  [/pixel size differs/i, 'One scene has a different pixel size. Use the same frequency (A) for all, and scenes from one group.'],
  [/same pixel lattice/i, 'The scenes do not line up pixel for pixel. Pick scenes from one group.'],
  [/do not overlap|empty common window/i, 'The scenes, or your area, do not overlap. Make sure the area is inside every scene.'],
  [/area too small/i, 'The area is too small. Make the square at least 1 km.'],
  [/no valid pixels/i, 'No radar data in this area. Move the area inside the scene; the scene edge is cut by "Edge cut".'],
  [/has no (\w+) layer/i, 'This file does not have that polarisation. Pick one of the polarisations the scene has.'],
  [/cannot open|No such file|os error 2/i, 'The file could not be opened. Is the drive still connected? Refresh the page to re-list the scenes.'],
  [/Could not start nisar_hydro/i, 'nisar_hydro could not be started. Reinstall NISAR Pro 1.1.4 or newer.'],
  [/closed while this ran/i, 'NISAR Pro was closed during the run. Run it again.'],
  [/Cancelled/i, 'You cancelled this run.'],
]
const adviceFor = (msg) => (ADVICE.find(([re]) => re.test(msg || '')) || [null, 'Read the log below for the details, or try a smaller area first.'])[1]

// ─── New run (#2, #3, #4, #7) ────────────────────────────────────────────────

const INITIAL = { tool: 'water', files: [], area: 'full', lat: NaN, lon: NaN, km: 20, box: null, pol: 'HH', freq: 'A', thr: 'auto', thrDb: -15, commonThr: false, changeDb: 3, pol2: '', k: 6, edge: 40, minPx: 8, nisarMask: false }

/** Request body for POST /hydro, or an error message. */
function buildRequest(v, pols) {
  const t = toolOf(v.tool)
  if (v.files.length < t.min) return { error: t.min === 1 ? 'Pick a scene.' : `Pick ${t.min === t.max ? 'exactly' : 'at least'} ${t.min} scenes.` }
  if (v.files.length > t.max) return { error: t.max === 1 ? 'Pick only one scene.' : `Pick at most ${t.max} scenes.` }
  const body = { command: v.tool, files: v.files }
  if (v.tool === 'inspect') return { body }
  if (v.area === 'square') {
    if (!Number.isFinite(v.lat) || !Number.isFinite(v.lon)) return { body, error: 'Set the centre: type it or pick it on the map.' }
    if (!(v.km >= 0.5 && v.km <= 400)) return { body, error: 'Square side must be 0.5 to 400 km.' }
    body.center = [v.lat, v.lon]
    body.km = v.km
  } else if (v.area === 'view') {
    if (!v.box) return { body, error: 'Press "Use map view" to set the box.' }
    body.bbox = [v.box.south, v.box.west, v.box.north, v.box.east].map((x) => Number(x.toFixed(5)))
  }
  // Sentinel-1 files hold one polarisation each; the file decides, so no --pol.
  const s1 = pols && pols.length === 1 && v.files.every((f) => /\.tiff?$/i.test(f))
  if (!s1 && v.pol !== 'HH') body.pol = v.pol
  if (pols && !pols.includes(v.pol) && !s1) return { body, error: `These scenes have ${pols.join(' and ')}, not ${v.pol}.` }
  if (v.freq !== 'A') body.freq = v.freq
  if (v.edge !== 40) body.edge = v.edge
  if (v.nisarMask) body.nisar_mask = true
  if (v.tool !== 'pol') {
    if (v.thr === 'db') {
      if (!Number.isFinite(v.thrDb) || v.thrDb < -40 || v.thrDb > 10) return { body, error: 'Fixed threshold must be −40 to 10 dB.' }
      body.thr = String(v.thrDb)
    } else if (v.thr !== 'auto') body.thr = v.thr
    if (v.minPx !== 8) body.min_px = v.minPx
  }
  if (v.tool === 'water' && v.commonThr && v.files.length > 1) body.common_thr = true
  if (v.tool === 'change' && v.changeDb !== 3) body.change_db = v.changeDb
  if (v.tool === 'stack' && v.pol2) body.pol2 = v.pol2
  if ((v.tool === 'stack' || v.tool === 'pol') && v.k !== 6) body.k = v.k
  return { body }
}

function Seg({ label, value, options, onChange, wide, disabled = [] }) {
  return (
    <div className={`seg${wide ? ' wide' : ''}`} role="group" aria-label={label}>
      {options.map(([k, l]) => <button key={k} type="button" aria-pressed={value === k} disabled={disabled.includes(k)} onClick={() => onChange(k)}>{l}</button>)}
    </div>
  )
}

function NewRun({ onStarted, onCancel, initialTool = 'water' }) {
  const { scenes, loadScenes } = useRunStore()
  const { viewBounds, picking, startPicking, setPreview } = useMapStore()
  const [v, setV] = useState(() => ({ ...INITIAL, tool: initialTool }))
  const [more, setMore] = useState(false)
  const [busy, setBusy] = useState(false)
  const [err, setErr] = useState(null)
  const set = (k) => (x) => setV((o) => ({ ...o, [k]: x }))
  const num = (k) => (e) => set(k)(e.target.value === '' ? NaN : Number(e.target.value))
  useEffect(() => { if (scenes == null) loadScenes() }, [scenes, loadScenes])
  useEffect(() => useMapStore.subscribe((s, prev) => {
    if (s.picked !== prev.picked && s.picked?.kind === 'centre') setV((o) => ({ ...o, area: 'square', lat: Number(s.picked.lat.toFixed(5)), lon: Number(s.picked.lon.toFixed(5)) }))
  }), [])
  // Outline the square or box on the map while the form is open.
  useEffect(() => {
    let g = null
    if (v.area === 'square' && Number.isFinite(v.lat) && Number.isFinite(v.lon) && v.km > 0) {
      const dLat = v.km / 2 / 111.32, dLon = v.km / 2 / (111.32 * Math.cos((v.lat * Math.PI) / 180))
      g = { west: v.lon - dLon, east: v.lon + dLon, south: v.lat - dLat, north: v.lat + dLat }
    } else if (v.area === 'view' && v.box) g = v.box
    setPreview(g ? { type: 'Polygon', coordinates: [[[g.west, g.north], [g.east, g.north], [g.east, g.south], [g.west, g.south], [g.west, g.north]]] } : null)
  }, [v.area, v.lat, v.lon, v.km, v.box, setPreview])
  useEffect(() => () => setPreview(null), [setPreview])

  const tool = toolOf(v.tool)
  const list = useMemo(() => (scenes || []).slice().sort((a, b) => (a.date || '').localeCompare(b.date || '')), [scenes])
  const groups = useMemo(() => {
    const m = new Map()
    for (const s of list) {
      const k = groupOf(s)
      if (!m.has(k)) m.set(k, { key: k, label: groupLabel(s), scenes: [] })
      m.get(k).scenes.push(s)
    }
    return [...m.values()]
  }, [list])
  const picked = list.filter((s) => v.files.includes(s.path))
  const lockGroup = v.tool !== 'inspect' && picked.length ? groupOf(picked[0]) : null
  // Polarisations every picked scene has (#4).
  const pols = useMemo(() => {
    const all = picked.map((s) => polsOf(s.name)).filter(Boolean)
    if (!all.length) return null
    return POLS.filter((p) => all.every((ps) => ps.includes(p)))
  }, [picked])
  // The chosen polarisation, moved to one the scenes have when they change.
  const pol = pols && pols.length && !pols.includes(v.pol) ? pols[0] : v.pol

  const toggle = (s) => setV((o) => {
    if (o.files.includes(s.path)) return { ...o, files: o.files.filter((f) => f !== s.path) }
    if (tool.max === 1) return { ...o, files: [s.path] }
    const date = (p) => list.find((x) => x.path === p)?.date || ''
    return { ...o, files: [...o.files, s.path].sort((a, b) => date(a).localeCompare(date(b))) }
  })
  const pickTool = (id) => setV((o) => {
    const t = toolOf(id)
    let files = t.max === 1 ? o.files.slice(-1) : o.files
    // Inspect takes any files; the others only one group (#3).
    if (id !== 'inspect' && files.length) {
      const g = groupOf(list.find((s) => s.path === files[0]))
      files = files.filter((f) => groupOf(list.find((s) => s.path === f)) === g)
    }
    return { ...o, tool: id, files }
  })

  const { body, error } = buildRequest({ ...v, pol }, pols)
  const run = async () => {
    if (error) { setErr(error); return }
    setErr(null)
    setBusy(true)
    try {
      const r = await api('/hydro', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })
      onStarted(r.id)
    } catch (e) { setErr(e.message) } finally { setBusy(false) }
  }
  const gap = v.tool === 'change' && picked.length === 2 ? daysBetween(picked[0].date, picked[1].date) : null

  return (
    <div className="process">
      <div className="insp-scroll">
        <div className="sec">
          <button type="button" className="link-btn" onClick={onCancel}><Icon name="back" size={13} /> All hydro runs</button>
          <div className="form-step" style={{ marginTop: 10 }}><span className="n">1</span>What do you want to know?</div>
          <div className="methods" role="radiogroup" aria-label="Question">
            {TOOLS.map((t) => (
              <label key={t.id} className={`method ${v.tool === t.id ? 'on' : ''}`}>
                <input type="radio" name="hydro-tool" value={t.id} checked={v.tool === t.id} onChange={() => pickTool(t.id)} />
                <span className="m-body">
                  <span className="m-name">{t.q} <span className="muted">· {t.name}</span></span>
                  {v.tool === t.id && <span className="m-what">{t.what}</span>}
                  {v.tool === t.id && <span className="m-when">Example: {t.eg}</span>}
                </span>
              </label>
            ))}
          </div>
        </div>

        <div className="sec">
          <div className="form-step"><span className="n">2</span>Scenes <span className="muted" style={{ fontWeight: 400 }}>{v.files.length} picked · {tool.min === tool.max ? `needs ${tool.min}` : `${tool.min}–${tool.max}`}</span></div>
          {scenes == null && <div className="skel" style={{ width: '80%' }} />}
          {scenes && scenes.length === 0 && <div className="hint">No scenes in the <span className="mono">nisar_data</span> folders. Download them in Processing → NASA catalog.</div>}
          {groups.map((g) => {
            const locked = lockGroup && g.key !== lockGroup
            return (
              <div key={g.key} className={`hydro-group${locked ? ' locked' : ''}`}>
                <div className="g-head">{g.label}</div>
                {locked && <div className="g-why">Not with your pick: a different band or grid. A “change” between them would be the band difference, not a real change.</div>}
                {g.scenes.map((s) => {
                  const on = v.files.includes(s.path)
                  const i = v.files.indexOf(s.path)
                  return (
                    <label key={s.path} className={`hydro-scene ${on ? 'on' : ''}`} title={s.name}>
                      <input type={tool.max === 1 ? 'radio' : 'checkbox'} name="hydro-scene" checked={on} disabled={locked && !on} onChange={() => toggle(s)} />
                      <span className="t1">{sceneLabel(s)}</span>
                      {on && v.tool === 'change' && <span className="badge">{i === 0 ? 'before' : 'after'}</span>}
                      {on && v.tool !== 'change' && tool.max > 1 && <span className="badge">{i + 1}</span>}
                    </label>
                  )
                })}
              </div>
            )
          })}
          {gap != null && <div className="hint">{formatDate(picked[0].date)} → {formatDate(picked[1].date)}: {gap} days apart.</div>}
          {v.tool === 'stack' && v.files.length === 2 && <div className="hint">Two dates work, but relative wetness needs 3 or more.</div>}
        </div>

        {v.tool !== 'inspect' && (
          <div className="sec">
            <div className="form-step"><span className="n">3</span>Where?</div>
            <Seg label="Area" value={v.area} options={AREAS} onChange={set('area')} wide />
            {v.area === 'full' && <div className="hint">The whole area all picked scenes cover. On this PC one full L-band date took 10 s, four dates 48 s.</div>}
            {v.area === 'square' && (
              <>
                <div className="row2" style={{ marginTop: 10 }}>
                  <label className="field"><span>Centre latitude</span><input className="input mono" type="number" step="0.0001" value={Number.isFinite(v.lat) ? v.lat : ''} onChange={num('lat')} /></label>
                  <label className="field"><span>Centre longitude</span><input className="input mono" type="number" step="0.0001" value={Number.isFinite(v.lon) ? v.lon : ''} onChange={num('lon')} /></label>
                </div>
                <div className="row2">
                  <label className="field"><span>Side (km)</span><input className="input mono" type="number" min="0.5" max="400" step="1" value={Number.isFinite(v.km) ? v.km : ''} onChange={num('km')} /></label>
                  <div className="field"><span>&nbsp;</span><button type="button" className="btn btn-sm" aria-pressed={picking === 'centre'} onClick={() => startPicking(picking === 'centre' ? null : 'centre')}><Icon name="target" size={14} />{picking === 'centre' ? 'Click the map…' : 'Pick on map'}</button></div>
                </div>
                <div className="hint">A small square runs in a second: good for trying settings before the full scene.</div>
              </>
            )}
            {v.area === 'view' && (
              <div className="watch-box" style={{ marginTop: 10 }}>
                <span className="mono">{v.box ? `${v.box.south.toFixed(3)}, ${v.box.west.toFixed(3)} → ${v.box.north.toFixed(3)}, ${v.box.east.toFixed(3)}` : 'Not set'}</span>
                <button type="button" className="btn btn-sm" disabled={!viewBounds} onClick={() => set('box')(viewBounds)}>Use map view</button>
              </div>
            )}
          </div>
        )}

        {v.tool !== 'inspect' && (
          <div className="sec">
            <div className="form-step"><span className="n">4</span>Radar and threshold</div>
            <div className="row-between">
              <span className="muted">Polarisation</span>
              <Seg label="Polarisation" value={pol} options={POLS.map((p) => [p, p])} onChange={set('pol')} disabled={pols ? POLS.filter((p) => !pols.includes(p)) : []} />
            </div>
            <div className="hint">
              {pols ? `${picked.length > 1 ? 'These scenes have' : 'This scene has'} ${pols.join(' and ')}. ` : ''}
              HH (co-pol) shows water best. HV (cross-pol) is darker overall and brighter where there is vegetation.
            </div>
            {v.tool !== 'pol' && (
              <>
                <div className="row-between" style={{ marginTop: 12 }}>
                  <span className="muted">Water threshold</span>
                  <Seg label="Water threshold" value={v.thr} options={[['auto', 'Auto'], ['otsu', 'Otsu'], ['ki', 'KI'], ['db', 'Fixed']]} onChange={set('thr')} />
                </div>
                {v.thr === 'db' && <label className="field" style={{ marginTop: 8 }}><span>Fixed threshold (dB)</span><input className="input mono" type="number" step="0.5" value={Number.isFinite(v.thrDb) ? v.thrDb : ''} onChange={num('thrDb')} /></label>}
                <div className="hint">
                  {{
                    auto: 'Recommended. Kittler–Illingworth (KI) on 64-pixel tiles that clearly hold water and land; Otsu only picks those tiles. Falls back to Otsu if no tile qualifies, and says so. The result shows all three values side by side.',
                    otsu: 'Otsu on the whole image. On a mostly-land scene it can split dark fields from bright fields, not water from land.',
                    ki: 'Kittler–Illingworth on the whole image.',
                    db: 'Your own value. Say it was set by hand when you report the result.',
                  }[v.thr]}
                </div>
              </>
            )}
            <button type="button" className="link-btn" aria-expanded={more} onClick={() => setMore((x) => !x)} style={{ marginTop: 10 }}>{more ? 'Hide more options' : 'More options'}</button>
            {more && (
              <div style={{ marginTop: 8 }}>
                <div className="row-between"><span className="muted">Frequency</span><Seg label="Frequency" value={v.freq} options={[['A', 'A'], ['B', 'B']]} onChange={set('freq')} /></div>
                <div className="hint">A is the main band in the file. S-band is a separate file (name starts NISAR_S).</div>
                <div className="row2" style={{ marginTop: 10 }}>
                  <label className="field"><span>Edge cut (px)</span><input className="input mono" type="number" min="0" max="400" value={v.edge} onChange={num('edge')} /></label>
                  {v.tool !== 'pol' && <label className="field"><span>Smallest region (px)</span><input className="input mono" type="number" min="0" value={v.minPx} onChange={num('minPx')} /></label>}
                </div>
                <div className="hint">Edge cut removes the noisy scene border (40 px = 3.2 km on the 80 m grid, as in the flood engine). Regions smaller than “smallest region” are dropped as noise.</div>
                {v.tool === 'change' && <label className="field"><span>Land brighter/darker by (dB)</span><input className="input mono" type="number" step="0.5" min="0.5" max="20" value={v.changeDb} onChange={num('changeDb')} /></label>}
                {v.tool === 'stack' && (
                  <div className="row-between" style={{ marginBottom: 8 }}><span className="muted">Also read</span><Seg label="Second polarisation" value={v.pol2} options={[['', 'none'], ['HV', 'HV'], ['VH', 'VH']]} onChange={set('pol2')} disabled={pols ? ['HV', 'VH'].filter((p) => !pols.includes(p)) : []} /></div>
                )}
                {(v.tool === 'stack' || v.tool === 'pol') && <label className="field"><span>Classes (k-means, 0 = none)</span><input className="input mono" type="number" min="0" max="12" value={v.k} onChange={num('k')} /></label>}
                {v.tool === 'water' && v.files.length > 1 && <label className="check"><input type="checkbox" checked={v.commonThr} onChange={(e) => set('commonThr')(e.target.checked)} /> One threshold for all dates</label>}
                <label className="check"><input type="checkbox" checked={v.nisarMask} onChange={(e) => set('nisarMask')(e.target.checked)} /> Drop pixels the NISAR mask marks invalid</label>
              </div>
            )}
          </div>
        )}

        <div className="sec"><CommandBox body={body} /></div>
      </div>
      <div className="form-foot">
        <div className="why">{err ? <><b>{adviceFor(err)}</b> <span className="muted">({err})</span></> : error || 'Runs on this computer. Flood runs are not changed.'}</div>
        <button type="button" className="btn btn-accent btn-run" onClick={run} disabled={busy || !!error}>{busy ? 'Starting…' : 'Run'}</button>
      </div>
    </div>
  )
}

// ─── Results ──────────────────────────────────────────────────────────────────

function WaterResult({ s }) {
  const multi = s.dates?.length > 1
  const [pick, setPick] = useState(0)
  const d = s.dates?.[Math.min(pick, (s.dates?.length || 1) - 1)]
  return (
    <>
      <div className="sec">
        <h3>Water on each date <span className="muted">{s.pol}{s.common_threshold ? ' · one threshold for all dates' : ''}</span></h3>
        <table className="ctable">
          <thead><tr><th>Date</th><th>Threshold</th><th>Water</th></tr></thead>
          <tbody>
            {s.dates.map((x) => (
              <tr key={x.date}><td>{fmtDate(x.date)}</td><td className="num">{db(x.threshold_db)}</td><td><A a={x.water} /></td></tr>
            ))}
          </tbody>
        </table>
        <div className="foot">Area read: <Area km2={s.dates[0]?.valid?.km2} acres={s.dates[0]?.valid?.acres} />.</div>
      </div>
      <div className="sec">
        <h3>How the threshold was chosen</h3>
        {multi && <Seg label="Date" value={String(pick)} options={s.dates.map((x, i) => [String(i), formatShortDate(ymd(x.date))])} onChange={(k) => setPick(Number(k))} wide />}
        <ThresholdRuler d={d} />
      </div>
      {multi && (
        <div className="sec">
          <h3>Across the dates</h3>
          <table className="ctable">
            <tbody>
              <tr><td>Water on every date</td><td><A a={s.permanent_water} /></td></tr>
              <tr><td>Water on some dates</td><td><A a={s.seasonal_water} /></td></tr>
              <tr><td>Largest extent (any date)</td><td><A a={s.largest_extent} /></td></tr>
            </tbody>
          </table>
        </div>
      )}
      {multi && s.changes?.length > 0 && (
        <div className="sec">
          <h3>Between dates</h3>
          <table className="ctable">
            <thead><tr><th>Period</th><th>New water</th><th>Water gone</th></tr></thead>
            <tbody>{s.changes.map((c) => <tr key={c.from + c.to}><td>{fmtDate(c.from)} → {fmtDate(c.to)}</td><td><A a={c.new_water} /></td><td><A a={c.water_gone} /></td></tr>)}</tbody>
          </table>
        </div>
      )}
    </>
  )
}

const CHANGE_ORDER = ['new water', 'water gone', 'water on both dates', 'land brighter', 'land darker', 'no change']
function ChangeResult({ s }) {
  const t = s.threshold_after
  return (
    <>
      <div className="sec">
        <h3>Change <span className="muted">{s.pol} · land change ±{s.change_db} dB</span></h3>
        <table className="ctable">
          <tbody>{CHANGE_ORDER.filter((k) => s.areas?.[k]).map((k) => <tr key={k}><td>{k[0].toUpperCase() + k.slice(1)}</td><td><A a={s.areas[k]} /></td></tr>)}</tbody>
        </table>
      </div>
      {t && (
        <div className="sec">
          <h3>Water threshold, later date</h3>
          <ThresholdRuler d={{ ...t, two_class_split: t.split }} />
        </div>
      )}
    </>
  )
}

function StackResult({ s }) {
  return (
    <>
      <div className="sec">
        <h3>Land and water over {s.dates?.length} dates <span className="muted">{s.pol}{s.pol2 ? ` + ${s.pol2}` : ''}</span></h3>
        <table className="ctable"><tbody>{(s.landwater_classes || []).map((c) => <tr key={c.class}><td>{c.name[0].toUpperCase() + c.name.slice(1)}</td><td><A a={c.area} /></td></tr>)}</tbody></table>
      </div>
      <div className="sec">
        <h3>Each date</h3>
        <table className="ctable">
          <thead><tr><th>Date</th><th>Median</th><th>Wetness</th>{s.pol2 && <th>RVI</th>}</tr></thead>
          <tbody>{(s.series || []).map((d) => <tr key={d.date}><td>{fmtDate(d.date)}</td><td className="num">{db(d.median_db)}</td><td className="num">{formatNumber(d.mean_soil_moisture_index, 2)}</td>{s.pol2 && <td className="num">{formatNumber(d.median_rvi, 2)}</td>}</tr>)}</tbody>
        </table>
        <div className="foot">Wetness is relative (0 = driest date of each pixel, 1 = wettest), not soil moisture in m³/m³.</div>
      </div>
    </>
  )
}

function PolResult({ s }) {
  const p = (x) => (x ? `${db(x[0])} / ${db(x[1])} / ${db(x[2])}` : '—')
  return (
    <>
      <div className="sec">
        <h3>Polarimetry <span className="muted">10th / 50th / 90th percentile</span></h3>
        <table className="ctable">
          <tbody>
            <tr><td>Area read</td><td><A a={s.valid} /></td></tr>
            <tr><td>Co-pol</td><td className="num">{p(s.co_db_p10_p50_p90)}</td></tr>
            <tr><td>Cross-pol</td><td className="num">{p(s.cross_db_p10_p50_p90)}</td></tr>
            <tr><td>Cross / co ratio</td><td className="num">{p(s.ratio_db_p10_p50_p90)}</td></tr>
            <tr><td>RVI</td><td className="num">{s.rvi_p10_p50_p90 ? s.rvi_p10_p50_p90.map((x) => formatNumber(x, 2)).join(' / ') : '—'}</td></tr>
          </tbody>
        </table>
        <div className="foot">Half the pixels are darker than the middle value. RVI = {s.rvi_formula}: low = bare or smooth, high = more vegetation.</div>
      </div>
      {s.kmeans_classes?.length > 0 && (
        <div className="sec">
          <h3>Classes <span className="muted">k-means, no names</span></h3>
          <table className="ctable">
            <thead><tr><th>#</th><th>Co</th><th>Cross</th><th>Area</th></tr></thead>
            <tbody>{s.kmeans_classes.map((c) => <tr key={c.class}><td>{c.class}</td><td className="num">{db(c.co_db)}</td><td className="num">{db(c.cross_db)}</td><td><A a={c.area} /></td></tr>)}</tbody>
          </table>
          <div className="foot">Dark in both = likely water or smooth ground; bright cross-pol = more vegetation. Check on the map before naming a class.</div>
        </div>
      )}
    </>
  )
}

const RESULT = { water: WaterResult, change: ChangeResult, stack: StackResult, pol: PolResult, forest: ForestResult }
// The picture put on the map as soon as a finished run opens (the user can switch to another).
const MAIN_PICTURE = [/^forest_type\.png$/, /^change_classes\.png$/, /^landwater_classes\.png$/, /^water_classes\.png$/, /^water_\d{8}\.png$/, /^false_colour/]

function Legend({ info }) {
  if (info.ramp) return <div className="hydro-legend"><span className="ramp" style={{ background: info.ramp }} /><span className="ends"><span>{info.lo}</span><span>{info.hi}</span></span></div>
  if (!info.keys?.length) return null
  return <div className="hydro-legend">{info.keys.map((k) => <span key={k.label} className="k"><i style={{ background: swatch(k.c) }} />{k.label}</span>)}</div>
}

/** Pictures with captions and keys, and the one shown on the map (#6). */
function Pictures({ run }) {
  const { hydroImage, setHydroImage } = useMapStore()
  const toast = useRunStore((s) => s.toast)
  const [busy, setBusy] = useState(null)
  const s = useMemo(() => run.summary || {}, [run.summary])
  const pngs = (run.files || []).filter((f) => f.name.endsWith('.png'))
  const shown = hydroImage?.key
  const place = useCallback(async (f, hideLand, opacity) => {
    if (!s.grid?.bounds_s_w_n_e) { toast('This run has no map grid.', 'err'); return }
    setBusy(f.url)
    try {
      const info = pictureInfo(f.name, s)
      const drop = hideLand ? (info.keys || []).filter((k) => k.land).map((k) => k.c) : []
      const w = await warpHydroPng(`${gatewayBase()}${f.url}`, s.grid, drop)
      const old = useMapStore.getState().hydroImage
      setHydroImage({ key: f.url, name: f.name, url: w.url, bbox: w.bbox, opacity, hideLand })
      if (old?.url?.startsWith('blob:')) setTimeout(() => URL.revokeObjectURL(old.url), 1000)
      if (!old || old.key !== f.url) fitBbox(w.bbox)
    } catch (e) { toast(e.message, 'err') } finally { setBusy(null) }
  }, [s, setHydroImage, toast])
  // Show the main picture on the map once, when the run opens.
  const auto = useRef(false)
  useEffect(() => {
    if (auto.current || shown || !s.grid?.bounds_s_w_n_e) return
    const main = MAIN_PICTURE.map((re) => pngs.find((f) => re.test(f.name))).find(Boolean)
    if (!main) return
    const t = setTimeout(() => { auto.current = true; place(main, false, 0.85) }, 0)
    return () => clearTimeout(t)
  }, [shown, s.grid, pngs, place])
  if (!pngs.length) return null
  const cur = pngs.find((f) => f.url === shown)
  const curInfo = cur && pictureInfo(cur.name, s)
  const canHide = curInfo?.keys?.some((k) => k.land)
  return (
    <div className="sec">
      <h3>Pictures <span className="muted">{pngs.length}</span></h3>
      {cur && (
        <div className="hydro-onmap">
          <div className="row-between"><b>On the map: {curInfo.title}</b><button type="button" className="icon-btn xs" aria-label="Remove from map" title="Remove from map" onClick={() => setHydroImage(null)}><Icon name="close" size={12} /></button></div>
          <Legend info={curInfo} />
          <label className="field" style={{ marginTop: 8 }}><span>Opacity {Math.round(100 * hydroImage.opacity)}%</span>
            <input type="range" min="0.2" max="1" step="0.05" value={hydroImage.opacity} onChange={(e) => setHydroImage({ ...hydroImage, opacity: Number(e.target.value) })} style={{ '--fill': `${((hydroImage.opacity - 0.2) / 0.8) * 100}%` }} />
          </label>
          {canHide && <label className="check"><input type="checkbox" checked={!!hydroImage.hideLand} disabled={busy === cur.url} onChange={(e) => place(cur, e.target.checked, hydroImage.opacity)} /> Hide land, show only water classes</label>}
        </div>
      )}
      <div className="hydro-pics">
        {pngs.map((f) => {
          const info = pictureInfo(f.name, s)
          const on = shown === f.url
          return (
            <figure key={f.name} className={on ? 'on' : ''}>
              <a href={`${gatewayBase()}${f.url}`} target="_blank" rel="noreferrer" title="Open full size"><img src={`${gatewayBase()}${f.url}`} alt={info.title} loading="lazy" /></a>
              <figcaption>
                <b>{info.title}</b>
                <Legend info={info} />
                <span className="cap">{info.caption}</span>
                <button type="button" className="chip sm" aria-pressed={on} disabled={busy === f.url} onClick={() => (on ? setHydroImage(null) : place(f, false, 0.85))}>{busy === f.url ? 'Placing…' : on ? 'On map' : 'Show on map'}</button>
              </figcaption>
            </figure>
          )
        })}
      </div>
      <div className="foot">Click a picture to open it full size. On the map it is re-gridded from the scene’s UTM grid; the GeoTIFF files hold the exact data.</div>
    </div>
  )
}

const kb = (n) => (n >= 1048576 ? `${(n / 1048576).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1024))} kB`)

function Elapsed({ since }) {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => { const t = setInterval(() => setNow(Date.now()), 1000); return () => clearInterval(t) }, [])
  return <span className="num">{Math.max(0, Math.round(now / 1000 - since))} s</span>
}

export function Result({ id, onBack, backLabel = 'All hydro runs' }) {
  const toast = useRunStore((s) => s.toast)
  const setHydroImage = useMapStore((s) => s.setHydroImage)
  const [run, setRun] = useState(null)
  const [err, setErr] = useState(null)
  // Load, and keep polling while the run is still going.
  useEffect(() => {
    let stop = false
    let t = null
    const tick = async () => {
      try {
        const r = await api(`/hydro/${id}`)
        if (stop) return
        setRun(r)
        if (r.status === 'running') t = setTimeout(tick, 1000)
      } catch (e) { if (!stop) setErr(e.message) }
    }
    tick()
    return () => { stop = true; clearTimeout(t) }
  }, [id])
  useEffect(() => () => setHydroImage(null), [id, setHydroImage])

  if (err) return <div className="sec"><div className="err-text">{err}</div><button type="button" className="btn btn-sm" onClick={onBack}>Back</button></div>
  if (!run) return <div className="sec">{[0, 1, 2].map((i) => <div key={i} className="skel" style={{ width: `${90 - i * 14}%` }} />)}</div>
  const Body = RESULT[run.command]
  const s = run.summary
  const t = toolOf(run.command)
  const cancel = () => api(`/hydro/${id}/cancel`, { method: 'POST' }).catch((e) => toast(e.message, 'err'))
  const prog = run.status === 'running' ? progressOf(run) : null
  const failed = ['failed', 'cancelled', 'interrupted'].includes(run.status)
  return (
    <>
      <div className="sec">
        <button type="button" className="link-btn" onClick={onBack}><Icon name="back" size={13} /> {backLabel}</button>
        <div className="hydro-head">
          <span className="kind">{t?.name || run.command}</span>
          <h3>{t?.q || run.command}</h3>
        </div>
        <div className="muted" style={{ fontSize: 12 }}>{run.status === 'running' ? 'Running' : run.status[0].toUpperCase() + run.status.slice(1)}{run.seconds != null ? ` in ${run.seconds} s` : ''} · {ago(run.created_at)}</div>
        {prog && (
          <div className="hydro-progress">
            <div className="row-between" style={{ alignItems: 'flex-start' }}><span style={{ display: 'flex', gap: 8, alignItems: 'center' }}><span className="spin" />{prog.step}</span><span style={{ whiteSpace: 'nowrap' }}><Elapsed since={run.created_at} /></span></div>
            <div className="hint">Expected: <Expected run={run} />.</div>
            <button type="button" className="btn btn-sm btn-danger" onClick={cancel} style={{ marginTop: 8 }}>Cancel</button>
          </div>
        )}
        {failed && (
          <div className="hydro-error">
            <b>{adviceFor(run.error)}</b>
            {run.error && <div className="muted">Tool said: {run.error}</div>}
          </div>
        )}
      </div>
      {run.status === 'completed' && run.command !== 'forest' && <div className="sec"><NotFlood tool={run.command} /></div>}
      {run.status === 'completed' && s && Body && <Body s={s} />}
      {run.status === 'completed' && s?.note && <div className="sec"><div className="foot" style={{ marginTop: 0 }}>{s.note}</div></div>}
      {run.status === 'completed' && <Pictures run={run} />}
      {run.files?.length > 0 && (
        <div className="sec">
          <h3>Files <span className="muted">GeoTIFF for QGIS, PNG for slides, CSV/JSON numbers</span></h3>
          <ul className="hydro-files">
            {run.files.map((f) => <li key={f.name}><a href={`${gatewayBase()}${f.url}`} download={f.name}>{f.name}</a><span className="muted num">{kb(f.size)}</span></li>)}
          </ul>
        </div>
      )}
      <div className="sec"><CommandBox body={run.request} /></div>
      <div className="sec">
        <details open={run.command === 'inspect' || failed}>
          <summary>Log</summary>
          <pre className="log-tail" style={{ maxHeight: 360, overflow: 'auto' }}>{run.log}</pre>
        </details>
      </div>
    </>
  )
}

export function RunList({ runs, onOpen, onDelete, canAdmin, empty = 'No hydro runs yet.' }) {
  const [showFailed, setShowFailed] = useState(false)
  if (!runs.length) return <div className="muted">{empty}</div>
  const bad = (r) => ['failed', 'cancelled', 'interrupted'].includes(r.status)
  const nBad = runs.filter(bad).length
  const shownRuns = showFailed ? runs : runs.filter((r) => !bad(r))
  return (<>{shownRuns.map((r) => {
    const t = toolOf(r.command)
    const files = r.request.files
    const ds = r.dates || []
    const dates = ds.length > 2 ? [`${formatDate(ds[0])} → ${formatDate(ds[ds.length - 1])} (${ds.length} dates)`] : ds.map((d) => formatDate(d))
    const area = r.request.center ? `${r.request.km} km square` : r.request.bbox ? 'box' : r.command === 'inspect' ? null : 'full scene'
    const h = r.headline
    return (
      <div key={r.id} className="hydro-run">
        <button type="button" className="job-row" data-status={r.status} onClick={() => onOpen(r.id)}>
          <span className="t">
            <span className="t1" title={`${t?.name || r.command}${r.band ? ` · ${r.band.toUpperCase()}-band` : ''}${area ? ` · ${area}` : ''}`}>{t?.name || r.command}{r.band ? ` · ${r.band.toUpperCase()}-band` : ''}{area ? ` · ${area}` : ''}</span>
            <span className="t2">{dates.length ? dates.join(r.command === 'change' ? ' → ' : ', ') : `${files.length} scene${files.length > 1 ? 's' : ''}`} · {r.status === 'running' ? 'running…' : r.status === 'completed' ? ago(r.created_at) : r.status}</span>
          </span>
          {h && <span className="v num"><b>{formatNumber(h.km2, 2)} km²</b><small>{formatNumber(h.acres)} acres</small></span>}
        </button>
        {canAdmin && r.status !== 'running' && <button type="button" className="icon-btn xs del" aria-label="Delete run" title="Delete run" onClick={() => onDelete(r.id)}><Icon name="close" size={12} /></button>}
      </div>
    )
  })}
  {nBad > 0 && <button type="button" className="link-btn" style={{ marginTop: 10 }} onClick={() => setShowFailed((x) => !x)}>{showFailed ? 'Hide failed and cancelled' : `Show ${nBad} failed or cancelled`}</button>}
  </>)
}

export default function HydroView() {
  const mode = useRunStore((s) => s.mode)
  const canAdmin = useRunStore((s) => s.canAdmin())
  const toast = useRunStore((s) => s.toast)
  const scenes = useRunStore((s) => s.scenes)
  const loadScenes = useRunStore((s) => s.loadScenes)
  const [status, setStatus] = useState(null)
  const [runs, setRuns] = useState([])
  const [page, setPage] = useState('list') // list | new | <run id>
  const [startTool, setStartTool] = useState('water')
  const refresh = useCallback(() => api('/hydro').then((r) => setRuns(r.filter((x) => x.command !== 'forest'))).catch(() => {}), [])
  useEffect(() => {
    if (mode !== 'local') return
    api('/hydro/status').then(setStatus).catch(() => setStatus({ found: false, old: true }))
    refresh()
    if (scenes == null) loadScenes()
  }, [mode, refresh, scenes, loadScenes])
  // Keep the list fresh while something runs.
  useEffect(() => {
    if (page !== 'list' || !runs.some((r) => r.status === 'running')) return
    const t = setTimeout(refresh, 1500)
    return () => clearTimeout(t)
  }, [page, runs, refresh])
  // Band and dates of each run, from the scene list (the request holds the file paths).
  const listed = useMemo(() => runs.map((r) => {
    const sc = r.request.files.map((f) => (scenes || []).find((s) => s.path === f)).filter(Boolean)
    return { ...r, band: sc.length && sc.every((s) => s.band === sc[0].band) ? sc[0].band : null, dates: sc.map((s) => s.date).filter(Boolean) }
  }), [runs, scenes])

  if (mode !== 'local') {
    return (
      <div className="empty-state">
        <Icon name="sliders" size={24} />
        <h3>Hydro tools run on your computer</h3>
        <p>Water per date, change, crops over time and polarimetry with nisar_hydro. Install NISAR Pro to use them.</p>
        <a className="btn" href="https://github.com/AdityaNarayanNayak-2/NISAR_PRO#install-and-run" target="_blank" rel="noreferrer">Get the app</a>
      </div>
    )
  }
  if (status && !status.found) {
    return (
      <div className="empty-state">
        <h3>nisar_hydro not found</h3>
        <p>{status.old ? 'This NISAR Pro server is older than the Hydro tools. Update NISAR Pro.' : 'The tool is not next to the engine. Install NISAR Pro 1.1.4 or newer, or build it with cargo build --release --bin nisar_hydro.'}</p>
      </div>
    )
  }
  if (page === 'new') return <NewRun initialTool={startTool} onStarted={(id) => { refresh(); setPage(id) }} onCancel={() => setPage('list')} />
  if (page !== 'list') return <div className="insp-scroll"><Result id={page} onBack={() => { refresh(); setPage('list') }} /></div>
  const del = async (id) => {
    try { await api(`/hydro/${id}`, { method: 'DELETE' }); refresh() } catch (e) { toast(e.message, 'err') }
  }
  return (
    <div className="insp-scroll">
      <div className="sec">
        <h3 style={{ marginTop: 0 }}>Ask a question</h3>
        <div className="q-tiles">
          {TOOLS.map((t) => (
            <button key={t.id} type="button" className="q-tile" disabled={!canAdmin} onClick={() => { setStartTool(t.id); setPage('new') }}>
              <span className="q">{t.q}</span>
              <span className="n">{t.name}</span>
            </button>
          ))}
        </div>
        <div className="hint">A second tool next to the flood engine. Its numbers are not the flood extent and never change it.</div>
      </div>
      <div className="sec">
        <h3>Your runs <span className="muted">{listed.filter((r) => !['failed', 'cancelled', 'interrupted'].includes(r.status)).length}</span></h3>
        <RunList runs={listed} onOpen={setPage} onDelete={del} canAdmin={canAdmin} empty="No runs yet. Pick a question above." />
      </div>
    </div>
  )
}
