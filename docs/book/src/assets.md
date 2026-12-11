# Assets — what ships beside the code

```
assets/
  art/PROVENANCE.md
  art/delver_female.png, delver_male.png, oathwarden.png
  art/vista_stratum1.png
  fonts/LiberationMono-Regular.ttf
  fonts/LiberationSans-Regular.ttf, LiberationSans-Bold.ttf
```

## The decisions

- **Assets live in the repo, at the root, named by the manifest.**
  `[package.metadata.android]` points at `assets/`, and the desktop
  build reads the same directory. One asset tree for every platform
  is the same one-source discipline as the lib/bin split.
- **Provenance is a file, not a memory.** `art/PROVENANCE.md` records
  where the art came from. In an estate where generated and authored
  media mix, the provenance file is what makes an asset auditable
  later — its presence in a four-file art directory is the standard
  being set while the directory is small enough to retrofit cheaply.
- **Fonts are Liberation (metric-compatible, openly licensed).**
  Shipping fonts rather than trusting system fonts is a rendering-
  determinism decision: text metrics are layout, and layout is
  gameplay in a game made of text. The licence choice keeps the
  game's own free-release model clean.
- **What is absent:** no asset pipeline, no compression or atlas
  step, no hot-loading. Four images and three fonts do not earn a
  pipeline; when the art census grows past what a directory listing
  can audit, that is the trigger — the same split-by-gravity rule as
  the source layout.
