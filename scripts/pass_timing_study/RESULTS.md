# Results: did NISAR / Sentinel-1 look while Indian rivers were high? (2026 monsoon)

Run 2026-12-08 (archive as of that day). Method, sources and limits: `README.md`. Numbers from `results.json`.
Figure: `pass_timing_2026.png` (also `.svg`).

River flow is the GloFAS model, not gauges. "A look" = the radar scene covers the river cell, not "flood mapped".

## Short answer

- 31 river towns, 1 Jun - 31 Oct 2026. GloFAS reached the 2-year level at 15 of them (28 high-flow spells, 209 high-flow days).
- Days from the season peak to the first look on or after it (median over 31 towns):
  NISAR 4, Sentinel-1 3, both together 2. Worst town: NISAR 19, Sentinel-1 23, both 9.
- First look within 2 days of the peak: NISAR 12 of 31 towns, Sentinel-1 13, both 20.
- High-flow spells with at least one look inside: NISAR 15 of 28, Sentinel-1 13 of 28, both 17 of 28.
- High-flow days that had a look that same day: NISAR 35 of 209, Sentinel-1 37, both 67.
- Longest wait between looks (median over towns): NISAR 21 days, Sentinel-1 12, both 9.

## What it means (plain)

1. **Two missions together are the real gain.** Peak-to-look median goes from 3-4 days (one mission) to 2 days, the
   worst case from 19-23 days to 9 days, and same-day looks on high-flow days almost double (35-37 to 67 of 209).
   Same message as the Assam replay, now on 31 towns.
2. **Long floods are always seen, short ones often not.** Spells of 6+ days: 8 of 8 seen. 3-5 days: 4 of 7.
   1-2 days: 5 of 13. Flash floods (Charaideo-type) are exactly the ones radar misses. The value for those is the
   river warning before, not the map after.
3. **NISAR had a gap.** The ASF archive has no NISAR GCOV over any of the 31 towns from 28 Jul to 9 Aug 2026
   (27 Jul -> 10 Aug = 14 days), in the middle of the monsoon. Sentinel-1's longest India-wide gap was 3 days.
   We do not know the reason (no acquisition, or products not published yet). 4 of the 11 spells nobody saw fall
   in that gap (Anandapur 29-31 Jul, Bhadrachalam 1-3 Aug, Rajahmundry 2-3 Aug, Surat 3 Aug).
4. **This is cadence, not luck.** Both together gave a median 45 look-days in 153 days (about one every 3.4 days).
   Check: from ANY day of the season, the median wait to the next look is NISAR 3, Sentinel-1 3, both 1 day
   (median over towns). From the peak day it was 4 / 3 / 2. So peaks were caught no faster than a random day.
   Nothing here says the satellites were aimed at floods; the only lever is more missions (or tasking).

## Honest limits

- GloFAS peaks are model peaks. In Assam (July 2026) GloFAS only reached the 2-year level while the real flood
  was severe, so some real floods are missing from "high-flow" here, and some model peaks may not be real floods.
- The Brahmaputra towns (Dibrugarh to Dhubri) never reached the 2-year level in GloFAS in 2026 (peaks 0.72-0.84x).
- Two river cells are doubtful: Sambalpur (7 x 7 search found a 128 m³/s cell, likely not the Mahanadi main
  stem below Hirakud) and Ahmedabad (22 m³/s even after the wider search). Without them (29 towns): medians
  NISAR 4, Sentinel-1 3, both 2 days; worst 19 / 23 / 9; spells seen by both 15 of 26. Same picture.
- 31 hand-picked towns, NISAR L-band only (no S-band at ASF), one season.

## Every town

