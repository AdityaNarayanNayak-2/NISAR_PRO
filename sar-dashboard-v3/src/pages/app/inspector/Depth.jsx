// Depth & 3D tab: how deep the new water may be (FwDET estimate from the flood edge and the
// Copernicus DEM), shown on 3D terrain, with a camera tour of the largest areas.
// Numbers come from depth_summary.json (nisar_hydro depth); nothing is computed or rounded here
// except the shares of the estimated area. The depth is an estimate, never a measurement.
import { useEffect, useMemo, useRef, useState } from 'react'
import { useRunStore } from '../stores/useRunStore'
import { useMapStore } from '../stores/useMapStore'
import { fetchDepth, startDepth, loadDepthLayer, resetTerrainCache, DEPTH_BANDS } from '../lib/depth'
import { regionList, hotspots } from '../lib/regions'
import { placeFor, placeLabel } from '../lib/places'
import { gatewayUrl } from '../lib/gateway'
import { demoTwinId } from '../lib/impact'
import { formatNumber } from '../lib/units'
import { site } from '../../../lib/site.js'
import { mapHandle, freePadding } from '../map/mapHandle'
import Area from '../ui/Area'
import Icon from '../ui/Icon'

const m = (v) => (Number.isFinite(v) ? `${v.toFixed(2)} m` : '—')
const reduced = () => typeof window !== 'undefined' && window.matchMedia?.('(prefers-reduced-motion: reduce)').matches

