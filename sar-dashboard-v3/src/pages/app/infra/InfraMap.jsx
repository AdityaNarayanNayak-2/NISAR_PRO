// Map of the Infrastructure page: same dark imagery as the Flood map, but 3D terrain on by default,
// asset pins, the line-of-sight picture of a run draped on the terrain, the reference point and the
// 80 m pixels of the quantum patch. Terrain: SRTM (Mapzen tiles on AWS Open Data), not NISAR.
import { useEffect, useRef, useState } from 'react'
import maplibregl from 'maplibre-gl'
import { STYLE, HILLSHADE_PAINT } from '../map/baseStyle'

const LOS_ID = 'infra-los'
const PATCH_ID = 'infra-patch'

/** Outline of every pixel of the patch, from the pixel centres (s x s of [lat, lon]). */
function patchCells(centres) {
  const s = centres?.length || 0
  if (s < 2 || centres.some((row) => row.some((p) => !p))) return null
  const at = (r, c) => centres[r][c]
  // One pixel along rows (dn) and columns (rt) from the neighbouring centre (works on any map grid).
  const vec = (r, c, dr, dc) => {
    const [a, b] = r + dr < s && c + dc < s ? [at(r, c), at(r + dr, c + dc)] : [at(r - dr, c - dc), at(r, c)]
    return [b[0] - a[0], b[1] - a[1]]
  }
  const features = []
  for (let r = 0; r < s; r++) {
    for (let c = 0; c < s; c++) {
      const p = at(r, c), dn = vec(r, c, 1, 0), rt = vec(r, c, 0, 1)
      const corner = (i, j) => [p[1] + (dn[1] * i + rt[1] * j) / 2, p[0] + (dn[0] * i + rt[0] * j) / 2]
      features.push({ type: 'Feature', properties: { r, c }, geometry: { type: 'Polygon', coordinates: [[corner(-1, -1), corner(-1, 1), corner(1, 1), corner(1, -1), corner(-1, -1)]] } })
    }
  }
  return { type: 'FeatureCollection', features }
}

