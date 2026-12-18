# Flood map as a quantum problem (Ising / QUBO) — what we built and measured

Measured 2026-12-18 on this PC (4 cores). Data: NISAR S-band GCOV, track 98 frame 14, Bihar, 31 Aug -> 12 Sep 2026,
full scene, erosion 40. Scores are agreement with other products, not accuracy.

## The model

Each pixel that is valid and not stable water is a spin: s = +1 new water, -1 not.

    E(s) = - sum_i h_i s_i  -  J sum_<ij> s_i s_j        (4 neighbours)

h comes from the change in dB: +1 at the seed threshold, -1 at the growth threshold, linear between, clamped to ±3.
J = 0.5 (fixed before any scoring, not tuned). With x = (1 + s)/2 the same E is a QUBO, the form a quantum annealer or
QAOA takes. Code: `sar_science_processor/src/ising.rs`, `src/qaoa.rs`.

## 1. Full scene: `--method ising` (quantum-inspired, CPU)

Solver: ballistic simulated bifurcation (Goto, Tatsumura & Dixon, Sci. Adv. 2019; Goto et al., Sci. Adv. 2021), 300 steps,
deterministic start. It replaces region growing; cleanup and classes as v1. v1 output is byte-identical (checked on run-a3496444).

| S-band, same pixels | Flood extent | Water 12 Sep vs Sentinel-2 F1 | Flood vs Sentinel-2 change F1 (P / R) | Water vs DSWx-S1 F1 |
|---|---|---|---|---|
| v1 (Otsu-capped seed + region growing) | 1,174.89 km² (290,322 ac) | 0.891 | 0.652 (0.714 / 0.600) | 0.809 |
| KI seed | 1,201.42 km² (296,877 ac) | 0.890 | 0.652 (0.711 / 0.602) | 0.806 |
| Tiles seed | 1,184.83 km² (292,778 ac) | 0.891 | 0.652 (0.714 / 0.600) | 0.808 |
| Ising (simulated bifurcation) | 937.02 km² (231,543 ac) | 0.891 | 0.633 (0.755 / 0.545) | 0.826 |

- Ising energy of its map -30,763,722.7 vs the v1 map under the same model -30,687,198.8: the solver finds a lower-energy map.
- Time: Ising step 17.9 s; whole run 46.4 s, peak RAM 1.02 GB (v1 35.4 s, 1.04 GB).
- Reading: the three threshold methods give almost the same map. Ising changes the map: more precise new water, misses more,
  closer to NASA DSWx-S1 water. Not better on every score.
- Reproduce: engine `--method ising`, then `BAND=s python3 scripts/dswx_check/eval_methods.py <class.tif> ising`, then
  `scripts/dswx_check/build_method_bench.py` (writes `public/reference/method_bench_s.json`).
- Not done: L-band (the 31 Aug L-band file is no longer on disk), other J values, other scenes.

## 2. Tiny patch: `nisar_hydro qaoa` (quantum circuit, simulated)

Same model on 12 pixels (3 x 4 = 12 qubits) at the largest flood area (25.243 N, 85.960 E), 80 m pixels. Change dB per pixel:
-2.92 -3.19 -3.19 -7.16 | -3.34 -2.95 -3.35 -6.15 | -6.11 -2.95 -2.95 -6.15. Seed -4.80 dB, growth -2.20 dB (S-band defaults).

| Solver | Answer | Energy | Time |
|---|---|---|---|
| Threshold only (each pixel alone) | 4 of 12 water | -14.85 | — |
| Brute force (all 4,096 maps) | 12 of 12 water (neighbours pull the weak pixels in) | -14.96 (exact minimum) | 18–25 µs |
| Simulated bifurcation | 4 of 12 (stuck in the threshold answer) | -14.85 | 7–33 ms |
| QAOA p = 1 / 2 / 3 / 4 / 5 / 6 / 7 / 8 (exact statevector, no noise) | exact answer comes out 0.9 / 0.7 / 2.2 / 5.6 / 10.1 / 12.5 / 15.0 / 16.7 % | approx. ratio 0.80 → 0.97 | 15 s for p 1–8 |

The most likely QAOA answer was never the exact one up to p = 8. Honest reading: on a patch this small a classical computer
checks every answer in microseconds; QAOA shows how a SAR problem maps to qubits, not a speed-up.