/** Depth estimate state for a run, polled while the gateway works on it. */
function useDepth(run, mode) {
  const [st, setSt] = useState({ id: null, status: 'loading' })
  const [tick, setTick] = useState(0)
  useEffect(() => {
    if (!run) return
    let off = false
    let t = 0
    const poll = () => fetchDepth(run, mode).then((d) => {
      if (off) return
      setSt({ id: run.id, ...d })
      if (d.status === 'running') t = setTimeout(poll, 2000)
    }, (e) => !off && setSt({ id: run.id, status: 'error', error: String(e.message || e) }))
    poll()
    return () => { off = true; clearTimeout(t) }
    // run object changes on every list refresh; the id is what matters
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [run?.id, mode, tick])
  return [st.id === run?.id ? st : { status: 'loading' }, () => setTick((x) => x + 1)]
}

/** Overture buildings in the flood extent by estimated depth, counted offline for the Bihar runs
 *  (scripts/impact_overture/build_depth_buildings.py). Local runs use the matching demo run. */
function useDepthBuildings(run, mode) {
  const rep = useRunStore((s) => s.reports[run.id]?.data)
  const [b, setB] = useState({ id: null, v: null })
  useEffect(() => {
    let off = false
    ;(async () => {
      const id = mode === 'demo' ? run.id : await demoTwinId(rep, site)
      if (!id) return null
      const res = await fetch(site(`/demo/runs/${id}/buildings.json`))
      return res.ok ? (await res.json())?.overture_by_depth || null : null
    })().then((v) => !off && setB({ id: run.id, v }), () => !off && setB({ id: run.id, v: null }))
    return () => { off = true }
  }, [run.id, mode, rep])
  return b.id === run.id ? b.v : null
}

function Bands({ summary, buildings }) {
  const rows = DEPTH_BANDS.map((b) => ({ ...b, area: summary.area_by_depth?.find((x) => x.band === b.band)?.area, bld: buildings?.bands?.find((x) => x.band === b.band)?.buildings }))
  const total = rows.reduce((s, r) => s + (r.area?.km2 || 0), 0)
  const max = Math.max(...rows.map((r) => r.area?.km2 || 0), 1e-9)
  return (
    <table className="depth-bands" aria-label="Flood extent by estimated depth">
      <thead><tr><th>Depth</th><th aria-hidden="true" /><th className="r">Area</th>{buildings && <th className="r">Buildings</th>}</tr></thead>
      <tbody>
        {rows.map((r) => (
          <tr key={r.band} title={total ? `${((100 * (r.area?.km2 || 0)) / total).toFixed(1)} % of the area with a depth estimate` : undefined}>
            <td><span className="sw" style={{ background: r.color }} />{r.label}</td>
            <td className="bar-cell"><span className="bar" style={{ width: `${Math.max(1.5, (100 * (r.area?.km2 || 0)) / max)}%`, background: r.color }} /></td>
            <td className="r">{r.area ? <Area km2={r.area.km2} acres={r.area.acres} stacked /> : '—'}</td>
            {buildings && <td className="r num bld">{r.bld == null ? '—' : formatNumber(r.bld)}</td>}
          </tr>
        ))}
      </tbody>
    </table>
  )
}

/** Camera tour: the five largest flood areas, one after another, tilted over the terrain. */
function Tour({ run, mode }) {
  const regions = useRunStore((s) => s.regions[run.id])
  const touring = useMapStore((s) => s.touring)
  const setTouring = useMapStore((s) => s.setTouring)
  const [stop, setStop] = useState(null)
  const top = useMemo(() => (regions?.status === 'ok' ? hotspots(regionList(regions.data), 5) : []), [regions])
  const timer = useRef(0)
  const [names, setNames] = useState({})
  useEffect(() => {
    let off = false
    top.forEach((r) => placeFor(r.lat, r.lon, mode, run.places).then((p) => !off && p && setNames((n) => ({ ...n, [r.id]: placeLabel(p) }))))
    return () => { off = true }
  }, [top, mode, run.places])
  useEffect(() => {
    const map = mapHandle.current
    if (!touring || !map || !top.length) return
    let i = 0
    const next = () => {
      if (i >= top.length) { setTouring(false); setStop(null); return }
      const r = top[i]
      setStop(i)
      const cam = { center: [r.lon, r.lat], zoom: 12.4, pitch: 64, bearing: -25 + i * 38, padding: freePadding(0) }
      if (reduced()) map.jumpTo(cam)
      else map.flyTo({ ...cam, duration: 4200, curve: 1.3, essential: false })
      i += 1
      timer.current = setTimeout(next, reduced() ? 3500 : 7000)
    }
    next()
    return () => clearTimeout(timer.current)
  }, [touring, top, setTouring])
  if (!top.length) return null
  return (
    <div className="tour">
      <div className="tour-row">
        <button type="button" className={`btn ${touring ? '' : 'btn-primary'}`} onClick={() => setTouring(!touring)}>
          <Icon name={touring ? 'close' : 'play'} size={13} />{touring ? 'Stop the tour' : top.length === 1 ? 'Fly to the flood area' : `Fly through the ${top.length} largest areas`}
        </button>
      </div>
      {touring && stop != null && (
        <p className="tour-now" aria-live="polite"><span className="num">{stop + 1}/{top.length}</span> {names[top[stop].id] || `${top[stop].lat.toFixed(3)}, ${top[stop].lon.toFixed(3)}`} · <Area km2={top[stop].km2} acres={top[stop].acres} /></p>
      )}
    </div>
  )
}

function HeightScale() {
  const exaggeration = useMapStore((s) => s.exaggeration)
  const setExaggeration = useMapStore((s) => s.setExaggeration)
  const info = useMapStore((s) => s.terrainInfo)
  return (
    <div className="kv-row">
      <span>Height</span>
      <div className="seg sm" role="group" aria-label="Vertical scale">
        {[1, 3, 10].map((x) => <button key={x} type="button" aria-pressed={exaggeration === x} onClick={() => setExaggeration(x)}>×{x}</button>)}
      </div>
      <small className="muted">{info?.label || 'Elevation tiles'}{exaggeration > 1 ? `, heights × ${exaggeration}` : ''}</small>
    </div>
  )
}

export default function DepthView({ run }) {
  const mode = useRunStore((s) => s.mode)
  const canAdmin = useRunStore((s) => s.canAdmin())
  const [st, refresh] = useDepth(run, mode)
  const setDepthImage = useMapStore((s) => s.setDepthImage)
  const depthImage = useMapStore((s) => s.depthImage)
  const setTerrain = useMapStore((s) => s.setTerrain)
  const terrain = useMapStore((s) => s.terrain)
  const [show, setShow] = useState(true)
  const [layerErr, setLayerErr] = useState(null)
  const [busy, setBusy] = useState(false)
  const buildings = useDepthBuildings(run, mode)

  // This tab is the 3D workflow: tilt the map once when it opens.
  useEffect(() => { setTerrain(true) }, [setTerrain])
  useEffect(() => () => { useMapStore.getState().setTouring(false) }, [])

  // Depth layer on the map while this tab is open and the estimate exists.
  const summary = st.status === 'completed' ? st.summary : null
  useEffect(() => {
    if (!summary || !show) { setDepthImage(null); return }
    let off = false
    let url = null
    resetTerrainCache()
    loadDepthLayer(st, mode).then((layer) => {
      if (off) return URL.revokeObjectURL(layer.url)
      url = layer.url
      setLayerErr(null)
      setDepthImage({ ...layer, opacity: 0.92 })
    }, (e) => !off && setLayerErr(String(e.message || e)))
    return () => {
      off = true
      setDepthImage(null)
      if (url) setTimeout(() => URL.revokeObjectURL(url), 1000)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [summary, show, mode])

  const start = async () => {
    setBusy(true)
    try { await startDepth(run); refresh() } catch (e) { setLayerErr(String(e.message || e)) } finally { setBusy(false) }
  }

  const pr = summary?.depth_m_median_p90_max || []
  return (
    <>
      <div className="sec">
        <h3>Water depth <span className="muted">(estimate)</span></h3>
        <p className="lede-sm">How deep the new water may be: the ground height where the flood meets dry land gives the water level; depth is that level minus the ground.</p>

        {st.status === 'loading' && <div className="skel" style={{ width: '70%' }} />}
        {(st.status === 'unavailable' || st.status === 'error') && (
          <p className="muted">{st.status === 'error' ? `Could not read the depth state: ${st.error}` : 'No depth estimate was shipped with this demo run.'}</p>
        )}
        {st.status === 'none' && (
          <>
            <ol className="steps-sm">
              <li><b>Terrain.</b> Copernicus DEM GLO-30 tiles for the scene (free, downloaded once, about 20–60 MB each).</li>
              <li><b>Water level.</b> Ground height at the flood edge, spread over the flooded area.</li>
              <li><b>Depth.</b> Level minus ground, for every 80 m flood pixel. Steeper than 7 % is left out.</li>
            </ol>
            {canAdmin
              ? <button type="button" className="btn btn-primary" disabled={busy || st.class_map === false} onClick={start}>{busy ? 'Starting…' : 'Estimate depth'}</button>
              : <p className="muted">Estimating depth needs the admin login on this NISAR Pro.</p>}
          </>
        )}
        {st.status === 'running' && <p className="running-line"><span className="spin" /> Working: {st.step || 'starting'}…</p>}
        {st.status === 'failed' && (
          <>
            <div className="warn-row">{st.error || 'The depth estimate failed.'}</div>
            {canAdmin && <button type="button" className="btn" onClick={start} disabled={busy}>Try again</button>}
          </>
        )}

        {summary && (
          <>
            <div className="depth-stats">
              <div><b className="num">{m(pr[0])}</b><span>median</span></div>
              <div><b className="num">{m(pr[1])}</b><span>9 in 10 pixels are shallower</span></div>
              <div><b className="num">{m(pr[2])}</b><span>deepest pixel</span></div>
            </div>
            <Bands summary={summary} buildings={buildings} />
            <p className="note">Depth estimated for <Area km2={summary.depth_estimated.km2} acres={summary.depth_estimated.acres} /> of <Area km2={summary.water.km2} acres={summary.water.acres} /> flood extent.</p>
            {buildings && <p className="note">Buildings: Overture Maps footprints (Google, Microsoft, OpenStreetMap) whose centre is on a flood pixel, {formatNumber(buildings.inside)} in all{buildings.no_depth_estimate ? `, ${formatNumber(buildings.no_depth_estimate)} without a depth estimate` : ''}. Exposure, not damage.</p>}
            <label className="switch-row">
              <input type="checkbox" checked={show} onChange={(e) => setShow(e.target.checked)} />
              <span>Show depth on the map</span>
              <small className="muted">{show ? 'replaces the confidence colours' : 'confidence colours shown'}</small>
            </label>
            {layerErr && <div className="warn-row">{layerErr}</div>}
          </>
        )}
      </div>

      <div className="sec">
        <h3>3D view</h3>
        {!terrain && <button type="button" className="btn" onClick={() => setTerrain(true)}>Tilt the map (3D)</button>}
        {terrain && <HeightScale />}
        <Tour run={run} mode={mode} />
        <p className="note">Right-drag (or Ctrl + drag) to tilt and turn. On a phone: two fingers.</p>
      </div>

      {summary && (
        <div className="sec">
          <h3>How far to trust it</h3>
          <ul className="plain-list">
            <li>An estimate, not a measurement. Not confirmed on the ground.</li>
            <li>The DEM is a surface model: trees and buildings at a flood edge raise the water level, so depth there comes out too high.</li>
            <li>Thin flood patches are nearly all edge, so their depth is about 0 m. This is why the median is small.</li>
            <li>Left out: slope over {summary.max_slope_pct} % <Area km2={summary.left_out_steep.km2} acres={summary.left_out_steep.acres} />, no land edge nearby <Area km2={summary.left_out_no_land_edge.km2} acres={summary.left_out_no_land_edge.acres} />.</li>
          </ul>
          <p className="note">Method: FwDET (Cohen et al. 2018), simplified, water level averaged over {2 * summary.smooth_px + 1} × {2 * summary.smooth_px + 1} pixels. Terrain: Copernicus DEM GLO-30 ({summary.dem?.length || 0} tiles), © DLR / Airbus, provided under COPERNICUS by the European Union and ESA.</p>
          {mode === 'local' && st.files?.depth_tif && <a className="btn" href={gatewayUrl(st.files.depth_tif, mode)} download><Icon name="download" size={13} />Depth GeoTIFF (metres, UTM)</a>}
        </div>
      )}
      {depthImage === null && summary && show && !layerErr && <div className="sr-only" aria-live="polite">Loading the depth picture…</div>}
    </>
  )
}
