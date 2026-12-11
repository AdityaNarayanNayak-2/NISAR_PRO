// Controls that sit on the map, in fixed slots (zoom and basemap, layers legend, replay, timeline).
import { useEffect, useState } from 'react'
import { useRunStore } from '../stores/useRunStore'
import { useMapStore } from '../stores/useMapStore'
import { CLASSES, granuleTime } from '../lib/report'
import { formatShortDate, formatDate, formatNumber } from '../lib/units'
import { mapHandle, fitBbox } from './mapHandle'
import Icon from '../ui/Icon'
import Timeline from './Timeline'
import { DEPTH_BANDS } from '../lib/depth'

function Legend({ report }) {
  const { layers, toggleLayer, setLayers, opacity, setOpacity, phase } = useMapStore()
  // Starts as a chip so the run itself has the map; a click opens it.
  const [open, setOpen] = useState(false)
  const rows = CLASSES.filter((c) => c.code !== 0)
  if (!open) {
    return (
      <button type="button" className="mctl legend-chip" onClick={() => setOpen(true)} aria-label="Show layers">
        {rows.map((c) => <span key={c.code} className="sw" style={{ background: c.color, margin: 0 }} />)}
        <span style={{ marginLeft: 6 }}>Layers</span>
      </button>
    )
  }
  return (
    <div className="mctl legend" data-map-ctl>
      <h4>
        Layers
        <button type="button" className="icon-btn" style={{ width: 24, height: 24 }} onClick={() => setOpen(false)} aria-label="Collapse layers"><Icon name="down" size={14} /></button>
      </h4>
      <div className="lg-presets" role="group" aria-label="Show">
        {[['All', { 1: true, 2: true, 3: true, 4: true, 5: true }], ['Flood only', { 1: false, 2: true, 3: true, 4: true, 5: false }], ['Water loss only', { 1: false, 2: false, 3: false, 4: false, 5: true }]].map(([label, patch]) => {
          const on = Object.entries(patch).every(([k, v]) => !!layers[k] === v)
          return <button key={label} type="button" aria-pressed={on} disabled={phase !== 'detected'} onClick={() => setLayers(patch)}>{label}</button>
        })}
      </div>
      {rows.map((c) => {
        const none = report && report.classes.find((x) => x.code === c.code)?.km2 === 0
        return (
          <button key={c.code} type="button" role="switch" aria-checked={!!layers[c.code]} className={`lg-row ${none ? 'none' : ''}`} onClick={() => toggleLayer(c.code)} disabled={phase !== 'detected'}>
            <span className="sw" style={{ background: c.color }} />
            {c.legend || c.label}
            {none ? <span className="none-tag">none</span> : <span className="eye" aria-hidden="true" />}
          </button>
        )
      })}
      <button type="button" role="switch" aria-checked={layers.radar !== false} className="lg-row" onClick={() => toggleLayer('radar')} disabled={phase !== 'detected'}>
        <span className="sw radar" />
        Radar image
        <span className="eye" aria-hidden="true" />
      </button>
      <label>
        Overlay opacity {Math.round(opacity * 100)}%
        <input type="range" min="0" max="1" step="0.05" value={opacity} onChange={(e) => setOpacity(Number(e.target.value))} style={{ '--fill': `${opacity * 100}%` }} />
      </label>
    </div>
  )
}

/** Date, UTC time and age of the later pass. Amber after 7 days: the picture may be out of date. */
function PassChip({ report }) {
  const [now] = useState(() => Date.now())
  const at = granuleTime(report?.activeId)
  if (!at) return null
  const days = Math.floor((now - at.getTime()) / 86400000)
  const age = days < 1 ? `${Math.max(0, Math.round((now - at.getTime()) / 3600000))} h ago` : `${formatNumber(days)} day${days === 1 ? '' : 's'} ago`
  return (
    <div className="mctl pass-chip" title={`Later radar pass of this run: ${formatDate(at.toISOString().slice(0, 10))}, ${at.toISOString().slice(11, 16)} UTC. Older than 7 days is marked amber.`}>
      <span className={`dot ${days > 7 ? 'warn' : 'ok'}`} />
      Pass {formatShortDate(at.toISOString().slice(0, 10))} {at.toISOString().slice(11, 16)} UTC · <b>{age}</b>
    </div>
  )
}

const PHASES = ['baseline', 'active', 'detected']

function Replay({ report }) {
  const { phase, setPhase, playing, setPlaying } = useMapStore()
  useEffect(() => {
    if (!playing) return
    const t = setInterval(() => {
      const i = PHASES.indexOf(useMapStore.getState().phase)
      if (i >= PHASES.length - 1) { setPlaying(false); return }
      setPhase(PHASES[i + 1])
    }, 1800)
    return () => clearInterval(t)
  }, [playing, setPhase, setPlaying])
  const atEnd = phase === 'detected'
  const onPlay = () => {
    if (playing) return setPlaying(false)
    if (atEnd) setPhase('baseline') // rewind, then play
    setPlaying(true)
  }
  return (
    <div className="mctl replay" data-map-ctl role="group" aria-label="Replay">
      <button type="button" className="play" onClick={onPlay} aria-label={playing ? 'Pause' : atEnd ? 'Replay from baseline' : 'Play'}>
        <Icon name={playing ? 'pause' : atEnd ? 'replay' : 'play'} />
      </button>
      <div className="segs">
        <button type="button" aria-pressed={phase === 'baseline'} onClick={() => { setPlaying(false); setPhase('baseline') }}>Baseline {formatShortDate(report?.baselineDate)}</button>
        <button type="button" aria-pressed={phase === 'active'} onClick={() => { setPlaying(false); setPhase('active') }}>Active {formatShortDate(report?.activeDate)}</button>
        <button type="button" aria-pressed={phase === 'detected'} onClick={() => { setPlaying(false); setPhase('detected') }}>Detected</button>
      </div>
    </div>
  )
}