Circuits: `qaoa_p<p>.qasm` (OpenQASM 2.0, `qelib1.inc`: h, cx, rz, rx, measure). Bit 1 = water, bit i = pixel i (row-major);
Qiskit prints c[n-1]...c[0]. A unit test checks that the gate sequence gives the same state as the simulation (overlap 1).
Not run on IBM hardware yet. On real hardware the 17 ZZ terms per layer need routing (extra SWAPs) and noise will lower the numbers.

## 2b. Whole square: Otsu vs exact optimum vs quantum (same comparison as the IBM session)

`nisar_hydro qaoa ... --km 1 --looks 1 --model otsu` also solves the whole square read around the centre:

- **Otsu alone**: one threshold T on the square's change values (the J = 0 answer of the model).
- **Exact optimum**: minimum s-t cut (max-flow, `ising::solve_exact`). With J >= 0 the Ising energy is submodular, so the cut
  is the proven global minimum (Greig, Porteous & Seheult 1989; Kolmogorov & Zabih 2004): the same energy an exact solver such as
  CPLEX must reach. A unit test checks it against brute force on 200 random 3 x 4 grids.
- **Simulated bifurcation** on the whole square; **QAOA** only on a 16-pixel patch inside it (solved on its own, border left out).

Otsu model: h = (T − change) / w, w = half the distance between the two Otsu class means (h = ±1 at the means), clamped ±3, J 0.5.

S-band Bihar pair, largest flood area (25.24317 N, 85.95982 E), 2026-12-18:

| Square | Method | New water | Energy above exact | Pixels differing from exact | Time |
|---|---|---|---|---|---|
| 0.99 km, 10 m (99 x 99, 9,233 usable), T −7.39 dB | Otsu alone | 0.53 km² / 130 ac | +1,335.99 | 1,131 | — |
| | Exact (minimum cut) | 0.55 km² / 136 ac | 0 | 0 | 17–19 ms |
| | Simulated bifurcation | 0.55 km² / 136 ac | +9.52 | 171 | 60–65 ms |
| 0.98 km, 20 m (49 x 49, 2,390 usable), T −7.29 dB | Otsu alone | 0.55 km² / 137 ac | +293.45 | 249 | — |
| | Exact (minimum cut) | 0.54 km² / 134 ac | 0 | 0 | 6 ms |
| | Simulated bifurcation | 0.56 km² / 137 ac | +7.68 | 50 | 27 ms |

QAOA on the 16-pixel patch (10 m run): exact answer 0.48 / 0.76 / 0.93 % at p 1 / 2 / 3, most likely answer never the exact one,
18.6 s simulated. Reading: this square sits inside the flood, so Otsu splits flooded pixels into two groups (class means −9.71 and
−5.07 dB); Otsu on a 1 km square only works when the square holds both water and land. The exact optimum of this model needs no
quantum computer: the cut solves 9,233 pixels in milliseconds.

## 3. Phase unwrapping: `nisar_hydro insar-qaoa` (Infrastructure page)

Same machinery on InSAR: how many whole 2π cycles each pixel of a 3 × 3 GUNW patch hides (16 qubits, 2 per pixel except the
first). Details in `Docs/nisar_hydro.md` (InSAR commands). Checked on the synthetic GUNW only (no real GUNW downloaded yet):
every solver matched NASA's cycles; QAOA puts 0.04–0.56 % of its probability on the exact answer at p 1–4 (65,536 answers,
random 0.0015 %) and its most likely answer was not always the exact one. Same honest reading as above: checking every answer
takes about 0.3 ms.

First real file (2026-12-18): Gangotri GUNW track 055, 3 -> 15 Dec 2026, on the 512 x 512 hands-on piece
(`scripts/insar_chunk/`). No 3 x 3 patch reaches coherence 0.7 there; at 0.6 the patch is 7.35 km from the point. Every solver
matched NASA's cycles; QAOA put 0.047 / 0.160 / 0.323 % on the exact answer at p 1 / 2 / 3 and its most likely answer was the
exact one. p 1-3 together 15.79 s, peak RAM 14 MB.

## In the app

Processing → Algorithm → "Quantum-inspired: Ising model". Evaluation hub → Compare algorithms (S-band table), then
"Quantum check: one small patch" (local app only; gateway `/hydro` command `qaoa`, at most 16 qubits, depth 1–6).
Infrastructure monitoring (`/app/infra`): step 3 "Quantum check" runs `insar-qaoa` near the chosen place (gateway `/insar/jobs`
workflow `quantum`), draws the 9 pixels on the map and compares the five answers.
