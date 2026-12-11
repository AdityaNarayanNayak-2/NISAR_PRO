// Watch: areas the gateway follows on its own (sar-gateway/src/watch.rs, outlook.rs).
// Before a flood: rain over the area and the GloFAS river forecast at its river points against
// their 2-/5-year levels (a model, not a gauge). During and after: every new NISAR and Sentinel-1
// pass is compared with the pass before; the flood extent inside the area is the sum of regions
// whose centre lies in the area's box. Alerts go to a webhook or Telegram and to the Atom/CAP feed.
// The website shows a read-only snapshot (public/demo/watch.json).
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useRunStore } from '../stores/useRunStore'
import { useMapStore } from '../stores/useMapStore'
import { gatewayBase } from '../lib/gateway'
import { formatDate, formatNumber, formatShortDate } from '../lib/units'
import { api, areaStatus, demoWatch, lookStats, MISSION_COLOR, nextLooks } from '../lib/watch'
import { fitBbox } from '../map/mapHandle'
import Area from '../ui/Area'
import Icon from '../ui/Icon'
import WatchTimeline from './WatchTimeline'

const toBox = (b) => ({ west: b[0], south: b[1], east: b[2], north: b[3] })
const ring = (b) => [[[b.west, b.north], [b.east, b.north], [b.east, b.south], [b.west, b.south], [b.west, b.north]]]
const boxGeom = (b) => ({ type: 'Polygon', coordinates: ring(b) })
const fmtBox = (b) => `${b.west.toFixed(2)}, ${b.south.toFixed(2)} → ${b.east.toFixed(2)}, ${b.north.toFixed(2)}`
const ago = (t) => {
  if (!t) return 'never'
  const m = Math.round((Date.now() / 1000 - t) / 60)
  return m < 1 ? 'just now' : m < 60 ? `${m} min ago` : m < 1440 ? `${Math.round(m / 60)} h ago` : `${Math.round(m / 1440)} d ago`
}
const missionOf = (e) => e.mission || (e.band === 'C' ? 'Sentinel-1' : 'NISAR')
const EMPTY = {
  id: '', name: '', box: null, band: '', track: '', frame: '', alert_km2: 10, end_date: '', webhook_url: '', telegram_bot_token: '', telegram_chat_id: '',
  sources: ['nisar', 'sentinel1'], river_level_years: 5, rivers: [],
}

