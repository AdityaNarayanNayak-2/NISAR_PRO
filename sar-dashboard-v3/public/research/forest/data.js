// made by make_figures.py from the result JSONs; do not edit
window.PAPER = {
 "grid": {
  "width": 1861,
  "height": 2547,
  "pixel_m": 80,
  "valid_pixels": 3724161,
  "train_pixels": 36380,
  "test_pixels": 434447,
  "area_km2": 23834.630400000002,
  "area_acres": 5889666.0518684145,
  "square_km2": 25.0,
  "square_acres": 6177.6351814840955,
  "block_km2": 400.0,
  "block_acres": 98842.16290374553
 },
 "classes": [
  {
   "code": 5,
   "name": "West Coast tropical evergreen",
   "colour": "#00441b",
   "f1": 0.57,
   "test_pixels": 133764,
   "train_pixels": 3000
  },
  {
   "code": 14,
   "name": "West Coast semi-evergreen",
   "colour": "#238b45",
   "f1": 0.259,
   "test_pixels": 66032,
   "train_pixels": 3000
  },
  {
   "code": 16,
   "name": "Secondary evergreen Dipterocarp",
   "colour": "#74c476",
   "f1": 0.33,
   "test_pixels": 15966,
   "train_pixels": 3000
  },
  {
   "code": 29,
   "name": "Lateritic semi-evergreen",
   "colour": "#c7e9c0",
   "f1": 0.218,
   "test_pixels": 586,
   "train_pixels": 451
  },
  {
   "code": 33,
   "name": "Very moist teak",
   "colour": "#8c510a",
   "f1": 0.27,
   "test_pixels": 6008,
   "train_pixels": 3000
  },
  {
   "code": 34,
   "name": "Moist teak",
   "colour": "#bf812d",
   "f1": 0.2,
   "test_pixels": 16057,
   "train_pixels": 3000
  },
  {
   "code": 36,
   "name": "Southern moist mixed deciduous",
   "colour": "#dfc27d",
   "f1": 0.306,
   "test_pixels": 119178,
   "train_pixels": 3000
  },
  {
   "code": 37,
   "name": "Secondary moist mixed deciduous",
   "colour": "#f6e8c3",
   "f1": 0.274,
   "test_pixels": 28100,
   "train_pixels": 3000
  },
  {
   "code": 83,
   "name": "Dry teak",
   "colour": "#e31a1c",
   "f1": 0.354,
   "test_pixels": 8704,
   "train_pixels": 3000
  },
  {
   "code": 85,
   "name": "Southern dry mixed deciduous",
   "colour": "#fb9a99",
   "f1": 0.359,
   "test_pixels": 10063,
   "train_pixels": 3000
  },
  {
   "code": 90,
   "name": "Dry deciduous scrub",
   "colour": "#ff7f00",
   "f1": 0.091,
   "test_pixels": 1050,
   "train_pixels": 797
  },
  {
   "code": 93,
   "name": "Dry grassland",
   "colour": "#ffff99",
   "f1": 0.217,
   "test_pixels": 6758,
   "train_pixels": 3000
  },
  {
   "code": 126,
   "name": "Nilgiri subtropical hill",
   "colour": "#1f78b4",
   "f1": 0.205,
   "test_pixels": 19824,
   "train_pixels": 3000
  },
  {
   "code": 127,
   "name": "Sub-tropical hill savannah",
   "colour": "#a6cee3",
   "f1": 0.156,
   "test_pixels": 2357,
   "train_pixels": 2132
  }
 ],
 "channels": [
  {
   "key": "L_DP_0902",
   "label": "L-band HH+HV, 2 Sep",
   "macro_f1": 0.1524,
   "ci95": [
    0.1299,
    0.1668
   ]
  },
  {
   "key": "S_DP_0902",
   "label": "S-band HH+HV, 2 Sep",
   "macro_f1": 0.1566,
   "ci95": [
    0.1325,
    0.1717
   ]
  },
  {
   "key": "LS_DP_0902",
   "label": "L + S, 2 Sep",
   "macro_f1": 0.2722,
   "ci95": [
    0.2289,
    0.294
   ]
  },
  {
   "key": "L_DPfromFP_0918",
   "label": "L-band HH+HV from full-pol, 18 Sep",
   "macro_f1": 0.1629,
   "ci95": [
    0.1362,
    0.1801
   ]
  },
  {
   "key": "L_FP_0918",
   "label": "L-band full-pol, 18 Sep",
   "macro_f1": 0.2444,
   "ci95": [
    0.205,
    0.266
   ]
  }
 ],
 "matrix": [
  {
   "key": "rf",
   "label": "Random forest, 7\u00d77 window (hackathon)",
   "macro_f1": 0.2722,
   "ci95": [
    0.2289,
    0.294
   ]
  },
  {
   "key": "tsqda",
   "label": "Tangent-space QDA (covariance matrix)",
   "macro_f1": 0.2006,
   "ci95": [
    0.1688,
    0.221
   ]
  },
  {
   "key": "wishart",
   "label": "Wishart classifier (covariance matrix)",
   "macro_f1": 0.1644,
   "ci95": [
    0.1364,
    0.1809
   ]
  },
  {
   "key": "bw",
   "label": "Bures-Wasserstein nearest centre",
   "macro_f1": 0.1584,
   "ci95": [
    0.1324,
    0.1739
   ]
  },
  {
   "key": "gemini",
   "label": "Geometric median + MRF pipeline",
   "macro_f1": 0.1329,
   "ci95": [
    0.1113,
    0.1485
   ]
  }
 ],
 "rf_pixel_vs_ctx": {
  "LS_DP_0902": {
   "ci95": [
    0.0838,
    0.1063
   ],
   "macro_f1": 0.0969
  },
  "LS_DP_0902_ctx7": {
   "ci95": [
    0.2289,
    0.294
   ],
   "macro_f1": 0.2722
  },
  "L_DP_0902": {
   "ci95": [
    0.0599,
    0.0712
   ],
   "macro_f1": 0.0667
  },
  "L_DP_0902_ctx7": {
   "ci95": [
    0.1299,
    0.1668
   ],
   "macro_f1": 0.1524
  },
  "L_DPfromFP_0918": {
   "ci95": [
    0.0642,
    0.0783
   ],
   "macro_f1": 0.0723
  },
  "L_DPfromFP_0918_ctx7": {
   "ci95": [
    0.1362,
    0.1801
   ],
   "macro_f1": 0.1629
  },
  "L_FP4pow_0918": {
   "ci95": [
    0.072,
    0.0891
   ],
   "macro_f1": 0.0819
  },
  "L_FP4pow_0918_ctx7": {
   "ci95": [
    0.176,
    0.2291
   ],
   "macro_f1": 0.2098
  },
  "L_FP_0918": {
   "ci95": [
    0.0791,
    0.0996
   ],
   "macro_f1": 0.091
  },
  "L_FP_0918_ctx7": {
   "ci95": [
    0.205,
    0.266
   ],
   "macro_f1": 0.2444
  },
  "S_DP_0902": {
   "ci95": [
    0.0608,
    0.0733
   ],
   "macro_f1": 0.0684
  },
  "S_DP_0902_ctx7": {
   "ci95": [
    0.1325,
    0.1717
   ],
   "macro_f1": 0.1566
  }
 },
 "cov_runs": {
  "LS_DP_0902.bw_box7": {
   "ci95": [
    0.1324,
    0.1739
   ],
   "macro_f1": 0.1584
  },
  "LS_DP_0902.bw_px": {
   "ci95": [
    0.0646,
    0.0791
   ],
   "macro_f1": 0.0729
  },
  "LS_DP_0902.bwgauss_box7": {
   "ci95": [
    0.1175,
    0.1525
   ],
   "macro_f1": 0.138
  },
  "LS_DP_0902.bwgauss_gm5": {
   "ci95": [
    0.1088,
    0.1441
   ],
   "macro_f1": 0.1293
  },
  "LS_DP_0902.bwgauss_gm5_mrf": {
   "ci95": [
    0.1113,
    0.1485
   ],
   "macro_f1": 0.1329
  },
  "LS_DP_0902.bwgauss_px": {
   "ci95": [
    0.0406,
    0.0562
   ],
   "macro_f1": 0.0491
  },
  "LS_DP_0902.tsqda_box7": {
   "ci95": [
    0.1688,
    0.221
   ],
   "macro_f1": 0.2006
  },
  "LS_DP_0902.tsqda_px": {
   "ci95": [
    0.0661,
    0.0865
   ],
   "macro_f1": 0.0779
  },
  "LS_DP_0902.wishart_box7": {
   "ci95": [
    0.1364,
    0.1809
   ],
   "macro_f1": 0.1644
  },
  "LS_DP_0902.wishart_box7_mrf": {
   "ci95": [
    0.1374,
    0.1857
   ],
   "macro_f1": 0.1677
  },
  "LS_DP_0902.wishart_px": {
   "ci95": [
    0.0724,
    0.0899
   ],
   "macro_f1": 0.0829
  },
  "L_DP_0902.bw_box7": {
   "ci95": [
    0.0708,
    0.0927
   ],
   "macro_f1": 0.0826
  },
  "L_DP_0902.bw_px": {
   "ci95": [
    0.0443,
    0.0548
   ],
   "macro_f1": 0.0498
  },
  "L_DP_0902.bwgauss_box7": {
   "ci95": [
    0.0752,
    0.0991
   ],
   "macro_f1": 0.0891
  },
  "L_DP_0902.bwgauss_gm5": {
   "ci95": [
    0.0643,
    0.0847
   ],
   "macro_f1": 0.076
  },
  "L_DP_0902.bwgauss_gm5_mrf": {
   "ci95": [
    0.0643,
    0.0847
   ],
   "macro_f1": 0.076
  },
  "L_DP_0902.bwgauss_px": {
   "ci95": [
    0.0363,
    0.0486
   ],
   "macro_f1": 0.0432
  },
  "L_DP_0902.tsqda_box7": {
   "ci95": [
    0.0687,
    0.0951
   ],
   "macro_f1": 0.0843
  },
  "L_DP_0902.tsqda_px": {
   "ci95": [
    0.0365,
    0.0508
   ],
   "macro_f1": 0.0445
  },
  "L_DP_0902.wishart_box7": {
   "ci95": [
    0.074,
    0.0955
   ],
   "macro_f1": 0.0858
  },
  "L_DP_0902.wishart_box7_mrf": {
   "ci95": [
    0.0713,
    0.0928
   ],
   "macro_f1": 0.083
  },
  "L_DP_0902.wishart_px": {
   "ci95": [
    0.0468,
    0.0589
   ],
   "macro_f1": 0.0534
  },
  "L_DPfromFP_0918.bw_box7": {
   "ci95": [
    0.0838,
    0.1108
   ],
   "macro_f1": 0.0988
  },
  "L_DPfromFP_0918.bw_px": {
   "ci95": [
    0.0533,
    0.0662
   ],
   "macro_f1": 0.0603
  },
  "L_DPfromFP_0918.bwgauss_box7": {
   "ci95": [
    0.0664,
    0.1011
   ],
   "macro_f1": 0.0863
  },
  "L_DPfromFP_0918.bwgauss_gm5": {
   "ci95": [
    0.07,
    0.1035
   ],
   "macro_f1": 0.0893
  },
  "L_DPfromFP_0918.bwgauss_gm5_mrf": {
   "ci95": [
    0.07,
    0.1035
   ],
   "macro_f1": 0.0893
  },
  "L_DPfromFP_0918.bwgauss_px": {
   "ci95": [
    0.0395,
    0.059
   ],
   "macro_f1": 0.05
  },
  "L_DPfromFP_0918.tsqda_box7": {
   "ci95": [
    0.1005,
    0.1363
   ],
   "macro_f1": 0.1213
  },
  "L_DPfromFP_0918.tsqda_px": {
   "ci95": [
    0.044,
    0.0615
   ],
   "macro_f1": 0.0538
  },
  "L_DPfromFP_0918.wishart_box7": {
   "ci95": [
    0.0871,
    0.1161
   ],
   "macro_f1": 0.1032
  },
  "L_DPfromFP_0918.wishart_box7_mrf": {
   "ci95": [
    0.0878,
    0.1182
   ],
   "macro_f1": 0.1043
  },
  "L_DPfromFP_0918.wishart_px": {
   "ci95": [
    0.0562,
    0.0711
   ],
   "macro_f1": 0.0642
  },
  "L_FP_0918.bw_box7": {
   "ci95": [
    0.1196,
    0.1546
   ],
   "macro_f1": 0.1401
  },
  "L_FP_0918.bw_px": {
   "ci95": [
    0.0649,
    0.0825
   ],
   "macro_f1": 0.0752
  },
  "L_FP_0918.bwgauss_box7": {
   "ci95": [
    0.0753,
    0.1105
   ],
   "macro_f1": 0.0961
  },
  "L_FP_0918.bwgauss_gm5": {
   "ci95": [
    0.0758,
    0.1103
   ],
   "macro_f1": 0.0964
  },
  "L_FP_0918.bwgauss_gm5_mrf": {
   "ci95": [
    0.0758,
    0.1103
   ],
   "macro_f1": 0.0964
  },
  "L_FP_0918.bwgauss_px": {
   "ci95": [
    0.0407,
    0.0621
   ],
   "macro_f1": 0.0525
  },
  "L_FP_0918.tsqda_box7": {
   "ci95": [
    0.1404,
    0.1911
   ],
   "macro_f1": 0.1712
  },
  "L_FP_0918.tsqda_px": {
   "ci95": [
    0.0544,
    0.0768
   ],
   "macro_f1": 0.0673
  },
  "L_FP_0918.wishart_box7": {
   "ci95": [
    0.1146,
    0.1539
   ],
   "macro_f1": 0.1378
  },
  "L_FP_0918.wishart_box7_mrf": {
   "ci95": [
    0.115,
    0.1556
   ],
   "macro_f1": 0.1389
  },
  "L_FP_0918.wishart_px": {
   "ci95": [
    0.0662,
    0.0866
   ],
   "macro_f1": 0.0775
  },
  "RF.LS_DP_0902": {
   "ci95": [
    0.0838,
    0.1063
   ],
   "macro_f1": 0.0969
  },
  "RF.LS_DP_0902_ctx7": {
   "ci95": [
    0.2289,
    0.294
   ],
   "macro_f1": 0.2722
  },
  "RF.L_DP_0902": {
   "ci95": [
    0.0599,
    0.0712
   ],
   "macro_f1": 0.0667
  },
  "RF.L_DP_0902_ctx7": {
   "ci95": [
    0.1299,
    0.1668
   ],
   "macro_f1": 0.1524
  },
  "RF.L_DPfromFP_0918": {
   "ci95": [
    0.0642,
    0.0783
   ],
   "macro_f1": 0.0723
  },
  "RF.L_DPfromFP_0918_ctx7": {
   "ci95": [
    0.1362,
    0.1801
   ],
   "macro_f1": 0.1629
  },
  "RF.L_FP4pow_0918": {
   "ci95": [
    0.072,
    0.0891
   ],
   "macro_f1": 0.0819
  },
  "RF.L_FP4pow_0918_ctx7": {
   "ci95": [
    0.176,
    0.2291
   ],
   "macro_f1": 0.2098
  },
  "RF.L_FP_0918": {
   "ci95": [
    0.0791,
    0.0996
   ],
   "macro_f1": 0.091
  },
  "RF.L_FP_0918_ctx7": {
   "ci95": [
    0.205,
    0.266
   ],
   "macro_f1": 0.2444
  },
  "RF.S_DP_0902": {
   "ci95": [
    0.0608,
    0.0733
   ],
   "macro_f1": 0.0684
  },
  "RF.S_DP_0902_ctx7": {
   "ci95": [
    0.1325,
    0.1717
   ],
   "macro_f1": 0.1566
  },
  "S_DP_0902.bw_box7": {
   "ci95": [
    0.1012,
    0.1329
   ],
   "macro_f1": 0.1203
  },
  "S_DP_0902.bw_px": {
   "ci95": [
    0.0468,
    0.0575
   ],
   "macro_f1": 0.0531
  },
  "S_DP_0902.bwgauss_box7": {
   "ci95": [
    0.0745,
    0.105
   ],
   "macro_f1": 0.0921
  },
  "S_DP_0902.bwgauss_gm5": {
   "ci95": [
    0.0737,
    0.1021
   ],
   "macro_f1": 0.0902
  },
  "S_DP_0902.bwgauss_gm5_mrf": {
   "ci95": [
    0.0737,
    0.1021
   ],
   "macro_f1": 0.0902
  },
  "S_DP_0902.bwgauss_px": {
   "ci95": [
    0.0256,
    0.0394
   ],
   "macro_f1": 0.0333
  },
  "S_DP_0902.tsqda_box7": {
   "ci95": [
    0.1207,
    0.1647
   ],
   "macro_f1": 0.1479
  },
  "S_DP_0902.tsqda_px": {
   "ci95": [
    0.0404,
    0.0546
   ],
   "macro_f1": 0.0485
  },
  "S_DP_0902.wishart_box7": {
   "ci95": [
    0.1025,
    0.1366
   ],
   "macro_f1": 0.1228
  },
  "S_DP_0902.wishart_box7_mrf": {
   "ci95": [
    0.1025,
    0.1407
   ],
   "macro_f1": 0.1251
  },
  "S_DP_0902.wishart_px": {
   "ci95": [
    0.0456,
    0.0576
   ],
   "macro_f1": 0.0529
  }
 },
 "cov_tally": {
  "all": 55,
  "rf_better": 54,
  "tie": 1,
  "rf_worse": 0,
  "no_tsqda": 45,
  "no_tsqda_rf_better": 45
 },
 "cov_diff": {
  "LS_DP_0902.tsqda_box7 minus RF.LS_DP_0902_ctx7": {
   "ci95": [
    -0.085,
    -0.0477
   ],
   "delta_macro_f1": -0.0715,
   "share_of_replicates_above_0": 0.0
  },
  "LS_DP_0902.tsqda_px minus RF.LS_DP_0902": {
   "ci95": [
    -0.0239,
    -0.0138
   ],
   "delta_macro_f1": -0.019,
   "share_of_replicates_above_0": 0.0
  },
  "L_DP_0902.tsqda_box7 minus RF.L_DP_0902_ctx7": {
   "ci95": [
    -0.0779,
    -0.0541
   ],
   "delta_macro_f1": -0.0681,
   "share_of_replicates_above_0": 0.0
  },
  "L_DP_0902.tsqda_px minus RF.L_DP_0902": {
   "ci95": [
    -0.0256,
    -0.0187
   ],
   "delta_macro_f1": -0.0222,
   "share_of_replicates_above_0": 0.0
  },
  "L_DPfromFP_0918.tsqda_box7 minus RF.L_DPfromFP_0918_ctx7": {
   "ci95": [
    -0.0536,
    -0.0273
   ],
   "delta_macro_f1": -0.0416,
   "share_of_replicates_above_0": 0.0
  },
  "L_DPfromFP_0918.tsqda_px minus RF.L_DPfromFP_0918": {
   "ci95": [
    -0.022,
    -0.0147
   ],
   "delta_macro_f1": -0.0185,
   "share_of_replicates_above_0": 0.0
  },
  "L_FP_0918.tsqda_box7 minus RF.L_FP_0918_ctx7": {
   "ci95": [
    -0.0852,
    -0.0554
   ],
   "delta_macro_f1": -0.0733,
   "share_of_replicates_above_0": 0.0
  },
  "L_FP_0918.tsqda_px minus RF.L_FP_0918": {
   "ci95": [
    -0.0281,
    -0.0198
   ],
   "delta_macro_f1": -0.0237,
   "share_of_replicates_above_0": 0.0
  },
  "S_DP_0902.tsqda_box7 minus RF.S_DP_0902_ctx7": {
   "ci95": [
    -0.0265,
    0.0095
   ],
   "delta_macro_f1": -0.0087,
   "share_of_replicates_above_0": 0.205
  },
  "S_DP_0902.tsqda_px minus RF.S_DP_0902": {
   "ci95": [
    -0.0241,
    -0.0156
   ],
   "delta_macro_f1": -0.0199,
   "share_of_replicates_above_0": 0.0
  }
 },
 "cv_raw": {
  "rf_ctx7h": 0.2089,
  "hgb_ctx7h": 0.2109,
  "et_ctx7h": 0.2084,
  "rf_px_ctx7": 0.2069,
  "rf_ms3": 0.253,
  "rf_ms4": 0.2849,
  "rf_ms5": 0.3092,
  "hgb_ms5": 0.3184,
  "et_ms5": 0.312,
  "rf_ms5coh": 0.3242,
  "hgb_ms5coh": 0.321,
  "rf_ms5all": 0.3233,
  "hgb_ms5all": 0.3257,
  "et_ms5all": 0.3248,
  "rf_ms5mean": 0.2635,
  "lda_ms5all": 0.2844,
  "logreg_ms5all": 0.2852,
  "mlp_ms5all": 0.3358,
  "hgb_ms5all_big": 0.3306,
  "rf_ms5all_600": 0.3235,
  "fcn": 0.2066,
  "svm_ms5all": 0.2973,
  "mlp_big": 0.3441,
  "mlp_deep": 0.3416,
  "mlp_reg": 0.3484,
  "mlp_ens5": 0.3588,
  "qda_ms5all": 0.1593
 },
 "n_methods": 27,
 "n_features": 80,
 "tool_macro_f1": 0.259,
 "chess_test": {
  "rf": 0.2722,
  "mlp_big": 0.4976,
  "selected": 0.5498,
  "selected_strict": 0.5275
 },
 "selection": {
  "probs": "mlp_big",
  "post": "gauss12",
  "strict_validation": 0.3772,
  "normal_validation": 0.396
 },
 "leak": {
  "0": {
   "rf_ctx7h__raw": {
    "macro_f1": 0.1992,
    "ci95": [
     0.1509,
     0.218
    ],
    "minus_rf_raw": 0.0,
    "minus_rf_raw_ci95": [
     0.0,
     0.0
    ]
   },
   "rf_ctx7h__gauss12_strict": {
    "macro_f1": 0.2223,
    "ci95": [
     0.1629,
     0.2402
    ],
    "minus_rf_raw": 0.0231,
    "minus_rf_raw_ci95": [
     -0.0095,
     0.0466
    ]
   },
   "rf_ms5all__raw": {
    "macro_f1": 0.2064,
    "ci95": [
     0.1652,
     0.2295
    ],
    "minus_rf_raw": 0.0072,
    "minus_rf_raw_ci95": [
     -0.0193,
     0.0467
    ]
   },
   "rf_ms5all__gauss12_strict": {
    "macro_f1": 0.2275,
    "ci95": [
     0.1637,
     0.2523
    ],
    "minus_rf_raw": 0.0283,
    "minus_rf_raw_ci95": [
     -0.0205,
     0.0725
    ]
   },
   "mlp_big__raw": {
    "macro_f1": 0.2557,
    "ci95": [
     0.1813,
     0.2751
    ],
    "minus_rf_raw": 0.0565,
    "minus_rf_raw_ci95": [
     0.0172,
     0.0794
    ]
   },
   "mlp_big__gauss12_strict": {
    "macro_f1": 0.2277,
    "ci95": [
     0.1702,
     0.2525
    ],
    "minus_rf_raw": 0.0285,
    "minus_rf_raw_ci95": [
     -0.0112,
     0.0705
    ]
   },
   "mlp_ens5__raw": {
    "macro_f1": 0.2718,
    "ci95": [
     0.1926,
     0.2974
    ],
    "minus_rf_raw": 0.0725,
    "minus_rf_raw_ci95": [
     0.0292,
     0.1013
    ]
   },
   "mlp_ens5__gauss12_strict": {
    "macro_f1": 0.2606,
    "ci95": [
     0.1766,
     0.2879
    ],
    "minus_rf_raw": 0.0613,
    "minus_rf_raw_ci95": [
     0.0082,
     0.1004
    ]
   },
   "mlp_reg__raw": {
    "macro_f1": 0.2658,
    "ci95": [
     0.1817,
     0.2884
    ],
    "minus_rf_raw": 0.0666,
    "minus_rf_raw_ci95": [
     0.0208,
     0.0892
    ]
   },
   "mlp_reg__gauss12_strict": {
    "macro_f1": 0.2623,
    "ci95": [
     0.176,
     0.2876
    ],
    "minus_rf_raw": 0.0631,
    "minus_rf_raw_ci95": [
     0.0094,
     0.099
    ]
   }
  },
  "2": {
   "rf_ctx7h__raw": {
    "macro_f1": 0.1744,
    "ci95": [
     0.1258,
     0.189
    ],
    "minus_rf_raw": 0.0,
    "minus_rf_raw_ci95": [
     0.0,
     0.0
    ]
   },
   "rf_ctx7h__gauss12_strict": {
    "macro_f1": 0.2223,
    "ci95": [
     0.138,
     0.2431
    ],
    "minus_rf_raw": 0.0479,
    "minus_rf_raw_ci95": [
     0.0041,
     0.0646
    ]
   },
   "rf_ms5all__raw": {
    "macro_f1": 0.195,
    "ci95": [
     0.1504,
     0.1997
    ],
    "minus_rf_raw": 0.0206,
    "minus_rf_raw_ci95": [
     -0.0078,
     0.0395
    ]
   },
   "rf_ms5all__gauss12_strict": {
    "macro_f1": 0.1854,
    "ci95": [
     0.138,
     0.1906
    ],
    "minus_rf_raw": 0.011,
    "minus_rf_raw_ci95": [
     -0.0206,
     0.0302
    ]
   },
   "mlp_big__raw": {
    "macro_f1": 0.2236,
    "ci95": [
     0.1649,
     0.2347
    ],
    "minus_rf_raw": 0.0492,
    "minus_rf_raw_ci95": [
     0.0176,
     0.0645
    ]
   },
   "mlp_big__gauss12_strict": {
    "macro_f1": 0.2075,
    "ci95": [
     0.1482,
     0.2228
    ],
    "minus_rf_raw": 0.0332,
    "minus_rf_raw_ci95": [
     -0.0045,
     0.0575
    ]
   },
   "mlp_ens5__raw": {
    "macro_f1": 0.2308,
    "ci95": [
     0.1689,
     0.24
    ],
    "minus_rf_raw": 0.0565,
    "minus_rf_raw_ci95": [
     0.0202,
     0.0703
    ]
   },
   "mlp_ens5__gauss12_strict": {
    "macro_f1": 0.216,
    "ci95": [
     0.1558,
     0.231
    ],
    "minus_rf_raw": 0.0416,
    "minus_rf_raw_ci95": [
     0.0016,
     0.0662
    ]
   },
   "mlp_reg__raw": {
    "macro_f1": 0.2226,
    "ci95": [
     0.1621,
     0.2337
    ],
    "minus_rf_raw": 0.0482,
    "minus_rf_raw_ci95": [
     0.0151,
     0.0654
    ]
   },
   "mlp_reg__gauss12_strict": {
    "macro_f1": 0.2088,
    "ci95": [
     0.147,
     0.2246
    ],
    "minus_rf_raw": 0.0344,
    "minus_rf_raw_ci95": [
     -0.0042,
     0.0581
    ]
   }
  }
 },
 "leak_meta": {
  "0": {
   "train_pixels": 28981,
   "test_pixels": 461014,
   "test_blocks": 28
  },
  "2": {
   "train_pixels": 33942,
   "test_pixels": 444474,
   "test_blocks": 26
  }
 },
 "mapcrop": {
  "pixels_scored": 39312,
  "rf_same": 0.2597171347171347,
  "mlp_same": 0.36212861212861214
 }
};
