// Fills every number from data.js (made by make_figures.py) and draws the charts and drawings.
const D = window.PAPER
const NS = 'http://www.w3.org/2000/svg'
const LC = '#8a56b8', SC = '#2f7a4f', AM = '#d08a1a', OTHER = '#a3a8b0'
const reduced = matchMedia('(prefers-reduced-motion: reduce)').matches
const get = (path) => path.split('/').reduce((o, k) => (o == null ? o : o[k]), D)
const sign = (x, d = 3) => (x >= 0 ? '+' : '−') + Math.abs(x).toFixed(d)
const n0 = (x) => Math.round(x).toLocaleString('en-US')
const km = (x) => x.toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 })
const FMT = {
  f3: (x) => x.toFixed(3), f2: (x) => x.toFixed(2), d3: (x) => sign(x), int: n0, km,
  abs2: (x) => Math.abs(x).toFixed(2), abs1: (x) => Math.abs(x).toFixed(1),
  ci: (a) => `${sign(a[0])} to ${sign(a[1])}`,
}
const bind = () => document.querySelectorAll('[data-v]').forEach((el) => {
  const v = get(el.dataset.v)
  el.textContent = v == null ? '—' : FMT[el.dataset.f || 'f3'](v)
})
bind()

// forest paper link: dashboard / study site use ../forest/, the repo folder uses ../forest_type_ingarss2026/paper/
if (location.pathname.includes('/research/flood_paper/')) document.getElementById('forest-link').href = '../forest_type_ingarss2026/paper/index.html'

// ---------------------------------------------------------------- classes table
const A = D.runs.aug_sep.areas
const CLS = [
  ['#64748b', 'Stable land', 'dry on both dates (not painted on maps)', 'stable_non_water'],
  ['#2f5aa6', 'Stable water', 'rivers, ponds: water on both dates', 'permanent_water'],
  ['#3d8df0', 'New water, high confidence', 'darker past the seed line', 'new_inundation_high'],
  ['#82b8f4', 'New water, medium confidence', 'grown from a seed, between the lines', 'new_inundation_medium'],
  ['#c2dbf7', 'New water, low confidence', 'secondary rule', 'new_inundation_low'],
  ['#d4892f', 'Water gone', 'water on 31 Aug, not on 12 Sep', 'receded_water'],
]
const tb = document.querySelector('#classes tbody')
CLS.forEach(([c, n, m, k]) => {
  const tr = document.createElement('tr')
  tr.innerHTML = `<td><span class="sw" style="background:${c}"></span>${n}</td><td>${m}</td><td class="r">${km(A[`${k}_km2`])} km²<br><small>${n0(A[`${k}_acres`])} acres</small></td>`
  tb.appendChild(tr)
})

// ---------------------------------------------------------------- tooltip + svg helpers
const tip = document.getElementById('tip')
const moveTip = (e) => { tip.style.left = `${Math.min(e.clientX + 14, innerWidth - tip.offsetWidth - 8)}px`; tip.style.top = `${e.clientY + 14}px` }
const showTip = (e, h) => { tip.innerHTML = h; tip.style.opacity = 1; moveTip(e) }
const hideTip = () => { tip.style.opacity = 0 }
function el(tag, attrs = {}, parent) {
  const n = document.createElementNS(NS, tag)
  for (const [k, v] of Object.entries(attrs)) n.setAttribute(k, v)
  if (parent) parent.appendChild(n)
  return n
}
function hover(node, html) {
  node.addEventListener('mouseenter', (e) => showTip(e, html))
  node.addEventListener('mousemove', moveTip)
  node.addEventListener('mouseleave', hideTip)
}
const BUILDERS = []
const chartW = (host) => Math.max(320, Math.min(720, host.clientWidth - 20))

