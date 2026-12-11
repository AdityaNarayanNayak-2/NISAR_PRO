// The only file that talks to MapLibre. It owns every image and vector layer of the open run.
import { useEffect, useMemo, useRef, useState } from 'react'
import maplibregl from 'maplibre-gl'
import { useRunStore } from '../stores/useRunStore'
import { useMapStore } from '../stores/useMapStore'
import { gatewayUrl } from '../lib/gateway'
import { paintClasses } from '../lib/classRaster'
import { formatArea, KM2_PER_ACRE } from '../lib/units'
import MapControls from './MapControls'
import AreaCard from './AreaCard'
import { regionList, hotspots } from '../lib/regions'
import { mapHandle, fitBbox, freePadding } from './mapHandle'
import { granuleTrackFrame } from '../lib/report'
import { localTerrain } from '../lib/depth'
import { runStatus } from '../lib/gateway'

// Dark satellite basemap: Esri World Imagery, desaturated and dimmed so the flood classes carry
// the colour, with Esri boundaries and place names on top. "Plain" hides the imagery.
// Offline, tiles simply don't load; the dark background and our layers still work.
const ESRI = 'https://server.arcgisonline.com/ArcGIS/rest/services'
const HILLSHADE_PAINT = { 'hillshade-shadow-color': 'rgba(0,0,0,0.55)', 'hillshade-highlight-color': 'rgba(255,255,255,0.10)', 'hillshade-accent-color': 'rgba(0,0,0,0.25)', 'hillshade-exaggeration': 0.45 }
const STYLE = {
  version: 8,
  sources: {
    imagery: { type: 'raster', tiles: [`${ESRI}/World_Imagery/MapServer/tile/{z}/{y}/{x}`], tileSize: 256, maxzoom: 19, attribution: 'Imagery © Esri, Maxar, Earthstar Geographics, and the GIS User Community' },
    // Elevation for 3D: Mapzen Terrain Tiles on AWS Open Data (free, no key; SRTM and others).
    // Two sources, as MapLibre recommends: one for the terrain mesh, one for hill shading.
    dem: { type: 'raster-dem', tiles: ['https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{z}/{x}/{y}.png'], encoding: 'terrarium', tileSize: 256, maxzoom: 15, attribution: 'Elevation: Mapzen Terrain Tiles (AWS Open Data)' },
    demShade: { type: 'raster-dem', tiles: ['https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{z}/{x}/{y}.png'], encoding: 'terrarium', tileSize: 256, maxzoom: 15 },
    labels: { type: 'raster', tiles: [`${ESRI}/Reference/World_Boundaries_and_Places/MapServer/tile/{z}/{y}/{x}`], tileSize: 256, maxzoom: 19, attribution: 'Boundaries and places © Esri' },
  },
  layers: [
    { id: 'background', type: 'background', paint: { 'background-color': '#0b0c0e' } },
    { id: 'imagery', type: 'raster', source: 'imagery', paint: { 'raster-brightness-max': 0.55, 'raster-contrast': 0.22, 'raster-saturation': -0.72, 'raster-fade-duration': 150 } },
    { id: 'hillshade', type: 'hillshade', source: 'demShade', layout: { visibility: 'none' }, paint: HILLSHADE_PAINT },
    { id: 'labels', type: 'raster', source: 'labels', paint: { 'raster-opacity': 0.5, 'raster-fade-duration': 150 } },
  ],
}
const BEFORE = 'labels' // run layers sit on the imagery, below boundaries and place names
// Zoomed in, image pixels are drawn as sharp 80 m squares; zoomed out they are smoothed.
const SHARP_FROM_ZOOM = 10
const resampling = (map) => (map.getZoom() >= SHARP_FROM_ZOOM ? 'nearest' : 'linear')

const CLASS_COLOR = ['match', ['get', 'class_code'], 2, '#3d8df0', 3, '#82b8f4', 4, '#c2dbf7', '#ffffff']

