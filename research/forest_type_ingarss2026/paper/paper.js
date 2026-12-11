// Fills every number from data.js (made by make_figures.py) and draws the charts and drawings.
const D = window.PAPER
const NS = 'http://www.w3.org/2000/svg'
const NN = '#2f7a4f', RF = '#8a56b8', OTHER = '#a3a8b0'
const reduced = matchMedia('(prefers-reduced-motion: reduce)').matches
const byKey = (a) => Object.fromEntries(a.map((x) => [x.key, x]))

const N = {
  ...D, ch: byKey(D.channels), mx: byKey(D.matrix), cov: D.cov_runs, cv: D.cv_raw, chess: D.chess_test,
  leak: D.leak,
}
const get = (path) => path.split('/').reduce((o, k) => (o == null ? o : o[k]), N)
const sign = (x, d = 3) => (x >= 0 ? '+' : '−') + Math.abs(x).toFixed(d)
const FMT = {
  f3: (x) => x.toFixed(3),
  d3: (x) => sign(x),
  int: (x) => Math.round(x).toLocaleString('en-US'),
  pct: (x) => `${Math.round(x * 100)} %`,
  ci: (a) => `${sign(a[0])} to ${sign(a[1])}`,
}
document.querySelectorAll('[data-v]').forEach((el) => {
  const v = get(el.dataset.v)
  el.textContent = v == null ? '—' : FMT[el.dataset.f || 'f3'](v)
})

// ---------------------------------------------------------------- legend
const lt = document.querySelector('#legend tbody')
D.classes.forEach((c) => {
  const tr = document.createElement('tr')
  tr.innerHTML = `<td><span class="sw" style="background:${c.colour}"></span>${c.name}</td><td class="r">${c.test_pixels.toLocaleString('en-US')}</td>`
  lt.appendChild(tr)
})

// ---------------------------------------------------------------- tooltip
const tip = document.getElementById('tip')
const showTip = (e, html) => { tip.innerHTML = html; tip.style.opacity = 1; moveTip(e) }
const moveTip = (e) => {
  const x = Math.min(e.clientX + 14, innerWidth - tip.offsetWidth - 8)
  tip.style.left = `${x}px`; tip.style.top = `${e.clientY + 14}px`
}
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

// ---------------------------------------------------------------- charts
// rows: [{label, v, ci?, color, tip, from?}] ; opt: {min, max, ticks, zero?, bar?}
const BUILDERS = []
const chartW = (host) => Math.max(320, Math.min(720, host.clientWidth - 20))
function rowChart(host, rows, opt) {
  BUILDERS.push(() => rowChart1(host, rows, opt))
}
function rowChart1(host, rows, opt) {
  host.replaceChildren()
  const W = chartW(host), stack = W < 560
  const L = stack ? 8 : opt.labelW || 250, R = 56, RH = (opt.rowH || 30) + (stack ? 18 : 0), T = 8, LY = stack ? 8 : 0
  const H = T + rows.length * RH + 26
  const svg = el('svg', { viewBox: `0 0 ${W} ${H}`, role: 'img', 'aria-label': opt.aria })
  const x = (v) => L + ((v - opt.min) / (opt.max - opt.min)) * (W - L - R)
  for (const t of opt.ticks) {
    el('line', { x1: x(t), x2: x(t), y1: T, y2: H - 22, class: t === opt.zero ? 'ax0' : 'ax' }, svg)
    const tx = el('text', { x: x(t), y: H - 6, 'text-anchor': 'middle' }, svg)
    tx.textContent = opt.tickFmt ? opt.tickFmt(t) : t.toFixed(2)
  }
  rows.forEach((r, i) => {
    const y = T + i * RH + RH / 2 + LY
    const g = el('g', {}, svg)
    const lb = stack
      ? el('text', { x: L, y: y - 13, class: 'lbl', 'font-weight': r.bold ? 700 : 400 }, g)
      : el('text', { x: L - 12, y: y + 4, 'text-anchor': 'end', class: 'lbl', 'font-weight': r.bold ? 700 : 400 }, g)
    lb.textContent = r.label
    if (opt.bar) {
      el('rect', { x: x(opt.min), y: y - 9, width: Math.max(1, x(r.v) - x(opt.min)), height: 18, rx: 4, fill: r.color, class: 'grow' }, g)
    }
    if (r.from != null) {
      el('line', { x1: x(r.from), x2: x(r.v), y1: y, y2: y, stroke: r.color, 'stroke-width': 3, class: 'grow' }, g)
      el('circle', { cx: x(r.from), cy: y, r: 5, fill: '#fff', stroke: OTHER, 'stroke-width': 2 }, g)
    }
    if (r.ci) {
      el('line', { x1: x(r.ci[0]), x2: x(r.ci[1]), y1: y, y2: y, stroke: r.color, 'stroke-width': 3, 'stroke-linecap': 'round', opacity: 0.45, class: 'grow' }, g)
    }
    if (!opt.bar) el('circle', { cx: x(r.v), cy: y, r: 6.5, fill: r.color, stroke: '#fff', 'stroke-width': 2, class: 'pop' }, g)
    const vt = el('text', { x: (r.ci ? x(Math.max(r.ci[1], r.v)) : x(r.v)) + 10, y: y + 4, class: 'pop', 'font-weight': 600 }, g)
    vt.textContent = opt.valFmt ? opt.valFmt(r.v) : r.v.toFixed(3)
    const hit = el('rect', { x: 0, y: y - RH / 2 - LY, width: W, height: RH, class: 'hit' }, g)
    hover(hit, r.tip)
  })
  host.appendChild(svg)
}

