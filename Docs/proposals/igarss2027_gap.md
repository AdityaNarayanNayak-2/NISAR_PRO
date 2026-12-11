# IGARSS 2027: what others presented in 2026, and where our paper can be above it

Checked 2026-12-09. Only titles were read (no full papers), so this is about topics, not quality.

## InGARSS 2026 (Hyderabad, 1-4 Dec 2026), programme book of 02-12-2026
Source: https://ingarss2026.co.in/assets/INGARSS-2026-PROGRAM-BOOK-02-12-2026.pdf (local copy ~/Downloads/ingarss2026_programbook/)

- Three oral sessions "Special Scientific Theme: NISAR" (NI0203D, NI0304C, NI0402D) plus NISAR posters.
  Topics: soil moisture (incl. Dharmendra Kumar Pandey, "Operational NISAR 100 m High Resolution Soil Moisture
  Product"), ecosystems products, glacier velocity, L+S InSAR deformation, built-up, wheat water content, NISAR L vs
  Sentinel-1 land-cover CNN, scene framing, mangroves, L+S biomass, S-band crops, S-band aquaculture, L+S internal
  waves, L/S-optical matching, despeckling.
- **No NISAR flood / surface-water mapping paper** in the titles.
- Flood papers are Sentinel-1/2 or EOS-04: deep learning segmentation (CMANet S1+S2, SwinDiffNet, EOS-04 DL),
  Kerala 2018 S1 Wishart change detection, flood susceptibility (ML/GEE), HEC-RAS, AlphaEarth embeddings (Nebraska).

## IGARSS 2026 (Washington DC, Aug 2026), accepted papers list (partly read)
- NISAR papers are mostly mission teams: cal/val soil moisture, RFI, image quality, forest disturbance, freeze-thaw,
  SWE, deformation, burn severity. No NISAR flood paper seen in the part that was read.
- SAR flood papers: VV+VH fusion, Ka-band (LJ02Flood), ML post-processing, SWOT + Sentinel-1.

## The gap
NISAR flood / water mapping with BOTH frequencies, compared with C-band on the same days, checked against
independent references, is not in either programme. That is our paper.

## What makes it above "case study" level (what reviewers reward)
1. Unique data: NISAR L + S acquired seconds apart, plus Sentinel-1 C on the same dates (Bihar 31 Aug / 12 Sep 2026).
2. Two independent references: Sentinel-2 NDWI (cloud-free, ~5 h gap) and NASA OPERA DSWx-S1 (state its C-band bias).
3. A finding with a physical reason, not just a score: global Otsu fails on L-band (48% vs DSWx; ~3x the water)
   because dry/dark L-band farmland makes the histogram non-bimodal; KI / tile-based thresholds recover it (79%).
   S-band and C-band are far less sensitive to the method.
4. NEW work needed (makes it a contribution, not a report):
   a. A simple pre-check that predicts when global thresholding will fail (histogram bimodality measure per band,
      e.g. Ashman's D or bimodality coefficient), tested on every band/date we have.
   b. A second flood: Assam July 2026 (NISAR L 10 -> 22 Jul + Sentinel-1 same week; S-band only if Bhoonidhi gives it).
   c. Per-land-cover breakdown of disagreement (cropland / built-up / vegetation) to back the physical reason.
5. Reproducible: open code, measured runtime/RAM (full scene pair ~25 s, ~1 GB) as one sentence, not the headline.

## Risks
- InGARSS hackathon overlap (L vs S vs fused on Bihar): check the hackathon terms; state that this extends it.
- S-band data rights for publication figures (ISRO / organisers).
- Mission teams at IGARSS will know NISAR better than us: keep every claim inside what the numbers show.
