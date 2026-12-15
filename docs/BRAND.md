# Lauwk brand assets

## Primary mark

`assets/lauwk-logo.svg` is a clean, scalable vector redraw traced from the approved duck-with-hat reference. The artwork uses a circular deep-teal field, ivory duck and hat, dark eye, and orange beak. Keep the symbol text-free and preserve its proportions.

## Mobile application icon

Android adaptive icons use separate layers rather than baking a launcher mask into the artwork:

- Foreground: `assets/app-icon-foreground.svg` (transparent canvas; mascot only).
- Background: `assets/app-icon-background.svg` (solid deep teal).

The launcher applies its own mask and safe-area crop. Export and test the icon on multiple masks and densities before release.

## Palette

- Deep teal: `#062D2B`
- Ivory: `#F8F4EA`
- Orange: `#F5A21A`

The SVGs use vector paths rather than embedded raster images. Generate and validate raster sizes and platform bundles as part of the mobile release process. The web launch remains the first delivery target.
