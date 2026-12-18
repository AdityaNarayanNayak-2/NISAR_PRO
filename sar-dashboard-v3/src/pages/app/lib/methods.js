// Detection algorithms the engine offers (--method). Every one keeps the same steps (dB, edge cut,
// median filter, change, stable water, region growing, cleanup, classes); they differ only in how
// the seed threshold is chosen (or, for vote, how the final decision is made).
// v1 is the published method and the default. Scores: public/reference/method_bench.json.
export const METHODS = [
  {
    id: 'v1',
    name: 'Standard (v1)',
    short: 'v1',
    what: 'Fixed band thresholds: a pixel seeds new water when it gets 5 dB darker (L-band), then grows to neighbours that got 2.5 dB darker.',
    when: 'The method of the published results. Use it unless you are comparing methods.',
    source: 'NISAR Pro, InGARSS 2026 study',
  },
  {
    id: 'v2',
    name: 'Standard + stricter permanent water (v2)',
    short: 'v2',
    bands: ['l'],
    what: 'Same flood extent as v1. Stable water must also be −14 dB or darker on the later date.',
    when: 'L-band only. Closer to NASA DSWx-S1 and Sentinel-2 water in our check.',
    source: 'NISAR Pro, checked against OPERA DSWx-S1',
  },
  {
    id: 'ki',
    name: 'Self-tuning seed: minimum error (KI)',
    short: 'KI',
    what: 'The seed threshold comes from the change histogram itself: the split that best separates two bell curves (Kittler–Illingworth). Never looser than the minimum change.',
    when: 'For scenes where the fixed thresholds may not fit.',
    source: 'Kittler & Illingworth 1986, a classic threshold for SAR water maps',
  },
  {
    id: 'tiled',
    name: 'Self-tuning seed: best tiles',
    short: 'Tiles',
    what: 'The scene is cut into 5 km tiles. Only the tiles with the strongest darkening contrast are used to compute the seed threshold (Otsu), so large dry areas do not dilute it.',
    when: 'For scenes where flood covers only a small part.',
    source: 'After Martinis et al. 2009 and Twele et al. 2016 (DLR), simplified',
  },
  {
    id: 'vote',
    name: 'Vote of three methods',
    short: 'Vote',
    what: 'Three detectors vote: standard change, tile-based change and later-date dark water. New water where at least 2 of 3 agree; 3 of 3 is high confidence.',
    when: 'To see where different methods agree.',
    source: 'Idea of the Copernicus Global Flood Monitoring ensemble (Wagner et al. 2025), simplified',
  },
  {
    id: 'ising',
    name: 'Quantum-inspired: Ising model',
    short: 'Ising',
    what: 'Every pixel is a spin: new water or not. Its radar change pulls it one way (+1 at the seed threshold, −1 at the growth threshold) and its four neighbours pull it to agree. The map with the lowest energy is found by simulated bifurcation, a quantum-inspired solver that runs on the CPU. Replaces region growing.',
    when: 'To compare a quantum-inspired optimiser with the threshold methods. The same energy is the QUBO a quantum computer would take.',
    source: 'Simulated bifurcation: Goto et al., Science Advances 2019 and 2021 (Toshiba)',
  },
]

export const methodById = (id) => METHODS.find((m) => m.id === id) || METHODS[0]
export const methodsForBand = (band) => METHODS.filter((m) => !m.bands || m.bands.includes(band))
