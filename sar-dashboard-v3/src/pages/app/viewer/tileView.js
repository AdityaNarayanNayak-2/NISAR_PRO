// Deep-zoom canvas for raw float tiles. Level L = mean of 2^L x 2^L source pixels; level 0 is the
// file's own pixels, drawn as sharp squares when zoomed past 1:1. Coarser cached tiles fill in
// while finer ones load. Tiles keep their float values, so changing the stretch or colour map
// repaints without fetching again.
import { TILE, paint, lut } from '../lib/viewer'

const MAX_TILES = 220 // ~56 MB of float32 at most
const PARALLEL = 6
const MAX_SCALE = 48 // screen px per source px

export default class TileView {
  constructor(canvas, { onChange } = {}) {
    this.canvas = canvas
    this.ctx = canvas.getContext('2d')
    this.onChange = onChange
    this.tiles = new Map() // key -> {data, bmp, used, state}
    this.queue = []
    this.active = 0
    this.layer = null
    this.view = { cx: 0, cy: 0, scale: 1 }
    this.display = { db: true, lo: -25, hi: 0, cmap: 'grey' }
    this.table = lut('grey')
    this.gen = 0
    this.frame = 0
    this.dpr = window.devicePixelRatio || 1
    this.ro = new ResizeObserver(() => this.resize())
    this.ro.observe(canvas)
    this.resize()
  }

  destroy() {
    this.ro.disconnect()
    cancelAnimationFrame(this.frame)
    this.gen++
    this.tiles.clear()
  }

  resize() {
    const r = this.canvas.getBoundingClientRect()
    this.dpr = window.devicePixelRatio || 1
    this.w = r.width
    this.h = r.height
    this.canvas.width = Math.max(1, Math.round(r.width * this.dpr))
    this.canvas.height = Math.max(1, Math.round(r.height * this.dpr))
    this.draw()
  }

  /** layer: {file, dataset, part, rows, cols, max_level} */
  setLayer(layer, display) {
    this.gen++
    this.tiles.clear()
    this.queue = []
    this.layer = layer
    if (display) this.setDisplay(display, false)
    this.fit()
  }

  setDisplay(d, redraw = true) {
    const cmapChanged = d.cmap && d.cmap !== this.display.cmap
    this.display = { ...this.display, ...d }
    if (cmapChanged) this.table = lut(this.display.cmap)
    for (const t of this.tiles.values()) t.bmp = null
    if (redraw) this.draw()
  }

  fit() {
    if (!this.layer) return
    const s = Math.min(this.w / this.layer.cols, this.h / this.layer.rows) * 0.92
    this.view = { cx: this.layer.cols / 2, cy: this.layer.rows / 2, scale: s }
    this.draw()
  }

  minScale() {
    return this.layer ? Math.min(this.w / this.layer.cols, this.h / this.layer.rows) * 0.5 : 0.001
  }

  zoomAt(factor, sx = this.w / 2, sy = this.h / 2) {
    const v = this.view
    const ns = Math.min(MAX_SCALE, Math.max(this.minScale(), v.scale * factor))
    const [px, py] = this.toSource(sx, sy)
    v.cx = px - (sx - this.w / 2) / ns
    v.cy = py - (sy - this.h / 2) / ns
    v.scale = ns
    this.draw()
  }

  /** Jump so that one screen px = one source px (or `s`), keeping the centre. */
  setScale(s) {
    this.view.scale = Math.min(MAX_SCALE, Math.max(this.minScale(), s))
    this.draw()
  }

  pan(dx, dy) {
    this.view.cx -= dx / this.view.scale
    this.view.cy -= dy / this.view.scale
    this.draw()
  }

  toSource(sx, sy) {
    const v = this.view
    return [v.cx + (sx - this.w / 2) / v.scale, v.cy + (sy - this.h / 2) / v.scale]
  }

  level() {
    if (!this.layer) return 0
    const l = Math.floor(Math.log2(1 / (this.view.scale * this.dpr)))
    return Math.max(0, Math.min(this.layer.max_level, l))
  }

  /** Visible source window [r0, r1, c0, c1], clamped to the layer. */
  window() {
    const [c0, r0] = this.toSource(0, 0)
    const [c1, r1] = this.toSource(this.w, this.h)
    const L = this.layer
    const cl = (v, m) => Math.max(0, Math.min(m, Math.round(v)))
    return [cl(r0, L.rows), cl(r1, L.rows), cl(c0, L.cols), cl(c1, L.cols)]
  }

  /** Value under a screen point: exact if the level-0 tile is cached, else the mean at the drawn level. */
  sample(sx, sy) {
    if (!this.layer) return null
    const [c, r] = this.toSource(sx, sy)
    if (r < 0 || c < 0 || r >= this.layer.rows || c >= this.layer.cols) return null
    const row = Math.floor(r), col = Math.floor(c)
    for (let L = 0; L <= this.layer.max_level; L++) {
      const f = 2 ** L
      const tx = Math.floor(col / (TILE * f)), ty = Math.floor(row / (TILE * f))
      const t = this.tiles.get(`${L}/${tx}/${ty}`)
      if (t?.data) {
        const i = Math.floor((row - ty * TILE * f) / f) * TILE + Math.floor((col - tx * TILE * f) / f)
        return { row, col, value: t.data[i], level: L, factor: f }
      }
    }
    return { row, col, value: undefined, level: null, factor: null }
  }

  key(L, tx, ty) {
    return `${L}/${tx}/${ty}`
  }

