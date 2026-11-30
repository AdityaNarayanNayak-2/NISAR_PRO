# Does Combining NISAR L-Band and S-Band Give a Better Water Map? Surface-Water Change over Bihar, July to October 2026

Aditya Narayan Nayak, Karnak Oza (Team RunLayer Labs)
NISAR Pro Systems & SAR Analytics, Kundura, Odisha, India
https://gitlab.com/Aditya-Narayan-Nayak/nisar_pro

## Abstract

In the monsoon, Bihar is under cloud and optical satellites see almost nothing. Radar sees through cloud.
NISAR carries two radars, L-band and S-band, so we asked one question: does a map made from both bands
show water better than a map made from one band? We used NISAR Level-2 GCOV data over the Ganga plain in
Bihar (track 98, frame 14), the full scene, and four L-band dates (26 July, 31 August, 12 September,
18 October 2026) plus two S-band dates (31 August, 12 September). One simple change-detection method runs
on both bands, and four if/then rules combine them. On the area both bands cover, 59,083.56 km²
(14,599,867 acres), the new water from 31 August to 12 September was 1,137.14 km² (280,993 acres) for
L-band, 1,174.89 km² (290,322 acres) for S-band and 1,337.15 km² (330,417 acres) for L+S. Against cloud-free
Sentinel-2, water on 12 September scored F1 0.859 (L), 0.891 (S) and 0.891 (L+S). Our answer: L+S is
better than L-band alone, but not better than S-band alone. The four L-band dates also show the water
spreading along the river until 12 September and about half of it gone by 18 October.

Index Terms: NISAR, L-band, S-band, GCOV, change detection, surface water, data fusion, Rust.

## The Question and the Short Answer

Water is smooth, so it sends the radar pulse away from the satellite and looks dark. Land and plants are
rough and look bright [1]. If a place becomes much darker between two dates, water probably came. The
two NISAR bands see this differently: the long L wave (24.2 cm) goes deeper into crops, and the short
S wave (9.4 cm) is more sensitive to rough surfaces. So each band can be wrong in its own way, and
combining them could fix some mistakes. Table I gives the whole result in one place.

Table: The result in one table, 31 Aug → 12 Sep 2026, on the area both bands cover. F1 is agreement with cloud-free Sentinel-2 (1.0 = same map), not accuracy.

| | L-band | S-band | L+S |
|---|---:|---:|---:|
| New water | 1,137.14 km²<br>(280,993 ac) | 1,174.89 km²<br>(290,322 ac) | 1,337.15 km²<br>(330,417 ac) |
| F1, water on 12 Sep | 0.859 | 0.891 | 0.891 |
| F1, water on 31 Aug | 0.807 | 0.874 | 0.834 |
| F1, new water | 0.555 | 0.652 | 0.637 |

In short:

1. **L+S is better than L-band.** It scored higher in all three tests, mainly because it made fewer false alarms.
2. **L+S is not better than S-band.** S-band alone was equal or better in every test here.
3. **Four dates tell more than one pair.** Only with July before and October after can we see when the water peaked.

## Data

Table: The NISAR scenes (track 98, frame 14, ascending, UTM 45N, 10 m pixels).

| Band | Dates (2026) | Source | Scene size |
|---|---|---|---|
| L (1.239 GHz) | 26 Jul, 31 Aug, 12 Sep, 18 Oct | NASA ASF [5] | 33,696 × 34,344 |
| S (3.2 GHz) | 31 Aug, 12 Sep | ISRO Bhoonidhi [6] | 33,120 × 34,200 |

On 31 August and 12 September both bands were taken within seconds of each other, on the same track, so
the L, S and L+S comparison is fair in time and geometry. We used the HH channel (HHHH term). Sentinel-2
Level-2A images from 29 August, 13 September and 18 October 2026 [7] were used only to check our maps,
never to make them.

## Reading a Full Scene on a Normal Computer

One L-band layer has 1,157,255,424 pixels (about 1.16 billion), about 4.6 GB. Two dates would need almost
10 GB of memory before any processing, and many computers freeze. NISAR files are stored in small
compressed blocks, so our Rust engine reads the scene in strips of 1,024 rows. Each strip is averaged
right away into 80 m pixels (every 8 × 8 block of 10 m pixels, and only if at least 32 of the 64 are
valid), then removed from memory. The result is a 4,212 × 4,293 grid of 72 MB. On a 4-core, 15 GB
computer one pair of dates (2.31 billion values) took 44–65 seconds with 1.87–2.32 GB peak memory. The
cost: ponds and channels narrower than about 80 m are lost.

