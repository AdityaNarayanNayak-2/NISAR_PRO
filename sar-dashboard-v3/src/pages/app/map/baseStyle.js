// Basemap shared by the Flood map (MapView.jsx) and the Infrastructure page (infra/InfraMap.jsx).
// Dark satellite basemap: Esri World Imagery, desaturated and dimmed so the flood classes carry
// the colour, with Esri boundaries and place names on top. "Plain" hides the imagery.
// Offline, tiles simply don't load; the dark background and our layers still work.
const ESRI = 'https://server.arcgisonline.com/ArcGIS/rest/services'
export const HILLSHADE_PAINT = { 'hillshade-shadow-color': 'rgba(0,0,0,0.55)', 'hillshade-highlight-color': 'rgba(255,255,255,0.10)', 'hillshade-accent-color': 'rgba(0,0,0,0.25)', 'hillshade-exaggeration': 0.45 }
export const STYLE = {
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