function AreaForm({ initial, onDone }) {
  const { viewBounds, picking, startPicking, setPreview } = useMapStore()
  const [v, setV] = useState(initial)
  const [err, setErr] = useState(null)
  const [busy, setBusy] = useState(false)
  const set = (k) => (e) => setV((o) => ({ ...o, [k]: e.target.value }))
  useEffect(() => useMapStore.subscribe((s, prev) => {
    if (s.picked === prev.picked) return
    if (s.picked?.kind === 'box') setV((o) => ({ ...o, box: s.picked.bbox }))
    if (s.picked?.kind === 'centre') setV((o) => ({ ...o, rivers: [...o.rivers, { name: '', lat: Number(s.picked.lat.toFixed(4)), lon: Number(s.picked.lon.toFixed(4)) }].slice(0, 5) }))
  }), [])
  useEffect(() => { setPreview(v.box ? boxGeom(v.box) : null) }, [v.box, setPreview])
  useEffect(() => () => setPreview(null), [setPreview])

  const box = v.box
  const size = box ? Math.max(box.east - box.west, box.north - box.south) : 0
  const toggle = (s) => setV((o) => ({ ...o, sources: o.sources.includes(s) ? o.sources.filter((x) => x !== s) : [...o.sources, s] }))
  const setRiver = (i, k) => (e) => setV((o) => ({ ...o, rivers: o.rivers.map((r, j) => (j === i ? { ...r, [k]: k === 'name' ? e.target.value : e.target.value } : r)) }))
  const save = async () => {
    setErr(null)
    if (!v.name.trim()) return setErr('Give the area a name.')
    if (!box) return setErr('Set the area: use the map view or draw a box.')
    if (size > 5) return setErr('The area can be at most 5° on a side. Zoom in or draw a smaller box.')
    if (!v.sources.length && Number(v.river_level_years) === 0) return setErr('Pick at least one satellite or turn the river warning on.')
    const rivers = v.rivers.map((r) => ({ name: r.name.trim() || `River point ${r.lat}, ${r.lon}`, lat: Number(r.lat), lon: Number(r.lon) }))
    if (rivers.some((r) => !Number.isFinite(r.lat) || !Number.isFinite(r.lon))) return setErr('Each river point needs a latitude and longitude.')
    const body = {
      id: v.id || undefined, name: v.name.trim(), bbox: [box.west, box.south, box.east, box.north].map((x) => Number(x.toFixed(4))),
      band: v.band || null, track: v.track ? Number(v.track) : null, frame: v.frame ? Number(v.frame) : null,
      alert_km2: Number(v.alert_km2) || 0, end_date: v.end_date || null, sources: v.sources, rivers, river_level_years: Number(v.river_level_years),
      webhook_url: v.webhook_url.trim() || null, telegram_bot_token: v.telegram_bot_token.trim() || null, telegram_chat_id: v.telegram_chat_id.trim() || null,
    }
    setBusy(true)
    try { await api('/watch/areas', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) }); onDone(true) } catch (e) { setErr(e.message) } finally { setBusy(false) }
  }
  const editing = !!v.id
  return (
    <div className="sec watch-form">
      <h3>{editing ? 'Edit area' : 'New area'}</h3>
      <label className="field"><span>Name</span><input className="input" value={v.name} onChange={set('name')} placeholder="e.g. Kosi embankment, Saharsa" maxLength={80} /></label>
      <div className="field">
        <span>Area</span>
        <div className="watch-box">
          <span className="mono">{box ? fmtBox(box) : 'Not set'}</span>
          <div style={{ display: 'flex', gap: 6 }}>
            <button type="button" className="btn btn-sm" disabled={!viewBounds} onClick={() => setV((o) => ({ ...o, box: viewBounds }))}>Use map view</button>
            <button type="button" className="btn btn-sm" aria-pressed={picking === 'box'} onClick={() => startPicking(picking === 'box' ? null : 'box')}><Icon name="box" size={14} />{picking === 'box' ? 'Click two corners…' : 'Draw box'}</button>
          </div>
        </div>
        {size > 5 && <p className="note" style={{ color: 'var(--err)' }}>{size.toFixed(1)}° wide; at most 5°.</p>}
      </div>

      <fieldset className="field watch-sats">
        <span>Satellites</span>
        <label className="check"><input type="checkbox" checked={v.sources.includes('nisar')} onChange={() => toggle('nisar')} /><i style={{ background: MISSION_COLOR.NISAR }} />NISAR L/S-band <em>needs an Earthdata token to download</em></label>
        <label className="check"><input type="checkbox" checked={v.sources.includes('sentinel1')} onChange={() => toggle('sentinel1')} /><i style={{ background: MISSION_COLOR['Sentinel-1'] }} />Sentinel-1 C-band <em>no account, about 2 GB per pass</em></label>
      </fieldset>
      {v.sources.includes('nisar') && (
        <div className="watch-grid">
          <label className="field"><span>NISAR band</span><select className="input" value={v.band} onChange={set('band')}><option value="">L and S</option><option value="l">L only</option><option value="s">S only</option></select></label>
          <label className="field"><span>Track</span><input className="input mono" inputMode="numeric" value={v.track} onChange={set('track')} placeholder="any" /></label>
          <label className="field"><span>Frame</span><input className="input mono" inputMode="numeric" value={v.frame} onChange={set('frame')} placeholder="any" /></label>
        </div>
      )}

      <div className="watch-grid two">
        <label className="field"><span>Radar alert at (km²)</span><input className="input mono" type="number" min="0" step="1" value={v.alert_km2} onChange={set('alert_km2')} /></label>
        <label className="field"><span>River warning at</span>
          <select className="input" value={v.river_level_years} onChange={set('river_level_years')}>
            <option value={2}>2-year level</option><option value={5}>5-year level</option><option value={20}>20-year level</option><option value={0}>Off</option>
          </select>
        </label>
      </div>

      {Number(v.river_level_years) > 0 && (
        <div className="field">
          <span>River points <em>· none set: the biggest rivers in the box</em></span>
          {v.rivers.map((r, i) => (
            <div key={i} className="watch-river">
              <input className="input" value={r.name} onChange={setRiver(i, 'name')} placeholder="River and town" maxLength={60} />
              <input className="input mono" value={r.lat} onChange={setRiver(i, 'lat')} aria-label="Latitude" />
              <input className="input mono" value={r.lon} onChange={setRiver(i, 'lon')} aria-label="Longitude" />
              <button type="button" className="icon-btn" onClick={() => setV((o) => ({ ...o, rivers: o.rivers.filter((_, j) => j !== i) }))} aria-label="Remove river point"><Icon name="close" size={13} /></button>
            </div>
          ))}
          {v.rivers.length < 5 && <button type="button" className="btn btn-sm" aria-pressed={picking === 'centre'} onClick={() => startPicking(picking === 'centre' ? null : 'centre')}><Icon name="plus" size={13} />{picking === 'centre' ? 'Click the river on the map…' : 'Add a river point'}</button>}
        </div>
      )}

      <label className="field"><span>Passes up to</span><input className="input mono" type="date" value={v.end_date} onChange={set('end_date')} /></label>
      <p className="note" style={{ marginTop: -4 }}>Leave empty to follow new passes and forecasts. A date replays a past season (river data is then history, not a forecast).</p>
      <details className="watch-notify">
        <summary>Where to send alerts</summary>
        <label className="field"><span>Webhook (Slack, Discord, Google Chat, n8n …)</span><input className="input mono tiny-input" value={v.webhook_url} onChange={set('webhook_url')} placeholder={editing ? 'leave empty to keep' : 'https://…'} spellCheck="false" /></label>
        <div className="watch-grid two">
          <label className="field"><span>Telegram bot token</span><input className="input mono tiny-input" type="password" autoComplete="off" value={v.telegram_bot_token} onChange={set('telegram_bot_token')} placeholder={editing ? 'leave empty to keep' : '123456:ABC…'} /></label>
          <label className="field"><span>Telegram chat id</span><input className="input mono tiny-input" value={v.telegram_chat_id} onChange={set('telegram_chat_id')} placeholder={editing ? 'leave empty to keep' : '-100…'} /></label>
        </div>
      </details>
      {err && <div className="warn-row" style={{ borderColor: 'rgba(248,113,113,.4)', marginTop: 8 }}>{err}</div>}
      <div style={{ display: 'flex', gap: 8, marginTop: 12 }}>
        <button type="button" className="btn btn-accent" disabled={busy} onClick={save}>{editing ? 'Save' : 'Start watching'}</button>
        <button type="button" className="btn" onClick={() => onDone(false)}>Cancel</button>
      </div>
    </div>
  )
}