const ciTxt = (c) => `95 % range ${c[0].toFixed(3)} to ${c[1].toFixed(3)}`

// pixel vs 7x7
const CH = [['L_DP_0902', 'L-band, 2 Sep'], ['S_DP_0902', 'S-band, 2 Sep'], ['LS_DP_0902', 'L + S, 2 Sep'],
  ['L_DPfromFP_0918', 'L-band 2 ch., 18 Sep'], ['L_FP_0918', 'L-band full-pol, 18 Sep']]
rowChart(document.getElementById('c-ctx'), CH.map(([k, lab]) => {
  const a = N.cov[`RF.${k}`].macro_f1, b = N.cov[`RF.${k}_ctx7`].macro_f1
  return { label: lab, from: a, v: b, color: k === 'LS_DP_0902' ? RF : OTHER, bold: k === 'LS_DP_0902',
    tip: `<b>${lab}</b><br>single pixel ${a.toFixed(3)} → with 7 × 7 ${b.toFixed(3)}` }
}), { min: 0, max: 0.3, ticks: [0, 0.1, 0.2, 0.3], aria: 'Pixel versus 7 by 7 neighbourhood' })

rowChart(document.getElementById('c-ch'), D.channels.map((c) => ({
  label: c.label.replace('HH+HV', '2 ch.'), v: c.macro_f1, ci: c.ci95, color: c.key === 'LS_DP_0902' ? RF : OTHER, bold: c.key === 'LS_DP_0902',
  tip: `<b>${c.label}</b><br>macro-F1 ${c.macro_f1.toFixed(3)}<br>${ciTxt(c.ci95)}`,
})), { min: 0, max: 0.3, ticks: [0, 0.1, 0.2, 0.3], aria: 'Hackathon result by radar channels' })

rowChart(document.getElementById('c-mx'), D.matrix.map((m) => ({
  label: m.label.replace(', 7×7 window (hackathon)', ' (ours)'), v: m.macro_f1, ci: m.ci95, color: m.key === 'rf' ? RF : OTHER, bold: m.key === 'rf',
  tip: `<b>${m.label}</b><br>macro-F1 ${m.macro_f1.toFixed(3)}<br>${ciTxt(m.ci95)}`,
})), { min: 0, max: 0.3, ticks: [0, 0.1, 0.2, 0.3], labelW: 300, aria: 'Covariance-matrix methods versus random forest' })

