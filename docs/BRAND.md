# Lauwk brand assets

## Primary mark

`assets/lauwk-logo.svg` is the current square, circular-badge logo: the duck mascot wearing a hat, in ivory and orange on deep teal. Keep the mark text-free and preserve its proportions.

## Mobile application icon

Mobile launchers do not all display icons in the same shape. Android adaptive icons should therefore use separate layers rather than baking a circle, rounded square or device mask into the artwork:

- Foreground: `assets/app-icon-foreground.svg` (transparent canvas; mascot only).
- Background: `assets/app-icon-background.svg` (solid deep teal).

The launcher applies its own mask and safe-area crop. Keep the mascot centered with sufficient breathing room; test the exported icon on multiple masks and densities before release. Do not assume every Android launcher uses the same visible shape.

## Palette

- Deep teal: `#092B29`
- Ivory: `#F6F2E9`
- Orange: `#F5A623`

These are initial brand assets, not final platform exports. Generate and validate the required raster sizes and platform bundles as part of the mobile release process. The web launch remains the first delivery target.