## Method: One Pipeline for Both Bands

The same Rust code runs on L-band and S-band. Only the thresholds change (Table III). Fig. 1 shows every
step on one 40 km window.

Table: Thresholds used by the engine. dB = decibel (log scale of radar power).

| Setting | L-band | S-band |
|---|---:|---:|
| Water on both dates (stable water) | −13.0 dB | −12.5 dB |
| Seed: strong darkening | −5.0 dB | −4.8 dB |
| Growth: weaker darkening next to a seed | −2.5 dB | −2.2 dB |

1. **Convert to dB and cut the edge.** σ⁰ = 10 · log₁₀(P). Power below 0.0001 (−40 dB) is no data. We drop a 3.2 km strip (40 pixels) along the scene edge, because values fall there and look like false water.
2. **Remove speckle.** Radar images are grainy. A 3 × 3 median filter keeps the middle value of each pixel and its 8 neighbours, on both dates.
3. **Measure the change.** Δ = dB(after) − dB(before). Negative Δ means the place got darker [4]. Anything that is the same on both dates, like slope, cancels out.
4. **Mark stable water.** Dark on both dates (below −13.0 dB for L) is water that was already there. It is kept out of the next step.
5. **Find new water by seed and grow.** Every pixel with Δ below −5.0 dB is a seed. A neighbour joins if Δ is below −2.5 dB, and this repeats until nothing joins. One strict threshold misses the edges of the water, one loose threshold finds noise everywhere; with two, a weak pixel counts only if it touches a strong one. Then a 3 × 3 opening removes thin lines, and groups smaller than 8 pixels (0.0512 km², 12.65 acres) are removed.
6. **Give every pixel one class and count.** Stable water; new water, high confidence (Δ below the seed) or medium confidence (the rest of the grown area); water loss (water before, not after, and at least 3 dB brighter); or no water. Area = pixels × 0.0064 km², and acres = km² / 0.004046856.

A note on Otsu [2]: the engine also computes the Otsu threshold of the change histogram, −3.26 dB for L and
−3.47 dB for S. The seed uses the stricter of Otsu and −5.0 dB, so here Otsu did not change the map. We
report it only to be open about it.

![Fig. 1. The steps on one 40 km × 40 km window (centre 25.35° N, 86.78° E), L-band, 31 Aug → 12 Sep 2026. Panels 1–2 show step 1 for each date, panels 3–7 show steps 2–6; the last panel is the whole-scene change histogram with the seed, Otsu and growth lines.](note_figures/fig_stages.jpg)

## One Pair, Two Bands: 31 August → 12 September

On its own full scene, L-band found 1,166.21 km² (288,178 acres) of new water, 3,355.07 km² (829,055 acres)
of stable water and 889.96 km² (219,915 acres) of water loss. S-band found 1,174.89 km² (290,321 acres) of
new water, 2,577.39 km² (636,887 acres) of stable water and 217.17 km² (53,664 acres) of water loss.

Near the river the two bands agree (Fig. 2). The difference is away from the river: L-band marks many
small dark patches in the west of the scene that get brighter between the dates, so it reports about four
times more water loss than S-band. Which band is right about these patches is what the next two sections test.

![Fig. 2. 31 Aug → 12 Sep 2026, 40 km river window (centre 25.35° N, 86.78° E). Before, after, change Δ and result classes for L-band (top) and S-band (bottom).](note_figures/fig_L_vs_S_aug31_sep12.jpg)

## Combining L and S

Both grids, and the 720 m and 2,880 m shift between them, are exact multiples of 80 m. So every L pixel
falls exactly on one S pixel and no resampling is needed. From here on all maps use only the area where
both bands are valid on both dates: 59,083.56 km² (14,599,867 acres). Four if/then rules decide each pixel
(Table IV), so anyone can check every decision. The rule names say what each rule is meant to catch; they
are not proven surface types.

Table*: The four fusion rules. L HH and S HH are the radar brightness in each band.

