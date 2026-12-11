# Make terrain the signal, then bound separability

**Recommended paper.** Model each forest type as a *curve* of covariance matrices on the Hermitian-positive-definite manifold, indexed by local incidence angle and azimuth slope. Call these terrain-conditioned Riemannian class models (TC-RCM). Fuse L-band, S-band dual-pol and S-band compact-pol in one tangent space. Pair the classifier with a Bhattacharyya separability atlas that states which of the 14 Indian forest-type distinctions NISAR can physically resolve, and under which configuration.

**Why this pairing.** It addresses the failure the user diagnosed: one class mean cannot fit across slopes. The notes found published *scalar*, per-class incidence-angle normalisation and published SPD geodesic regression, but no paper that makes a PolSAR class covariance an explicit function of terrain. They also found no fine-grained (more than 10 types) classical PolSAR forest-type classifier, no NISAR forest-type paper, and no L+S study over Indian forest types. Separately, the bare application (spaceborne NISAR L+S, 14 Indian types, classical statistics) is probably first, but only for a short time. S-band products became routine only in July 2026, and concurrent work is likely.

**How strong the novelty claim is.** "Novel" here means "no prior work found in our search". That search was about 20–25 queries per topic through a general search engine, without direct Google Scholar or IEEE Xplore API access. Several publishers blocked full-text retrieval.

**What to expect.** Do not assume the classical model will beat the user's random forest (RF, macro-F1 0.272). The publishable story is a physically interpretable model that clearly beats Wishart and a mixture with the same number of parameters, plus a quantitative ceiling on what NISAR can resolve. The macro-F1 numbers that support it need block-bootstrap error bars.

## The map: classical tools are mature, Indian forest typing with NISAR is empty

The classical PolSAR toolbox is old and well tested:
- Wishart maximum likelihood (ML) and H/A/α-Wishart;
- Freeman-Durden, Yamaguchi and van Zyl decompositions;
- compact-pol m-χ/m-δ;
- K, G⁰ and Kummer-U texture models;
- Riemannian distances and means.

Published *forest-type* work has three consistent features. It uses few, structurally contrasting classes. It increasingly feeds decomposition features into RF or SVM rather than pure statistical classifiers. It reports overall accuracy (OA), which hides minority-class failure.