function Result({ e, onOpen, demo }) {
  if (e.kind === 'river') {
    const r = e.river || {}
    return (
      <li className="watch-ev river">
        <div className="h"><span className="d">{formatDate(r.date)}</span><span className="watch-alert"><Icon name="warn" size={12} />River warning</span></div>
        <div className="a">{r.name}</div>
        <div className="m">GloFAS forecast median {formatNumber(r.value)} m³/s, at or above the {r.level_years}-year level ({formatNumber(r.level)} m³/s). Model forecast, not a gauge.</div>
        {e.notified?.length > 0 && <div className="m">Sent to {e.notified.join(', ')}</div>}
      </li>
    )
  }
  const delta = Number.isFinite(e.flood_km2) && Number.isFinite(e.previous_flood_km2) ? e.flood_km2 - e.previous_flood_km2 : null
  const m = missionOf(e)
  return (
    <li className={`watch-ev ${e.status}`}>
      <div className="h">
        <span className="d">{formatShortDate(e.baseline_date)} → {formatShortDate(e.active_date)}</span>
        <span className="badge sm"><i className="mdot" style={{ background: MISSION_COLOR[m] }} />{m === 'Sentinel-1' ? 'Sentinel-1' : `NISAR ${e.band}`}</span>
        {e.alert && <span className="watch-alert" title="At or above the alert level"><Icon name="warn" size={12} />Alert</span>}
        {e.status !== 'done' && <span className={`watch-st ${e.status}`}>{e.status === 'waiting' ? 'Waiting' : 'Failed'}</span>}
      </div>
      {e.status === 'done' ? (
        <>
          <div className="v"><Area km2={e.flood_km2} acres={e.flood_acres} /></div>
          <div className="m">
            {formatNumber(e.regions_in_area)} regions
            {delta != null && <> · {delta >= 0 ? '+' : '−'}{formatNumber(Math.abs(delta), 2)} km² vs previous pass</>}
            {e.notified?.length > 0 && <> · sent to {e.notified.join(', ')}</>}
          </div>
          {(e.run_id || (e.alert && !demo)) && (
            <div className="acts">
              {e.run_id && <button type="button" className="btn btn-sm" onClick={() => onOpen(e.run_id)}>Open the map</button>}
              {e.alert && !demo && <a className="btn btn-sm" href={`${gatewayBase()}/watch/cap/${e.id}.xml`} target="_blank" rel="noreferrer">CAP alert <Icon name="external" size={12} /></a>}
            </div>
          )}
        </>
      ) : <div className="m">{e.note}</div>}
    </li>
  )
}