/** Depth view: colour key of the depth bands and the estimate under the cursor. */
function DepthLegend() {
  const at = useMapStore((s) => s.depthImage?.at)
  const cursor = useMapStore((s) => s.cursor)
  const v = cursor && at ? at(cursor.lon, cursor.lat) : null
  return (
    <div className="mctl legend depth-legend" data-map-ctl>
      <h4>Water depth <span className="muted">estimate</span></h4>
      <div className="dl-ramp" aria-hidden="true">{DEPTH_BANDS.map((b) => <span key={b.band} style={{ background: b.color }} />)}</div>
      <div className="dl-ticks" aria-hidden="true"><span>0</span><span>0.5</span><span>1</span><span>2</span><span>3</span><span>m</span></div>
      <p className="dl-cursor">Under the cursor <b className="num">{v == null ? '—' : `${v.toFixed(2)} m`}</b></p>
    </div>
  )
}

/** Shown in 3D only: vertical scale and an honest note about what the relief is. */
function TerrainCard() {
  const exaggeration = useMapStore((s) => s.exaggeration)
  const setExaggeration = useMapStore((s) => s.setExaggeration)
  const info = useMapStore((s) => s.terrainInfo)
  return (
    <div className="mctl terrain-card" data-map-ctl>
      <div className="tc-row">
        <span className="tc-l">Height</span>
        <div className="seg sm" role="group" aria-label="Vertical scale">
          {[1, 3, 10].map((x) => <button key={x} type="button" aria-pressed={exaggeration === x} onClick={() => setExaggeration(x)}>×{x}</button>)}
        </div>
      </div>
      <p className="tc-note">Terrain from {info?.label || 'elevation tiles'}, not from NISAR. Heights × {exaggeration}. Right-drag to tilt and turn.</p>
    </div>
  )
}

export default function MapControls() {
  const run = useRunStore((s) => s.runs.find((r) => r.id === s.openId))
  const report = useRunStore((s) => (s.openId ? s.reports[s.openId]?.data : null))
  const basemap = useMapStore((s) => s.basemap)
  const setBasemap = useMapStore((s) => s.setBasemap)
  const labels = useMapStore((s) => s.labels)
  const toggleLabels = useMapStore((s) => s.toggleLabels)
  const terrain = useMapStore((s) => s.terrain)
  const setTerrain = useMapStore((s) => s.setTerrain)
  const depthOn = useMapStore((s) => !!s.depthImage)
  const view = useRunStore((s) => s.view)
  const hasReplay = !!(run?.artifacts?.active_preview && run?.artifacts?.baseline_preview && run?.bbox)
  return (
    <div className="map-slots">
      <div className="mctl zoom" data-map-ctl>
        <button type="button" aria-label="Zoom in" onClick={() => mapHandle.current?.zoomIn()}>+</button>
        <button type="button" aria-label="Zoom out" onClick={() => mapHandle.current?.zoomOut()}>−</button>
        {run?.bbox && <button type="button" aria-label="Fit to run" title="Fit to run" onClick={() => fitBbox(run.bbox)}>⤢</button>}
        <button type="button" aria-label={basemap === 'plain' ? 'Show satellite imagery' : 'Hide satellite imagery'} title={basemap === 'plain' ? 'Satellite basemap' : 'Plain basemap'} aria-pressed={basemap !== 'plain'} onClick={() => setBasemap(basemap === 'plain' ? 'satellite' : 'plain')}><Icon name="globe" size={15} /></button>
        <button type="button" aria-label={labels ? 'Hide place names' : 'Show place names'} title={labels ? 'Hide place names' : 'Show place names'} aria-pressed={labels} onClick={toggleLabels} className="lbl-btn">Aa</button>
        <button type="button" aria-label={terrain ? 'Back to flat 2D map' : 'Show 3D terrain'} title={terrain ? '2D map' : '3D terrain (right-drag to tilt and turn)'} aria-pressed={terrain} onClick={() => setTerrain(!terrain)} className="lbl-btn">3D</button>
      </div>
      {terrain && view !== 'depth' && <TerrainCard />}
      {depthOn ? <DepthLegend /> : run?.artifacts?.overlay && <Legend report={report} />}
      <div className="bottom-stack">
        <div className="bs-row">
          {report && <PassChip report={report} />}
          {hasReplay && <Replay report={report} />}
        </div>
        {view !== 'watch' && <Timeline />}
      </div>
    </div>
  )
}