function corners(b) {
  return [[b.west, b.north], [b.east, b.north], [b.east, b.south], [b.west, b.south]]
}

function beforeId(map) {
  return map.getLayer(BEFORE) ? BEFORE : undefined
}

function setImage(map, id, url, bbox, opacity, visible) {
  const src = map.getSource(id)
  if (!url || !bbox) {
    if (map.getLayer(id)) map.setLayoutProperty(id, 'visibility', 'none')
    return
  }
  const coordinates = corners(bbox)
  if (!src) {
    map.addSource(id, { type: 'image', url, coordinates })
    map.addLayer({ id, type: 'raster', source: id, paint: { 'raster-opacity': opacity, 'raster-fade-duration': 250, 'raster-resampling': resampling(map) } }, beforeId(map))
  } else if (src._ws_url !== url) {
    src.updateImage({ url, coordinates })
  }
  if (map.getSource(id)) map.getSource(id)._ws_url = url
  map.setPaintProperty(id, 'raster-opacity', opacity)
  map.setLayoutProperty(id, 'visibility', visible ? 'visible' : 'none')
}

export default function MapView() {
  const el = useRef(null)
  const [map, setMap] = useState(null)
  const [tip, setTip] = useState(null)
  const mode = useRunStore((s) => s.mode)
  const openId = useRunStore((s) => s.openId)
  const run = useRunStore((s) => s.runs.find((r) => r.id === s.openId))
  const regions = useRunStore((s) => (s.openId ? s.regions[s.openId] : null))
  const loadRegions = useRunStore((s) => s.loadRegions)
  const { phase, layers, opacity, selectedRegionId, selectRegion, setCursor, resetForRun, setViewBounds, picking, preview, aoi, basemap, labels, facilities, terrain, exaggeration, hydroImage, depthImage, setTerrainInfo } = useMapStore()
  const fitted = useRef(null)
  const classUrl = useRef(null)

  // Create the map once.
  useEffect(() => {
    const m = new maplibregl.Map({
      container: el.current,
      style: STYLE,
      center: [82, 23],
      zoom: 3.6,
      attributionControl: { compact: true },
      dragRotate: false,
      pitchWithRotate: false,
    })
    m.touchZoomRotate.disableRotation()
    m.on('error', () => {}) // missing basemap tiles (offline) are not an error for the user
    m.on('load', () => setMap(m))
    m.on('zoomend', () => {
      for (const id of ['run-radar', 'run-classes', 'depth-img']) if (m.getLayer(id)) m.setPaintProperty(id, 'raster-resampling', resampling(m))
    })
    mapHandle.current = m
    let raf = 0
    m.on('mousemove', (e) => {
      cancelAnimationFrame(raf)
      raf = requestAnimationFrame(() => setCursor({ lat: e.lngLat.lat, lon: e.lngLat.lng }))
    })
    const ro = new ResizeObserver(() => m.resize())
    ro.observe(el.current)
    return () => { ro.disconnect(); m.remove(); mapHandle.current = null }
  }, [setCursor])

  // Basemap: dark satellite, or plain dark with boundaries and names only.
  useEffect(() => {
    if (map?.getLayer('imagery')) map.setLayoutProperty('imagery', 'visibility', basemap === 'plain' ? 'none' : 'visible')
  }, [map, basemap])
  useEffect(() => {
    if (map?.getLayer('labels')) map.setLayoutProperty('labels', 'visibility', labels ? 'visible' : 'none')
  }, [map, labels])

  // 3D: terrain mesh + hill shading + sky, map tilted; right-drag (or Ctrl+drag) rotates and tilts.
  // Elevation: local Copernicus DEM GLO-30 tiles when a depth run made them for this place (same DEM
  // as the depth estimate, works offline), else Mapzen's SRTM tiles from the internet.
  // 2D stays exactly as before (flat, north up, no rotation).
  const runBboxKey = run?.bbox ? [run.bbox.west, run.bbox.south, run.bbox.east, run.bbox.north].join(',') : ''
  useEffect(() => {
    if (!map) return
    let cancelled = false
    const hide = () => { for (const id of ['hillshade', 'hillshade-local']) if (map.getLayer(id)) map.setLayoutProperty(id, 'visibility', 'none') }
    if (terrain) {
      const [w, so, e, n] = runBboxKey ? runBboxKey.split(',').map(Number) : []
      localTerrain(runBboxKey ? { west: w, south: so, east: e, north: n } : null, mode).then((local) => {
        if (cancelled) return
        const key = local ? `${local.tiles}|${local.bounds.join(',')}` : null
        if (local && map.getSource('demLocal')?._ws_key !== key) {
          if (map.getTerrain()?.source === 'demLocal') map.setTerrain(null)
          if (map.getLayer('hillshade-local')) map.removeLayer('hillshade-local')
          for (const id of ['demLocal', 'demLocalShade']) if (map.getSource(id)) map.removeSource(id)
          const src = { type: 'raster-dem', tiles: [local.tiles], encoding: 'terrarium', tileSize: 256, minzoom: local.minzoom, maxzoom: local.maxzoom, bounds: local.bounds }
          map.addSource('demLocal', { ...src, attribution: 'Elevation: Copernicus DEM GLO-30 (ESA, AWS Open Data)' })
          map.addSource('demLocalShade', { ...src })
          map.getSource('demLocal')._ws_key = key
          map.addLayer({ id: 'hillshade-local', type: 'hillshade', source: 'demLocalShade', layout: { visibility: 'none' }, paint: HILLSHADE_PAINT }, 'hillshade')
        }
        hide()
        map.setTerrain({ source: local ? 'demLocal' : 'dem', exaggeration })
        map.setLayoutProperty(local ? 'hillshade-local' : 'hillshade', 'visibility', 'visible')
        setTerrainInfo({ local: !!local, label: local ? 'Copernicus DEM GLO-30' : 'SRTM (Mapzen terrain tiles, internet)' })
      })
      map.setSky?.({ 'sky-color': '#0b0c0e', 'horizon-color': '#1b1d22', 'fog-color': '#0b0c0e', 'sky-horizon-blend': 0.6, 'horizon-fog-blend': 0.6, 'fog-ground-blend': 0.4 })
      map.setMaxPitch(80)
      map.dragRotate.enable()
      map.touchZoomRotate.enableRotation()
      if (map.getPitch() < 30) map.easeTo({ pitch: 62, bearing: -18, duration: 1200 })
    } else {
      map.setTerrain(null)
      hide()
      map.dragRotate.disable()
      map.touchZoomRotate.disableRotation()
      if (map.getPitch() > 0 || map.getBearing() !== 0) map.easeTo({ pitch: 0, bearing: 0, duration: 800 })
    }
    return () => { cancelled = true }
  }, [map, terrain, exaggeration, runBboxKey, mode, depthImage, setTerrainInfo])

  // New run: reset view state, fetch regions, fit bounds once.
  useEffect(() => {
    resetForRun()
    if (openId) loadRegions(openId)
  }, [openId, loadRegions, resetForRun])

  useEffect(() => {
    if (!map || !run?.bbox || fitted.current === run.id) return
    fitted.current = run.id
    fitBbox(run.bbox)
  }, [map, run?.id, run?.bbox])

  // Home (no run open): only scene footprints are drawn, one per track and frame.
  const runs = useRunStore((s) => s.runs)
  const footprints = useMemo(() => {
    const byKey = new Map()
    for (const r of runs) {
      if (!r.bbox || runStatus(r).kind !== 'completed') continue
      const tf = granuleTrackFrame(r.summary?.active_id || r.request?.input_file)
      const key = tf ? `Track ${tf.track} · Frame ${tf.frame}` : `${r.bbox.west.toFixed(2)},${r.bbox.south.toFixed(2)}`
      const f = byKey.get(key) || { key, bbox: { ...r.bbox }, count: 0 }
      f.count += 1
      f.bbox.west = Math.min(f.bbox.west, r.bbox.west); f.bbox.east = Math.max(f.bbox.east, r.bbox.east)
      f.bbox.south = Math.min(f.bbox.south, r.bbox.south); f.bbox.north = Math.max(f.bbox.north, r.bbox.north)
      byKey.set(key, f)
    }
    return [...byKey.values()]
  }, [runs])

  const footprintsRef = useRef([])
  const homeFit = useRef(null)
  useEffect(() => { footprintsRef.current = footprints }, [footprints])

  useEffect(() => {
    if (!map) return
    const data = {
      type: 'FeatureCollection',
      features: footprints.map((f, i) => ({
        type: 'Feature', id: i,
        properties: { label: `${f.key} · ${f.count} run${f.count > 1 ? 's' : ''}`, i },
        geometry: { type: 'Polygon', coordinates: [[...corners(f.bbox), corners(f.bbox)[0]]] },
      })),
    }
    const src = map.getSource('footprints')
    if (src) { src.setData(data); return }
    map.addSource('footprints', { type: 'geojson', data })
    map.addLayer({ id: 'footprints-fill', type: 'fill', source: 'footprints', paint: { 'fill-color': '#ffffff', 'fill-opacity': ['case', ['boolean', ['feature-state', 'hover'], false], 0.1, 0.03] } })
    map.addLayer({ id: 'footprints-line', type: 'line', source: 'footprints', paint: { 'line-color': '#e2e4e9', 'line-opacity': 0.8, 'line-width': 1.2, 'line-dasharray': [3, 2] } })
    let hovered = null
    map.on('mousemove', 'footprints-fill', (e) => {
      const f = e.features?.[0]
      if (!f) return
      if (hovered != null) map.setFeatureState({ source: 'footprints', id: hovered }, { hover: false })
      hovered = f.id
      map.setFeatureState({ source: 'footprints', id: hovered }, { hover: true })
      map.getCanvas().style.cursor = 'pointer'
      setTip({ x: e.point.x, y: e.point.y, text: `${f.properties.label} · click to zoom` })
    })
    map.on('mouseleave', 'footprints-fill', () => {
      if (hovered != null) map.setFeatureState({ source: 'footprints', id: hovered }, { hover: false })
      hovered = null
      map.getCanvas().style.cursor = ''
      setTip(null)
    })
    map.on('click', 'footprints-fill', (e) => {
      if (useMapStore.getState().picking) return
      const f = e.features?.[0]
      const fp = footprintsRef.current[f?.properties?.i]
      if (fp) fitBbox(fp.bbox)
    })
  }, [map, footprints])

  useEffect(() => {
    if (!map?.getLayer('footprints-fill')) return
    for (const id of ['footprints-fill', 'footprints-line']) map.setLayoutProperty(id, 'visibility', openId ? 'none' : 'visible')
    if (openId) { homeFit.current = null; return }
    fitted.current = null
    // Fit once per visit to the home view (and again when the first footprint arrives).
    const key = `home:${footprints.length > 0}`
    if (homeFit.current === key) return
    homeFit.current = key
    // Show every footprint, or India when there are none.
    if (footprints.length) {
      const b = footprints.reduce((a, f) => ({ west: Math.min(a.west, f.bbox.west), east: Math.max(a.east, f.bbox.east), south: Math.min(a.south, f.bbox.south), north: Math.max(a.north, f.bbox.north) }), { ...footprints[0].bbox })
      const pad = 2.5 // degrees of context around the scenes
      fitBbox({ west: b.west - pad, east: b.east + pad, south: b.south - pad, north: b.north + pad })
    } else {
      map.easeTo({ center: [82, 23], zoom: 3.6, padding: freePadding(0), duration: 700 })
    }
  }, [map, openId, footprints])

  // Radar preview: baseline or active image depending on the replay phase.
  useEffect(() => {
    if (!map) return
    const a = run?.artifacts || {}
    const url = phase === 'baseline' ? a.baseline_preview : a.active_preview
    // Under the depth colours the radar is only context, so it steps back.
    setImage(map, 'run-radar', gatewayUrl(url, mode), run?.bbox, phase === 'detected' ? (depthImage ? 0.32 : 0.65) : 1, layers.radar !== false || phase !== 'detected')
  }, [map, run, phase, layers.radar, mode, depthImage])

  // Class overlay, repainted when classes are switched.
  useEffect(() => {
    if (!map) return
    const url = gatewayUrl(run?.artifacts?.overlay, mode)
    if (!url || !run?.bbox) {
      setImage(map, 'run-classes', null)
      return
    }
    let cancelled = false
    const visible = { 1: layers[1], 2: layers[2], 3: layers[3], 4: layers[4], 5: layers[5] }
    paintClasses(url, visible)
      .then((blobUrl) => {
        if (cancelled) return URL.revokeObjectURL(blobUrl)
        setImage(map, 'run-classes', blobUrl, run.bbox, opacity, phase === 'detected' && !useMapStore.getState().depthImage)
        if (classUrl.current) setTimeout(((old) => () => URL.revokeObjectURL(old))(classUrl.current), 1000)
        classUrl.current = blobUrl
      })
      .catch(() => setImage(map, 'run-classes', url, run.bbox, opacity, phase === 'detected'))
    return () => { cancelled = true }
    // opacity and phase are applied by the effect below without repainting.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [map, run?.id, run?.artifacts?.overlay, layers[1], layers[2], layers[3], layers[4], layers[5], mode])

  useEffect(() => {
    if (!map?.getLayer('run-classes')) return
    map.setPaintProperty('run-classes', 'raster-opacity', opacity)
    map.setLayoutProperty('run-classes', 'visibility', phase === 'detected' && !depthImage ? 'visible' : 'none')
  }, [map, opacity, phase, depthImage])

  // Depth view: the coloured depth estimate (already on Web Mercator, see lib/depth.js) in place of the classes.
  useEffect(() => {
    if (!map) return
    const src = map.getSource('depth-img')
    if (src && depthImage?.url && src._ws_url !== depthImage.url) {
      if (map.getLayer('depth-img')) map.removeLayer('depth-img')
      map.removeSource('depth-img')
    }
    setImage(map, 'depth-img', depthImage?.url || null, depthImage?.bbox, depthImage?.opacity ?? 0.92, !!depthImage && phase === 'detected')
  }, [map, depthImage, phase])

  // Hydro tools: one nisar_hydro picture (already re-gridded to Web Mercator by lib/hydroWarp.js).
  useEffect(() => {
    if (!map) return
    // A new picture replaces the layer outright: updateImage on this source kept drawing the
    // old picture when only its colours changed (Hide land).
    const src = map.getSource('hydro-img')
    if (src && hydroImage?.url && src._ws_url !== hydroImage.url) {
      if (map.getLayer('hydro-img')) map.removeLayer('hydro-img')
      map.removeSource('hydro-img')
    }
    setImage(map, 'hydro-img', hydroImage?.url || null, hydroImage?.bbox, hydroImage?.opacity ?? 0.9, !!hydroImage)
  }, [map, hydroImage])

  // Region polygons: invisible fill for hover/click, outlines for hover and selection.
  useEffect(() => {
    if (!map) return
    const data = regions?.status === 'ok' ? regions.data : { type: 'FeatureCollection', features: [] }
    const src = map.getSource('regions')
    if (src) src.setData(data)
    else {
      map.addSource('regions', { type: 'geojson', data, promoteId: 'region_id' })
      map.addLayer({ id: 'regions-hit', type: 'fill', source: 'regions', paint: { 'fill-color': CLASS_COLOR, 'fill-opacity': 0 } }, beforeId(map))
      // The engine writes each area as one-pixel-high row strips (a MultiPolygon), so outlines would
      // draw a line on every 80 m row. Hover and selection are therefore fills, without antialiasing
      // so the strips meet without seams; the pixel layer itself gives the crisp edges.
      map.addLayer({ id: 'regions-hover', type: 'fill', source: 'regions', paint: { 'fill-antialias': false, 'fill-color': '#ffffff', 'fill-opacity': ['case', ['boolean', ['feature-state', 'hover'], false], 0.22, 0] } }, beforeId(map))
      map.addLayer({ id: 'regions-selected', type: 'fill', source: 'regions', filter: ['==', ['get', 'region_id'], ''], paint: { 'fill-antialias': false, 'fill-color': '#ffffff', 'fill-opacity': 0.34 } }, beforeId(map))
      let hovered = null
      map.on('mousemove', 'regions-hit', (e) => {
        const f = e.features?.[0]
        if (!f) return
        if (hovered != null) map.setFeatureState({ source: 'regions', id: hovered }, { hover: false })
        hovered = f.id
        map.setFeatureState({ source: 'regions', id: hovered }, { hover: true })
        map.getCanvas().style.cursor = 'pointer'
        const p = f.properties
        const a = formatArea(Number(p.area_acres) * KM2_PER_ACRE, Number(p.area_acres))
        setTip({ x: e.point.x, y: e.point.y, text: `${p.region_id} · ${String(p.confidence || '').toLowerCase()} confidence · ${a.km2} · ${a.acres}` })
      })
      map.on('mouseleave', 'regions-hit', () => {
        if (hovered != null) map.setFeatureState({ source: 'regions', id: hovered }, { hover: false })
        hovered = null
        map.getCanvas().style.cursor = ''
        setTip(null)
      })
      map.on('click', (e) => {
        if (useMapStore.getState().picking) return
        const f = map.queryRenderedFeatures(e.point, { layers: ['regions-hit'] })[0]
        useMapStore.getState().selectRegion(f ? f.properties.region_id : null)
      })
    }
  }, [map, regions])

  // Regions are only interactive where new water is shown.
  useEffect(() => {
    if (!map?.getLayer('regions-hit')) return
    const on = phase === 'detected'
    const visibleCodes = [2, 3, 4].filter((c) => layers[c])
    const filter = ['in', ['get', 'class_code'], ['literal', visibleCodes]]
    for (const id of ['regions-hit', 'regions-hover']) {
      map.setLayoutProperty(id, 'visibility', on ? 'visible' : 'none')
      map.setFilter(id, filter)
    }
  }, [map, phase, layers, regions])

  useEffect(() => {
    if (!map?.getLayer('regions-selected')) return
    const f = ['==', ['get', 'region_id'], selectedRegionId || '']
    map.setFilter('regions-selected', f)
    // Over the depth colours a light veil, so the depth of the selected area stays readable.
    map.setPaintProperty('regions-selected', 'fill-opacity', depthImage ? 0.14 : 0.34)
  }, [map, selectedRegionId, regions, depthImage])

  // Numbered pins at the centres of the 10 largest areas (same ranking as the panel lists).
  const regionRows = useMemo(() => (regions?.status === 'ok' ? regionList(regions.data) : []), [regions])
  const top = useMemo(() => hotspots(regionRows, 10), [regionRows])
  useEffect(() => {
    const floodOn = layers[2] || layers[3] || layers[4]
    if (!map || phase !== 'detected' || !top.length || !floodOn) return
    const markers = top.map((r, i) => {
      const el = document.createElement('button')
      el.type = 'button'
      el.className = 'pin'
      el.textContent = String(i + 1)
      el.setAttribute('aria-label', `Area ${i + 1}`)
      el.addEventListener('click', (e) => { e.stopPropagation(); useMapStore.getState().selectRegion(r.id) })
      return new maplibregl.Marker({ element: el }).setLngLat([r.lon, r.lat]).addTo(map)
    })
    // Zoomed out, pins of nearby areas pile up: keep the higher-ranked one, hide the others.
    const declutter = () => {
      const shown = []
      markers.forEach((mk, i) => {
        const p = map.project([top[i].lon, top[i].lat])
        const clash = shown.some((q) => Math.hypot(q.x - p.x, q.y - p.y) < 28)
        mk.getElement().style.visibility = clash ? 'hidden' : ''
        if (!clash) shown.push(p)
      })
    }
    declutter()
    map.on('moveend', declutter)
    return () => { map.off('moveend', declutter); markers.forEach((m) => m.remove()) }
  }, [map, top, phase, layers])
  const selected = useMemo(() => regionRows.find((r) => r.id === selectedRegionId) || null, [regionRows, selectedRegionId])
  const selectedRank = selected ? top.findIndex((r) => r.id === selected.id) + 1 : 0

  // Visible part of the map between the panels, for "In this view" and catalog search.
  useEffect(() => {
    if (!map) return
    const upd = () => {
      const pad = freePadding(0)
      const c = map.getContainer()
      const p = typeof pad === 'number' ? { top: pad, left: pad, right: pad, bottom: pad } : pad
      const nw = map.unproject([p.left, p.top])
      const se = map.unproject([c.clientWidth - p.right, c.clientHeight - p.bottom])
      setViewBounds({ west: nw.lng, north: nw.lat, east: se.lng, south: se.lat })
    }
    let t = 0
    const later = () => { clearTimeout(t); t = setTimeout(upd, 150) }
    upd()
    map.on('moveend', later)
    window.addEventListener('resize', later)
    return () => { clearTimeout(t); map.off('moveend', later); window.removeEventListener('resize', later) }
  }, [map, setViewBounds])

  // Outlines: crop box / catalog footprint (preview), drawn area (aoi), box being drawn (draft).
  useEffect(() => {
    if (!map) return
    const empty = { type: 'FeatureCollection', features: [] }
    if (!map.getSource('shapes')) {
      map.addSource('shapes', { type: 'geojson', data: empty })
      map.addLayer({ id: 'shapes-fill', type: 'fill', source: 'shapes', filter: ['==', ['get', 'kind'], 'aoi'], paint: { 'fill-color': '#ffffff', 'fill-opacity': 0.05 } })
      map.addLayer({ id: 'shapes-line', type: 'line', source: 'shapes', paint: {
        'line-color': '#ffffff',
        'line-width': 1.5,
        'line-dasharray': [2, 2],
      } })
      // Points in the preview (Watch river points): small rings.
      map.addLayer({ id: 'shapes-pt', type: 'circle', source: 'shapes', filter: ['==', ['geometry-type'], 'Point'], paint: {
        'circle-radius': 5, 'circle-color': '#3987e5', 'circle-stroke-color': '#ffffff', 'circle-stroke-width': 1.5,
      } })
    }
    const box = (b) => ({ type: 'Polygon', coordinates: [[[b.west, b.north], [b.east, b.north], [b.east, b.south], [b.west, b.south], [b.west, b.north]]] })
    const feats = []
    if (preview?.type === 'FeatureCollection') feats.push(...preview.features.map((f) => ({ ...f, properties: { ...f.properties, kind: 'preview' } })))
    else if (preview) feats.push({ type: 'Feature', properties: { kind: 'preview' }, geometry: preview })
    if (aoi && openId) feats.push({ type: 'Feature', properties: { kind: 'aoi' }, geometry: box(aoi) })
    map.getSource('shapes').setData({ type: 'FeatureCollection', features: feats })
  }, [map, preview, aoi, openId])

  // Impact tab: OpenStreetMap facilities near the flood extent, coloured by group.
  useEffect(() => {
    if (!map) return
    if (!map.getSource('facilities')) {
      map.addSource('facilities', { type: 'geojson', data: { type: 'FeatureCollection', features: [] } })
      map.addLayer({ id: 'facilities', type: 'circle', source: 'facilities', paint: {
        'circle-radius': ['interpolate', ['linear'], ['zoom'], 7, 3, 12, 6],
        'circle-color': ['match', ['get', 'kind'], 'health', '#f87171', 'school', '#fbbf24', 'emergency', '#c4b5fd', '#86efac'],
        'circle-stroke-color': '#07090d',
        'circle-stroke-width': 1.5,
      } })
      const enter = (e) => {
        const p = e.features[0].properties
        map.getCanvas().style.cursor = 'pointer'
        setTip({ x: e.point.x, y: e.point.y, text: `${p.name || p.amenity} · ${Number(p.distM) === 0 ? 'inside flood area' : `${p.distM} m from water`}` })
      }
      const leave = () => { map.getCanvas().style.cursor = ''; setTip(null) }
      map.on('mousemove', 'facilities', enter)
      map.on('mouseleave', 'facilities', leave)
    }
    const feats = (facilities || []).map((f) => ({ type: 'Feature', properties: { name: f.name, amenity: f.amenity, kind: f.kind, distM: f.distM }, geometry: { type: 'Point', coordinates: [f.lon, f.lat] } }))
    map.getSource('facilities').setData({ type: 'FeatureCollection', features: feats })
    if (map.getLayer('facilities')) map.moveLayer('facilities')
  }, [map, facilities])

  // Picking on the map: a centre point, or a box from two clicks.
  useEffect(() => {
    if (!map || !picking) return
    const canvas = map.getCanvas()
    canvas.style.cursor = 'crosshair'
    let first = null
    const bboxOf = (a, b) => ({ west: Math.min(a.lng, b.lng), east: Math.max(a.lng, b.lng), south: Math.min(a.lat, b.lat), north: Math.max(a.lat, b.lat) })
    const draft = (b) => {
      const src = map.getSource('shapes')
      if (!src) return
      const g = { type: 'Polygon', coordinates: [[[b.west, b.north], [b.east, b.north], [b.east, b.south], [b.west, b.south], [b.west, b.north]]] }
      src.setData({ type: 'FeatureCollection', features: [{ type: 'Feature', properties: { kind: 'draft' }, geometry: g }] })
    }
    const onClick = (e) => {
      const st = useMapStore.getState()
      if (picking === 'centre') return st.finishPicking({ kind: 'centre', lat: e.lngLat.lat, lon: e.lngLat.lng })
      if (!first) { first = e.lngLat; return }
      const b = bboxOf(first, e.lngLat)
      first = null
      st.finishPicking({ kind: 'box', bbox: b })
    }
    const onMove = (e) => { if (first) draft(bboxOf(first, e.lngLat)) }
    const onKey = (e) => { if (e.key === 'Escape') useMapStore.getState().startPicking(null) }
    map.on('click', onClick)
    map.on('mousemove', onMove)
    window.addEventListener('keydown', onKey)
    return () => {
      canvas.style.cursor = ''
      map.off('click', onClick)
      map.off('mousemove', onMove)
      window.removeEventListener('keydown', onKey)
    }
  }, [map, picking])

  useEffect(() => {
    const onKey = (e) => { if (e.key === 'Escape') selectRegion(null) }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [selectRegion])

  return (
    <div className="ws-map" data-panel="map">
      <div ref={el} className="map-canvas" aria-label="Map" />
      {tip && <div className="map-tip" style={{ left: tip.x, top: tip.y }}>{tip.text}</div>}
      {picking && <div className="pick-hint glass">{picking === 'centre' ? 'Click the map to set the centre' : 'Click two corners on the map'} · Esc to cancel</div>}
      {selected && phase === 'detected' && <AreaCard map={map} region={selected} rank={selectedRank} run={run} />}
      <MapControls />
    </div>
  )
}