function Looks({ outlook }) {
  const both = lookStats(outlook.passes, ['NISAR', 'Sentinel-1'])
  const rows = [['NISAR only', lookStats(outlook.passes, ['NISAR'])], ['Sentinel-1 only', lookStats(outlook.passes, ['Sentinel-1'])], ['Both', both]]
  const next = nextLooks(outlook.passes)
  const days = Math.round((Date.parse(outlook.until) - Date.parse(outlook.start)) / 86400000)
  return (
    <div className="sec">
      <h3>Radar looks</h3>
      <table className="watch-looks">
        <thead><tr><th>Last {days} days</th><th>Looks</th><th>Longest wait</th></tr></thead>
        <tbody>{rows.map(([k, s]) => <tr key={k} className={k === 'Both' ? 'hi' : ''}><td>{k}</td><td>{s.looks}</td><td>{s.gap == null ? '—' : `${s.gap} days`}</td></tr>)}</tbody>
      </table>
      <p className="note">A look = a pass whose scene covers at least 90 % of the area. Radar sees through cloud, day and night.</p>
      {next.length > 0 && (
        <>
          <h4 className="watch-h4">Next looks <span className="muted">predicted</span></h4>
          <ul className="watch-next">
            {next.map((p) => (
              <li key={p.date + p.platform + p.orbit + p.frame}>
                <i className="mdot" style={{ background: MISSION_COLOR[p.mission] }} />
                <span className="d">{formatShortDate(p.date)}</span>
                <span>{p.mission === 'NISAR' ? `NISAR ${p.band}, track ${p.orbit}` : `${p.platform}, orbit ${p.orbit}`}</span>
                <span className="muted">{Math.round(p.coverage * 100)} %</span>
              </li>
            ))}
          </ul>
          <p className="note">From each orbit's 12-day repeat. A satellite can skip a pass.</p>
        </>
      )}
    </div>
  )
}

function Rivers({ outlook }) {
  if (!outlook.rivers?.length) return null
  return (
    <ul className="watch-rivers">
      {outlook.rivers.map((r) => {
        const fa = r.first_above
        const verb = outlook.live ? (fa?.by === 'forecast median' ? 'forecast to reach' : fa ? 'could reach' : null) : fa ? 'reached' : null
        return (
          <li key={r.name} className={r.status}>
            <b>{r.name}</b>
            <span>
              {verb ? <>{verb} its {fa.level_years}-year level on {formatShortDate(fa.date)} ({formatNumber(fa.value)} m³/s{fa.by === 'ensemble maximum' ? ', wettest forecast member' : ''})</>
                : r.peak ? <>stays under its {outlook.level_years}-year level; peak {formatNumber(r.peak.value)} m³/s on {formatShortDate(r.peak.date)}</> : r.error || 'no data'}
            </span>
          </li>
        )
      })}
    </ul>
  )
}

