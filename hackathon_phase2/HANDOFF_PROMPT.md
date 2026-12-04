# Prompt for Claude on Karnak's laptop (paste everything below the line)

---

We are in the InGARSS 2026 Phase II hackathon. The task is **forest-type classification with NISAR L2 GCOV**, Central Western Ghats. Code and results are **due 12:30 IST**; it is about 11:30 now. Work fast and do not start anything new beyond the steps below.

**Repo folder:** `hackathon_phase2/TEAM/`, pulled from the main branch.
- `README.md` has the full method and the results of Experiments 1 and 2.
- `scripts/forest_exp.py` is the whole workflow.
- `scripts/nisar_pol.py` is the NISAR HDF5 reader. It uses h5py, no GDAL.

**Experiments 1 and 2 are already done** on another PC: 12 runs, metrics in `outputs/metrics/`, maps in `outputs/maps/`. **Do not rerun them or change them.**

**Your job: finish Experiment 3 (S-band DP vs S-band CP).** The S-CP file is on this laptop:
`NISAR_S2_PR_GCOV_031_005_D_082_2500_CRNA_A_20260918T132738_20260918T132814_P00500_M_F_I_001.h5`

## Rules (from the organisers; keep them)
- **Fixed setup:**
  - Use only the four NISAR acquisitions; no DEM and no outside data.
  - Same grid, labels, chessboard, training pixels, test pixels and model as the other runs; no tuning.
  - Never use the dark (test) squares for training or for any choice.
- **Reporting:**
  - Lead with **macro-F1**, not overall accuracy.
  - Report the residual differences of Exp 3: 2 Sep ascending vs 18 Sep descending, 10 m vs 20 m source pixels, 16 days apart.
  - Use only numbers that the scripts write; never invent or round differently.
- **Wording:** say "agreement with the reference" or "accuracy on test squares". Write plainly.

## Steps
1. **Check Python and install packages.** Python 3.11–3.13 is best.
   `python -m pip install -r hackathon_phase2/TEAM/requirements.txt`
   Packages: numpy, scipy, h5py, rasterio, pyproj, matplotlib, scikit-learn.

2. **Make one data folder**, for example `D:\nisar` (call it DATA). It must hold:
   - the S-CP `.h5` file above, with its original name;
   - `organiser_ref\Forest_Type_20201.tif`, plus its `.tfw` and `.aux.xml`, from the organisers' reference package `InGARSS_2026_Phase_II_Forest_Reference_Data_Package.zip`. Unzip it into `DATA\organiser_ref\`.

   Then set the path, in PowerShell: `$env:NISAR_DATA = "D:\nisar"`. In cmd it is `set NISAR_DATA=D:\nisar`.

3. **Inventory of the CP file** (it goes into the README table, section 1). Run this from the DATA folder:
   `python <repo>\hackathon_phase2\TEAM\scripts\nisar_pol.py layers <S-CP .h5>`
   Note the covariance terms it lists, expected RHRH, RVRV and RHRV, and the pixel spacing.

4. **Stokes and m-χ, about 5–10 min.** Run this **from the DATA folder**, so the output lands in `DATA\pol_out\`:
   `python <repo>\hackathon_phase2\TEAM\scripts\nisar_pol.py cp <S-CP .h5>`
   - It prints a receive-phase check on calm water. Note the measured phase, the offset and whether it was removed; they are also in `cp_summary.json` in the new `pol_out\NISAR_S2_PR_GCOV_031_005_..._cp` folder.
   - If you run out of memory, close other programs and retry. Do not crop: the whole scene is needed.

5. **S-CP features on the common grid.** Run this from `hackathon_phase2\TEAM`:
   `python scripts\forest_exp.py prepare --scp-only`
   - This rebuilds the labels and the chessboard from the reference, using nearest neighbour, and writes the S-CP features.
   - The common pixel set is fixed in `outputs\features\common_valid.tif`.
   - **Check:** `python -c "import sys; sys.path.insert(0,'scripts'); import forest_exp as F; lab,p,t,e,v=F.base_masks(); print((e&v&(t==1)).sum())"` must print **434447**. If it does not, stop and report it.

6. **Runs (about 2–3 min each):**
   ```
   python scripts\forest_exp.py run --only S_CP_0918
   python scripts\forest_exp.py run --only S_CP_0918 --ctx 7
   python scripts\forest_exp.py summary
   python scripts\forest_exp.py bootstrap
   ```
   - `bootstrap` prints "S_CP_0918 minus S_DP_0902" for both versions, with 95 % intervals.
   - Check `missing_share_test` in `outputs\metrics\S_CP_0918_metrics.json`. It should be close to 0; if not, report it.

7. **Update `README.md`, using only numbers from the files.**
   - **Section 1:** fill the S-CP row: the terms in the file and the terms used (RHRH, RVRV, RHRV → Stokes g0–g3, m, m-χ, CPR).
   - **Section 4:**
     - add the rows `S_CP_0918 ctx7` and `S_CP_0918 pixel` to the results table: macro-F1 with CI from `bootstrap_macroF1.json`, weighted-F1, OA and kappa from `S_CP_0918*_metrics.json`;
     - add "Exp 3: S-CP − S-DP" to the paired-differences table.
   - **Section 5 (Experiment 3):** 3–5 plain sentences.
     - Is S-CP better, worse, or not different from S-DP? Not different if the interval crosses 0.
     - Which classes change most (per-class F1 from the metrics)?
     - The residual differences: ascending vs descending, 10 m vs 20 m, 16 days.
     - The CP phase-check result from step 4.
   - **Section 6:** delete the bullet that says the S-CP product was not available, and the sentence about the browser download.
   - **Top of the file:** set "Team:" to our team name and rename the `TEAM` folder to it.

8. **Zip and submit.** Zip the team folder **without** `outputs\features\`, then upload it through the organisers' submission link before 12:30. File names already say experiment, configuration and date.

If something fails and it is past 12:10, submit the folder as it is: Experiments 1 and 2 are complete, and the README already says Experiment 3 is pending.