  request(L, tx, ty, prio) {
    const k = this.key(L, tx, ty)
    if (this.tiles.has(k)) {
      this.tiles.get(k).used = performance.now()
      return
    }
    this.tiles.set(k, { state: 'queued', used: performance.now(), L, tx, ty, prio })
    this.queue.push(k)
  }

  pump() {
    // Drop queued tiles that are no longer wanted, nearest first.
    if (!this.wanted) return
    this.queue = this.queue.filter((k) => this.tiles.get(k)?.state === 'queued' && this.wanted.has(k))
    for (const k of [...this.tiles.keys()]) {
      const t = this.tiles.get(k)
      if (t.state === 'queued' && !this.wanted.has(k)) this.tiles.delete(k)
    }
    this.queue.sort((a, b) => this.tiles.get(a).prio - this.tiles.get(b).prio)
    while (this.active < PARALLEL && this.queue.length) {
      const k = this.queue.shift()
      const t = this.tiles.get(k)
      if (!t) continue
      t.state = 'loading'
      this.active++
      const gen = this.gen
      const { file, dataset, part } = this.layer
      const url = this.layer.tileUrl(file, dataset, part, t.L, t.tx, t.ty)
      fetch(url)
        .then((r) => (r.ok ? r.arrayBuffer() : Promise.reject(new Error(r.status))))
        .then((buf) => {
          if (gen !== this.gen) return
          t.data = new Float32Array(buf)
          t.state = 'ready'
          this.evict()
          this.draw()
        })
        .catch(() => { if (gen === this.gen) { t.state = 'error' } })
        .finally(() => { if (gen === this.gen) { this.active--; this.pump(); this.onChange?.() } })
    }
    this.onChange?.()
  }

  evict() {
    if (this.tiles.size <= MAX_TILES) return
    const ready = [...this.tiles.entries()].filter(([k, t]) => t.state === 'ready' && !this.wanted?.has(k)).sort((a, b) => a[1].used - b[1].used)
    for (const [k] of ready.slice(0, this.tiles.size - MAX_TILES)) this.tiles.delete(k)
  }

  bitmap(t) {
    if (t.bmp) return t.bmp
    const px = paint(t.data, { ...this.display, table: this.table })
    const c = document.createElement('canvas')
    c.width = TILE
    c.height = TILE
    c.getContext('2d').putImageData(new ImageData(px, TILE, TILE), 0, 0)
    t.bmp = c
    return c
  }

  pending() {
    return this.queue.length + this.active
  }

  draw() {
    cancelAnimationFrame(this.frame)
    this.frame = requestAnimationFrame(() => this.render())
  }

  render() {
    const { ctx, dpr } = this
    ctx.setTransform(1, 0, 0, 1, 0, 0)
    ctx.clearRect(0, 0, this.canvas.width, this.canvas.height)
    if (!this.layer) return
    const v = this.view
    const L0 = this.level()
    const [c0, r0] = this.toSource(0, 0)
    const [c1, r1] = this.toSource(this.w, this.h)
    this.wanted = new Set()
    const [mx, my] = this.toSource(this.w / 2, this.h / 2)
    // Coarser cached levels first (fill-in), then the wanted level on top.
    const top = Math.min(this.layer.max_level, L0 + 4)
    for (let L = top; L >= L0; L--) {
      const span = TILE * 2 ** L
      const tx0 = Math.max(0, Math.floor(c0 / span)), tx1 = Math.min(Math.ceil(this.layer.cols / span) - 1, Math.floor(c1 / span))
      const ty0 = Math.max(0, Math.floor(r0 / span)), ty1 = Math.min(Math.ceil(this.layer.rows / span) - 1, Math.floor(r1 / span))
      const pixelated = v.scale * 2 ** L * dpr > 1.01
      ctx.imageSmoothingEnabled = !pixelated
      for (let ty = ty0; ty <= ty1; ty++) {
        for (let tx = tx0; tx <= tx1; tx++) {
          const k = this.key(L, tx, ty)
          if (L === L0) {
            this.wanted.add(k)
            const d = Math.hypot((tx + 0.5) * span - mx, (ty + 0.5) * span - my)
            this.request(L, tx, ty, d)
          }
          const t = this.tiles.get(k)
          if (t?.state !== 'ready') continue
          t.used = performance.now()
          const sx = (tx * span - v.cx) * v.scale + this.w / 2
          const sy = (ty * span - v.cy) * v.scale + this.h / 2
          const size = span * v.scale
          // Snap to device pixels so tiles meet without hairline gaps.
          const x0 = Math.floor(sx * dpr), y0 = Math.floor(sy * dpr)
          const x1 = Math.ceil((sx + size) * dpr), y1 = Math.ceil((sy + size) * dpr)
          ctx.drawImage(this.bitmap(t), x0, y0, x1 - x0, y1 - y0)
        }
      }
    }
    // Pixel grid when one source pixel is large on screen.
    if (v.scale >= 14) {
      ctx.strokeStyle = 'rgba(255,255,255,.08)'
      ctx.lineWidth = 1
      ctx.beginPath()
      for (let c = Math.ceil(c0); c <= c1; c++) {
        const x = Math.round(((c - v.cx) * v.scale + this.w / 2) * dpr) + 0.5
        ctx.moveTo(x, 0); ctx.lineTo(x, this.canvas.height)
      }
      for (let r = Math.ceil(r0); r <= r1; r++) {
        const y = Math.round(((r - v.cy) * v.scale + this.h / 2) * dpr) + 0.5
        ctx.moveTo(0, y); ctx.lineTo(this.canvas.width, y)
      }
      ctx.stroke()
    }
    this.pump()
  }
}
