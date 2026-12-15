# Lauwk brand assets

## Primary mark

`assets/lauwk-logo.svg` is a clean vector redraw of the approved duck-with-hat artwork. It preserves the reference composition: circular deep-teal field, ivory duck and hat, dark eye, and orange beak. Keep the symbol text-free and preserve its proportions.

## Mobile application icon

Android adaptive icons use separate layers rather than baking a circle, rounded square or device mask into the artwork:

- Foreground: `assets/app-icon-foreground.svg` (transparent canvas; mascot only).
- Background: `assets/app-icon-background.svg` (solid deep teal).

The launcher applies its own mask and safe-area crop. Keep the mascot centered with sufficient breathing room; test exported icons on multiple masks and densities.

## Palette

- Deep teal: `#062B29`
- Ivory: `#F9F4EA`
- Orange: `#F89D11`

Generate and validate raster sizes and platform bundles as part of the mobile release process. The web launch remains the first delivery target.