// validation ranking
const NAMES = {
  rf_ctx7h: 'Random forest, hackathon features', hgb_ctx7h: 'Gradient boosting, hackathon features', et_ctx7h: 'Extra trees, hackathon features',
  rf_px_ctx7: 'Random forest, pixel + 7×7', rf_ms3: 'Random forest, 3 window sizes', rf_ms4: 'Random forest, 4 window sizes',
  rf_ms5: 'Random forest, 5 window sizes', rf_ms5coh: 'RF, 5 windows + S coherence', rf_ms5all: 'Random forest, wide view (all)',
  rf_ms5mean: 'RF, window averages only', rf_ms5all_600: 'Random forest, wide view, 600 trees',
  et_ms5: 'Extra trees, 5 windows', et_ms5all: 'Extra trees, wide view', hgb_ms5: 'Gradient boosting, 5 windows',
  hgb_ms5all: 'Gradient boosting, wide view', hgb_ms5coh: 'Gradient boosting, + coherence', hgb_ms5all_big: 'Gradient boosting, bigger',
  lda_ms5all: 'LDA (straight-line borders)', qda_ms5all: 'QDA (curved borders)', logreg_ms5all: 'Logistic regression',
  svm_ms5all: 'SVM', fcn: 'U-Net image network (CPU)', mlp_ms5all: 'Neural net 128-64', mlp_big: 'Neural net 256-128 (chosen)',
  mlp_deep: 'Neural net 256-256-128', mlp_reg: 'Neural net 128-64, strong decay', mlp_ens5: 'Neural net, 5 averaged',
}
const cvRows = Object.entries(D.cv_raw).sort((a, b) => b[1] - a[1]).map(([k, v]) => ({
  label: NAMES[k] || k, v, color: k.startsWith('mlp') ? NN : k === 'rf_ctx7h' ? RF : OTHER, bold: k === 'mlp_big' || k === 'rf_ctx7h',
  tip: `<b>${NAMES[k] || k}</b><br>validation macro-F1 ${v.toFixed(3)}<br><small>mean of 2 spatial folds, light squares only</small>`,
}))
rowChart(document.getElementById('c-cv'), cvRows, { min: 0, max: 0.4, ticks: [0, 0.1, 0.2, 0.3, 0.4], bar: true, rowH: 24, labelW: 280, aria: 'Validation ranking of all methods' })

// slope: validation -> chessboard -> leak-proof
BUILDERS.push(function slope() {
  const host = document.getElementById('c-slope')
  host.replaceChildren()
  const W = chartW(host), narrow = W < 560, H = 300, T = 34, B = 40
  const X = narrow ? [W * 0.2, W * 0.52, W * 0.84] : [170, 360, 550]
  const y = (v) => T + (1 - v / 0.6) * (H - T - B)
  const svg = el('svg', { viewBox: `0 0 ${W} ${H}`, role: 'img', 'aria-label': 'Scores in three tests' })
  for (const t of [0, 0.2, 0.4, 0.6]) {
    el('line', { x1: X[0] - 60, x2: X[2] + 60, y1: y(t), y2: y(t), class: 'ax' }, svg)
    el('text', { x: X[0] - 66, y: y(t) + 4, 'text-anchor': 'end' }, svg).textContent = t.toFixed(1)
  }
  const stages = ['Validation', 'Hackathon chessboard', 'Leak-proof (layout A)']
  const short = ['Validation', 'Chessboard', 'Leak-proof']
  stages.forEach((s, i) => { el('text', { x: X[i], y: H - 12, 'text-anchor': 'middle', class: 'lbl', 'font-weight': 600 }, svg).textContent = narrow ? short[i] : s })
  el('rect', { x: X[1] - 70, y: T - 26, width: 140, height: H - T - B + 30, rx: 12, fill: '#b8641f', opacity: 0.08 }, svg)
  el('text', { x: X[1], y: T - 10, 'text-anchor': 'middle', fill: '#b8641f', 'font-weight': 600 }, svg).textContent = 'leaky'
  const series = [
    ['Neural net', NN, [D.cv_raw.mlp_big, D.chess_test.mlp_big, D.leak['0'].mlp_big__raw.macro_f1]],
    ['Random forest', RF, [D.cv_raw.rf_ctx7h, D.chess_test.rf, D.leak['0'].rf_ctx7h__raw.macro_f1]],
  ]
  for (const [name, c, v] of series) {
    const p = el('polyline', { points: v.map((vv, i) => `${X[i]},${y(vv)}`).join(' '), fill: 'none', stroke: c, 'stroke-width': 3, class: 'pop' }, svg)
    p.style.transitionDelay = '0.2s'
    v.forEach((vv, i) => {
      const dot = el('circle', { cx: X[i], cy: y(vv), r: 7, fill: c, stroke: '#fff', 'stroke-width': 2 }, svg)
      const lx = i === 0 ? X[i] - 12 : i === 1 || narrow ? X[i] : X[i] + 14, ly = i === 1 ? y(vv) - 14 : narrow && i === 2 ? y(vv) + (c === NN ? -12 : 22) : y(vv) + 4
      el('text', { x: lx, y: ly, 'text-anchor': ['end', 'middle', narrow ? 'middle' : 'start'][i], 'font-weight': 600 }, svg).textContent = vv.toFixed(3)
      hover(dot, `<b>${name}</b><br>${stages[i]}: ${vv.toFixed(3)}`)
    })
    if (narrow) el('text', { x: X[0] - 60, y: T - 10 + (c === RF ? 16 : 0), fill: c, 'font-weight': 700 }, svg).textContent = `● ${name}`
    else el('text', { x: X[2] + 64, y: y(v[2]) + 4, fill: c, 'font-weight': 700 }, svg).textContent = name
  }
  host.appendChild(svg)
})

