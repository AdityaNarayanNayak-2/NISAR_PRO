# README animations

| File | Made by |
|---|---|
| `Docs/media/nisar_pro_phase1_run.webp` | `demo_gateway.sh` (isolated gateway on 127.0.0.1:3100, fresh `results/`, symlinked scene folder, Watch off, no Earthdata token), then `record_phase1_run.py` (Playwright + Chrome, CDP screencast of the real dashboard), then `build_phase1_preview.py FRAMES OLD.webp OUT.webp RUN_SECONDS` (camera moves, step labels, then the older clip `nisar_pro_preview.webp`). |
| `Docs/media/nisar_pro_phase2_forest.webp` | `build_phase2_preview.py OUT.webp [LEAKMAPS]`: real radar, chessboard and leak-proof blocks, the RF and MLP maps from `leakcheck.py --save-maps`, numbers from the result JSONs. Never draws the organisers' reference map. |

The recording runs a real flood job (S-band 31 Aug -> 12 Sep 2026, full scene) in a separate results folder, so the
reference runs in `sar-gateway/results` are never touched. The path box is shown as `~/...` in the recording.
