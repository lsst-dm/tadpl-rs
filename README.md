# tadpl

A read-only, wasm-compatible Rust reader for image files written by the Python `tadpl` package.
The design is in [design spec](docs/superpowers/specs/2026-11-06-tadpl-rust-reader-design.md).

## Example

```rust
let mi = tadpl::MaskedImage::read("visit.fits")?;
let (ra, dec) = mi.sky_projection.as_ref().unwrap().pixel_to_sky(&[100.0], &[200.0])?;
let saturated = mi.mask.get("SATURATED");
let bbox = tadpl::Bbox {
    y: tadpl::Interval { start: 100, stop: 164 },
    x: tadpl::Interval { start: 200, stop: 264 },
};
let cutout = mi.subset(&bbox)?;
```