| Rule | If | Then | Why |
|---|---|---|---|
| 1. Sandbar | L HH below −13 dB, but S HH −10.5 dB or brighter on either date | not stable water | smooth dry ground can look dark to L but bright to S |
| 2. Wind | L HH below −15.5 dB and L HV below −22.0 dB on both dates | stable water, even if S missed it | small wind waves disturb S more than L |
| 3. Canopy | L HH drops at least 3.26 dB, later HV below −20 dB, later HH below −12 dB | new-water candidate | L goes through crops better than S (not proven here) |
| 4. S-band gate | any new-water candidate, from L, S or rule 3 | kept only if S HH on 12 Sep is below −10.5 dB | the main filter against false water |

Water loss needs either band to say loss and L-band to get at least 3 dB brighter. Because candidates come
from both bands, the L+S new-water area is partly bigger by design. To see what each rule really does, we
switched each one off and ran again. The S-band gate matters most: it removed 338.70 km² (83,695 acres) of
candidates. The canopy rule adds 223.53 km² (55,236 acres) of new water, and the wind rule adds
270.51 km² (66,844 acres) of stable water.

Table: The three maps on the common area, 31 Aug → 12 Sep 2026.

| | L-band | S-band | L+S |
|---|---:|---:|---:|
| Stable water | 3,314.83 km²<br>(819,112 ac) | 2,546.37 km²<br>(629,222 ac) | 2,652.29 km²<br>(655,395 ac) |
| New water | 1,137.14 km²<br>(280,993 ac) | 1,174.89 km²<br>(290,322 ac) | 1,337.15 km²<br>(330,417 ac) |
| Water loss | 888.84 km²<br>(219,637 ac) | 214.98 km²<br>(53,123 ac) | 723.37 km²<br>(178,749 ac) |
| Water on 12 Sep | 4,451.97 km²<br>(1,100,105 ac) | 3,721.26 km²<br>(919,544 ac) | 3,989.43 km²<br>(985,811 ac) |

L-band and S-band new water overlap on 858.56 km² (212,155 acres), a Jaccard index of 0.59: the bands
agree on the main pattern, not on every detail.

## How We Checked It

Sentinel-2 is an optical satellite, so it is a fully independent check. We averaged its 10 m bands to
80 m and called a pixel water if NDWI ≥ 0 [3]. This threshold was fixed before scoring. We scored every
pixel with no cloud, shadow or missing data inside the NISAR area, with no sampling (Table VI; P =
precision, how much of our water is also Sentinel-2 water; R = recall, how much of Sentinel-2 water we found).

Table: Agreement with Sentinel-2 water on cloud-free pixels (optical labels, not ground truth).

| Test and scored area | Map | P | R | F1 |
|---|---|---:|---:|---:|
| Water, 12 Sep (S-2 5 h later), 7,946.03 km² (1,963,507 ac) | L | 0.826 | 0.895 | 0.859 |
| | S | 0.911 | 0.872 | 0.891 |
| | L+S | 0.900 | 0.881 | 0.891 |
| Water, 31 Aug (S-2 2.8 days earlier), 3,580.03 km² (884,645 ac) | L | 0.730 | 0.902 | 0.807 |
| | S | 0.885 | 0.864 | 0.874 |
| | L+S | 0.801 | 0.869 | 0.834 |
| New water, 31 Aug → 12 Sep, 952.55 km² (235,380 ac) | L | 0.692 | 0.464 | 0.555 |
| | S | 0.714 | 0.600 | 0.652 |
| | L+S | 0.734 | 0.562 | 0.637 |

How to read it: L-band finds a lot of water but also many false alarms (low P). The fusion rules remove
many of them, so L+S has higher P than L in every test and the best P for new water (0.734). S-band alone
still has the best F1. Confusion matrices are in `VALIDATION.md`.

**Were the sandbar pixels really not water?** These are pixels dark for L but bright for S. In cloud-free
Sentinel-2 only 8.7% of them were water on 12 September (107.60 km², 26,589 acres scored) and 9.2% on
31 August (74.38 km², 18,380 acres), against 80.3% and 70.3% where both bands were dark. So S-band was right
to flag them. But they were not all sand: bare ground led on 31 August (56.8%) and vegetation on
12 September (63.2%).

**HH or HV?** HH separated water from land better than HV in both bands (separability 4.28 against 3.30
for L, 4.94 against 3.40 for S). On 12 September, L-band HH alone gave F1 0.848, adding an HV test gave
0.835 and HH + 2·HV gave 0.854, so HV added little here. Details: `POLARIZATION_ASSESSMENT.md`.

## Four Dates: What One Pair Cannot Show