The closest analogue to the user's problem is a nine-class Amazon successional study with ALOS-2 quad-pol. It reached **OA 76.9–83.3% with Yamaguchi features plus RF**, yet advanced secondary forest had a **producer's accuracy of 17.8%** because it was confused with primary forest ([Wiederkehr et al. 2020](https://www.mdpi.com/2072-4292/12/21/3512)). An ESA PolSAR book chapter says outright that forest category identification is "significantly more complex" than forest/non-forest mapping. It says conventional parameters saturate or correlate with factors unrelated to species, and that classification "is perturbed by topography and acquisition geometry" ([Papathanassiou et al. 2021](https://research.chalmers.se/publication/523338/file/523338_Fulltext.pdf)).

Compact-pol and dual-pol lose only about **3–10 OA points relative to quad-pol** for land cover ([Omari et al. 2020](https://www.mdpi.com/2072-4292/12/12/1941)). This suggests that NISAR's dual/compact restriction over India is not the main bottleneck; within-class variability is.

India-specific SAR forest work centres on biomass, phenology and change, not type:
- EOS-04 C-band phenology over teak-dominated dry deciduous forest in Betul ([Singhal et al. 2024](https://link.springer.com/article/10.1007/s12524-023-01790-1)).
- The only L+S classification found used the ISRO-SAC airborne precursor (LS-ASAR). That study classified four coarse classes over Santa Barbara, California, with SVM, reaching **OA 93.35% when L and S features were combined** ([Verma et al. 2023](https://doaj.org/article/fc9b94dfacbc4bbd89af74921df8e072)).

The label source matters. India's national vegetation-type map was produced by visual interpretation of seasonal LISS-III imagery, guided by Champion & Seth climate and elevation envelopes. It has **about 90% pixel-level accuracy (about 96% with a 600 m buffer)** ([Roy et al. 2015](https://ris.utwente.nl/ws/files/276818546/New_vegetation_type_map_of_India_prepared_using_satellite_remote_sensing_comparison_with_global_vegetation_maps_and_utilities.pdf)).

NISAR launched on 30 July 2025. ISRO announced operational S-band products from **Cycle 25 (8 July 2026)** on 24 July 2026 ([ISRO](https://www.isro.gov.in/NISARS_Band_SAR_Data_Products_Release.html)). Forest type is not a NISAR mission product or requirement, and S-band has no formal science requirements ([NISAR Handbook](https://assets.science.nasa.gov/content/dam/science/missions/nisar/nisar-jpl/pdf/NISAR_FINAL_9-6-19.pdf)). No peer-reviewed NISAR forest-type classification was found. The search did, however, surface items that could not be read and that are the most likely sources of concurrent work:
- an IEEE paper on S-band initial results ([IEEE 11677604](https://ieeexplore.ieee.org/abstract/document/11677604/));
- the PolInSAR & Biomass 2026 proceedings ([ResearchGate](https://www.researchgate.net/publication/400449406_PolInSAR_Biomass_2026_Conference_Proceedings));
- a FRINGE 2026 abstract ([ESA](https://fringe2026.esa.int/iframe-agenda/files/ID_218.pdf));
- an IIRS post, seen by title only, called "Seeing Through Forests: How NISAR Reveals What Lies Beneath" ([IIRS](https://science.iirs.gov.in/nisar-beginning-of-a-new-era-of-spaceborne-dual-multi-frequency-sar-missions/)).

Riemannian HPD methods are mature for full-pol benchmarks, but they have been tested on crops and cities (Flevoland, San Francisco), not forest types. Examples are AIRM nearest-regularised subspace ([Shi & Jin](https://arxiv.org/pdf/2201.00337)) and geometry-aware dictionary learning ([Zhang et al. 2021](https://www.mdpi.com/2072-4292/13/6/1218)). The general theory of Riemannian Gaussian mixtures with EM exists ([Said et al.](https://arxiv.org/abs/1507.01760v2)). Multi-frequency classification on the SPD manifold has also been published ([Yang et al. 2015](https://www.mdpi.com/2072-4292/7/7/8469)), so "multi-frequency + Riemannian" alone is **not** new.

Segment-level classification by minimum stochastic distance between Wishart models is published. It beat per-pixel Wishart on SIR-C L-band ([Silva, Frery et al.](https://arxiv.org/html/1303.2108)) and was applied to ALOS-PALSAR Tapajós land cover ([Negri et al.](https://arxiv.org/pdf/1805.07438)).

On terrain, gamma-nought radiometric terrain flattening raised Austrian Sentinel-1 forest-type OA **from 78% to 82%, with gains of up to 20 points in mountains**. Accuracy still varied with aspect afterwards, and was worst on slopes facing the sensor ([Dostálová et al. 2022](https://repositum.tuwien.at/bitstream/20.500.12708/80333/1/Dostalova%20Alena%20-%202022%20-%20The%20effects%20of%20radiometric%20terrain%20flattening%20on...pdf)). Two studies modelled the leftover land-cover-specific incidence-angle dependence as a scalar linear slope per pixel or per class, but used it only to *normalise* the data:
- [Navacchi et al. 2025](https://mdpi.com/2072-4292/17/3/361);
- [Widhalm et al. 2018](https://www.mdpi.com/2072-4292/10/4/551), with 56 classes, spruce about −0.08 dB/° and bare surfaces about −0.3 dB/°.

One Wishart study found that stacking two incidence angles beat either alone: **72.6% vs 67.2% and 65.4%** ([Ranjbar et al. 2013](https://isprs-archives.copernicus.org/articles/XL-1-W3/341/2013/)). Treating angle as information rather than nuisance is therefore empirically supported.

## Why 1 dB and one mean per class sink Wishart

The user's numbers follow a coherent pattern. Wishart (0.164), Bures-Wasserstein distance to the class mean (0.158) and BW with geometric median plus MRF (0.133) are all **single-prototype rules**. They treat everything except speckle around one class centre as error. RF (0.272) can carve multi-modal, terrain-mixed classes into pieces. The MRF probably made things worse because it smoothed wrong per-pixel posteriors into wrong regions.

Physics explains the unimodality failure. On slopes, the projected area, the ground/volume ratio and the polarisation orientation all change. Radiometric terrain correction fixes only the area term ([Papathanassiou et al. 2021](https://research.chalmers.se/publication/523338/file/523338_Fulltext.pdf); [Navacchi et al. 2025](https://mdpi.com/2072-4292/17/3/361)). Monsoon acquisitions add to the problem. At C-band, deciduous and coniferous forests differ by only about **1 dB**, and the seasonal sign of the difference flips between types and polarisations ([Rüetschi et al. 2018](https://www.mdpi.com/2072-4292/10/1/55)). At S-band, conifer crowns are nearly opaque (transmissivity below 0.1), and S-band backscatter saturates around **100 t/ha** ([Ningthoujam et al. 2016](https://www.mdpi.com/2072-4292/8/7/609); [2017](https://www.mdpi.com/2072-4292/9/11/1116)). This compresses differences among high-biomass Indian types such as wet evergreen and moist sal.

A back-of-envelope calculation (our derivation, not from the notes) sets the scale:
- The log of an L-look gamma intensity has variance ψ′(L), the trigamma function. Its standard deviation is about **4.34/√L dB**.
- At about 6 looks per 24 m pixel, that is about 1.8 dB. A 1 dB class difference then gives d′ ≈ 0.55 and a two-class Bayes error near **Φ(−0.275) ≈ 0.39** from speckle alone, before any natural variability.
- Reaching d′ = 2 for a 1 dB contrast needs roughly **75 independent looks**.

So pooling (segments, dates), conditioning (terrain, season) and an explicit separability analysis are the logical answer to the data, not decoration.

One more caution affects the "Riemannian" framing. For reflection-symmetric forest, the HH–HV correlation of dual-pol data is close to zero, so the 2×2 matrix is nearly diagonal ([covariance-geometry notes, via Formont et al.](https://hal-univ-rennes1.archives-ouvertes.fr/hal-00638829)). For diagonal matrices, the affine-invariant Riemannian metric (AIRM) reduces to Euclidean distance between log-intensities. The manifold machinery therefore earns its keep mainly in three places:
- the compact-pol RH/RV matrix, where the off-diagonal term carries degree-of-polarisation and phase information;
- the coupled residual covariance across L, S-DP and S-CP;
- a principled curve model that keeps every class centre positive-definite.

The paper should say this plainly instead of overselling the geometry.

## Ten candidate ideas, graded honestly

Every verdict below rests on about 20 targeted queries per topic. "Appears novel" means no close prior art turned up; it is not a proof of absence. Confidence means our confidence that the verdict would survive a proper Scholar/Xplore check.

| # | Idea | What exists | Verdict | Confidence | Role |
|---|---|---|---|---|---|
| C1 | Class covariance as a function of terrain, Σ_c(θ_loc, ω), on the HPD manifold | Scalar per-class angle slopes ([Widhalm 2018](https://www.mdpi.com/2072-4292/10/4/551), [Navacchi 2025](https://mdpi.com/2072-4292/17/3/361)); land-cover-specific angle correction ([RG 350855862](https://www.researchgate.net/publication/350855862_A_correction_of_the_local_incidence_angle_of_SAR_data_a_land_cover_specific_approach_for_time_series_analysis)); SPD geodesic regression ([Fletcher](https://www.researchgate.net/publication/257672097_Geodesic_Regression_and_the_Theory_of_Least_Squares_on_Riemannian_Manifolds)) | Appears novel as a PolSAR class model | Moderate: optical class-specific topographic correction and medical SPD regression were not searched | **Primary** |
| C9 | Separability atlas (Bhattacharyya/Chernoff bounds) for L, S-DP, S-CP and L+S, by terrain, season and number of looks | Stochastic distances between Wishart models ([Silva/Frery](https://arxiv.org/html/1303.2108)) | Method known; appears novel as a NISAR analysis | Moderate-high | **Primary (paired with C1)** |
| C6 | 12-day trajectories on the SPD manifold (path length, harmonic amplitude/phase) | Multitemporal PolSAR for crops ([Hanis TGRS 2025](https://iris.unibas.it/bitstream/11563/201056/2/93_Hanis_TGRS_2025_Covariance_Symmetries_Classification_in_Multitemporal.pdf)); TWDTW ([Maus 2016](https://zenodo.org/records/3832412)) | Partially done; appears novel for forest phenology | Moderate | Secondary (depends on data) |
| C2b | L/S HV "spectral slope" index | Dual-frequency work for biomass and soil moisture ([Liao & Kim 2022](https://www.mdpi.com/2072-4292/14/22/5875)) | Partially done; novel only as a type feature | Moderate | Secondary |
| C2a | Complex L–S cross-coherence | None needed | Physically ≈ 0 for distributed targets (our inference) | High that it fails | Do not pursue |
| C3 | vMF/Kent model of compact-pol Stokes vectors | Optics only ([JOSA A 2024](https://opg.optica.org/josaa/abstract.cfm?uri=josaa-41-7-1287)) | Appears novel as an application, but it reparameterises what Wishart already models | Moderate | Side or negative result |
| C8 | Statistically tested class merging plus conformal prediction sets | Conformal for land cover ([RSE 2023](https://www.sciencedirect.com/science/article/abs/pii/S003442572300233X); [LCZ](https://ieeexplore.ieee.org/document/11641856/)) | Partially done; novel combination for SAR forest | Moderate | Reporting layer |
| C7 | Joint L+S water-cloud/RVoG parameters as features | Single-band inversions mature | Partially done; under-identified from single-date data | Moderate | Skip unless multi-date |
| C5 | Champion & Seth niche prior × SAR likelihood | Ancillary priors in ML classification since the 1990s ([Maselli-type 1995](https://www.sciencedirect.com/science/article/abs/pii/092427169598210Q)) | Method done; risk of circularity | High | Clearly separated add-on only |
| C4/C10 | Segment-level Wishart tests; Wishart/U mixtures | [Silva/Frery](https://arxiv.org/html/1303.2108); [Doulgeris](https://munin.uit.no/bitstream/10037/6927/1/article.pdf) | Already done | High | **Baselines** |

C2a is rejected deliberately. L (~1.26 GHz) and S (~3.2 GHz) occupy non-overlapping spectra, so speckle at the two frequencies is independent and ⟨S_L S_S*⟩ ≈ 0 over forest. That conclusion is our inference from standard spectral-decorrelation theory and was not tested in any source. The legitimate L–S coupling is between *intensities and textures*, and the primary model captures it through cross-band residual covariance. A one-figure sanity check of the measured complex coherence costs little and pre-empts a reviewer question.

## Primary contribution: terrain-conditioned Riemannian class models with separability limits

Working title: *"Terrain-conditioned Riemannian class models and the separability limits of NISAR L+S for 14 Indian forest types."* The method has six parts. Everything is closed-form or a short fixed-point iteration, with small Hermitian matrices (2×2 per band, block-diagonal up to 6×6), so it is a good fit for a solo Rust implementation.

### Observations and terrain covariates

The data form three matrices per pixel (or segment) $x$:
- **L-band:** $C_L = \frac{1}{n}\sum \mathbf{k}\mathbf{k}^H$ with $\mathbf{k}=[S_{HH},S_{HV}]^T$, from GSLC. Use 3×3 if L quad-pol exists over the site.
- **S-band dual-pol (ascending, 06:00):** $C_{S,DP}$, built the same way.
- **S-band compact-pol (descending, 18:00):** $C_{S,CP}$ with $\mathbf{k}=[E_{RH},E_{RV}]^T$.

Each matrix is radiometrically flattened by the scalar area factor of Small's terrain-flattening method ([NASA RTC ATBD](https://www.earthdata.nasa.gov/s3fs-public/2024-09/rtc_atbd_v1.2_final.pdf)). A scalar factor is a congruence, so it is safe on the manifold. Record the effective number of looks $L_x$.

From the Copernicus DEM and each pass's geometry, compute two covariates:
- local incidence angle $\theta_{loc}$;
- azimuth slope $\omega$, which drives the polarisation-orientation shift ([Lee, Schuler & Ainsworth 2000](https://www.scilit.net/publications/37ef72fb2c481c22d5b3e468ef9949be)).

The terrain feature vector is

$$\varphi(z)=\big[\,1,\ \Delta\theta,\ \Delta\theta^2,\ \omega\,\big]^T,\qquad \Delta\theta=\theta_{loc}-\theta_{ref},$$

computed separately for each pass, because ascending and descending passes see the same slope from different sides.

Mask the following pixels, where even flattened data collapse ([Dostálová et al. 2022](https://repositum.tuwien.at/bitstream/20.500.12708/80333/1/Dostalova%20Alena%20-%202022%20-%20The%20effects%20of%20radiometric%20terrain%20flattening%20on...pdf)):
- layover and shadow;
- slopes above about 50°.

### Common tangent chart

Compute one global reference $M_0$ for each band. It is the AIRM Karcher mean of all training matrices, found by the fixed-point iteration

$$M \leftarrow M^{1/2}\exp\!\Big(\tfrac{1}{N}\textstyle\sum_i \log(M^{-1/2}C_iM^{-1/2})\Big)M^{1/2}.$$

Map every observation to the tangent space at $M_0$:

$$V(C)=\log\!\big(M_0^{-1/2}\,C\,M_0^{-1/2}\big),\qquad v=\big[V_{11},\,V_{22},\,\sqrt2\,\mathrm{Re}V_{12},\,\sqrt2\,\mathrm{Im}V_{12}\big]^T\in\mathbb R^4.$$

Then concatenate the bands: $v=[v_L;\,v_{S,DP};\,v_{S,CP}]\in\mathbb R^{12}$.

A single shared chart is a deliberate choice. Densities for different classes then live in the same coordinates, so no per-class Jacobian correction is needed. This is the tangent-space approach used in brain-computer-interface work. The AIRM distance $d(X,Y)=\|\log(X^{-1/2}YX^{-1/2})\|_F$ is preserved exactly along rays from $M_0$ and approximately nearby. Forest dispersion around $M_0$ is moderate, so the approximation error is small. Report it as a diagnostic.

### Class model: a covariance curve plus natural dispersion

For class $c$, the model is a linear model in the tangent space:

$$v = B_c^T\varphi(z)+\varepsilon,\qquad \varepsilon\sim\mathcal N(0,\Sigma_c).$$

Mapped back to the manifold, the class centre is a terrain-indexed curve that stays positive-definite by construction:

$$\Sigma_c(z)=M_0^{1/2}\exp\!\big(\mathrm{mat}(B_c^T\varphi(z))\big)M_0^{1/2}.$$

Two choices keep the fit stable.

**Hierarchical shrinkage, because steep-slope samples are sparse for some classes.** Each class's slope rows are pulled toward a pooled slope $\bar B$ fitted on all classes:

$$B_c=\big(\Phi_c^TW_c\Phi_c+\lambda\Gamma\big)^{-1}\big(\Phi_c^TW_cV_c+\lambda\Gamma\bar B\big).$$

Here:
- $\Gamma=\mathrm{diag}(0,1,1,1)$, so the intercept is not shrunk;
- $W_c$ holds block-balancing weights, giving each training chessboard square equal total weight;
- $\lambda$ is chosen by inner block cross-validation on training squares only.

**Shrunk residual covariance.** $\Sigma_c$ is the Ledoit–Wolf-shrunk covariance of the residuals.

Tangent-space linear regression at a fixed chart approximates the exact geodesic regression of [Fletcher](https://www.researchgate.net/publication/257672097_Geodesic_Regression_and_the_Theory_of_Least_Squares_on_Riemannian_Manifolds). Offer exact geodesic regression as a refinement if reviewers push.

Two simpler reductions of the model serve as ablations:
- the scalar per-class slope model of Widhalm and Navacchi, which keeps only the diagonal intensity terms and the linear $\Delta\theta$ term;
- the constant model ($\varphi=[1]$), which is a tangent-space quadratic discriminant analysis (QDA) on the manifold.

### Speckle-aware scoring that adapts to segment size

$\Sigma_c$ mixes natural within-class variability with speckle at the training number of looks $L_{tr}$. For the diagonal tangent entries, the speckle part is known exactly: $\mathrm{Var}[\ln I]=\psi'(L)$. The off-diagonal speckle variance should be tabulated once by Monte-Carlo simulation of complex-Wishart matrices at each $L$, which takes a few lines of Rust.

Write the speckle covariance as $S(L)$. The effective class covariance for a test observation with $L_x$ looks is then

$$\Sigma_{c}^{\text{eff}}(L_x)=\Sigma_c-S(L_{tr})+S(L_x),$$

projected to the positive-definite cone if needed. The class score is

$$\ell_c(x)=-\tfrac12\big(v_x-B_c^T\varphi(z_x)\big)^T\Sigma_c^{\text{eff}}(L_x)^{-1}\big(v_x-B_c^T\varphi(z_x)\big)-\tfrac12\ln\det\Sigma_c^{\text{eff}}(L_x),$$

with decision $\hat c=\arg\max_c \ell_c(x)$ and uniform priors, which suits macro-F1.

This is the step that separates the model from Wishart. Wishart assumes $\Sigma_c^{\text{nat}}=0$, so all within-class scatter is treated as speckle. A useful secondary check is a Wishart score with the conditioned centre, $-L_x[\ln\det\Sigma_c(z)+\mathrm{tr}(\Sigma_c(z)^{-1}C_x)]$. It isolates how much of the gain comes from terrain conditioning and how much from modelling natural dispersion.

For **segments**, the observation is the segment covariance. Its look count is $L_x=n\,L_{px}/\rho$, where $\rho$ is a spatial-autocorrelation inflation factor estimated from the empirical variogram, and $z$ is the segment's mean terrain. Segments come from SLIC on log-intensities plus slope, so segments do not cross ridges. An optional Potts MRF on the segment graph follows.

The look-dependent covariance also gives the separability atlas its "how many looks or dates do you need" axis.

### Guarding against extrapolation and terrain leakage

Clamp each element of $z$ to the class's 2.5–97.5% training range before evaluating $\varphi(z)$. Without the clamp, a class seen only on gentle slopes would get an arbitrary extrapolated curve on steep ones. Such a curve could win or lose for reasons unrelated to radar physics. Clamped pixels should be reported as a fraction of the test set.

### Per-class test of whether terrain matters

For each class and band, compare the constant model with the terrain model by a likelihood ratio:

$$\Lambda_c=\frac{N_{\text{eff}}}{N}\,2(\ell_{\text{terrain}}-\ell_{\text{const}})\ \dot\sim\ \chi^2_{d\cdot k},$$

where:
- $d$ is the tangent dimension;
- $k$ is the number of added covariates;
- $N_{\text{eff}}/N$ discounts for spatial autocorrelation.

Because the χ² approximation is fragile under autocorrelation, confirm it with a block bootstrap. The output is a per-class table of which forest types show significant angular structure, at L and at S. That table is a physical result in its own right. Hypotheses to test: S-band volume-dominated evergreen types will be flatter, and open dry deciduous types steeper, consistent with Widhalm's forest-versus-bare ordering.

### Separability atlas

For classes $c,k$ at terrain $z$ and sensor configuration $s$, choose $s$ from:
- L-DP;
- S-DP;
- S-CP;
- L+S;
- L quad-pol where available.

In each configuration, the class models are Gaussians in the tangent space. The Bhattacharyya distance between two such classes is

$$D_B=\tfrac18\Delta\mu^T\bar\Sigma^{-1}\Delta\mu+\tfrac12\ln\frac{\det\bar\Sigma}{\sqrt{\det\Sigma_c\det\Sigma_k}},\qquad \bar\Sigma=\tfrac12(\Sigma_c^{\text{eff}}+\Sigma_k^{\text{eff}}),$$

where $\Delta\mu=(B_c-B_k)^T\varphi(z)$.

With $\rho_{ck}=e^{-D_B}$, the pairwise Bayes error is bounded on both sides:

$$\tfrac12\Big(1-\sqrt{1-4\pi_c\pi_k\rho_{ck}^2}\Big)\ \le\ P_e^{(ck)}\ \le\ \sqrt{\pi_c\pi_k}\,\rho_{ck}.$$

The multiclass union bound is $P_e^{(c)}\le\sum_{k\ne c}\sqrt{\pi_c\pi_k}\rho_{ck}$.

The atlas reports these bounds:
- averaged over each class's terrain distribution;
- stratified by slope bins;
- as a function of look count $L_x$, standing in for segment size or the number of averaged dates;
- for constant versus terrain-conditioned models.

Conditioning should shrink $\Sigma_c$ and so tighten the bounds. The size of that tightening is the paper's quantitative claim.

Two checks make the atlas credible:
1. **Bias correction.** Plug-in distances are biased upward with finite samples. Estimate them on half of the training blocks and validate on the other half, with block-bootstrap bias correction.
2. **Prediction check.** Show that the predicted pairwise error ranks agree with the empirical test confusion matrix, for example by Spearman correlation across the 91 class pairs.

The atlas also turns the user's informal findings into tested statements: "L+S beats L or S alone" and "full-pol beats dual-pol" become differences in $D_B$ with intervals. It also identifies which Champion & Seth groups should be merged, which links to C8.

## Secondary contributions that add without diluting

**L/S spectral-slope index (C2b).** The index is $\Delta\sigma^0_{HV}=\sigma^0_{L,HV}-\sigma^0_{S,HV}$ in dB, plus its local variance.

The physical reasoning is as follows. Resonant scatterers at S-band are leaves, needles and twigs. At L-band they are branches, trunks and ground–trunk double bounce ([Ningthoujam et al. 2016](https://www.mdpi.com/2072-4292/8/7/609)). A large difference should therefore mark open, leaf-off or large-stemmed canopies, and a small one dense evergreen or conifer crowns. That reasoning is our inference, and no validated L/S index was found.

Inside TC-RCM this information is already present implicitly: it is the difference of the $V_{22}$ entries across bands. Present it as an interpretability figure, with per-class distributions and terrain curves, not as a separate classifier.

**Season- and time-aware extension (C6).** Phenology is the strongest published forest-type discriminant in India. In Similipal, a time series beat a single leaf-off image by about 10 points: **97.1% vs 86.6% OA**, optical data with RF ([Kurein et al. 2025](https://repository.ias.ac.in/140831)). Dry-season leaf-off contrast should exceed the monsoon's roughly 1 dB. At L-band in dry forests, vegetation-moisture effects are small ([Carreiras et al. 2026](https://eprints.whiterose.ac.uk/id/eprint/238758/1/1-s2.0-S0034425725006170-main.pdf)), so S-band should carry most of the leaf signal. That last point is an inference.

The classical extension fits a per-pixel harmonic in the tangent space:

$$v(t)=a_0+\sum_{k=1}^{2}\big[a_k\cos(2\pi kt/T)+b_k\sin(2\pi kt/T)\big].$$

The terrain-conditioned model is then applied to $(a_0,|a_1|,\arg a_1)$, with the phase treated as a circular variable. As a simpler alternative, add a season covariate to $\varphi(z)$.

The key unknown is data availability. Bhoonidhi sample acquisitions span 9 March–12 July 2026 ([Bhoonidhi](https://bhoonidhi.nrsc.gov.in/NISAR/NisarProducts.html)), and earlier cycles are being reprocessed. Whether a full 2026 dry season of calibrated S-band exists over the study area must be checked first. If it does not, make C6 a follow-up paper rather than delaying the first.

**DEM-predicted orientation de-rotation for compact-pol (side note, to verify).** Under a target rotation by angle $\theta$, a circular-transmit compact-pol covariance should transform, up to a phase, as $C\to R(\theta)\,C\,R(\theta)^T$. This is our derivation and needs checking against the compact-pol literature. If it holds, the DEM-predicted orientation angle can de-rotate $C_{S,CP}$ before modelling. Lee et al. 2000 give the geometric relation as $\tan\theta=\tan\omega/(-\tan\gamma\cos\phi+\sin\phi)$, where $\gamma$ is range slope and $\phi$ the look angle; the formula is recalled and must be checked. Dual-pol HH/HV cannot be de-rotated, which is why $\omega$ is a regression covariate instead. The de-rotation is a small, testable ablation, not a headline.

**Abstaining, tested-merge reporting (C8).** Merge sibling classes whose pairwise Bhattacharyya bounds from the atlas imply near-chance separability. Confirm each merge with a Wishart equality test, Box's-M style, with Bonferroni correction. Then wrap the classifier in split-conformal prediction, calibrated on held-out *blocks*: Mondrian/class-conditional, with block-level exchangeability. Report the mean prediction-set size per class at 90% coverage. This turns a low macro-F1 into an honest map of which types NISAR cannot separate.

**Niche prior (C5), firewalled.** The posterior would be $P(c\mid x,z)\propto p(x\mid c,z)\,P(c\mid \text{rain},\text{elev},\text{zone})$. The difficulty is that the label map was itself drawn with climate and elevation envelopes ([Roy et al. 2015](https://ris.utwente.nl/ws/files/276818546/New_vegetation_type_map_of_India_prepared_using_satellite_remote_sensing_comparison_with_global_vegetation_maps_and_utilities.pdf)). If included at all, report prior-only, SAR-only and fused results, and frame the result as "what SAR adds beyond the niche". Keep it out of the headline numbers.

**C3 (vMF/Kent on Stokes vectors).** Run it only as an equivalence test against compact-pol Wishart on the same 2×2 matrices. Forest compact-pol returns are strongly depolarised, so the direction on the sphere is noisy. A "no gain" result is reportable, and a short GRSL letter is enough.

## An evaluation protocol reviewers will trust

The comparisons below separate *terrain structure* from *more parameters*, and *classical vs ML* from *features vs model*.

| Baseline | Purpose |
|---|---|
| Per-pixel Wishart ML ([Lee 1994 lineage](https://arxiv.org/html/1303.2108)) | The user's 0.164 reference |
| Tangent-space QDA, constant model ($\varphi=[1]$) | Isolates the gain from modelling natural dispersion |
| Wishart / U mixture per class with matched parameter count ([Doulgeris](https://munin.uit.no/bitstream/10037/6927/1/article.pdf)) | Shows the gain is *terrain-structured*, not just extra components |
| Terrain-binned class means (θ bins) | Naive stratification; does the smooth curve beat binning? |
| Scalar per-class angle normalisation, then Wishart ([Widhalm 2018](https://www.mdpi.com/2072-4292/10/4/551); [Navacchi 2025](https://mdpi.com/2072-4292/17/3/361)) | The nearest prior art; must be beaten |
| Segment minimum stochastic distance ([Silva/Frery](https://arxiv.org/html/1303.2108)) | The published segment-level classical method |
| RF on the same features, with and without θ_loc/ω covariates | The ML ceiling; tests whether terrain information helps any model |
| Terrain-only classifier (DEM covariates, no SAR) | A leakage alarm: how much can terrain alone predict the labels? |
| User's BW / geometric median / MRF | Continuity with prior results |

**Spatial design.** Keep the 208×208 chessboard. Pixel-random splits inflate OA by about **8–14 points** ([Karasiak et al. 2022](https://link.springer.com/content/pdf/10.1007/s10994-021-05972-1.pdf)), and even object-level non-spatial splits are biased. Add three things:
1. A **buffer** that drops test pixels within *b* of any training-square edge. Set *b* from the empirical variogram range of tangent residuals, likely a few pixels to about 500 m.
2. A **leave-region-out** test that holds out a whole forest division or district, to show the class curves transfer ([Roberts et al. 2017](https://www.biometrie.uni-freiburg.de/mitarbeiter/dormann/roberts-et-al-2017-ecography.pdf)).
3. **Hyperparameters** ($\lambda$, SLIC scale, buffer, merge thresholds) chosen only by inner block cross-validation inside training squares.

Use identical pixel masks for every method.

**Metrics and error bars.** Report the following:
- macro-F1 as the headline, plus per-class F1, producer's and user's accuracy, balanced accuracy and OA;
- macro-F1 by slope bins (0–10°, 10–20°, 20–35°, 35–50°) and by aspect relative to the look direction, where the method should show its gain;
- 95% intervals from a **block bootstrap** over test squares (B ≥ 1000), not over pixels;
- **paired** bootstrap intervals for differences between methods, resampling the same blocks for both. Wishart 0.164 vs BW 0.158 is plausibly within noise, and only a paired interval can say;
- area-weighted accuracy following [Olofsson et al. 2014](https://ui.adsabs.harvard.edu/abs/2014RSEnv.148...42O) if maps are presented.

**Reference-noise ceiling.** The reference map is about 90% accurate at pixel level ([Roy et al. 2015](https://ris.utwente.nl/ws/files/276818546/New_vegetation_type_map_of_India_prepared_using_satellite_remote_sensing_comparison_with_global_vegetation_maps_and_utilities.pdf)). Evaluate on two sets: all pixels, and a "clean core" of polygon interiors eroded by k pixels. Also simulate the macro-F1 that a perfect classifier would score against a label map with that noise level, so that observed scores are read against a realistic ceiling rather than 1.0. NISAR's own 80% classification requirement for cropland and inundation ([NISAR Handbook](https://assets.science.nasa.gov/content/dam/science/missions/nisar/nisar-jpl/pdf/NISAR_FINAL_9-6-19.pdf)) is a reasonable external yardstick for merged-class results.

**Success criteria, stated in advance.** The paper is publishable if:
- (a) the paired-bootstrap interval for TC-RCM minus Wishart, and for TC-RCM minus the parameter-matched mixture, excludes zero;
- (b) the gain concentrates on steeper slopes;
- (c) atlas-predicted confusions rank-correlate with observed confusions.

Beating RF is a bonus, not a requirement. If RF with terrain covariates also gains a lot, that independently confirms the terrain hypothesis and should be reported as such.

## NISAR data: GSLC for anything off-diagonal, and verify coverage first

The single most important data fact is about GCOV content. For dual-pol and compact-pol modes, **NISAR GCOV contains only the diagonal terms** (HHHH and HVHV, or RHRH and RVRV), as RTC gamma-nought. Off-diagonal terms exist only for quad-pol, and ASF's own words are that users who need them "must generate them from GSLC products" ([ASF GCOV guide](https://nisar-docs.asf.alaska.edu/gcov/)).

TC-RCM needs $\langle HH\,HV^*\rangle$ and, more importantly, $\langle RH\,RV^*\rangle$, so build covariances from **GSLC**. Apply terrain flattening yourself; GCOV carries an `rtcGammaToSigmaFactor` layer and number-of-looks layers that can help if the grids match. GCOV-only use reduces the model to log-intensities, which is still valid, but is a different and weaker paper.

Product sizes matter for a solo developer. The average S-band GSLC is about **54 GB versus 11 GB for GCOV** ([ARSET 2026 Part 2](https://www.earthdata.nasa.gov/s3fs-public/2026-07/arset-2026-nisar-part2-isro.pdf)). Subset early with the STAC API.

| Item | Status in the notes | Action |
|---|---|---|
| S-band over India | Open data on Bhoonidhi. HH/HV on ascending (06:00) and RH/RV on descending (18:00) passes. Operational from Cycle 25, 8 July 2026; earlier cycles being reprocessed ([ISRO](https://www.isro.gov.in/NISARS_Band_SAR_Data_Products_Release.html); [CEOS, Apr 2026](https://ceos.org/document_management/Working_Groups/WGCV/Meetings/WGCV-56_LSI-VC-19/Presentations/L2.2_Jayasri_ISRO_CEOS-SAR-ARD-LSI-VC-19-April2026.pdf)) | Use the observation-plan (ROP) tool to list cycles over the site, per pass |
| S-band posting and multilooking | Not confirmed | Read ISRO Product Specification V1.2.1 |
| L-band over India | Public on ASF ([ASF notice](https://asf.alaska.edu/notices/nisar-l-band-data-now-publicly-available/)); via Bhoonidhi only where "of ISRO interest" ([ARSET Part 2](https://www.earthdata.nasa.gov/s3fs-public/2026-07/arset-2026-nisar-part2-isro.pdf)); L GCOV at 10/20 m | Confirm the mode (dual or quad) and the dates over the forest site |
| Known S-band issues | Residual radiometric banding over low-SNR areas; residual RFI ([ISRO](https://www.isro.gov.in/NISARS_Band_SAR_Data_Products_Release.html)) | Inspect tangent residual maps for stripes; mask them |
| Geometry | Incidence about 33–47°, 12-day repeat, ascending and descending ([eoPortal](https://www.eoportal.org/satellite-missions/nisar)) | Fit separate terrain curves per pass |
| Inconsistencies | GUNW is listed as released in July 2026 but targeted for 2027 in April 2026; pre-launch decks showed S-band compact-pol only over polar regions | Trust ISRO's operational statement; verify by downloading a CRNA (presumably compact-pol) file |

A common grid of about 20–25 m is sensible. L-band and S-band arrive on different passes and at different times of day: dew and wet canopy at 06:00 differ from 18:00. That is another reason to model them as separate blocks that share a class label, not as one jointly acquired matrix.

## Risks that could sink the paper

**Circularity in the labels.** The reference map was drawn using climate and elevation envelopes ([Roy et al. 2015](https://ris.utwente.nl/ws/files/276818546/New_vegetation_type_map_of_India_prepared_using_satellite_remote_sensing_comparison_with_global_vegetation_maps_and_utilities.pdf)). Any DEM-derived input can therefore "learn the map". TC-RCM limits this structurally. Terrain enters only through $p(x\mid c,z)$ with uniform class priors, never through $p(z\mid c)$, and curves are clamped outside each class's terrain range. Leakage can still occur indirectly, so the terrain-only baseline and a test where $\theta_{loc}$ is randomly permuted are needed to show the gain disappears without real terrain. Reviewers will look for exactly this. Keep niche priors out of the headline result.

**Label noise.** About 90% pixel accuracy and about 6 points of sensitivity to the matching buffer mean that a ceiling below 1.0 is real. Fine Champion & Seth distinctions may simply be unresolved in the labels. Report clean-core results, the simulated ceiling, and tested class merges.

**Concurrent work.** Earliest routine S-band availability was July 2026. ISRO, SAC and IIRS teams have privileged early access, CodeLab for the science team, and a stated interest in forests. The notes list several potential sources that could not be read (IEEE 11677604, PolInSAR 2026, FRINGE ID_218, IGARSS 2026, AGU25 [Saatchi](https://studio.m-anage.com/agu/agu25/meetingapp.cgi/Paper/1937039)). The application novelty is probably measured in months. The *method* novelty (terrain-conditioned class curves, the separability atlas) is the durable part. Post an arXiv preprint as soon as results are stable.

**Null or modest result.** Terrain conditioning may recover only a few macro-F1 points if most confusion is phenological rather than topographic. The atlas protects the paper here. A rigorous demonstration that monsoon-season NISAR cannot separate certain type pairs, and of how many looks or dates would be needed, is a publishable finding for mission scientists.

**Approximation and identifiability.** The tangent-chart approximation degrades for strongly dispersed classes. Report the AIRM-versus-chart distance distortion. With 12 tangent dimensions and a quadratic term, a 14-class model has many parameters, so the shrinkage and the parameter-matched mixture ablation are essential.

**Data gaps.** L-band coverage over the site and S-band dry-season coverage may be missing. Plan an S-only version of the paper (DP plus CP), with L added where available.

## Before submitting: novelty checks and venues

The checks below should be completed and logged in the paper's related-work section. The defensible wording of any novelty claim is: "to our knowledge, and based on searches of IEEE Xplore, Scopus/Google Scholar and arXiv up to [date], no prior work has…".

| # | Check | Why |
|---|---|---|
| 1 | Xplore/Scholar: "incidence angle" AND (Riemannian OR "geodesic regression" OR "tangent space") AND (PolSAR OR "covariance matrix"); "angle-dependent Wishart"; "terrain-conditioned" AND SAR classification | Core C1 claim |
| 2 | Optical literature on *class-specific* topographic correction (C-correction, Minnaert per class) and "terrain-stratified maximum likelihood" | Closest conceptual prior art outside SAR, not searched |
| 3 | Diffusion-tensor imaging and statistics literature on regression of SPD matrices on covariates; also [SPD regression](https://arxiv.org/pdf/2307.12438) and [geodesic approximation of SPD sets](https://www.researchgate.net/publication/270677865_Approximating_Sets_of_Symmetric_and_Positive-Definite_Matrices_by_Geodesics) | Rules out "the method itself already exists" (it probably does as math, which is fine if the PolSAR class-model use is new) |
| 4 | Full text of [Ranjbar 2013](https://isprs-archives.copernicus.org/articles/XL-1-W3/341/2013/), [Navacchi 2025](https://mdpi.com/2072-4292/17/3/361), [Widhalm 2018](https://www.mdpi.com/2072-4292/10/4/551), the [land-cover LIA correction](https://www.researchgate.net/publication/350855862_A_correction_of_the_local_incidence_angle_of_SAR_data_a_land_cover_specific_approach_for_time_series_analysis) and the sea-ice angle work ([IJRS 2024](https://www.tandfonline.com/doi/full/10.1080/01431161.2024.2394237)) | Must cite and differentiate |
| 5 | The [HAL matrix-information-geometry PolSAR review](https://hal-centralesupelec.archives-ouvertes.fr/hal-02494996) and Ilea et al. CVPRW 2018 (blocked during the search) | May already contain tangent-space PolSAR QDA |
| 6 | "separability" AND (NISAR OR "L-band" AND "S-band") AND "forest type"; Bhattacharyya atlas for dual- vs compact- vs quad-pol | C9 claim |
| 7 | Read [Verma 2023](https://doaj.org/article/fc9b94dfacbc4bbd89af74921df8e072), the [ASAR dual- vs full-pol RT paper](https://www.tandfonline.com/doi/full/10.1080/01431161.2024.2302952), and [Kumar 2025](https://isprs-annals.copernicus.org/articles/X-5-W2-2025/341/2025/isprs-annals-X-5-W2-2025-341-2025.pdf) | L+S precursor prior art |
| 8 | Scan [IGARSS 2026 accepted papers](https://2026.ieeeigarss.org/papers/accepted_papers.php), PolInSAR 2026 proceedings, FRINGE 2026, InGARSS/ISRS, the J. Indian Soc. Remote Sens. 2026 issues, the IIRS NISAR posts, and [IEEE 11677604](https://ieeexplore.ieee.org/abstract/document/11677604/) | Concurrent NISAR forest work |
| 9 | "compact polarimetry" AND (orientation OR "azimuth slope") AND compensation | De-rotation side note |
| 10 | "conformal" AND SAR AND forest; "Riemannian" AND "time series" AND PolSAR AND forest | C8 and C6 claims |
| 11 | Set a Google Scholar alert on "NISAR" + "forest type", and re-run checks 1, 6 and 8 the week of submission | Concurrent work moves fast |

**Venues.** The full method plus atlas fits *IEEE Transactions on Geoscience and Remote Sensing*: classical statistics, a manifold model and rigorous evaluation are its core audience. *IEEE JSTARS* is the open-access, application-tolerant alternative, and a better fit if the atlas and NISAR data analysis dominate. *Remote Sensing of Environment* becomes realistic only if the atlas yields strong ecological conclusions about which Indian forest types are radar-distinguishable, ideally with the seasonal extension. Short side results (vMF equivalence, compact-pol de-rotation, the L/S index) suit *IEEE GRSL*. For priority and community visibility, submit an IGARSS 2027 or InGARSS abstract together with an arXiv preprint. The *Journal of the Indian Society of Remote Sensing* reaches the ISRO and Forest Survey user community, but carries less weight as a methods venue.

## Conclusion

The idea that best fits both the literature gap and the user's own failure analysis is not a cleverer distance to one class centre. It is to stop treating terrain as noise and to model each forest type as a family of covariances that moves with slope. Doing that on the manifold keeps every class centre physically valid and lets L, S-DP and S-CP share one coherent likelihood. The user's diagnosis, that one mean fits poorly across slopes, becomes a testable hypothesis with a per-class significance table.

The separability atlas is what makes a low macro-F1 publishable. It reframes "the classifier scored 0.3" as "here is how separable these 14 types are to NISAR, by band, polarisation, slope and look count, with the bound validated against observed confusion". That is useful to mission and forest scientists whether or not the classifier beats RF.

The application novelty is short-lived and the method novelty is moderate-confidence. Close the eleven checks, preprint early, and claim only "no prior work found in our search".
