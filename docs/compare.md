# Demo — `Hamburgefonstiv`

The Demo font's numeric signature beside the four system fonts a designer reaches
for, on macOS. Demo is read with `font qualities`; each reference font is read with
`font measure --against`, which reports vertical metrics, the advance spread, stems
and sidebearings, set width, measured overshoot, kerning, the ink's mass-centre and
the measured terminal shapes — the serif share (what fraction of stroke feet are
serifed) and the mean flare (a terminal's width over its stem, 1.0 for a butt or
round, wider for a serif).
Each measured quality is reported as its median with the 10th and 90th percentile
in brackets — the headline a designer reads a distribution by; `font qualities
--detailed` adds the full p5/10/25/50/75/90/95 fan. The mean and stddev stay in the
reply beside them. What a built font does not store — the declared terminals, the
overshoot rule, pen angle and join thinning — is design-only and stays blank for
them; the terminal shapes are read off its outlines, so they are filled in. A
`.ttc` collection is read at its first face.

![Demo renders “Hamburgefonstiv”](compare-demo.png)

![The same word in Helvetica, Arial, Avenir Next and Futura](compare-reference.png)

| quality | Demo | Helvetica | Arial | Avenir Next | Futura |
|---|---:|---:|---:|---:|---:|
| x-height / upm | 0.500 | 0.523 | 0.519 | 0.498 | 0.482 |
| cap height / upm | 0.700 | 0.717 | 0.716 | 0.708 | 0.761 |
| ascender / upm | 0.800 | 0.770 | 0.905 | 1.000 | 1.039 |
| descender / upm | -0.250 | -0.230 | -0.212 | -0.366 | -0.260 |
| stem weight / upm | 0.080 | — | — | — | — |
| stem median (p10–p90) | 83.800 (80.000–90.500) | 192.000 (173.000–213.000) | 191.900 (177.100–202.800) | 167.400 (153.200–202.400) | 233.000 (222.100–258.500) |
| set width median / upm (p10–p90) | 0.580 (0.260–0.700) | 0.556 (0.278–0.778) | 0.556 (0.278–0.778) | 0.617 (0.318–0.811) | 0.583 (0.309–0.843) |
| left sidebearing median (p10–p90) | 50.000 (0.000–60.000) | 80.000 (21.000–173.200) | 80.000 (0.000–161.000) | 39.000 (-14.000–73.000) | 102.000 (8.000–185.000) |
| right sidebearing median (p10–p90) | 49.900 (0.000–70.000) | 81.000 (19.200–152.000) | 85.000 (-3.000–157.400) | 39.000 (-20.000–66.400) | 100.000 (3.000–185.000) |
| overshoot rule | 10.000 | — | — | — | — |
| measured overshoot | 20.000 | 23.250 | 17.875 | 23.875 | 42.375 |
| pen angle (deg) | 0.000 | — | — | — | — |
| italic angle (deg) | 0.000 | — | — | — | — |
| terminal default | butt | — | — | — | — |
| serif share (terminals measured) | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| mean flare ratio | 1.000 | 0.997 | 0.997 | 1.000 | 0.998 |
| join thinning | 0.150 | — | — | — | — |
| kerning pairs | 0 | 104 | 104 | 5339 | 2094 |
| kerning median magnitude (p10–p90) | — | 112.000 (36.000–227.000) | 113.000 (37.000–227.000) | 18.000 (12.000–78.000) | 41.000 (14.000–104.000) |

The reference fonts were read from:

- Helvetica — `/System/Library/Fonts/Helvetica.ttc`
- Arial — `/System/Library/Fonts/Supplemental/Arial.ttf`
- Avenir Next — `/System/Library/Fonts/Avenir Next.ttc`
- Futura — `/System/Library/Fonts/Supplemental/Futura.ttc`

The reference fonts are read from the macOS system fonts named below, not bundled
here; the images are rendered output of those fonts, not the font software. Do not
commit or serve the font files themselves.