// rows: [{label, v, ci?, color, tip, bold?}] ; opt: {min, max, ticks, zero?, bar?, labelW, valFmt, tickFmt}
function rowChart(host, rows, opt) { if (host) BUILDERS.push(() => rowChart1(host, rows, opt)) }
function rowChart1(host, rows, opt) {
  host.replaceChildren()
  const W = chartW(host), stack = W < 560
  const L = stack ? 8 : opt.labelW || 250, R = 70, RH = (opt.rowH || 30) + (stack ? 18 : 0), T = 8, LY = stack ? 8 : 0
  const H = T + rows.length * RH + 26
  const svg = el('svg', { viewBox: `0 0 ${W} ${H}`, role: 'img', 'aria-label': opt.aria })
  const x = (v) => L + ((v - opt.min) / (opt.max - opt.min)) * (W - L - R)
  for (const t of opt.ticks) {
    el('line', { x1: x(t), x2: x(t), y1: T, y2: H - 22, class: t === opt.zero ? 'ax0' : 'ax' }, svg)
    el('text', { x: x(t), y: H - 6, 'text-anchor': 'middle' }, svg).textContent = opt.tickFmt ? opt.tickFmt(t) : t.toFixed(2)
  }
  rows.forEach((r, i) => {
    const y = T + i * RH + RH / 2 + LY
    const g = el('g', {}, svg)
    const lb = stack
      ? el('text', { x: L, y: y - 13, class: 'lbl', 'font-weight': r.bold ? 700 : 400 }, g)
      : el('text', { x: L - 12, y: y + 4, 'text-anchor': 'end', class: 'lbl', 'font-weight': r.bold ? 700 : 400 }, g)
    lb.textContent = r.label
    if (opt.bar) el('rect', { x: x(opt.min), y: y - 9, width: Math.max(1, x(r.v) - x(opt.min)), height: 18, rx: 4, fill: r.color, class: 'grow' }, g)
    if (r.ci) el('line', { x1: x(r.ci[0]), x2: x(r.ci[1]), y1: y, y2: y, stroke: r.color, 'stroke-width': 3, 'stroke-linecap': 'round', opacity: 0.45, class: 'grow' }, g)
    if (!opt.bar) el('circle', { cx: x(r.v), cy: y, r: 6.5, fill: r.color, stroke: '#fff', 'stroke-width': 2, class: 'pop' }, g)
    el('text', { x: (r.ci ? x(Math.max(r.ci[1], r.v)) : x(r.v)) + 10, y: y + 4, class: 'pop', 'font-weight': 600 }, g).textContent = opt.valFmt ? opt.valFmt(r.v) : r.v.toFixed(3)
    hover(el('rect', { x: 0, y: y - RH / 2 - LY, width: W, height: RH, class: 'hit' }, g), r.tip)
  })
  host.appendChild(svg)
}

// ---------------------------------------------------------------- change histogram (log scale)
BUILDERS.push(function hist() {
  const host = document.getElementById('c-hist')
  host.replaceChildren()
  const h = D.hist, W = chartW(host), H = 280, L = 54, R = 14, T = 30, B = 40
  const xs = (v) => L + ((v + 12) / 24) * (W - L - R)
  const maxC = Math.max(...h.counts)
  const ys = (c) => (c > 0 ? T + (1 - Math.log10(c) / Math.log10(maxC)) * (H - T - B) : H - B)
  const svg = el('svg', { viewBox: `0 0 ${W} ${H}`, role: 'img', 'aria-label': 'Histogram of change in dB' })
  for (const p of [1, 2, 3, 4, 5, 6, 7]) {
    if (10 ** p > maxC * 1.01) break
    el('line', { x1: L, x2: W - R, y1: ys(10 ** p), y2: ys(10 ** p), class: 'ax' }, svg)
    el('text', { x: L - 6, y: ys(10 ** p) + 4, 'text-anchor': 'end' }, svg).textContent = p >= 6 ? `${10 ** (p - 6)}M` : p >= 3 ? `${10 ** (p - 3)}k` : `${10 ** p}`
  }
  h.counts.forEach((c, i) => {
    const a = h.edges[i], b = h.edges[i + 1]
    const col = b <= h.seed ? '#3d8df0' : b <= h.growth ? '#82b8f4' : '#b9bdc4'
    const r = el('rect', { x: xs(a) + 0.5, y: ys(c), width: Math.max(1, xs(b) - xs(a) - 1), height: H - B - ys(c), fill: col, class: 'grow-y' }, svg)
    hover(r, `${a.toFixed(2)} to ${b.toFixed(2)} dB<br><b>${n0(c)}</b> pixels`)
  })
  for (const [v, name, col, dy] of [[h.seed, 'seed', '#1b1d21', 0], [h.growth, 'growth', '#1b1d21', 0], [h.otsu, 'Otsu', '#7b818b', 36]]) {
    el('line', { x1: xs(v), x2: xs(v), y1: T - 8 + dy, y2: H - B, stroke: col, 'stroke-width': 1.5, 'stroke-dasharray': name === 'Otsu' ? '4 3' : '' }, svg)
    el('text', { x: xs(v) + (name === 'growth' ? 4 : -4), y: T - 12 + dy, 'text-anchor': name === 'growth' ? 'start' : 'end', 'font-weight': 600, fill: col, class: 'lbl-halo' }, svg).textContent = `${name} ${v.toFixed(2)}`
  }
  for (const t of [-12, -8, -4, 0, 4, 8, 12]) el('text', { x: xs(t), y: H - 20, 'text-anchor': 'middle' }, svg).textContent = t > 0 ? `+${t}` : `${t}`
  el('text', { x: (L + W - R) / 2, y: H - 4, 'text-anchor': 'middle', class: 'lbl' }, svg).textContent = 'change in dB (12 Sep minus 31 Aug) · pixels on a log scale'
  host.appendChild(svg)
})

