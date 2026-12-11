// Early-warning timeline of one Watch area: rain over the area, river flow at its river points
// with their 2- and 5-year levels, and the radar passes (NISAR, Sentinel-1) on one date axis.
// Each measure has its own small chart (no shared y axis); the date axis is shared.
import { useMemo, useRef, useState } from 'react'
import { formatNumber, formatShortDate } from '../lib/units'
import { dayNum, FULL_COVER, MISSION_COLOR, RAIN_COLOR, RIVER_COLOR } from '../lib/watch'

const W = 340
const M = { l: 60, r: 30 }
const PW = W - M.l - M.r
const RAIN_H = 34
const RIVER_H = 44
const LANE_H = 16
const GAP = 16
const DAY = 86400000
const iso = (d) => new Date(d * DAY).toISOString().slice(0, 10)
const fmt = (v) => (v == null ? '—' : v >= 1000 ? formatNumber(v, 0) : formatNumber(v, v >= 100 ? 0 : 1))
const short = (s, n = 15) => (s.length > n ? `${s.slice(0, n - 1)}…` : s)

export default function WatchTimeline({ outlook, events }) {
  const [hover, setHover] = useState(null)
  const box = useRef(null)
  const g = useMemo(() => {
    const x0 = dayNum(outlook.start)
    const until = dayNum(outlook.until)
    const lastData = Math.max(until,
      ...(outlook.rivers || []).flatMap((r) => r.days.map((d) => dayNum(d.t))),
      ...((outlook.rain?.days || []).map((d) => dayNum(d.t))))
    const x1 = Math.min(Math.max(lastData, until + 14), until + 30)
    const x = (d) => M.l + ((d - x0) / (x1 - x0)) * PW
    const inside = (d) => d >= x0 && d <= x1
    const rain = (outlook.rain?.days || []).filter((d) => inside(dayNum(d.t)) && d.mean != null)
    const rainMax = Math.max(20, ...rain.map((d) => d.mean))
    const rivers = (outlook.rivers || []).filter((r) => r.days?.length).map((r) => {
      const days = r.days.filter((d) => inside(dayNum(d.t)))
      const vals = days.flatMap((d) => [d.v, d.med, d.max]).filter((v) => v != null)
      const lv = r.levels
      const top = Math.max(...vals, lv ? lv.y5 : 0) * 1.08 || 1
      return { ...r, days, top }
    })
    const passes = (outlook.passes || []).filter((p) => inside(dayNum(p.date)))
    const ticks = []
    const first = new Date(x0 * DAY)
    // Weekly ticks on Mondays.
    for (let d = x0 + ((8 - first.getUTCDay()) % 7); d <= x1; d += 7) ticks.push(d)
    const rainY = 26
    const riverY = rivers.map((_, i) => rainY + RAIN_H + GAP + 10 + i * (RIVER_H + GAP + 10))
    const laneY = rainY + RAIN_H + GAP + 10 + rivers.length * (RIVER_H + GAP + 10) + 6
    const axisY = laneY - 6 + 2 * LANE_H + 16
    return { x0, x1, x, until, rain, rainMax, rivers, passes, ticks, rainY, riverY, laneY, axisY, H: axisY + 14 }
  }, [outlook])

  const radarEvents = (events || []).filter((e) => e.kind !== 'river' && e.baseline_date && e.active_date)
  const lanes = ['NISAR', 'Sentinel-1']
  const onMove = (ev) => {
    const r = box.current?.getBoundingClientRect()
    if (!r) return
    const px = ((ev.clientX - r.left) / r.width) * W
    if (px < M.l || px > W - M.r) return setHover(null)
    const d = Math.round(g.x0 + ((px - M.l) / PW) * (g.x1 - g.x0))
    setHover(d)
  }
  const hd = hover != null ? iso(hover) : null
  const tip = hd && {
    rain: g.rain.find((d) => d.t === hd),
    rivers: g.rivers.map((r) => ({ name: r.name, d: r.days.find((x) => x.t === hd) })),
    passes: g.passes.filter((p) => p.date === hd),
  }
  const summary = `Timeline from ${formatShortDate(iso(g.x0))} to ${formatShortDate(iso(g.x1))}: rain, river flow at ${g.rivers.length} points and ${g.passes.filter((p) => !p.predicted).length} radar passes.`

  return (
    <div className="wt" ref={box} onPointerMove={onMove} onPointerLeave={() => setHover(null)}>
      <svg viewBox={`0 0 ${W} ${g.H}`} width="100%" role="img" aria-label={summary}>
        {/* "today" / end of replay */}
        <line x1={g.x(g.until)} x2={g.x(g.until)} y1={4} y2={g.axisY} className="wt-now" />
        <text x={g.x(g.until) + 3} y={9} className="wt-now-l">{outlook.live ? 'today' : 'replay end'}</text>

        {/* Rain */}
        <text x={0} y={g.rainY - 4} className="wt-l">Rain over the area <tspan className="wt-s">mm/day, mean of 16 points</tspan></text>
        <line x1={M.l} x2={W - M.r} y1={g.rainY + RAIN_H} y2={g.rainY + RAIN_H} className="wt-base" />
        {g.rain.map((d) => {
          const h = (d.mean / g.rainMax) * RAIN_H
          const bw = Math.max(1.5, PW / (g.x1 - g.x0) - 1.5)
          return <rect key={d.t} x={g.x(dayNum(d.t)) - bw / 2} y={g.rainY + RAIN_H - h} width={bw} height={Math.max(h, 0.5)} rx={1} fill={RAIN_COLOR} opacity={dayNum(d.t) > g.until ? 0.45 : 0.9} />
        })}
        <text x={M.l - 4} y={g.rainY + 7} textAnchor="end" className="wt-s">{formatNumber(g.rainMax, 0)}</text>
        <text x={M.l - 4} y={g.rainY + RAIN_H} textAnchor="end" className="wt-s">0</text>

        {/* Rivers */}
        {g.rivers.map((r, i) => {
          const y0 = g.riverY[i]
          const sy = (v) => y0 + RIVER_H - (v / r.top) * RIVER_H
          const past = r.days.filter((d) => d.v != null && dayNum(d.t) <= g.until)
          const fut = r.days.filter((d) => dayNum(d.t) >= g.until)
          const path = (pts, k) => pts.filter((d) => d[k] != null).map((d, j) => `${j ? 'L' : 'M'}${g.x(dayNum(d.t)).toFixed(1)},${sy(d[k]).toFixed(1)}`).join('')
          const band = fut.filter((d) => d.max != null && (d.med ?? d.v) != null)
          const bandPath = band.length > 1 ? `${band.map((d, j) => `${j ? 'L' : 'M'}${g.x(dayNum(d.t)).toFixed(1)},${sy(d.max).toFixed(1)}`).join('')}${[...band].reverse().map((d) => `L${g.x(dayNum(d.t)).toFixed(1)},${sy(d.med ?? d.v).toFixed(1)}`).join('')}Z` : null
          return (
            <g key={r.name + i}>
              <text x={0} y={y0 - 4} className="wt-l">{short(r.name, 34)} <tspan className="wt-s">m³/s</tspan></text>
              <line x1={M.l} x2={W - M.r} y1={y0 + RIVER_H} y2={y0 + RIVER_H} className="wt-base" />
              {r.levels && [['2-yr', r.levels.y2], ['5-yr', r.levels.y5]].filter(([, v]) => v <= r.top).map(([k, v]) => (
                <g key={k}>
                  <line x1={M.l} x2={W - M.r} y1={sy(v)} y2={sy(v)} className={`wt-lvl ${k === '5-yr' ? 'hi' : ''}`} />
                  {/* both labels only when they do not touch */}
                  {(k === '5-yr' || sy(r.levels.y2) - sy(r.levels.y5) >= 10) && <text x={W - M.r + 4} y={sy(v) + 3} className="wt-s">{k}</text>}
                </g>
              ))}
              <text x={M.l - 4} y={y0 + RIVER_H} textAnchor="end" className="wt-s">0</text>
              <text x={M.l - 4} y={y0 + 7} textAnchor="end" className="wt-s">{fmt(r.top / 1.08)}</text>
              {bandPath && <path d={bandPath} fill={RIVER_COLOR} opacity={0.18} />}
              <path d={path(past, 'v')} fill="none" stroke={RIVER_COLOR} strokeWidth={2} strokeLinejoin="round" />
              {fut.length > 1 && <path d={path(fut, fut.some((d) => d.med != null) ? 'med' : 'v')} fill="none" stroke={RIVER_COLOR} strokeWidth={2} strokeDasharray="4 3" />}
            </g>
          )
        })}

        {/* Radar passes */}
        {lanes.map((m, i) => {
          const y = g.laneY + i * LANE_H
          return (
            <g key={m}>
              <text x={0} y={y + 4} className="wt-l">{m}</text>
              <line x1={M.l} x2={W - M.r} y1={y} y2={y} className="wt-lane" />
              {radarEvents.filter((e) => (e.mission || (e.band === 'C' ? 'Sentinel-1' : 'NISAR')) === m && e.status === 'done').map((e) => (
                <line key={e.id} x1={g.x(Math.max(g.x0, dayNum(e.baseline_date)))} x2={g.x(dayNum(e.active_date))} y1={y} y2={y} stroke={MISSION_COLOR[m]} strokeWidth={4} strokeLinecap="round" opacity={0.45}>
                  <title>{`Processed ${e.baseline_date} → ${e.active_date}`}</title>
                </line>
              ))}
              {g.passes.filter((p) => p.mission === m).map((p) => {
                const full = p.coverage >= FULL_COVER
                return (
                  <circle key={`${p.date}${p.orbit}${p.frame}${p.platform}`} cx={g.x(dayNum(p.date))} cy={y} r={full ? 4 : 2.6}
                    fill={p.predicted ? 'var(--panel-solid, #121316)' : full ? MISSION_COLOR[m] : 'none'}
                    stroke={MISSION_COLOR[m]} strokeWidth={1.5} strokeDasharray={p.predicted ? '2 1.5' : undefined} opacity={full ? 1 : 0.7}>
                    <title>{`${p.platform} ${p.band}-band, ${p.date}${p.predicted ? ' (predicted)' : ''}, covers ${Math.round(p.coverage * 100)} % of the area`}</title>
                  </circle>
                )
              })}
            </g>
          )
        })}

        {/* Date axis */}
        {g.ticks.map((d) => (
          <g key={d}>
            <line x1={g.x(d)} x2={g.x(d)} y1={g.axisY - 4} y2={g.axisY} className="wt-base" />
            <text x={g.x(d)} y={g.axisY + 11} textAnchor="middle" className="wt-s">{formatShortDate(iso(d))}</text>
          </g>
        ))}
        {hover != null && <line x1={g.x(hover)} x2={g.x(hover)} y1={4} y2={g.axisY} className="wt-cross" />}
      </svg>
      {tip && (
        <div className="wt-tip" style={{ left: `${Math.min(70, Math.max(0, ((g.x(hover) / W) * 100) - 20))}%` }}>
          <b>{formatShortDate(hd)}{dayNum(hd) > g.until ? (outlook.live ? ' · forecast' : '') : ''}</b>
          {tip.rain && <div>Rain {fmt(tip.rain.mean)} mm (wettest point {fmt(tip.rain.max)})</div>}
          {tip.rivers.map((r) => r.d && <div key={r.name}>{short(r.name, 22)}: {fmt(r.d.med ?? r.d.v)}{r.d.max != null ? ` (max ${fmt(r.d.max)})` : ''} m³/s</div>)}
          {tip.passes.map((p) => <div key={p.platform + p.orbit + p.frame}>{p.predicted ? 'Predicted: ' : ''}{p.platform} {p.band}-band, {Math.round(p.coverage * 100)} % of area</div>)}
        </div>
      )}
      <div className="wt-key">
        <span><i className="sw" style={{ background: RAIN_COLOR }} />Rain</span>
        <span><i className="ln" style={{ background: RIVER_COLOR }} />River flow</span>
        <span><i className="ln dash lo" />2-year level</span>
        <span><i className="ln dash" />5-year level</span>
        <span><i className="dot" style={{ background: MISSION_COLOR.NISAR }} />NISAR</span>
        <span><i className="dot" style={{ background: MISSION_COLOR['Sentinel-1'] }} />Sentinel-1</span>
        <span><i className="dot hollow" />Predicted</span>
      </div>
    </div>
  )
}