// leak-proof differences
const DIFF = [['mlp_big__raw', 'Neural net 256-128 (chosen)'], ['mlp_ens5__raw', 'Neural net, 5 averaged'], ['mlp_reg__raw', 'Neural net, strong decay'], ['rf_ms5all__raw', 'Random forest, wide view']]
const dRows = []
for (const s of ['0', '2']) {
  for (const [k, lab] of DIFF) {
    const r = D.leak[s][k]
    const win = r.minus_rf_raw_ci95[0] > 0
    dRows.push({ label: `${s === '0' ? 'A' : 'B'} · ${lab}`, v: r.minus_rf_raw, ci: r.minus_rf_raw_ci95, color: k.startsWith('mlp') ? NN : OTHER, bold: k === 'mlp_big__raw',
      tip: `<b>Layout ${s === '0' ? 'A' : 'B'}: ${lab}</b><br>score ${r.macro_f1.toFixed(3)} vs forest ${D.leak[s].rf_ctx7h__raw.macro_f1.toFixed(3)}<br>gain ${sign(r.minus_rf_raw)}, ${ciTxt(r.minus_rf_raw_ci95)}<br><b>${win ? 'WIN' : 'tie'}</b>` })
  }
}
rowChart(document.getElementById('c-diff'), dRows, { min: -0.04, max: 0.12, ticks: [-0.04, 0, 0.04, 0.08, 0.12], zero: 0, labelW: 290,
  valFmt: (v) => sign(v), tickFmt: (t) => (t === 0 ? '0' : sign(t, 2)), aria: 'Gain over the hackathon random forest in the leak-proof test' })

// ---------------------------------------------------------------- macro-F1 mini chart: real per-class F1 of the hackathon RF (L+S)
;(function mf1() {
  const host = document.getElementById('mf1bars')
  const f = D.classes.map((c) => c.f1)
  const avg = f.reduce((a, b) => a + b, 0) / f.length
  D.classes.forEach((c) => {
    const i = document.createElement('i')
    i.dataset.h = c.f1
    i.style.background = c.colour
    i.title = `${c.name}: F1 ${c.f1.toFixed(3)}`
    host.appendChild(i)
  })
  const line = document.createElement('div')
  line.className = 'avg'
  line.style.bottom = `${(avg / 0.6) * 100}%`
  line.innerHTML = `<span>average = macro-F1 ${avg.toFixed(3)}</span>`
  host.appendChild(line)
  host.querySelectorAll('i').forEach((i) => { i.style.height = `${(+i.dataset.h / 0.6) * 100}%` })
  host.parentElement.insertAdjacentHTML('afterend', '<p class="note">Bars: the real F1 of each of the 14 types in our best hackathon run (L + S), coloured as on the map. The dashed line is their plain average.</p>')
})()

