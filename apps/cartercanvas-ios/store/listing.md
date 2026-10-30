# CarterCanvas: App Store listing

What to enter in App Store Connect for CarterCanvas (iPhone and iPad; also runs on Apple silicon
Macs as "Designed for iPad"). Length limits are App Store Connect's.

## App record

| Field | Value |
|---|---|
| Platform | iOS |
| Name (30) | CarterCanvas: Photo Editor |
| Primary language | English (U.S.) |
| Bundle ID | `com.carterware.cartercanvas` |
| SKU | `cartercanvas-ios` |
| User access | Full access |
| Price | Free (no in-app purchases) |
| Availability | All countries and regions |
| Mac (Designed for iPad) | Available on Apple silicon Macs: yes |

## App information

| Field | Value |
|---|---|
| Subtitle (30) | Layers, masks & PSD editing |
| Primary category | Photo & Video |
| Secondary category | Graphics & Design |
| Content rights | Contains no third-party content |
| Age rating | 4+ (every questionnaire answer "None" / "No") |
| Copyright | 2026 CarterWare |
| Support URL | https://tweaks.carterware.net |
| Marketing URL | https://carterware.net |
| Privacy policy URL | the published copy of `store/privacy.md` (see below) |

The privacy policy must be at a public URL before submission. Either publish `store/privacy.md` on
carterware.net (for example `https://carterware.net/cartercanvas/privacy`) or push this
repository and use
`https://github.com/carterisanartist/cartercanvas/blob/carterware/main/apps/cartercanvas-ios/store/privacy.md`.

## App privacy

Data collection: **"No, we do not collect data from this app."** (No account, analytics, ads or
network requests of its own; `xcode/CarterCanvas/Resources/PrivacyInfo.xcprivacy` declares no
tracking and no collected data types.)

## Export compliance

`ITSAppUsesNonExemptEncryption` is `false` in `Info.plist`, so no questions are asked per build.

## Version information

Promotional text (170):

> A full layered photo editor in your pocket: layers, masks, adjustments, brushes and PSD files,
> with no account, no ads and no subscription.

Description (4000):

> CarterCanvas is a serious, layered image editor for iPhone and iPad. Retouch photos, build
> composites and paint, then save your work as a layered PSD or export it for anywhere.
>
> LAYERS AND MASKS
> • Unlimited layers with blend modes, opacity, fill and groups
> • Layer masks, clipping masks and quick mask
> • Non-destructive adjustment layers: levels, curves, hue/saturation, color balance and more
> • Layer styles: shadows, glows, strokes and overlays
>
> SELECT, RETOUCH AND TRANSFORM
> • Marquee, lasso, magic wand, quick selection and object selection
> • Spot healing, healing, patch, clone stamp and remove
> • Free transform, crop, perspective crop and content-aware move
>
> PAINT AND DRAW
> • A pressure-sensitive brush engine with Apple Pencil support
> • Brush, pencil, mixer brush, eraser, gradient and paint bucket
> • Dodge, burn, sponge, blur, sharpen and smudge
> • Type, pen paths and shapes
>
> FILES THE WAY YOU WORK
> • Open and save layered PSD and PSB files
> • Open PNG, JPEG, HEIC, TIFF, WebP, AVIF, GIF, BMP and camera RAW
> • 8, 16 and 32 bits per channel; RGB, grayscale, CMYK and Lab
> • Works with the Files app, iCloud Drive and the share sheet
>
> MADE FOR TOUCH
> • On iPhone, the canvas gets the whole screen: tools and panels sit at the bottom, in thumb
>   reach
> • On iPad, a full desktop-class workspace with docked panels
> • Pinch to zoom and rotate, two-finger tap to undo
>
> PRIVATE BY DESIGN
> Everything happens on your device. No account, no ads, no tracking, no subscription.

Keywords (100):

> photo editor,layers,psd,mask,retouch,brush,raw,heic,healing,clone,selection,adjustment,draw

What's new (first version): "First release."

## App Review information

- Sign-in required: no.
- Notes:

> CarterCanvas needs no account. Tap "New document…" on the Home screen (or open any image from
> Files) to start. On iPhone the tools are in the strip at the bottom; long-press a tool for its
> related tools. The tabs below it open the Layers, Properties, Color, Brushes, History and
> Navigator panels. On iPad the panels are docked at the right.

## Screenshots

Required sets: iPhone 6.9" (1320 × 2868, the iPhone 17 Pro Max simulator) and iPad 13"
(2064 × 2752, the iPad Pro 13-inch (M5) simulator). Take them with `tools/run-sim.sh` and
`tools/ccctl.py screenshot`, using public-domain art only.
