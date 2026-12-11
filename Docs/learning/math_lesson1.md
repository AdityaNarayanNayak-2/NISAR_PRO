# Math lesson 1: mean, variance, and how Otsu splits a histogram

Pen and paper. No calculator needed except for squaring. The pixel values below are a TOY example (made up to be
small enough to do by hand), not real NISAR data. Real data comes in lesson 2.

## 1. Mean
Mean = add all values, divide by how many.
Radar brightness in dB: water is dark (very negative, like -22), land is bright (less negative, like -8).

## 2. Variance
Variance = how spread out the values are around their mean.
1. Subtract the mean from each value (the "deviation").
2. Square each deviation (so minus and plus do not cancel).
3. Take the mean of those squares.
Standard deviation = square root of the variance (back in dB units).

## 3. Histogram
Put values in bins and count how many fall in each. Water and land give two humps ("bimodal"). The job of a
threshold is to cut in the valley between the humps.

## 4. Otsu's idea
Try every possible cut t. Pixels below t = class A ("water"), at or above t = class B ("land").
For each cut compute the **between-class variance**:

    sigma_B^2 = wA * wB * (muA - muB)^2

- wA, wB = share of pixels in A and in B (they add to 1)
- muA, muB = mean of A and mean of B

Pick the cut with the largest sigma_B^2. Why: total variance = within-class variance + between-class variance,
and the total is fixed. So making "between" as big as possible makes "within" as small as possible: two tight
groups, far apart.

---

## Exercise 1 (do it before looking at the answers)

Ten pixels, in dB:
water: -24, -22, -21, -23
land:  -9, -7, -8, -10, -6, -9

a) Mean of all 10 pixels.
b) Variance and standard deviation of the 4 water pixels.
c) Draw the histogram on paper (bins of 2 dB from -25 to -5).
d) Otsu: compute sigma_B^2 for these three cuts: t = -21.5, t = -15, t = -8.5. Which wins?

## Exercise 2: the L-band problem

Now the "land" contains dark wet farmland, like L-band paddy fields:
water:         -24, -22, -21, -23
dark farmland: -16, -17, -15
bright land:   -7, -8, -6

e) Compute sigma_B^2 for cuts t = -19 (between water and farmland) and t = -11 (between farmland and bright land).
f) Which cut does Otsu choose? How many pixels does it call water? How many are really water?
g) In one sentence: why did Otsu go wrong?

## Exercise 3 (think, no numbers)
h) Our real Bihar result: on L-band, Otsu chose -10.2 dB and found 8,369.94 km² of water; NASA's map had
   2,692.46 km² (Docs/method_comparison_bihar.md). Does Exercise 2 look like the same story? What would you check
   in the real L-band histogram to prove it?

---

## Answers

a) Sum = -90 + (-49) = -139. Mean = -13.9 dB.

b) Water mean = -90 / 4 = -22.5. Deviations: -1.5, 0.5, 1.5, -0.5. Squares: 2.25, 0.25, 2.25, 0.25, sum 5.
   Variance = 5 / 4 = 1.25. Standard deviation = 1.12 dB.
   (Land: mean -8.17, variance 1.81.) Both groups are tight, and 14 dB apart: a clear two-hump histogram.

d) t = -21.5: A = {-24, -22, -23}, muA = -23, wA = 0.3; B = the other 7, muB = -10, wB = 0.7.
   sigma_B^2 = 0.3 x 0.7 x 13^2 = 35.49
   t = -15: A = the 4 water, muA = -22.5, wA = 0.4; B = the 6 land, muB = -8.17, wB = 0.6.
   sigma_B^2 = 0.24 x 14.33^2 = 49.31  <- winner
   t = -8.5: A = 7 pixels, muA = -16.86; B = {-7, -8, -6}, muB = -7.
   sigma_B^2 = 0.21 x 9.86^2 = 20.40
   Otsu cuts in the gap between -21 and -10. Correct.
   Check: total variance of all 10 = 50.89 = within (1.58) + between (49.31).

e) t = -19: A = 4 water, muA = -22.5, wA = 0.4; B = 6 others, muB = -11.5. sigma_B^2 = 0.24 x 11^2 = 29.04
   t = -11: A = water + farmland (7), muA = -19.71, wA = 0.7; B = bright land, muB = -7. sigma_B^2 = 0.21 x 12.71^2 = 33.95
   (Also t = -16.5: 30.25 and t = -15.5: 31.74.)

f) Otsu picks t = -11. It calls 7 pixels water; only 4 are. 1.75 times too much water.

g) The dark farmland made a third hump. Otsu always cuts into exactly two groups, so it cut at the biggest
   gap (farmland vs bright land), not the water gap.

h) Yes, same pattern: a cut near -10/-11 dB and about 3 times too much water. To prove it, look at the real L-band
   histogram: is there a third hump (or a long shoulder) of dark farmland between water and bright land? And does
   S-band show two clean humps instead? That is lesson 2, on the real Bihar data. If it holds, a number that measures
   "how two-humped is this histogram" could warn BEFORE thresholding. That is the seed of a method.