export default function InfraMap({ assets, selected, onSelect, terrain, exaggeration, los, patch, refPoint, padding }) {
  const el = useRef(null)
  const [map, setMap] = useState(null)
  const pins = useRef(new Map())
  const refMarker = useRef(null)

  useEffect(() => {
    const m = new maplibregl.Map({
      container: el.current, style: STYLE, center: [82.5, 21], zoom: 4.2,
      attributionControl: { compact: true }, maxPitch: 80,
    })
    m.on('error', () => {}) // missing tiles offline are not an error for the user
    m.on('load', () => {
      // Start with the attribution folded to its (i) button; it opens on click.
      el.current?.querySelector('.maplibregl-ctrl-attrib')?.classList.remove('maplibregl-compact-show')
      setMap(m)
    })
    const ro = new ResizeObserver(() => m.resize())
    ro.observe(el.current)
    return () => { ro.disconnect(); m.remove() }
  }, [])

  // Terrain mesh + hill shading. 2D: flat and north up.
  useEffect(() => {
    if (!map) return
    if (terrain) {
      map.setTerrain({ source: 'dem', exaggeration })
      map.setLayoutProperty('hillshade', 'visibility', 'visible')
      map.setPaintProperty('hillshade', 'hillshade-exaggeration', HILLSHADE_PAINT['hillshade-exaggeration'])
      map.setSky?.({ 'sky-color': '#0b0c0e', 'horizon-color': '#1b1d22', 'fog-color': '#0b0c0e', 'sky-horizon-blend': 0.6, 'horizon-fog-blend': 0.6, 'fog-ground-blend': 0.4 })
      map.dragRotate.enable()
      map.touchZoomRotate.enableRotation()
    } else {
      map.setTerrain(null)
      map.setLayoutProperty('hillshade', 'visibility', 'none')
      map.dragRotate.disable()
      map.touchZoomRotate.disableRotation()
      if (map.getPitch() > 0 || map.getBearing() !== 0) map.easeTo({ pitch: 0, bearing: 0, duration: 700 })
    }
  }, [map, terrain, exaggeration])

  // Asset pins.
  useEffect(() => {
    if (!map) return
    const seen = new Set()
    for (const a of assets) {
      seen.add(a.id)
      let m = pins.current.get(a.id)
      if (!m) {
        const b = document.createElement('button')
        b.type = 'button'
        b.className = 'inf-pin'
        b.innerHTML = '<i></i><span></span>'
        b.addEventListener('click', (e) => { e.stopPropagation(); onSelect(b.dataset.id) })
        m = new maplibregl.Marker({ element: b, anchor: 'center' }).setLngLat([a.lon, a.lat]).addTo(map)
        pins.current.set(a.id, m)
      }
      const b = m.getElement()
      b.dataset.id = a.id
      b.querySelector('span').textContent = a.name
      b.setAttribute('aria-label', `${a.name}, ${a.kind}`)
      b.classList.toggle('on', a.id === selected)
      m.setLngLat([a.lon, a.lat])
    }
    for (const [id, m] of pins.current) if (!seen.has(id)) { m.remove(); pins.current.delete(id) }
  }, [map, assets, selected, onSelect])

  // Fly to the chosen asset.
  const padKey = JSON.stringify(padding)
  useEffect(() => {
    if (!map) return
    const a = assets.find((x) => x.id === selected)
    if (!a) return
    const reduce = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches
    map.flyTo({ center: [a.lon, a.lat], zoom: a.zoom || 12, pitch: terrain ? 62 : 0, bearing: terrain ? -24 : 0, padding: JSON.parse(padKey), duration: reduce ? 0 : 2200, essential: true })
    // assets is a new array on every render; only the selection and layout move the camera
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [map, selected, padKey])

  // Line-of-sight picture (already re-gridded to Web Mercator).
  useEffect(() => {
    if (!map) return
    const src = map.getSource(LOS_ID)
    if (!los?.url) { if (map.getLayer(LOS_ID)) map.setLayoutProperty(LOS_ID, 'visibility', 'none'); return }
    const b = los.bbox
    const coordinates = [[b.west, b.north], [b.east, b.north], [b.east, b.south], [b.west, b.south]]
    // With 3D terrain on, MapLibre caches the draped layers per terrain tile and did not redraw them
    // when this image finished loading (seen 2026-12-18 with 5.24): clear that cache once the image is
    // in, and again after the next frame (the image texture is made during a frame).
    const losLayer = () => ({ id: LOS_ID, type: 'raster', source: LOS_ID, paint: { 'raster-opacity': los.opacity, 'raster-fade-duration': 250, 'raster-resampling': 'nearest' }, layout: { visibility: los.visible ? 'visible' : 'none' } })
    const freeDrape = () => { map.terrain?.tileManager?.freeRtt?.(); map.triggerRepaint() }
    const redrape = (e) => {
      if (e.sourceId !== LOS_ID || !e.isSourceLoaded) return
      map.off('sourcedata', redrape)
      freeDrape()
      map.once('render', freeDrape)
    }
    if (!src || src._inf_url !== los.url) map.on('sourcedata', redrape)
    if (!src) {
      map.addSource(LOS_ID, { type: 'image', url: los.url, coordinates })
      map.addLayer(losLayer(), map.getLayer('labels') ? 'labels' : undefined)
    } else if (src._inf_url !== los.url) src.updateImage({ url: los.url, coordinates })
    map.getSource(LOS_ID)._inf_url = los.url
    map.setPaintProperty(LOS_ID, 'raster-opacity', los.opacity)
    map.setLayoutProperty(LOS_ID, 'visibility', los.visible ? 'visible' : 'none')
    return () => map.off('sourcedata', redrape)
  }, [map, los])

  // Quantum patch pixels.
  useEffect(() => {
    if (!map) return
    const data = patchCells(patch) || { type: 'FeatureCollection', features: [] }
    const src = map.getSource(PATCH_ID)
    if (src) src.setData(data)
    else {
      map.addSource(PATCH_ID, { type: 'geojson', data })
      map.addLayer({ id: `${PATCH_ID}-fill`, type: 'fill', source: PATCH_ID, paint: { 'fill-color': '#ffffff', 'fill-opacity': 0.08 } })
      map.addLayer({ id: `${PATCH_ID}-line`, type: 'line', source: PATCH_ID, paint: { 'line-color': '#ffffff', 'line-width': 1.2, 'line-opacity': 0.9 } })
    }
  }, [map, patch])

  // Reference point of the classical run (zero motion by definition).
  useEffect(() => {
    if (!map) return
    refMarker.current?.remove()
    refMarker.current = null
    if (!refPoint) return
    const d = document.createElement('div')
    d.className = 'inf-ref'
    d.title = 'Reference point: motion is measured relative to here'
    d.innerHTML = '<i></i><span>Reference</span>'
    refMarker.current = new maplibregl.Marker({ element: d, anchor: 'center' }).setLngLat([refPoint.lon, refPoint.lat]).addTo(map)
  }, [map, refPoint])

  return <div ref={el} className="inf-map" role="region" aria-label="Map: assets, line-of-sight change and terrain" />
}
