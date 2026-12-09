# assets

App icon for loveletter: an aged cream envelope, lying flat, sealed shut with a filled heart-shaped red wax seal.

| File | Purpose |
| --- | --- |
| `logo.svg` | Master icon. Self-contained SVG (gradients + filters, no external fonts/images), 1024x1024 viewBox, transparent background; the letter is scaled to fill the canvas with only the cast shadow near the edge. |
| `logo-simple.svg` | Flat 32x32 mark (3 colours, no filters) for 16-32 px and monochrome uses; recolour the fills as needed. |
| `icon-1024.png` | `logo.svg` rasterized with `rsvg-convert`. |
| `icon-256.png` | 256 px downscale for the GTK `.desktop` icon. |
| `Loveletter.ico` | Windows icon in six sizes: 16, 24 and 32 px from `logo-simple.svg`, 48, 64 and 256 px from `icon-1024.png`. The Windows app shows it in its title bar and on the taskbar, and the program file carries it. |
| `icons/hicolor/256x256/apps/loveletter.png` | The same picture as `icon-256.png`, where a Linux icon theme looks for the icon `loveletter`. |
| `nettsundere.loveletter.desktop` | The desktop entry of the Linux app; it names the icon `loveletter`. |
| `Loveletter.icns` | macOS icon bundle built from `icon-1024.png` with `sips` + `iconutil`. |

`screenshots/` holds the pictures at the top of the project's README: `cli.svg`, `macos.png`, `linux.png` and `windows.png`. `cargo xtask picture --out assets/screenshots` takes them again.

Regenerate:

```sh
rsvg-convert -w 1024 -h 1024 assets/logo.svg -o assets/icon-1024.png
sips -z 256 256 assets/icon-1024.png --out assets/icon-256.png
# build Loveletter.iconset (icon_16x16.png ... icon_512x512@2x.png) with sips -z, then:
iconutil -c icns Loveletter.iconset -o assets/Loveletter.icns
# Loveletter.ico: an ICO file whose six entries are PNG files, 16/24/32 px
# from `rsvg-convert -w N -h N assets/logo-simple.svg` and 48/64/256 px from
# `sips -z N N assets/icon-1024.png`
```
