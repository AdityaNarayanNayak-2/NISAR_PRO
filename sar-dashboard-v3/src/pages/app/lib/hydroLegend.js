// What each nisar_hydro picture shows: title, one plain sentence and its colour key.
// Colours are copied from sar_science_processor/src/bin/nisar_hydro.rs (png_classes / png_ramp
// calls); change both together. `land: true` marks colours that "Hide land" removes on the map.
const hex = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16))
const rgb = (c) => `rgb(${c[0]}, ${c[1]}, ${c[2]})`
const ymd = (d) => `${d.slice(0, 4)}-${d.slice(4, 6)}-${d.slice(6, 8)}`
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']
const day = (d) => (d && d.length === 8 ? `${Number(d.slice(6))} ${MONTHS[Number(d.slice(4, 6)) - 1]} ${d.slice(0, 4)}` : d)

const DARK_BLUE = [47, 90, 166], LIGHT_BLUE = [130, 184, 244], BLUE = [61, 141, 240]
const AMBER = [212, 137, 47], GREEN = [120, 170, 60], PURPLE = [150, 80, 140], TAN = [216, 179, 101]
// k-means class colours, class 1, 2, 3 … (class_palette in nisar_hydro.rs)
const CLASS_COLS = [[47, 90, 166], [130, 184, 244], [140, 81, 10], [216, 179, 101], [120, 170, 60], [27, 120, 55], [150, 80, 140], [230, 120, 60], [200, 200, 200], [90, 90, 90]]

const ramp = (stops, lo, hi) => ({ ramp: `linear-gradient(90deg, ${stops.map(rgb).join(', ')})`, lo, hi })
const GREY = ramp([[0, 0, 0], [255, 255, 255]], 'dark', 'bright')