// ---------------------------------------------------------------- drawings
;(function waves() {
  const s = document.getElementById('waves')
  el('rect', { x: 0, y: 250, width: 720, height: 50, fill: '#d9cdb5' }, s)
  for (let i = 0; i < 6; i++) {
    const cx = 300 + i * 78
    el('rect', { x: cx - 5, y: 150, width: 10, height: 100, fill: '#7a5a3a' }, s)
    el('path', { d: `M${cx} 180 L${cx + 26} 160 M${cx} 200 L${cx - 24} 178`, stroke: '#7a5a3a', 'stroke-width': 4 }, s)
    for (const [dx, dy, r] of [[0, 120, 38], [-26, 135, 26], [26, 135, 26]]) el('circle', { cx: cx + dx, cy: dy, r, fill: '#4f8a5b', opacity: 0.85 }, s)
  }
  el('rect', { x: 18, y: 12, width: 56, height: 22, rx: 4, fill: '#30343b' }, s)
  el('rect', { x: 0, y: 19, width: 18, height: 8, fill: '#9aa0a8' }, s)
  el('rect', { x: 74, y: 19, width: 18, height: 8, fill: '#9aa0a8' }, s)
  el('text', { x: 100, y: 28, 'font-size': 13, fill: '#4a4f58' }, s).textContent = 'NISAR'
  const sine = (x0, y0, x1, y1, amp, n) => {
    let d = `M${x0} ${y0}`
    const steps = 120
    const dx = x1 - x0, dy = y1 - y0, len = Math.hypot(dx, dy), nx = -dy / len, ny = dx / len
    for (let k = 1; k <= steps; k++) {
      const t = k / steps, w = Math.sin(t * n * 2 * Math.PI) * amp
      d += ` L${(x0 + dx * t + nx * w).toFixed(1)} ${(y0 + dy * t + ny * w).toFixed(1)}`
    }
    return d
  }
  const sp = sine(60, 40, 300, 100, 5, 22) + ' ' + sine(300, 100, 110, 58, 5, 18).replace('M', 'L')
  const lp = sine(60, 40, 486, 240, 10, 9) + ' ' + sine(486, 240, 150, 62, 10, 7).replace('M', 'L')
  for (const [d, c] of [[sp, 's'], [lp, 'l']]) {
    el('path', { d, class: 'path-bg', stroke: c === 's' ? NN : RF }, s)
    if (!reduced) el('path', { d, class: `wave ${c}`, pathLength: 900 }, s)
  }
  el('text', { x: 330, y: 48, fill: NN, 'font-weight': 700, 'font-size': 15 }, s).textContent = 'S-band, 10 cm: bounces off the leaves'
  el('text', { x: 20, y: 282, fill: RF, 'font-weight': 700, 'font-size': 15 }, s).textContent = 'L-band, 24 cm: reaches branches, trunks, ground'
})()

;(function forest() {
  const s = document.getElementById('rf')
  el('rect', { x: 20, y: 95, width: 110, height: 60, rx: 10, fill: '#30343b' }, s)
  el('text', { x: 75, y: 121, 'text-anchor': 'middle', fill: '#fff', 'font-size': 13, 'font-weight': 600 }, s).textContent = 'one pixel'
  el('text', { x: 75, y: 139, 'text-anchor': 'middle', fill: '#c9ccd3', 'font-size': 11 }, s).textContent = 'HH, HV, ratio…'
  const votes = ['Moist teak', 'Moist teak', 'Dry teak']
  const colOf = (n) => (D.classes.find((c) => c.name === n) || {}).colour || OTHER
  const cols = votes.map(colOf)
  ;[0, 1, 2].forEach((t) => {
    const ox = 210 + t * 150, oy = 30
    el('path', { d: `M130 125 C 170 125, ${ox - 20} ${oy + 10}, ${ox + 40} ${oy + 10}`, stroke: '#c8c3b8', 'stroke-width': 2, fill: 'none' }, s)
    const nodes = [[40, 10], [15, 60], [65, 60], [0, 110], [30, 110], [55, 110], [80, 110]]
    ;[[0, 1], [0, 2], [1, 3], [1, 4], [2, 5], [2, 6]].forEach(([a, b]) => el('line', { x1: ox + nodes[a][0], y1: oy + nodes[a][1], x2: ox + nodes[b][0], y2: oy + nodes[b][1], stroke: '#8d939c', 'stroke-width': 2 }, s))
    nodes.forEach(([x, y], i) => {
      const c = el('circle', { cx: ox + x, cy: oy + y, r: i ? 7 : 9, fill: i >= 3 ? cols[t] : '#4a4f58' }, s)
      if (i === 0 || i === 1 + (t === 2 ? 1 : 0) || i === 3 + t) { c.setAttribute('class', 'pulse'); c.style.animationDelay = `${t * 0.3}s` }
    })
    const g = el('g', { class: 'vote' }, s)
    g.style.animationDelay = `${t * 0.35}s`
    el('rect', { x: ox - 10, y: 160, width: 100, height: 26, rx: 13, fill: '#fff', stroke: cols[t], 'stroke-width': 2 }, g)
    el('text', { x: ox + 40, y: 177, 'text-anchor': 'middle', 'font-size': 12, 'font-weight': 600, fill: '#1b1d21' }, g).textContent = votes[t]
    el('text', { x: ox + 40, y: 22, 'text-anchor': 'middle', 'font-size': 12, fill: '#7b818b' }, s).textContent = `tree ${t + 1}`
  })
  const g = el('g', { class: 'vote' }, s)
  g.style.animationDelay = '1.3s'
  el('rect', { x: 250, y: 205, width: 300, height: 34, rx: 17, fill: '#30343b' }, g)
  el('text', { x: 400, y: 227, 'text-anchor': 'middle', fill: '#fff', 'font-size': 14, 'font-weight': 700 }, g).textContent = 'Majority: Moist teak (2 of 3)'
})()

