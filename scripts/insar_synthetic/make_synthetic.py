#!/usr/bin/env python3
"""Synthetic NISAR GSLC pair + matching GUNW, in the real HDF5 layout, to test the InSAR tools.

Nothing here is real data. The scene: speckle amplitude, a random but shared scattering phase
(coherent), and a deformation bowl of known size between the two dates. The secondary GSLC grid is
shifted by whole pixels to test the grid offset. The GUNW holds the same signal at 20 m (wrapped)
and 80 m (unwrapped + a smooth "ionosphere" ramp, connected components, coherence).

    python3 make_synthetic.py OUT_DIR [--rows 4096 --cols 6144]

Layout follows ISCE3 GUNW_writer.py / the GSLC product (checked 2026-12-17):
/science/LSAR/GSLC/grids/frequencyA/{HH, xCoordinates, yCoordinates, ...}
/science/LSAR/GUNW/grids/frequencyA/{centerFrequency, unwrappedInterferogram/HH/..., wrappedInterferogram/HH/...}
"""
import argparse
import json
import os

import h5py
import numpy as np

EPSG = 32644  # UTM 44N (Gangotri's zone), synthetic coordinates
DX = 5.0
CENTER_FREQ = 1.257e9  # synthetic value for the test file only
WAVELENGTH = 299_792_458.0 / CENTER_FREQ
X0, Y0 = 300_000.0, 3_430_000.0  # outer upper-left corner of the reference grid


SCENE = {}  # set in main: full-resolution reference size in metres


def bowl(rows, cols, y0, x0, dx, cycles=3.0):
    """Deformation phase (radians, ref x conj(sec) convention) on pixel centres of a grid.
    The bowl is fixed in map coordinates, so every grid (5, 20, 80 m) sees the same signal."""
    yy = y0 - (np.arange(rows) + 0.5) * dx
    xx = x0 + (np.arange(cols) + 0.5) * dx
    h, w = SCENE["h"], SCENE["w"]
    cy = Y0 - h * 0.45
    cx = X0 + w * 0.55
    r2 = ((yy[:, None] - cy) ** 2 + (xx[None, :] - cx) ** 2) / (min(h, w) * 0.25) ** 2
    return (2 * np.pi * cycles * np.exp(-r2)).astype(np.float32)


def put_grid(g, rows, cols, x_ul, y_ul, dx):
    g.create_dataset("xCoordinates", data=x_ul + (np.arange(cols) + 0.5) * dx)
    g.create_dataset("yCoordinates", data=y_ul - (np.arange(rows) + 0.5) * dx)
    g.create_dataset("xCoordinateSpacing", data=dx)
    g.create_dataset("yCoordinateSpacing", data=-dx)
    p = g.create_dataset("projection", data=np.uint32(EPSG))
    p.attrs["epsg_code"] = np.int32(EPSG)


def gslc(path, rows, cols, x_ul, y_ul, rng_amp, scat, defo, noise, seed):
    rng = np.random.default_rng(seed)
    with h5py.File(path, "w") as f:
        g = f.create_group("science/LSAR/GSLC/grids/frequencyA")
        put_grid(g, rows, cols, x_ul, y_ul, DX)
        f.create_dataset("science/LSAR/identification/zeroDopplerStartTime", data=np.bytes_(os.path.basename(path).split("_")[11][:8] + "T000000"))
        ds = g.create_dataset("HH", shape=(rows, cols), dtype=np.complex64, chunks=(512, 512), compression="gzip", compression_opts=4, shuffle=True)
        for r0 in range(0, rows, 512):
            r1 = min(rows, r0 + 512)
            amp = rng_amp[r0:r1]
            ph = scat[r0:r1] + (defo[r0:r1] if defo is not None else 0)
            n = noise * (rng.standard_normal(amp.shape) + 1j * rng.standard_normal(amp.shape))
            ds[r0:r1] = (amp * np.exp(1j * ph) + n).astype(np.complex64)
        txt = "runconfig:\n  processing:\n    geocode:\n      flatten: True\n"
        f.create_dataset("science/LSAR/GSLC/metadata/processingInformation/parameters/runConfigurationContents", data=np.bytes_(txt))