| Town (river) | 2-yr level m³/s | Season peak (GloFAS) | Peak / 2-yr | High-flow days | Peak → first look, days: NISAR / S1 / both | High-flow spells seen (both) |
|---|---|---|---|---|---|---|
| Dibrugarh (Brahmaputra) | 27,478 | 06-29 · 23,066 | 0.84 | 0 | 4 / 4 / 4 | — |
| Tezpur (Brahmaputra) | 45,393 | 06-30 · 36,897 | 0.81 | 0 | 2 / 3 / 2 | — |
| Guwahati (Brahmaputra) | 51,760 | 07-01 · 38,993 | 0.75 | 0 | 1 / 7 / 1 | — |
| Goalpara (Brahmaputra) | 62,660 | 07-01 · 45,289 | 0.72 | 0 | 1 / 0 / 0 | — |
| Dhubri (Brahmaputra) | 63,532 | 07-02 · 45,813 | 0.72 | 0 | 7 / 1 / 1 | — |
| Silchar (Barak) | 1,705 | 08-10 · 1,971 | 1.16 | 48 | 0 / 3 / 0 | 1 of 2 |
| Jalpaiguri (Teesta) | 4,284 | 07-21 · 2,824 | 0.66 | 0 | 0 / 4 / 0 | — |
| Varanasi (Ganga) | 17,297 | 09-12 · 23,013 | 1.33 | 18 | 2 / 5 / 2 | 1 of 1 |
| Patna (Ganga) | 41,686 | 10-01 · 47,862 | 1.15 | 19 | 0 / 2 / 0 | 2 of 2 |
| Bhagalpur (Ganga) | 43,550 | 09-14 · 49,544 | 1.14 | 18 | 0 / 2 / 0 | 2 of 2 |
| Sahibganj (Ganga) | 52,844 | 09-10 · 55,975 | 1.06 | 13 | 4 / 6 / 4 | 1 of 2 |
| Farakka (Ganga) | 52,844 | 09-10 · 56,104 | 1.06 | 13 | 4 / 6 / 4 | 1 of 2 |
| Mathura (Yamuna) | 1,745 | 07-11 · 1,887 | 1.08 | 1 | 4 / 23 / 4 | 0 of 1 |
| Ayodhya (Ghaghra) | 9,999 | 09-29 · 10,543 | 1.05 | 2 | 6 / 2 / 2 | 1 of 1 |
| Birpur (Kosi) | 7,924 | 07-21 · 6,137 | 0.77 | 0 | 5 / 2 / 2 | — |
| Valmiki Nagar (Gandak) | 7,779 | 09-27 · 7,361 | 0.95 | 0 | 1 / 2 / 1 | — |
| Durgapur (Damodar) | 1,229 | 09-05 · 1,098 | 0.89 | 0 | 7 / 2 / 2 | — |
| Sambalpur (Mahanadi) | 205 | 09-03 · 290 | 1.41 | 42 | 6 / 2 / 2 | 2 of 2 |
| Cuttack (Mahanadi) | 18,835 | 09-30 · 19,587 | 1.04 | 1 | 1 / 3 / 1 | 0 of 1 |
| Talcher (Brahmani) | 3,482 | 09-03 · 5,320 | 1.53 | 17 | 11 / 9 / 9 | 2 of 3 |
| Anandapur (Baitarani) | 1,386 | 08-15 · 2,197 | 1.59 | 8 | 4 / 1 / 1 | 2 of 3 |
| Bhadrachalam (Godavari) | 30,060 | 08-02 · 34,513 | 1.15 | 4 | 9 / 3 / 3 | 1 of 2 |
| Rajahmundry (Godavari) | 34,434 | 08-02 · 36,812 | 1.07 | 3 | 9 / 10 / 9 | 1 of 2 |
| Vijayawada (Krishna) | 11,454 | 08-07 · 4,623 | 0.40 | 0 | 4 / 10 / 4 | — |
| Bharuch (Narmada) | 7,294 | 09-08 · 4,741 | 0.65 | 0 | 0 / 10 / 0 | — |
| Surat (Tapi) | 6,838 | 07-27 · 7,779 | 1.14 | 2 | 19 / 5 / 5 | 0 of 2 |
| Ahmedabad (Sabarmati) | 660 | 07-26 · 148 | 0.22 | 0 | 15 / 6 / 6 | — |
| Tiruchirappalli (Kaveri) | 1,689 | 10-27 · 1,412 | 0.84 | 0 | 3 / 1 / 1 | — |
| Aluva (Periyar) | 823 | 08-09 · 684 | 0.83 | 0 | 9 / 1 / 1 | — |
| Rupnagar (Sutlej) | 232 | 10-12 · 204 | 0.88 | 0 | 11 / 7 / 7 | — |
| Srinagar (Jhelum) | 616 | 07-23 · 380 | 0.62 | 0 | 1 / 1 / 1 | — |

High-flow spells with no look from either mission (11): Silchar 25-26 Jul, Sahibganj and Farakka 2-3 Oct,
Mathura 11 Jul, Cuttack 30 Sep, Talcher 3-7 Sep, Anandapur 29-31 Jul, Bhadrachalam 1-3 Aug, Rajahmundry 2-3 Aug,
Surat 27 Jul and 3 Aug.

## Where to use it

- IGARSS 2027 (board #106): the abstract's evidence for "combine NISAR + Sentinel-1, and warn before".
- Assam pitch (#5): one line, "across 31 Indian river towns in 2026, one satellite alone left a worst-case wait of
  19-23 days after the river peak; both together, 9 days".
- Interview (ICEYE-type): you measured revisit vs real river peaks from public archives, and you know its limits.