;(function mlp() {
  const s = document.getElementById('mlp')
  const layers = [[90, 8, 'inputs'], [300, 7, '256'], [480, 6, '128'], [640, 5, '14 types']]
  const pos = layers.map(([x, n]) => Array.from({ length: n }, (_, i) => [x, 40 + (i + 0.5) * (180 / n)]))
  for (let l = 0; l < 3; l++) {
    for (const a of pos[l]) for (const b of pos[l + 1]) el('line', { x1: a[0], y1: a[1], x2: b[0], y2: b[1], stroke: '#d6d1c6', 'stroke-width': 1 }, s)
  }
  if (!reduced) {
    for (let k = 0; k < 14; k++) {
      const l = k % 3, a = pos[l][(k * 3) % pos[l].length], b = pos[l + 1][(k * 5) % pos[l + 1].length]
      const c = el('circle', { r: 3.5, fill: NN }, s)
      el('animateMotion', { dur: '1.6s', repeatCount: 'indefinite', begin: `${(k * 0.21).toFixed(2)}s`, path: `M${a[0]} ${a[1]} L${b[0]} ${b[1]}` }, c)
    }
  }
  pos.forEach((ps, l) => ps.forEach(([x, y], i) => {
    const out = l === 3
    el('circle', { cx: x, cy: y, r: out ? 9 : 8, fill: out ? (i === 1 ? NN : '#cfd3d9') : l === 0 ? '#4a4f58' : '#fff', stroke: '#4a4f58', 'stroke-width': 1.5, class: out && i === 1 ? 'pulse' : '' }, s)
  }))
  layers.forEach(([x, , t]) => { el('text', { x, y: 245, 'text-anchor': 'middle', 'font-size': 13, fill: '#4a4f58', 'font-weight': 600 }, s).textContent = t })
  el('text', { x: 660, y: pos[3][1][1] + 4, 'font-size': 12, fill: NN, 'font-weight': 700 }, s).textContent = 'highest'
  el('text', { x: 90, y: 24, 'text-anchor': 'middle', 'font-size': 12, fill: '#7b818b' }, s).textContent = 'pixel + windows'
})()

BUILDERS.forEach((b) => b())
let lastW = innerWidth
addEventListener('resize', () => {
  if (Math.abs(innerWidth - lastW) < 40) return
  lastW = innerWidth
  BUILDERS.forEach((b) => b())
  document.querySelectorAll('.chart').forEach((c) => c.classList.add('in'))
})

// ---------------------------------------------------------------- reveal on scroll + progress bar
const io = new IntersectionObserver((es) => es.forEach((e) => {
  if (!e.isIntersecting) return
  e.target.classList.add('in')
  e.target.querySelectorAll('.chart').forEach((c) => c.classList.add('in'))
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