S-band has only two dates, so any L+S map sees one 12-day step. With L-band on 26 July and 18 October we ran
the same engine on the pair before and the pair after (Table VII), and counted dark water on each date
(below −13 dB after the median filter, same area on every date, Fig. 3).

Table: L-band pairs, each on its own valid area.

| Pair | New water | Water loss |
|---|---:|---:|
| 26 Jul → 31 Aug | 1,695.81 km² (419,043 ac) | 1,471.24 km² (363,553 ac) |
| 31 Aug → 12 Sep | 1,166.21 km² (288,178 ac) | 889.96 km² (219,915 ac) |
| 12 Sep → 18 Oct | 239.60 km² (59,207 ac) | 2,551.94 km² (630,597 ac) |

Dark water over the whole scene was 4,682 km² (1,156,896 acres) on 26 July, 4,856 km² (1,200,020 acres) on
31 August, 4,773 km² (1,179,372 acres) on 12 September and 2,262 km² (558,915 acres) on 18 October. In the
40 km river window it was 213, 617, 812 and 299 km² (52,609, 152,400, 200,608 and 73,872 acres).

Three things we learn only from four dates:

1. **Where the water rose.** The whole-scene total hardly moved from July to September, which alone reads as "no change". But the river window nearly quadrupled.
2. **When it peaked.** From one pair we cannot say if the water was still rising. With July and October, the river window was fullest on 12 September, and about half of all dark water was gone by 18 October.
3. **What is really new.** 1,282.78 km² (316,982 acres) of the L+S new water lies outside any water seen on 26 July or 31 August. This is the potential temporary inundation the problem statement asks for, and we need the July date to find it. Radar alone does not tell us why it appeared.

![Fig. 3. L-band time-lapse, one picture per date (blue = darker than −13 dB after the median filter): full scene (top) and 40 km river window (bottom).](note_figures/fig_timelapse.jpg)

## Limits

1. Cloud let us score only about 14% of the area on 12 September.
2. The fusion thresholds are set by hand. Moving the S-band gate by ±1 dB moves L+S new water between 1,208.44 and 1,449.29 km² (298,611 to 358,128 acres).
3. New water means "got much darker", not a direct water test: 97.94 km² (24,201 acres) of L+S new water is still brighter than both water thresholds on the later date.
4. "Stable water" means water on two dates, not permanent water. We make no claim about what caused any change, and optical data cannot check water under plants.

## Conclusion

Does L+S give a better water map? Better than L-band alone, yes: it removed much of L-band's false water
and had the best precision for new water. Better than S-band alone, no, not in these tests. Whether L-band
finds water under crops is still open, because our optical check cannot see there. The four L-band dates
showed what one pair cannot: the water spread along the river until at least 12 September and about half
was gone by 18 October. Next: labels under vegetation, tested thresholds, more L+S dates, and the
full-polarimetric L-band data on track 120. The whole workflow runs on the full scene in about 2 GB of
memory, and every number can be checked.

**How to check our numbers.** With plain Python 3 and no granules, `python3 run_bihar_analysis.py` checks
every packaged file against its SHA-256 hash, prints every number in this note by task (A–H) and ends with
`ALL CHECKS PASSED`. A full rerun on 7–10 November 2026 gave exactly the same areas.

## References

[1] P. A. Rosen et al., "The NASA-ISRO SAR mission dual-band radar instrument preliminary design," in Proc. IEEE IGARSS, 2017.
[2] N. Otsu, "A threshold selection method from gray-level histograms," IEEE Trans. Syst., Man, Cybern., vol. 9, no. 1, pp. 62–66, 1979.
[3] S. K. McFeeters, "The use of the normalized difference water index (NDWI) in the delineation of open water features," Int. J. Remote Sens., vol. 17, no. 7, pp. 1425–1432, 1996.
[4] L. Giustarini et al., "A change detection approach to flood mapping in urban areas using TerraSAR-X," IEEE Trans. Geosci. Remote Sens., vol. 51, no. 4, pp. 2417–2430, 2013.
[5] Alaska Satellite Facility, NISAR data search, https://search.asf.alaska.edu/
[6] NRSC/ISRO, Bhoonidhi NISAR data, https://bhoonidhi.nrsc.gov.in/NISAR/
[7] Microsoft Planetary Computer, Sentinel-2 Level-2A, https://planetarycomputer.microsoft.com/dataset/sentinel-2-l2a
[8] Software: Rust (rustyhdf5, ndarray, Rayon, tiff); Python (NumPy, h5py, rasterio, matplotlib).
