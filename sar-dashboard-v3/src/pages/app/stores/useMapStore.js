import { create } from 'zustand'

export const DEFAULT_LAYERS = { 1: true, 2: true, 3: true, 4: true, 5: true, radar: true }

export const useMapStore = create((set) => ({
  phase: 'detected', // baseline | active | detected
  basemap: 'satellite', // satellite | plain
  labels: true, // place names and boundaries on the basemap
  terrain: false, // 3D: map tilted over elevation tiles, flood layers draped on top
  exaggeration: 3, // vertical scale in 3D (the Ganga plain is nearly flat)
  playing: false,
  layers: { ...DEFAULT_LAYERS },
  opacity: 0.85,
  selectedRegionId: null,
  hoverClass: null,
  cursor: null,
  viewBounds: null, // {west, south, east, north} of the visible map, updated on moveend
  aoi: null, // box drawn by the user for "In this area"
  // Map picking for the Process panel and the Brief: null | 'centre' | 'box' | 'aoi'
  picking: null,
  picked: null, // last result: {kind: "centre", lat, lon} | {kind: "box", bbox}
  preview: null, // GeoJSON geometry outlined on the map (crop box, catalog footprint)
  facilities: null, // Impact tab: OpenStreetMap facilities near the flood extent, drawn as dots
  hydroImage: null, // Hydro tools: {url, bbox, opacity} of one nisar_hydro picture on the map
  depthImage: null, // Depth view: {url, bbox, opacity} of the coloured depth estimate (replaces the class colours)
  terrainInfo: null, // which elevation the 3D mesh uses: {label, local}
  touring: false, // Depth view: camera flying through the largest areas
  setPhase: (phase) => set({ phase }),
  setBasemap: (basemap) => set({ basemap }),
  toggleLabels: () => set((s) => ({ labels: !s.labels })),
  // Esri place names are flat pictures that smear when tilted: 3D starts without them, 2D gets back
  // whatever the user had. Aa still works in 3D.
  setTerrain: (terrain) => set((s) => (terrain === s.terrain ? {} : terrain ? { terrain, labels: false, labels2d: s.labels } : { terrain, labels: s.labels2d ?? s.labels })),
  setExaggeration: (exaggeration) => set({ exaggeration }),
  setPlaying: (playing) => set({ playing }),
  setLayers: (patch) => set((s) => ({ layers: { ...s.layers, ...patch } })),
  toggleLayer: (key) => set((s) => ({ layers: { ...s.layers, [key]: !s.layers[key] } })),
  setOpacity: (opacity) => set({ opacity }),
  selectRegion: (selectedRegionId) => set({ selectedRegionId }),
  setHoverClass: (hoverClass) => set({ hoverClass }),
  setCursor: (cursor) => set({ cursor }),
  setViewBounds: (viewBounds) => set({ viewBounds }),
  setAoi: (aoi) => set({ aoi }),
  setPreview: (preview) => set({ preview }),
  setFacilities: (facilities) => set({ facilities }),
  setHydroImage: (hydroImage) => set({ hydroImage }),
  setDepthImage: (depthImage) => set({ depthImage }),
  setTerrainInfo: (terrainInfo) => set({ terrainInfo }),
  setTouring: (touring) => set({ touring }),
  startPicking: (picking) => set({ picking }),
  finishPicking: (picked) => set((s) => (s.picking === 'aoi' ? { picking: null, aoi: picked.bbox } : { picking: null, picked })),
  resetForRun: () => set({ phase: 'detected', playing: false, selectedRegionId: null, hoverClass: null, aoi: null, depthImage: null, touring: false }),
}))