// ---------------------------------------------------------------- season
const PER = [['jul_aug', '26 Jul → 31 Aug'], ['aug_sep', '31 Aug → 12 Sep'], ['sep_oct', '12 Sep → 18 Oct']]
const kmTip = (t, k, a) => `<b>${t}</b><br>${km(k)} km² · ${n0(a)} acres`
rowChart(document.getElementById('c-season'), PER.flatMap(([k, t]) => {
  const a = D.runs[k].areas
  return [
    { label: `${t} · new water`, v: a.total_flood_km2, color: '#3d8df0', bold: true, tip: kmTip(`${t}, newly detected water`, a.total_flood_km2, a.total_flood_acres) },
    { label: `${t} · water gone`, v: a.receded_water_km2, color: AM, tip: kmTip(`${t}, water gone`, a.receded_water_km2, a.receded_water_acres) },
  ]
}), (() => { const m = Math.ceil(Math.max(...PER.flatMap(([k]) => [D.runs[k].areas.total_flood_km2, D.runs[k].areas.receded_water_km2])) / 500) * 500; const t = []; for (let v = 0; v <= m; v += m > 2000 ? 1000 : 500) t.push(v); return { min: 0, max: m, ticks: t, bar: true, rowH: 26, labelW: 230, valFmt: km, tickFmt: (x) => n0(x), aria: 'Flood extent per period' } })())

// ---------------------------------------------------------------- L vs S vs fused
const F = D.fused
rowChart(document.getElementById('c-ls'), [
  ['l_band_only', 'L-band only', LC], ['s_band_only', 'S-band only', SC], ['ls_fused', 'L + S fused', OTHER],
].map(([k, t, c]) => ({ label: t, v: F[k].total_flood_km2, color: c, bold: true, tip: kmTip(t, F[k].total_flood_km2, F[k].total_flood_acres) })),
{ min: 0, max: 1500, ticks: [0, 500, 1000, 1500], bar: true, labelW: 200, valFmt: km, tickFmt: (t) => n0(t), aria: 'Flood extent by band' })

const S2 = D.s2.tests
const s2row = (test, k, t, c) => {
  const r = S2[test].results['ndwi_0.0'][k]
  return r && { label: t, v: r.f1, color: c, bold: true, tip: `<b>${t}</b><br>F1 ${r.f1.toFixed(3)} · precision ${r.precision.toFixed(3)} · recall ${r.recall.toFixed(3)}` }
}
rowChart(document.getElementById('c-ls-s2'), [s2row('water_12sep', 'l_only', 'L-band only', LC), s2row('water_12sep', 's_only', 'S-band only', SC), s2row('water_12sep', 'fused', 'L + S fused', OTHER)],
  { min: 0.6, max: 1, ticks: [0.6, 0.7, 0.8, 0.9, 1], labelW: 200, aria: 'Agreement with Sentinel-2 by band' })

const TESTS = [['water_31aug', 'Water 31 Aug'], ['water_12sep', 'Water 12 Sep'], ['water_18oct', 'Water 18 Oct'], ['gain_31aug_to_12sep', 'Gain 31 Aug → 12 Sep']]
rowChart(document.getElementById('c-s2'), TESTS.flatMap(([k, t]) => [
  s2row(k, 'l_only', `${t} · L`, LC), s2row(k, 's_only', `${t} · S`, SC), s2row(k, 'fused', `${t} · L + S`, OTHER),
].filter(Boolean)), { min: 0.4, max: 1, ticks: [0.4, 0.6, 0.8, 1], rowH: 26, labelW: 250, aria: 'Agreement with Sentinel-2 per test' })