function AreaDetail({ area, outlook, events, onBack, onCheck, onEdit, onRemove, onRefresh, checking, canAdmin, demo, onOpen, loading }) {
  const st = areaStatus(outlook, events)
  const rainPeak = (outlook?.rain?.days || []).filter((d) => d.t <= outlook.until && d.mean != null).reduce((a, d) => (!a || d.mean > a.mean ? d : a), null)
  return (
    <>
      <div className="sec watch-head">
        <button type="button" className="link back" onClick={onBack}><Icon name="back" size={14} />All areas</button>
        <h2>{area.name}</h2>
        <div className="watch-tags">
          <span className={`watch-pill ${st.key}`}>{st.label}</span>
          {area.end_date ? <span className="muted">Replay of a past season, up to {formatDate(area.end_date)}</span> : <span className="muted">Live · checked {ago(area.last_checked)}</span>}
        </div>
        {canAdmin && !demo && (
          <div className="acts">
            <button type="button" className="btn btn-sm" disabled={checking} onClick={onCheck}>{checking ? <><span className="spin" />Checking…</> : 'Check now'}</button>
            <button type="button" className="btn btn-sm" onClick={onRefresh} disabled={loading}>Refresh outlook</button>
            <button type="button" className="btn btn-sm" onClick={onEdit}>Edit</button>
            <button type="button" className="icon-btn" onClick={onRemove} aria-label={`Stop watching ${area.name}`} title="Stop watching"><Icon name="trash" size={14} /></button>
          </div>
        )}
      </div>

      <div className="sec">
        <h3>Before the flood: rain and rivers</h3>
        {!outlook ? <p className="note">{loading ? <><span className="spin" /> Asking GloFAS, ERA5, NASA and Planetary Computer… (up to a minute)</> : 'No outlook yet.'}</p> : (
          <>
            <WatchTimeline outlook={outlook} events={events} />
            {rainPeak && <p className="watch-lead">Wettest day over the area: <b>{formatShortDate(rainPeak.t)}</b>, {formatNumber(rainPeak.mean, 1)} mm on average.</p>}
            <Rivers outlook={outlook} />
            <p className="note">
              River flow: GloFAS v4 model (Copernicus) on a 5 km grid, not a gauge. Flood levels are the 2- and 5-year yearly maxima of its {outlook.rivers?.[0]?.levels ? `${outlook.rivers[0].levels.first_year}–${outlook.rivers[0].levels.last_year}` : ''} history.
              {outlook.live ? ' Forecast: dashed line = median of the ensemble, shaded = up to the wettest member.' : ' Replay: the river and rain lines are history, so they show what happened, not what was forecast.'}
              {' '}Check the official forecasts (CWC, state water resources) before acting.
            </p>
            {outlook.errors?.length > 0 && <div className="warn-row">{outlook.errors.join(' · ')}</div>}
          </>
        )}
      </div>

      {outlook && <Looks outlook={outlook} />}

      <div className="sec">
        <h3>During and after: what radar saw <span className="muted">{events.filter((e) => e.kind !== 'river').length || ''}</span></h3>
        {events.length === 0 ? <p className="note" style={{ marginTop: 0 }}>Each processed pass pair appears here.</p> : (
          <ul className="watch-evs">{events.slice(0, 30).map((e) => <Result key={e.id} e={e} onOpen={onOpen} demo={demo} />)}</ul>
        )}
        <p className="note">Flood extent inside the area counts the regions whose centre is inside it. Water detected by radar; not confirmed on the ground.</p>
      </div>
    </>
  )
}

function AreaRow({ a, outlook, events, onPick }) {
  const st = areaStatus(outlook, events)
  const next = outlook ? nextLooks(outlook.passes, 1)[0] : null
  return (
    <li>
      <button type="button" className="watch-row" onClick={onPick}>
        <span className="h"><span className="n">{a.name}</span><span className={`watch-pill ${st.key}`}>{st.label}</span></span>
        <span className="m">
          {st.radar ? <>Radar {formatShortDate(st.radar.active_date)}: <Area km2={st.radar.flood_km2} acres={st.radar.flood_acres} /></> : 'No radar result yet'}
        </span>
        <span className="m">
          {(a.sources || []).map((s) => (s === 'nisar' ? 'NISAR' : 'Sentinel-1')).join(' + ') || 'River only'}
          {next ? ` · next look ${formatShortDate(next.date)} (${next.mission === 'NISAR' ? 'NISAR' : next.platform})` : ''}
          {a.end_date ? ` · replay to ${formatShortDate(a.end_date)}` : ''}
        </span>
      </button>
    </li>
  )
}