/** {title, caption, keys: [{c, label, land}], ramp?: {ramp, lo, hi}} for a PNG file name. */
export function pictureInfo(file, s = {}) {
  const name = file.replace(/\.png$/, '')
  let m
  if ((m = /^water_(\d{8})$/.exec(name))) {
    const d = (s.dates || []).find((x) => x.date === m[1])
    return {
      title: `Water on ${day(m[1])}`,
      caption: `Pixels darker than ${d?.threshold_db != null ? `${d.threshold_db.toFixed(1)} dB` : 'the threshold'} are water. Water is dark because smooth water sends the radar away from the satellite.`,
      keys: [{ c: DARK_BLUE, label: 'Water' }, { c: [110, 110, 110], label: 'Not water', land: true }],
    }
  }
  if (name === 'water_classes') return { title: 'Water on every / some dates', caption: 'Dark blue was water on every date (rivers, ponds). Light blue was water on only some dates (seasonal or flood water). Never water is left clear.', keys: [{ c: DARK_BLUE, label: 'Every date' }, { c: LIGHT_BLUE, label: 'Some dates' }] }
  if (name === 'water_occurrence_pct') return { title: 'How often water', caption: 'Share of the dates on which each pixel was water. Never water is left clear.', ...ramp([[194, 219, 247], [20, 50, 120]], '0%', '100%') }
  if (name === 'change_classes') return {
    title: 'What changed', caption: `Water before and after, and land that got at least ${s.change_db ?? 3} dB brighter or darker. Brighter or darker land can be crops growing, harvest, tillage, wetness or rain. No change is left clear.`,
    keys: [{ c: BLUE, label: 'New water' }, { c: AMBER, label: 'Water gone' }, { c: DARK_BLUE, label: 'Water on both dates' }, { c: GREEN, label: 'Land brighter' }, { c: PURPLE, label: 'Land darker' }],
  }
  if (name === 'change_db') return { title: 'Brightness change (dB)', caption: 'After minus before. Red = got darker (often wetter or new water), blue = got brighter, white = about the same.', ...ramp([[178, 24, 43], [235, 235, 235], [33, 102, 172]], '−10 dB', '+10 dB') }
  if (name === 'landwater_classes') return {
    title: 'Land and water over the season',
    caption: `Water on every date; water on some dates; flooded then growing (water on a date, then at least ${s.parameters?.rise_db ?? 3} dB brighter and dry later, typical of transplanted paddy, also any field that drained); land that changes a lot (crops, tillage, wetness); land that stays the same.`,
    keys: [{ c: DARK_BLUE, label: 'Water every date' }, { c: LIGHT_BLUE, label: 'Water some dates' }, { c: GREEN, label: 'Flooded, then growing' }, { c: TAN, label: 'Changing land', land: true }, { c: [90, 90, 90], label: 'Stable land', land: true }],
  }
  if (name === 'temporal_mean_db') return { title: 'Average brightness', caption: 'Mean of all dates (2nd–98th percentile stretch). Dark = water or smooth ground, bright = towns and trees.', ...GREY }
  if (name === 'temporal_std_db') return { title: 'How much it changed', caption: 'Standard deviation of brightness over the dates. Bright = busy fields or changing water; dark = stable.', ...ramp([[20, 20, 20], TAN, [255, 250, 230]], '0 dB', '4 dB') }
  if (name === 'rgb_first_middle_last') return { title: 'Three dates in one picture', caption: 'Red = first date, green = middle date, blue = last date (−25 to 0 dB). Grey or white = same on all dates; a strong colour = bright on that date only.', keys: [{ c: [220, 50, 50], label: 'First' }, { c: [50, 180, 70], label: 'Middle' }, { c: [60, 90, 220], label: 'Last' }] }
  if ((m = /^soil_moisture_index_(\d{8})$/.exec(name))) return { title: `Relative wetness, ${day(m[1])}`, caption: 'Each land pixel compared with itself over the stack: 0 = its driest date, 1 = its wettest. Relative only, not soil moisture in m³/m³. Left out: water, pixels that change less than 1 dB, and stacks of fewer than 3 dates.', ...ramp([[140, 81, 10], [246, 232, 195], DARK_BLUE], '0 driest', '1 wettest') }
  if ((m = /^(HH|HV|VV|VH)_db$/.exec(name))) return { title: `${m[1]} brightness`, caption: `${m[1]} backscatter in dB (2nd–98th percentile stretch). Dark = water or smooth ground.${/HV|VH/.test(m[1]) ? ' Cross-pol is brighter where there is vegetation.' : ''}`, ...GREY }
  if (name === 'rvi') return { title: 'Radar Vegetation Index', caption: `RVI = ${s.rvi_formula || '4·cross/(co+cross)'}. Low = bare or smooth ground, high = more vegetation.`, ...ramp([[140, 81, 10], [246, 232, 195], [1, 102, 94]], '0', '1') }
  if (name === 'false_colour_co_cross_ratio') return { title: 'Polarisation false colour', caption: 'Red = co-pol brightness, green = cross-pol brightness (vegetation adds cross-pol), blue = co-pol minus cross-pol.', keys: [{ c: [220, 50, 50], label: 'Co-pol' }, { c: [50, 180, 70], label: 'Cross-pol' }, { c: [60, 90, 220], label: 'Co − cross' }] }
  if (name === 'pol_classes' || name === 'timeseries_classes') {
    const list = name === 'pol_classes' ? s.kmeans_classes : s.timeseries_classes
    const n = Array.isArray(list) ? list.length : 6
    return {
      title: name === 'pol_classes' ? 'Classes from polarisation' : 'Classes from the time series',
      caption: 'Groups of pixels that behave alike, found by k-means. They have no names: compare their dB values in the table to say what they are.',
      keys: CLASS_COLS.slice(0, Math.min(n, 10)).map((c, i) => ({ c, label: `Class ${i + 1}` })),
    }
  }
  if (name === 'forest_type' || name === 'reference_on_grid') {
    const keys = (s.classes || []).map((c) => ({ c: hex(c.colour), label: c.name }))
    return name === 'forest_type'
      ? { title: 'Forest types from radar', caption: 'Each pixel gets the type the model finds most likely. Learned from the reference map on the training squares; not checked on the ground.', keys }
      : { title: 'Reference map (on the radar grid)', caption: 'The map the model learned from, put on the same 80 m grid, for comparison.', keys }
  }
  if (name === 'confidence') return { title: 'How sure the model is', caption: 'Share of the trees that voted for the chosen type. Low values mark mixed or confusing areas.', ...ramp([[140, 81, 10], [246, 232, 195], [27, 120, 55]], '0 unsure', '1 sure') }
  return { title: name.replace(/_/g, ' '), caption: '', keys: [] }
}

export const swatch = rgb
export const dateOf = (d) => (d && d.length === 8 ? ymd(d) : d)
