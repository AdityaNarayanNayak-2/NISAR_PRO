// Watch helpers: the early-warning outlook of an area (gateway GET /watch/areas/:id/outlook,
// sar-gateway/src/outlook.rs) and the radar results of its passes.
import { gatewayBase } from './gateway'

export const MISSION_COLOR = { NISAR: '#d95926', 'Sentinel-1': '#9085e9' } // dataviz slots 2 and 7 (dark)
export const RIVER_COLOR = '#3987e5' // dataviz slot 1 (dark)
export const RAIN_COLOR = '#8b929c'
/** A pass counts as a look at the area when its scene box covers this much of it. */
export const FULL_COVER = 0.9

const DAY = 86400000
export const dayNum = (iso) => Math.round(Date.parse(`${iso.slice(0, 10)}T00:00:00Z`) / DAY)

export const api = (p, init) => fetch(`${gatewayBase()}${p}`, init).then(async (r) => {
  if (!r.ok) throw new Error((await r.text()) || `${r.status}`)
  return r.status === 204 ? null : r.json()
})

/** Static snapshot for the website demo (public/demo/watch.json, made from the installed app). */
export const demoWatch = () => fetch('/demo/watch.json').then((r) => (r.ok ? r.json() : null)).catch(() => null)

/**
 * Looks at the area (passes covering >= 90 % of it) in the window, per mission and together:
 * number of distinct days and the longest wait between two looks, in days.
 */
export function lookStats(passes, missions) {
  const days = [...new Set((passes || [])
    .filter((p) => !p.predicted && p.coverage >= FULL_COVER && missions.includes(p.mission))
    .map((p) => dayNum(p.date)))].sort((a, b) => a - b)
  let gap = 0
  for (let i = 1; i < days.length; i++) gap = Math.max(gap, days[i] - days[i - 1])
  return { looks: days.length, gap: days.length > 1 ? gap : null }
}

/** Next predicted passes that cover most of the area, soonest first. */
export function nextLooks(passes, n = 5) {
  return (passes || []).filter((p) => p.predicted && p.coverage >= 0.5).slice(0, n)
}

const RANK = { warning: 4, happened: 3, watch: 2, quiet: 1 }
/** One status for an area from its outlook and its newest radar result. */
export function areaStatus(outlook, events) {
  const radar = (events || []).find((e) => e.kind !== 'river' && e.status === 'done')
  const river = outlook?.status || null
  if (radar?.alert) return { key: 'flood', label: 'Flood seen by radar', radar, river }
  if (river === 'warning') return { key: 'warning', label: 'River warning', radar, river }
  if (river === 'happened' || river === 'watch') return { key: 'watch', label: outlook?.live ? 'River watch' : 'River was high', radar, river }
  if (radar) return { key: 'quiet', label: 'Quiet', radar, river }
  return { key: 'none', label: outlook ? 'Quiet' : 'Not checked yet', radar, river }
}

export const statusRank = (s) => RANK[s] || 0