export default function WatchView() {
  const mode = useRunStore((s) => s.mode)
  const open = useRunStore((s) => s.open)
  const refreshRuns = useRunStore((s) => s.refresh)
  const canAdmin = useRunStore((s) => s.canAdmin())
  const setPreview = useMapStore((s) => s.setPreview)
  const [data, setData] = useState(null)
  const [outlooks, setOutlooks] = useState({})
  const [loadingOutlook, setLoadingOutlook] = useState({})
  const [err, setErr] = useState(null)
  const [form, setForm] = useState(null)
  const [sel, setSel] = useState(null)
  const [checking, setChecking] = useState({})
  const demo = mode !== 'local'


  const requested = useRef(new Set())
  const getOutlook = useCallback(async (id, fresh = false) => {
    requested.current.add(id)
    setLoadingOutlook((l) => ({ ...l, [id]: true }))
    try {
      const o = await api(`/watch/areas/${id}/outlook${fresh ? '?fresh=1' : ''}`)
      setOutlooks((m) => ({ ...m, [id]: o }))
    } catch (e) { setErr(e.message) } finally { setLoadingOutlook((l) => ({ ...l, [id]: false })) }
  }, [])
  // The list, then the outlook of each area not asked for yet (the gateway keeps them 30 minutes).
  const load = useCallback(() => api('/watch').then((d) => {
    setData(d)
    setErr(null)
    for (const a of d.areas || []) if (!requested.current.has(a.id)) getOutlook(a.id)
  }).catch((e) => setErr(e.message)), [getOutlook])
  useEffect(() => {
    if (mode === 'local') {
      let alive = true
      const tick = () => alive && load()
      tick()
      const t = setInterval(tick, 10000)
      return () => { alive = false; clearInterval(t) }
    }
    if (mode === 'demo') {
      demoWatch().then((d) => {
        if (!d) return
        setData({ areas: d.areas, events: d.events, demo: true, made_at: d.made_at })
        setOutlooks(d.outlooks || {})
      })
    }
    return undefined
  }, [mode, load])
  const areas = useMemo(() => data?.areas || [], [data])
  const events = useMemo(() => data?.events || [], [data])

  // Map: all watched boxes in the list, the chosen one in detail.
  const selArea = areas.find((a) => a.id === sel)
  useEffect(() => {
    if (form) return undefined
    if (selArea) {
      // The box and the river cells the outlook used.
      const pts = (outlooks[selArea.id]?.rivers || []).map((r) => ({ type: 'Feature', properties: { name: r.name }, geometry: { type: 'Point', coordinates: [r.lon, r.lat] } }))
      setPreview({ type: 'FeatureCollection', features: [{ type: 'Feature', properties: {}, geometry: boxGeom(toBox(selArea.bbox)) }, ...pts] })
    }
    else if (areas.length) setPreview({ type: 'MultiPolygon', coordinates: areas.map((a) => ring(toBox(a.bbox))) })
    return () => setPreview(null)
  }, [selArea, areas, form, setPreview, outlooks])

  if (mode !== 'local' && !data) {
    return (
      <div className="sec home-hero">
        <h2>Watch an area</h2>
        <p>The installed app follows your areas: rain and river forecasts before a flood, then every new NISAR and Sentinel-1 pass, with alerts when the flood extent passes your level.</p>
        <div className="home-acts"><a className="btn" href="https://github.com/AdityaNarayanNayak-2/NISAR_PRO/blob/main/deploy/README.md" target="_blank" rel="noreferrer">How to install it</a></div>
      </div>
    )
  }

  const check = async (id) => {
    setChecking((c) => ({ ...c, [id]: true }))
    try {
      await api(`/watch/areas/${id}/check`, { method: 'POST' })
      const start = Date.now()
      const before = data?.areas.find((a) => a.id === id)?.last_checked
      while (Date.now() - start < 60 * 60 * 1000) {
        await new Promise((r) => setTimeout(r, 4000))
        const d = await api('/watch')
        setData(d)
        if (d.areas.find((a) => a.id === id)?.last_checked !== before) break
      }
      refreshRuns?.()
      getOutlook(id)
    } catch (e) { setErr(e.message) } finally { setChecking((c) => ({ ...c, [id]: false })) }
  }
  const remove = async (a) => {
    if (!window.confirm(`Stop watching "${a.name}"? Past results stay in the list.`)) return
    try { await api(`/watch/areas/${a.id}`, { method: 'DELETE' }); setSel(null); load() } catch (e) { setErr(e.message) }
  }
  const edit = (a) => setForm({
    ...EMPTY, id: a.id, name: a.name, box: toBox(a.bbox), band: a.band || '', track: a.track ?? '', frame: a.frame ?? '', alert_km2: a.alert_km2, end_date: a.end_date || '',
    sources: a.sources || EMPTY.sources, river_level_years: a.river_level_years ?? 5, rivers: a.rivers || [],
  })
  const pick = (a) => { setSel(a.id); fitBbox(toBox(a.bbox)) }
  const evOf = (id) => events.filter((e) => e.area_id === id)

  if (form) return <AreaForm initial={form} onDone={(saved) => { setForm(null); if (saved) { load(); if (form.id) getOutlook(form.id, true) } }} />

  if (selArea) {
    return (
      <AreaDetail area={selArea} outlook={outlooks[selArea.id]} events={evOf(selArea.id)} loading={loadingOutlook[selArea.id]} demo={demo}
        onBack={() => setSel(null)} onCheck={() => check(selArea.id)} checking={checking[selArea.id]} canAdmin={canAdmin}
        onEdit={() => edit(selArea)} onRemove={() => remove(selArea)} onRefresh={() => getOutlook(selArea.id, true)} onOpen={(id) => open(id)} />
    )
  }

  return (
    <>
      <div className="sec">
        <p className="watch-intro">Each area is followed in two steps. <b>Before</b>: rain and the river forecast against the river's own flood levels. <b>During and after</b>: every new NISAR and Sentinel-1 pass is compared with the one before, through cloud.</p>
        {data?.demo ? <p className="note">A snapshot from the installed app{data.made_at ? `, ${formatDate(data.made_at.slice(0, 10))}` : ''}. The online demo does not check new passes.</p> : data && (
          <div className="watch-chips">
            <span className="chip">Checks every {formatNumber(data.interval_minutes)} min{data.enabled ? '' : ' (off)'}</span>
            <span className={`chip ${data.can_download ? '' : 'warn'}`}>{data.can_download ? 'NISAR downloads on' : 'NISAR: no Earthdata token'}</span>
            <span className="chip">Sentinel-1: no account needed</span>
          </div>
        )}
        {err && <div className="warn-row" style={{ borderColor: 'rgba(248,113,113,.4)', marginTop: 10 }}>{err}</div>}
      </div>

      <div className="sec">
        <h3>Areas <span className="muted">{areas.length || ''}</span></h3>
        {areas.length === 0 && <p className="note" style={{ marginTop: 0 }}>{canAdmin ? 'No area yet. Move the map to a district or river reach and add it.' : 'No area is watched on this machine yet.'}</p>}
        <ul className="watch-areas">
          {areas.map((a) => <AreaRow key={a.id} a={a} outlook={outlooks[a.id]} events={evOf(a.id)} onPick={() => pick(a)} />)}
        </ul>
        {canAdmin && !demo && <button type="button" className="btn" style={{ marginTop: 12 }} onClick={() => setForm({ ...EMPTY })}><Icon name="plus" size={14} />Add area</button>}
      </div>

      {!demo && (
        <div className="sec">
          <h3>For other systems</h3>
          <div className="watch-links">
            <a className="btn btn-sm" href={`${gatewayBase()}/watch/feed.xml`} target="_blank" rel="noreferrer">Alert feed (Atom + CAP 1.2) <Icon name="external" size={12} /></a>
            <a className="btn btn-sm" href={`${gatewayBase()}/stac`} target="_blank" rel="noreferrer">STAC catalog of all runs <Icon name="external" size={12} /></a>
          </div>
          <p className="note">CAP is the alert format used by disaster agencies, India's SACHET included. STAC lets QGIS, ArcGIS or any GIS find every run's GeoTIFF and GeoJSON.</p>
        </div>
      )}
    </>
  )
}