def main():
    a = argparse.ArgumentParser()
    a.add_argument("out")
    a.add_argument("--rows", type=int, default=4096)
    a.add_argument("--cols", type=int, default=6144)
    args = a.parse_args()
    os.makedirs(args.out, exist_ok=True)
    rows, cols = args.rows, args.cols
    SCENE.update(h=rows * DX, w=cols * DX)
    rng = np.random.default_rng(7)
    # Shared scene on a padded canvas so the secondary can be shifted.
    pad = 32
    R, C = rows + 2 * pad, cols + 2 * pad
    amp = np.sqrt(rng.exponential(1.0, (R, C))).astype(np.float32)
    scat = rng.uniform(-np.pi, np.pi, (R, C)).astype(np.float32)
    defo_c = bowl(R, C, Y0 + pad * DX, X0 - pad * DX, DX)
    # reference grid = canvas[pad:pad+rows, pad:pad+cols]; secondary shifted by (+16 rows, -8 cols)
    sr, sc = 16, -8
    ref_name = "NISAR_L2_PR_GSLC_036_055_A_017_4005_DHDH_A_20261121T000451_20261121T000526_P05036_N_F_J_001_SYNTHETIC.h5"
    sec_name = "NISAR_L2_PR_GSLC_037_055_A_017_4005_DHDH_A_20261203T000452_20261203T000526_P05036_N_F_J_001_SYNTHETIC.h5"
    ref_sl = (slice(pad, pad + rows), slice(pad, pad + cols))
    sec_sl = (slice(pad + sr, pad + sr + rows), slice(pad + sc, pad + sc + cols))
    # ref x conj(sec) must have phase +defo: sec carries -defo.
    gslc(os.path.join(args.out, ref_name), rows, cols, X0, Y0, amp[ref_sl], scat[ref_sl], None, 0.15, 1)
    gslc(os.path.join(args.out, sec_name), rows, cols, X0 + sc * DX, Y0 - sr * DX, amp[sec_sl], scat[sec_sl], -defo_c[sec_sl], 0.15, 2)

    # GUNW: 20 m wrapped (4x4 of the reference grid), 80 m unwrapped (16x16).
    gname = "NISAR_L2_PR_GUNW_036_055_A_017_037_4000_SH_20261121T000451_20261121T000526_20261203T000452_20261203T000526_P05036_N_F_J_001_SYNTHETIC.h5"
    with h5py.File(os.path.join(args.out, gname), "w") as f:
        base = f.create_group("science/LSAR/GUNW/grids/frequencyA")
        base.create_dataset("centerFrequency", data=CENTER_FREQ)
        w = base.create_group("wrappedInterferogram/HH")
        r20, c20 = rows // 4, cols // 4
        put_grid(w, r20, c20, X0, Y0, 20.0)
        d20 = bowl(r20, c20, Y0, X0, 20.0)
        w.create_dataset("wrappedInterferogram", data=np.exp(1j * d20).astype(np.complex64), chunks=(256, 256), compression="gzip", shuffle=True)
        w.create_dataset("coherenceMagnitude", data=np.full((r20, c20), 0.9, np.float32), chunks=(256, 256), compression="gzip")
        w.create_dataset("validDataMask", data=np.full((r20, c20), 3, np.uint8))
        u = base.create_group("unwrappedInterferogram/HH")
        r80, c80 = rows // 16, cols // 16
        put_grid(u, r80, c80, X0, Y0, 80.0)
        d80 = bowl(r80, c80, Y0, X0, 80.0)
        iono = np.linspace(0, 1.5, c80, dtype=np.float32)[None, :].repeat(r80, 0)
        cc = np.ones((r80, c80), np.uint16)
        cc[: r80 // 8, : c80 // 8] = 0  # unreliable corner
        cc[-10:, -10:] = 2  # small island
        coh = np.full((r80, c80), 0.85, np.float32)
        coh[r80 // 2 : r80 // 2 + 6, :12] = 0.1  # a low-coherence strip
        uw = u.create_dataset("unwrappedPhase", data=(d80 + iono + 0.5).astype(np.float32), chunks=(128, 128), compression="gzip")
        uw.attrs["units"] = np.bytes_("radians")
        uw.attrs["description"] = np.bytes_("Unwrapped interferogram between HH layers (SYNTHETIC)")
        u.create_dataset("ionospherePhaseScreen", data=iono)
        u.create_dataset("ionospherePhaseScreenUncertainty", data=np.full((r80, c80), 0.05, np.float32))
        u.create_dataset("coherenceMagnitude", data=coh)
        u.create_dataset("connectedComponents", data=cc)
        u.create_dataset("validDataMask", data=np.full((r80, c80), 3, np.uint8))
    truth = {
        "wavelength_m": WAVELENGTH,
        "bowl_peak_rad": float(d80.max()),
        "bowl_peak_los_mm_toward": float(-d80.max() * WAVELENGTH * 1000 / (4 * np.pi)),
        "secondary_offset_px": {"rows": sr, "cols": sc},
        "files": [ref_name, sec_name, gname],
        "note": "SYNTHETIC test data, not NISAR observations.",
    }
    with open(os.path.join(args.out, "truth.json"), "w") as fh:
        json.dump(truth, fh, indent=2)
    print(json.dumps(truth, indent=2))


if __name__ == "__main__":
    main()