const DW = D.dswx.rows
rowChart(document.getElementById('c-dswx'), [['L', 'NISAR L-band', LC], ['S', 'NISAR S-band', SC], ['C', 'Sentinel-1 (our engine)', OTHER]].map(([k, t, c]) => ({
  label: t, v: DW[k].f1, color: c, bold: k !== 'C',
  tip: `<b>${t}</b><br>F1 ${DW[k].f1.toFixed(3)} · precision ${DW[k].precision.toFixed(3)} · recall ${DW[k].recall.toFixed(3)}<br>our water ${km(DW[k].ours_water_km2)} km², DSWx ${km(DW[k].dswx_water_km2)} km²`,
})), { min: 0.6, max: 1, ticks: [0.6, 0.7, 0.8, 0.9, 1], labelW: 220, aria: 'Agreement with DSWx-S1' })

// ---------------------------------------------------------------- ML test
const ML = D.ml
const NAMES = { engine_L: 'Our engine, L-band', engine_S: 'Our engine, S-band', rf_L__dswx: 'Random forest, L', mlp_L__dswx: 'Neural net, L', rf_LS__dswx: 'Random forest, L + S', mlp_LS__dswx: 'Neural net, L + S' }
const colOf = (k) => (k === 'engine_L' ? LC : k === 'engine_S' ? SC : k === 'mlp_LS__dswx' ? AM : OTHER)
if (ML) {
  const lays = [['shift0', 'A'], ['shift125', 'B']]
  const rows = []
  for (const [s, n] of lays) {
    const J = ML.layouts[s].judges.s2.runs
    for (const k of Object.keys(NAMES)) {
      const r = J[k]
      rows.push({ label: `${n} · ${NAMES[k]}`, v: r.f1, ci: r.ci95, color: colOf(k), bold: k.startsWith('engine') || k === 'mlp_LS__dswx',
        tip: `<b>Layout ${n}: ${NAMES[k]}</b><br>F1 vs Sentinel-2 ${r.f1.toFixed(3)} (${r.ci95[0].toFixed(3)}–${r.ci95[1].toFixed(3)})<br>precision ${r.precision.toFixed(3)} · recall ${r.recall.toFixed(3)}` })
    }
  }
  const lo = Math.floor(Math.min(...rows.map((r) => r.ci[0])) * 20) / 20
  rowChart(document.getElementById('c-ml'), rows, { min: lo, max: 1, ticks: [lo, (lo + 1) / 2, 1].map((t) => +t.toFixed(2)), rowH: 26, labelW: 260, aria: 'Learned models vs engine, judged by Sentinel-2' })
  const drows = []
  for (const [s, n] of lays) {
    const r = ML.layouts[s].judges.s2.runs.mlp_LS__dswx
    for (const e of ['engine_L', 'engine_S']) {
      const d = r[`minus_${e}`], ci = r[`minus_${e}_ci95`]
      drows.push({ label: `${n} · net minus ${NAMES[e].replace('Our engine, ', 'engine ')}`, v: d, ci, color: AM, bold: true,
        tip: `<b>Layout ${n}</b>: ${sign(d)} (95 % ${sign(ci[0])} to ${sign(ci[1])})<br><b>${ci[0] > 0 ? 'WIN for the network' : ci[1] < 0 ? 'LOSS for the network' : 'tie'}</b>` })
    }
  }
  const ext = Math.max(0.05, ...drows.map((r) => Math.max(Math.abs(r.ci[0]), Math.abs(r.ci[1])))) * 1.1
  const step = ext > 0.1 ? 0.05 : 0.02
  const tks = []
  for (let t = -Math.ceil(ext / step) * step; t <= ext + 1e-9; t += step) tks.push(+t.toFixed(2))
  rowChart(document.getElementById('c-ml-diff'), drows, { min: tks[0], max: tks[tks.length - 1], ticks: tks, zero: 0, labelW: 260, valFmt: (v) => sign(v), tickFmt: (t) => (t === 0 ? '0' : sign(t, 2)), aria: 'Network minus engine' })
  const v = document.getElementById('ml-verdict')
  const wins = drows.filter((r) => r.ci[0] > 0).length, losses = drows.filter((r) => r.ci[1] < 0).length
  if (!v.textContent.trim()) v.innerHTML = `<b>Result:</b> the network wins ${wins} of ${drows.length} comparisons, loses ${losses}, ties ${drows.length - wins - losses}.`
  const dl = lays.map(([s]) => ML.layouts[s].judges.s2.runs.mlp_LS__dswx.minus_engine_L).sort((p, q) => p - q)
  document.querySelector('#hero-ml .n').textContent = `${sign(dl[0])} to ${sign(dl[1])}`
  const sw = lays.filter(([s]) => ML.layouts[s].judges.s2.runs.mlp_LS__dswx.minus_engine_S_ci95[0] > 0).length
  document.querySelector('#hero-ml .l').innerHTML = `learned model minus our L-band rules<br><small>both leak-proof layouts, judged by Sentinel-2 · vs our S-band rules: win in ${sw} of ${lays.length} layouts</small>`
} else {
  document.getElementById('ml-verdict').textContent = 'The learned-model test has not finished yet.'
}

