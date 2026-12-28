# iced_graphics patch

Source: `iced/graphics` of github.com/pop-os/libcosmic at the revision in the root `Cargo.lock` (b713738b).

Changes:

- `src/damage.rs`: `group` ends with `merge_close`, which keeps merging any two damage regions whose union adds at
  most `AREA_THRESHOLD` of uncovered area. Upstream merges only neighbors in distance order, so a scrolling list of
  rows leaves hundreds of separate regions and the software renderer pays a fixed cost for each.
- `src/text/paragraph.rs`: `with_spans` passes the ellipsis setting on. Upstream drops it, so rich text that is too long
  is cut without one.
- `src/text.rs`, `src/text/paragraph.rs`, `src/damage.rs`: letters can lean out of the width that is measured for their
  row, up to 6 px here, a bold slanted W of 29 px. `Weak::min_bounds` has that room at the right, and `Text::visible_bounds` and `group` add it at the
  left. Upstream does not paint that part again, so a faint column of an old letter stays, or one of a new letter is
  missing. It also paints a paragraph without a clip when its measured width lies within the damage. Where the damage
  ends between the measured width and the ink, the ink comes on top of the old one and is too strong.
- `src/damage.rs`, `src/viewport.rs`: the regions of `group` end on whole pixels of the screen, at any scale. The software
  renderer clears only pixels whose center is in a region, and the soft edge of a shape in one that is not cleared comes on
  top of the old one, or goes missing where the pixel is cleared and the shape lies beyond the region. `group` is given
  regions and the window in logical pixels, without the scale. `iced_tiny_skia` asks `Viewport::logical_size` for the window
  right before it calls `group`, so that function leaves the scale for it, per thread. Upstream should give `group` the scale.
- `src/lib.rs`: `#![allow(unused_imports)]`, since two imports are unused with the features the app builds with.
- `Cargo.toml`: the workspace inheritance is written out so the crate builds outside libcosmic's workspace.

Effect, a list of 5,000 rows scrolling in the software renderer, p95 work per frame:
scale 1 16.2 ms to 5.2 ms, scale 2 52.9 ms to 15.2 ms.

Drop this folder and the `[patch]` entry in the root `Cargo.toml` when the pinned libcosmic carries the same fixes.
