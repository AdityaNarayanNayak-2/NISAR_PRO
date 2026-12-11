# NISAR Pro for Assam: radar flood maps + early warning watch (free pilot proposal)

To: ASDMA / ASRSAC / NESAC (draft, not sent)
From: Aditya Narayan Nayak, NISAR Pro (Kundura, Odisha)
Status: DRAFT. Radar numbers from gateway runs run-3b10f48c and run-45b7940a (`scripts/assam_demo/`).

## Why I am writing

In July 2026 Upper Assam got one of the worst floods in years. Assam University report (Aug 2026) says rain in the
Naga hills on 19 July (Aboi, Mon district: 137 mm) came down the Dikhow, Disang, Jhanji and Dhansiri very fast, and
embankments broke in Jorhat on 20 July. The report says downstream districts got "little warning". ASDMA bulletins
(as summarised by others) show 7.05 lakh people affected on 25 July, with Sivasagar, Charaideo and Jorhat worst.

Assam already has FLEWS by NESAC since 2009, it gives 12-24 h warnings by revenue circle. We do not want to replace it.
We want to add two things FLEWS does not do today: a map of where water really is, through cloud, every few days,
and a single place that ties rain, river forecast and satellite passes together for a district.

## What NISAR Pro does (all working today, on one normal PC)

1. **Before the flood (watch).** For a box you draw (a district, a river reach) it shows the rain over the box and the
   river flow at the rivers you choose, from the GloFAS model, against that river's own 2-year and 5-year flood level.
   If the forecast crosses the level it sends an alert (Telegram, webhook, and CAP 1.2, the same format SACHET uses).
   It also tells which radar satellite will pass next and when.
2. **During and after (radar).** Every new NISAR (L-band) and Sentinel-1 (C-band) pass over the box is compared with
   the pass before, on its own, no button. Radar sees through cloud and at night. Output: flood extent in km² and
   acres, map, GeoTIFF/GeoJSON for QGIS, water depth estimate from the terrain, buildings inside the water.
3. **One pass = about 30 seconds** of processing on a 4-core PC, about 1 GB RAM.

## What we got for July 2026, Upper Assam (Jorhat, Sivasagar, Charaideo, Golaghat, Majuli)

We replayed the season up to 29 July with the Watch tool. Box 93.8–95.2 °E, 26.4–27.2 °N.

- **Clouds.** Sentinel-2 (optical) had 45 images over the box from 18 Jul to 6 Aug. The clearest was still 42.2 %
  cloud, half were more than 96.2 % cloud. Optical satellites could not see this flood.
- **Radar looks.** In the 40 days to 29 July, passes covering at least 90 % of the box:
  NISAR alone 6 looks (longest wait 9 days), Sentinel-1 alone 8 looks (longest wait 10 days),
  both together 13 different days (longest wait 5 days). Using both cuts the longest wait from 9-10 days to 5 days.
- **Rain and river.** Rain over the box peaked on 19 July (50.8 mm average of 16 points, 105.6 mm at the wettest point,
  ERA5). GloFAS river flow peaked on 20 July at the Dikhow near Sivasagar (917 m³/s) and Dhansiri near Golaghat
  (1,918 m³/s). Both only crossed their 2-year level, not the 5-year level. So a global river model alone would not
  have shouted for this flood. This is exactly why local gauge data is needed (see "what we need").
- **Radar flood extent.** Sentinel-1, 15 July → 27 July: 344.15 km² (85,042 acres) inside the box, 868.10 km²
  (214,513 acres) on the whole scene. Sentinel-1, 17 July → 29 July: 296.17 km² (73,184 acres) inside the box.
- **By district** (15 → 27 July, whole scene, pixel centre in district, geoBoundaries 2021): Hojai 176.35 km²,
  Golaghat 170.40, Karbi Anglong East 158.39, Sivasagar 137.43, Jorhat 112.61, Nagaon 57.21. All six are on ASDMA's
  25 July list of affected districts. But Charaideo, worst hit by people, shows only 2.24 km². Its floods were flash
  floods from the hills on 19-20 July; by 27 July (7 days later) most water was gone. A look on 22 July (NISAR track
  40 covered the whole box that day) would have been much closer to the peak. This is the main lesson: for flash
  floods even a 5-day gap is too long, so the pass right after the rain matters most.

- **Same check on 31 river towns across India (2026 monsoon, `scripts/pass_timing_study/`).** From the river's
  season peak (GloFAS) to the first radar look: one satellite alone, median 3-4 days, worst town 19-23 days;
  NISAR + Sentinel-1 together, median 2 days, worst 9 days. Floods that stayed high 6 days or more were always
  seen (8 of 8); 1-2 day floods only 5 of 13. NISAR had no product over any of the 31 towns from 28 Jul to 9 Aug
  2026. So: use every radar satellite, and for flash floods rely on the river warning, not on the map.

Water detected by radar, not confirmed on the ground. Radar does not see water under thick forest or between
tall buildings well, and a freshly flooded paddy field also looks like water.

## Honest limits

- GloFAS is a model on a 5 km grid, not a gauge. For flash floods from the Naga hills it was late and low in 2026.
- We have not trained our own AI forecast yet. Research (Google Flood Hub, Nature 2024; many Brahmaputra LSTM papers)
  shows learned models beat global models when they get real station data. We need that data from you.
- NISAR pairs need a free NASA Earthdata login to download. The NISAR pair 10 July → 22 July (track 40, frame 15)
  covers the whole box and is the same date Assam University mapped with one NISAR image; we can run it in the pilot.
- ALOS-2 (JAXA, L-band) is not in the free daily stream. ASDMA/NRSC already used Sentinel Asia emergency requests
  for ALOS-2 in 2020 and 2022. If such images come, NISAR Pro can be extended to read them.

## The pilot we propose (free, one monsoon)

1. You give one contact person and the districts to watch (we suggest Jorhat, Sivasagar, Charaideo, Golaghat, Majuli,
   Lakhimpur, Dhemaji).
2. We run NISAR Pro (on our PC or on your server, it is one installer) and send alerts to your Telegram group / SEOC.
3. After each pass you get a map and a table, in the same hour the data is available.
4. You share river gauge levels (WRD / CWC stations on the south-bank tributaries) and a few ground reports.
   With these we build and test a learned river forecast for these rivers and score our maps against the ground.
5. End of season: a short report of what worked and what did not, with numbers.

No cost for the pilot. All code is open (GitHub), so your team can run it without us.

Contact: [Aditya, email / phone]

## Sources

- Assam University, Silchar: "2026 Assam floods, a comprehensive situation report" (Aug 2026).
- ASDMA FLEWS page: https://asdma.gov.in/project_flood_warning.html
- Sentinel Asia ALOS-2 for Assam floods: https://sentinel-asia.org/EO/2020/article20200713IN.html , https://sentinel-asia.org/EO/2022/article20220615IN.html
- Google flood forecasting (Nature 2024): https://research.google/blog/using-ai-to-expand-global-access-to-reliable-flood-forecasts/
- GloFAS v4 via Open-Meteo Flood API; ERA5 via Open-Meteo archive; Sentinel-1/2 via Microsoft Planetary Computer;
  NISAR via NASA ASF.
