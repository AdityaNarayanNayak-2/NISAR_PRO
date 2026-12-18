# One piece of a NASA GUNW (for hands-on sessions)

A full NISAR GUNW is about 2.3 GB. `cut_gunw_chunk.py` cuts a 512 x 512 pixel piece (40.96 km x 40.96 km
of the 80 m grid) around a point and writes it in the same GUNW layout. NISAR Pro (Infrastructure page,
InSAR page, Viewer) and `nisar_hydro` read it like the full file.

```bash
python3 scripts/insar_chunk/cut_gunw_chunk.py GUNW.h5 --point 30.92,79.08 --label GANGOTRI --out-dir OUT
```

Needs `h5py`, `numpy`, `pyproj`. The output is named `<source name>_CHUNK_<label>.h5`. Put it in the app's
data folder: the Infrastructure page lists it under "Small pieces on this computer" and picks it when no
full file is there (it also works with no internet).

What is cut: every grid layer to the same map box (unwrapped and pixel offsets 80 m, wrapped 20 m, radarGrid
cubes 500 m with 2 extra cells each side). Everything else is copied. Changed on purpose: the bounding polygon,
the min/max/mean/stddev attributes of cut layers (recomputed for the piece), and `subset_*` root attributes
(source granule, rows, cols).

## Gangotri piece (checked 2026-12-18)

Source: `NISAR_L2_PR_GUNW_037_055_A_017_038_4000_SH_20261203T000452_20261203T000526_20261215T000452_20261215T000527_P05036_N_F_J_001.h5`
(track 055 ascending, frame 017, 3 Dec -> 15 Dec 2026, HH, 2,348.81 MB). Downloaded from ASF.

| | Full file | Piece |
|---|---|---|
| Size | 2,348.81 MB | 56.9 MB |
| 80 m grid | 4,221 x 4,311 | 512 x 512 (rows 1569-2081, cols 3142-3654) |
| Area with data | 60,195.52 km² (14,874,638 acres) | 1,677.72 km² (414,574 acres) |
| `insar-deform` time, peak RAM | 3.2 s, 0.77 GB | 0.04 s, 18 MB |

- Cutting took 5.2 s, 175 MB peak.
- Every cut layer (unwrapped phase, coherence, connected components, ionosphere, offsets, wrapped
  interferogram, wrapped coherence, coordinates) is identical to the same window of the full file, and every
  uncut dataset is identical.
- `insar-deform --probe 30.92,79.08` with the same reference point (31.0840, 79.0640, chosen automatically in
  the piece) gives the same answer on both: median -13.968 mm line-of-sight (away from the satellite), min
  -20.68, max 0.647, coherence 0.572, 18.28 km from the reference. Without the same reference the numbers
  differ: the zero point of the full file is 216 km away.
- Only 223.33 km² (55,187 acres) of the piece is used (the reference connected component, coherence >= 0.3):
  snow and steep slopes lose coherence in 12 days. The glacier body itself is mostly masked.
- `insar-qaoa`: no 3 x 3 patch reaches the default coherence 0.7 in the piece. With `--min-coherence 0.6` the
  nearest patch is 7.35 km from the point; exact, simulated bifurcation, QAOA (most likely answer, p 1-3),
  the classical path and NASA all give the same cycles (cost 0). QAOA probability of the exact answer
  0.047 / 0.160 / 0.323 % at p 1 / 2 / 3; depths 1-3 took 15.8 s.

Line-of-sight change between two dates, not confirmed on the ground; troposphere and tides not applied yet.
NISAR data: NASA/JPL-Caltech and ISRO, from the ASF DAAC; keep the source granule name when sharing a piece.