// ---------------------------------------------------------------- mirror drawing
;(function mirror() {
  const s = document.getElementById('mirror')
  el('rect', { x: 0, y: 190, width: 330, height: 50, fill: '#b89f78' }, s)
  for (let i = 0; i < 11; i++) el('path', { d: `M${10 + i * 30} 190 l10 -14 l10 14`, fill: '#8f7a57' }, s)
  el('rect', { x: 390, y: 196, width: 330, height: 44, fill: '#3d6fb3' }, s)
  el('rect', { x: 330, y: 8, width: 60, height: 22, rx: 4, fill: '#30343b' }, s)
  el('text', { x: 360, y: 46, 'text-anchor': 'middle', 'font-size': 12, fill: '#4a4f58' }, s).textContent = 'NISAR'
  const pulse = (d, c, delay) => {
    el('path', { d, fill: 'none', stroke: c, 'stroke-width': 1.5, opacity: 0.3 }, s)
    if (!reduced) {
      const p = el('path', { d, class: 'wave s', pathLength: 900, style: `stroke:${c};animation-delay:${delay}s` }, s)
      return p
    }
  }
  pulse('M350 30 L170 185', '#4a4f58', 0)
  for (const [dx, dy] of [[-60, -40], [0, -70], [60, -50], [100, -20]]) pulse(`M170 185 L${170 + dx} ${185 + dy}`, '#4a4f58', 1.3)
  pulse('M370 30 L555 190 L720 40', '#2f6fd0', 0.2)
  el('text', { x: 20, y: 120, 'font-size': 14, 'font-weight': 700, fill: '#1b1d21' }, s).textContent = 'rough land: echo comes back → bright'
  el('text', { x: 430, y: 180, 'font-size': 14, 'font-weight': 700, fill: '#2f5aa6' }, s).textContent = 'calm water: bounces away → dark'
})()

// ---------------------------------------------------------------- draw, reveal, progress
BUILDERS.forEach((b) => b())
let lastW = innerWidth
addEventListener('resize', () => {
  if (Math.abs(innerWidth - lastW) < 40) return
  lastW = innerWidth
  BUILDERS.forEach((b) => b())
  document.querySelectorAll('.chart').forEach((c) => c.classList.add('in'))
})
const io = new IntersectionObserver((es) => es.forEach((e) => {
  if (!e.isIntersecting) return
  e.target.classList.add('in')
  io.unobserve(e.target)
}), { threshold: 0.08 })
document.querySelectorAll('.reveal').forEach((s) => io.observe(s))
const cio = new IntersectionObserver((es) => es.forEach((e) => { if (e.isIntersecting) { e.target.classList.add('in'); cio.unobserve(e.target) } }), { threshold: 0.25 })
document.querySelectorAll('.chart').forEach((c) => cio.observe(c))
const bar = document.querySelector('.progress i')
addEventListener('scroll', () => { bar.style.width = `${(scrollY / (document.body.scrollHeight - innerHeight)) * 100}%` }, { passive: true })

// ---------------------------------------------------------------- section numbers, contents rail
document.querySelectorAll('.num-h').forEach((e) => { e.textContent = e.textContent.trim().padStart(2, '0') })
{
  const toc = document.querySelector('.toc')
  const links = [...toc.querySelectorAll('a[href^="#"]')]
  const byId = new Map(links.map((a) => [a.getAttribute('href').slice(1), a]))
  const hero = document.querySelector('.hero')
  let last = null
  const pick = () => {
    let cur = null
    for (const id of byId.keys()) {
      const s = document.getElementById(id)
      if (s && s.getBoundingClientRect().top < innerHeight * 0.35) cur = id
    }
    links.forEach((a) => a.classList.toggle('on', a === byId.get(cur)))
    const on = byId.get(cur)
    if (on && cur !== last && toc.scrollWidth > toc.clientWidth && getComputedStyle(toc).flexDirection === 'row') {
      toc.scrollTo({ left: on.offsetLeft - 16, behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' })
    }
    last = cur
    toc.classList.toggle('show', hero.getBoundingClientRect().bottom < 0)
  }
  addEventListener('scroll', pick, { passive: true })
  pick()
}
