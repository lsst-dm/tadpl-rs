# tadpl Rust Reader Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A standalone, read-only, wasm-compatible Rust crate `tadpl` that opens image products written by the Python `tadpl` and `lsst.images` packages, as FITS or JSON archives, and returns a `MaskedImage` (image, mask with named planes, variance, AST sky projection).
It is built so that more archive formats, a writer, and product crates such as `lsst-images-rs` can be added later without reworking it.
The plan also makes the Python change in `tadpl` (and the matching one in `lsst/images`) that its real-data fixtures need.

**Architecture:**
The crate reads the whole file into memory.
A format-neutral `InputArchive` trait, mirroring Python's, separates the tree from the archive that holds its binary parts.
FITS and JSON are its two backends, each behind a default cargo feature.
For FITS, fitsrs walks the HDUs and decompresses pixels, and the tree is read straight from the `JSON` HDU's heap.
Trees are parsed with `json5` into hand-written serde types for the masked-image core only.
Those types also serialize and keep every field of the core nodes, so a later writer can reuse them.
Per-node schema stamps gate what is read; the crate knows no product schema except its own `masked_image`.
Public `from_model` constructors and the `MaskedImageTree` trait let a product crate build its own types around a `MaskedImage` (spec, Designing for later work).
The sky projection is rebuilt with the pure-Rust `starlink-ast`.
Tests are data-driven: a Python script, run in the LSST stack, writes FITS fixtures and reference JSON (pixels, mask bits, sky coordinates) that the Rust tests compare against.

**Tech Stack:** Rust 2024 edition (MSRV 1.88, for `let` chains; `starlink-ast` needs 1.87), `fitsrs` (git, the local clone `/Users/timj/work/lsst/pipelines/fitsrs` at rev `bc9616c` on branch `issue-49-pr53`, which is PR #52, the issue #49 fixes and PR #53; see Task 1 Step 2 and Execution notes), `starlink-ast` (git `Starlink/starlink-ast-rs` at rev `190f103`), `serde`, `json5`, `ndarray`, `thiserror`; Python 3 with `tadpl` and `lsst.images` in the EUPS stack for fixtures.; `prek` runs the hooks in `.pre-commit-config.yaml`, as in starlink-ast-rs

**Spec:** `docs/superpowers/specs/2026-11-06-tadpl-rust-reader-design.md` (in this repository). Read it before any task; it holds the file-format facts this plan cites.

## Global Constraints

- Crate repository at `/Users/timj/work/lsst/pipelines/tadpl-rs` (already `git init`ed; this plan and the spec live in it), crate name `tadpl`; no remote; never push.
- The Python repositories are `tadpl` at `/Users/timj/work/lsst/pipelines/tadpl` (generic models, `tadpl-admin`) and `lsst/images` at `/Users/timj/work/lsst/pipelines/images` (Rubin products, built on `tadpl`).
  Their paths in this plan and the spec start with `tadpl/` or `images/` to say which; inside a task that names one repository, paths are relative to it.
- Pure Rust; `cargo build --lib --target wasm32-unknown-unknown` and `cargo check --lib --no-default-features` must succeed after every task from Task 1 on.
- Backend code lives in `src/archive/<format>.rs` behind its cargo feature (`fits`, `json`), and no other module uses a backend directly; the core works through `InputArchive`.
- Everything a product crate needs is `pub`: the archive trait and `open_archive`, the serde models, `check_stamp`, `MaskedImageTree`, and the `from_model` constructors.
  Nothing in the crate names a product schema other than `masked_image`.
- No threads; no `std::fs` outside `MaskedImage::read`, which is `#[cfg(not(target_arch = "wasm32"))]`.
- Tooling follows starlink-ast-rs (local checkout `/Users/timj/work/lsst/starlink-astrs`, branch `main`): `prek` runs the hooks in `.pre-commit-config.yaml` on every commit, and `prek run --all-files` must be clean after every task.
  The hooks are file hygiene, `cargo fmt`, `cargo clippy --all-targets` and `cargo doc --no-deps`.
  The `[lints]` table in `Cargo.toml` denies rustc warnings, clippy's default groups and rustdoc's lints, so plain `cargo` commands are as strict as CI.
  Never bypass a hook with `--no-verify`.
- Run `cargo check` after edits before trusting rust-analyzer.
- Python changes in `tadpl` or `lsst/images` must be ruff- and mypy-clean; use a branch, never `main` (ask the user for the `DM-` ticket number for the branch name and news fragment).
- Code comments and docstrings describe the code, never the plan or its history.
- Record every bug or quirk found in the Python packages under Python Issues for Upstreaming, in the same commit as the work that found it.
- One sentence per line in Markdown; American spelling.
- Commit messages end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`; fixups use `git commit --fixup`.
- Version rule (spec, Versioning): reject a node when its `min_read_version` exceeds the supported major of its schema; supported majors are 1 for `image`, `mask`, `sky_projection`, `transform` and `masked_image`.
  Any other product opens on its node checks alone (spec, Which products open).
  The FITS container version `FMTVER` must be at most 1.
- Pixel values against Python are compared bitwise (NaN-aware), except quantized (lossy) pixels: those must agree within two f32 ULPs or 2.5e-7 × the plane's largest `ZSCALE`, whichever is larger.
  Without a fused multiply-add in fitsrs, their last-bit rounding differs from astropy's CFITSIO (spec, Risks and unknowns).
  `ZZERO` is about 2^31 × `ZSCALE`, so half an f64 ULP of it is about 2.4e-7 × `ZSCALE`, which bounds the difference for values near zero.
- Sky-coordinate tolerance against Python: 1 milliarcsecond = `4.848_136_811_095_36e-9` rad; inverse (sky to pixel) tolerance 0.005 pixel.
- Pixel output of `pixel_to_sky` is ICRS radians with RA wrapped into `[0, 2π)` (`rem_euclid(TAU)`), Dec unchanged.
- Rust toolchain: the shell's LSST conda environment supplies `cargo` and `rustc` (and exports `RUSTC`, `CARGO`, `RUSTUP_HOME`, `CARGO_BUILD_TARGET` and `CARGO_BUILD_RUSTFLAGS`); native builds, tests and the hooks use it.
  It has no wasm32 standard library, so wasm builds use rustup's `stable` toolchain in a cleaned environment:
  `env -u RUSTC -u CARGO -u CARGO_BUILD_TARGET -u CARGO_BUILD_RUSTFLAGS -u CARGO_CONFIG -u RUSTUP_HOME -u CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER CARGO_HOME=$HOME/.cargo PATH=/opt/homebrew/opt/rustup/bin:/usr/bin:/bin rustup run stable cargo build --lib --target wasm32-unknown-unknown`.
- Python scripts run in the EUPS stack environment with both checkouts set up: `tadpl` first, then `lsst/images` with `setup -k` so that it keeps that `tadpl` (its table file requires `tadpl`; see the `lsst-eups` skill).

## Review Focus

Failure modes the spec implies but its tests would not exercise, most likely first.
Each has a test in the task named.

1. Quantized `RICE_1` + `SUBTRACTIVE_DITHER_2` pixels, as in DP2 visit images, must match Python, including pixels that are exactly zero — fixture variant `lossy` (Task 2), read in Task 5 and Task 8.
   fitsrs master gets this wrong (fitsrs issue #49).
2. Images with `NaN` pixels (NO_DATA regions) must read back as `NaN`, not error or zero — fixture variant `nan` (Task 2), compared NaN-aware (Task 8).
3. Masks with more than 31 planes are split over several int32 HDUs, and `null` placeholders shift bit positions — synthetic 40-plane unpack test (Task 6).
4. Non-zero image origin (`yx0`) must shift both pixel indices and the GRID frame correctly — cell coadd fixture has `yx0 = (48, 36)`; GRID test (Task 7).
5. Tile shapes other than one row, with partial edge tiles, must reassemble in image order — fixture variant `tiled` with tile shape (5, 7) on 16×16 (Task 2), `place_pixels` unit tests (Task 5).
6. Uncompressed `IMAGE` HDUs (compression disabled at write time) must read like compressed ones — fixture variant `uncompressed` (Task 2), read in Task 5 and Task 8.
7. Core node models that drop a field would make a later writer lose data silently — no-unknown-fields test over every fixture (Task 3, and Task 5 for FITS trees).
8. A product crate must be able to wrap a `MaskedImage` using only the public API — stand-in product test outside the crate (Task 8).

---

## Python Issues for Upstreaming

This section lists bugs and quirks found in the Python `tadpl` and `lsst.images` packages while building this crate, so they can be reported or fixed upstream later.
Add an entry whenever a task finds one, in the same commit as the work that found it, and update an entry's status when it changes.
Do not change the Python code outside Task 9 without asking the user.
When the crate has to accommodate one of these behaviors, its code comment describes the Python behavior itself, not this list.
Problems in other dependencies are recorded elsewhere: `fitsrs` decoding is covered in the spec's Risks and unknowns and in fitsrs issue #49.

Each entry gives:
- a one-line summary and the package;
- where it is (file and function, or schema and field);
- what happens, and what the crate does about it, if anything;
- its status: `open`, `to confirm` (it may be intended), `reported` (with the ticket or issue), or `fixed upstream` (with the version or commit);
- when and where it was found (date, and task or spec section).

1. **Frozen product schemas are not strict JSON** (`tadpl-admin schemas` output for `lsst.images` models).
   - Where: `images/schemas/visit_image/visit_image-1.1.0.json` and `images/schemas/difference_image/difference_image-1.3.0.json` each contain 61 `"default": NaN` values (counted 2026-12-16).
   - Effect: standard JSON Schema tools, including `typify`, cannot parse these files.
     The `typify` spike stripped the values first (spec, Models generated from the JSON schemas).
   - Status: open.
   - Found: 2026-11-06, `typify` spike.
2. **Plain unions have no discriminators** (`tadpl`, `lsst.images`).
   - Where: pydantic plain unions (`anyOf` of object or array shapes), such as the `"ICRS"`-or-frame list entries, polygon coordinates and the four shapes of image `data`.
   - Effect: code generators cannot tell the alternatives apart; `typify` parsed inline image `data` silently wrong.
     The crate hand-writes untagged enums for these.
   - Status: open.
   - Found: 2026-11-06, `typify` spike.
3. **The JSON tree uses non-standard `NaN` and `Infinity` tokens** (`tadpl` serialization).
   - Where: the `JSON` HDU, for example `summary_stats` in visit images.
     `ArchiveTree` in `tadpl/python/tadpl/serialization/_common.py`, the base of every archive tree, sets pydantic's `ser_json_inf_nan="constants"`.
   - Effect: strict JSON parsers such as `serde_json` reject the whole document.
     The crate parses it with `json5`.
   - Status: to confirm (set deliberately; the question is whether non-Python readers should get strict JSON).
   - Found: 2026-11-06, design (spec, The JSON HDU).
4. **Published schemas do not describe FITS pointer fields** (`tadpl`).
   - Where: generic models such as `ImageSerializationModel[P]` are published with `P = ArrayReferenceModel`, but FITS files use the `{column, row}` pointer model for `P`.
   - Effect: types generated from the schemas would mistype those fields when reading FITS files.
   - Status: to confirm.
   - Found: 2026-11-06, design (spec, Can serde represent these models?).
5. **`tadpl-admin minify` cannot pass options to minifiers** (`tadpl`).
   - Where: `tadpl/python/tadpl/tests/_minify_for_fixtures.py`, `minify()`, which calls the registered minifier with the object alone.
   - Effect: the real sky projection cannot be kept when minifying visit and difference images.
   - Status: fixed by Task 9 on the `tickets/DM-57505` branch of `tadpl` (not yet merged).
   - Found: 2026-12-16, plan update for the package split.
6. **The `lsst.images` minifier uses `tadpl` private code** (`lsst.images`).
   - Where: `_linear_approx_projection` in `images/python/lsst/images/tests/_minify_for_fixtures.py` uses `Transform._ast_mapping` and `tadpl._transforms._ast.PolyMap`.
   - Effect: a private change in `tadpl` can break `lsst.images`.
   - Status: fixed by Task 9 on the `tickets/DM-57505` branches (not yet merged): the fit is the public `SkyProjection.linear_approx`.
   - Found: 2026-12-16, plan update for the package split.
7. **No public way to replace a product's sky projection** (`tadpl`, `lsst.images`).
   - Where: `Image.view(sky_projection=...)` exists, but `MaskedImage` and products such as `VisitImage` have no equivalent, so `_subset_visit_image` rebuilds the whole `VisitImage` from its components.
   - Effect: any code that swaps a projection must know every component of the product type.
     The crate does not need this.
   - Status: open.
   - Found: 2026-12-16, Task 9 design.
8. **Core schemas are frozen in both repositories** (`tadpl`, `lsst.images`).
   - Where: `images/schemas/{image,mask,masked_image,sky_projection,transform}/` hold byte-identical copies of the frozen schemas in `tadpl/schemas/` (checked 2026-12-16).
   - Effect: the two copies can drift apart.
     The crate copies its JSON fixtures, not these schemas, so it is not affected.
   - Status: to confirm (the copies may be intended).
   - Found: 2026-12-16, plan update for the package split.
9. **Files do not declare the models they extend** (`tadpl`).
   - Where: `DATAMODL` and the top-level `schema_url` name only the product schema, and `tree_class_for_info` in `tadpl/python/tadpl/serialization/_io.py` rejects a schema that no installed package registers.
   - Effect: a reader that does not know a product cannot tell that it extends `masked_image` without fetching its JSON schema, and Python cannot open a visit image at all without `lsst.images` installed.
     The crate finds the core from the node stamps instead (spec, Which products open).
   - Proposal (under discussion, 2026-12-16): a FITS primary-header keyword `TADPLMDL` with the schema URL of the nearest `tadpl` model the product extends, mirrored in the tree for JSON and NDF.
     Open points, including how a reader learns the base's `min_read_version`, are in the spec (A declared `tadpl` base model).
   - Status: open.
   - Found: 2026-12-16, design discussion of product crates.

## Execution notes

Executed 2026-12-16 to 2026-12-17 on branch `rust-reader`.
Where execution departed from the task text below, this list is the record.

- fitsrs pin: tile-compressed `int32` pixels were scaled through `f32`, which loses mask planes 24–30, so the pin moved to the local branch `issue-49-pr53` (rev `bc9616c`), which adds fitsrs PR #53.
  Task 5b's fixture fails at the old pin and passes at the new one.
- Task 5: fitsrs yields each tile-compressed pixel with its global index, so `src/archive/tiles.rs` and `untile` were not built; `place_pixels` in `src/archive/fits.rs` places each pixel by index and rejects out-of-range, repeated and missing pixels.
  Images with non-identity `BSCALE`/`BZERO`, and tile-compressed `float64` images (fitsrs yields them as `f32`), are refused as unsupported.
- Task 5b (added): a fixture whose mask sets planes in the top bits of an `int32` element, with a test that reads them exactly.
- Task 7: a stored FrameSet stays a FrameSet as its step, the GRID FrameSet's sky frame leaves `System` unset as Python's `SkyFrame("")` does, points AST cannot convert become `NaN`, empty input gives empty output, coordinates are standardized as Python's `Transform.apply_forward`/`apply_inverse` do, and the pixel-unit and ICRS checks apply only to `pixel_to_sky`, as in `SkyProjection.__init__`.
- Task 8b (added): `Image`, `Mask` and `MaskedImage` gain `subset(&Bbox)`, as Python's `__getitem__` with a `Box`, with `Interval`/`Bbox` `contains` and `slice_within` and `Error::OutOfBounds`.
- Task 8c (added): `MaskedImage::new` checks the variance unit against the image unit through AST's unit support, as Python's `MaskedImage.__init__` does, and fills in a missing variance unit with AST's normalized square of the image unit.
- Task 9 used ticket DM-57505: `tadpl` 7908e75 and `lsst.images` f969abf on `tickets/DM-57505`, not merged.
- Task 10 used a DP2 visit image and a DP2 cell coadd supplied by the user; `make_fixtures.py` takes one path per `--real`.
- Final review fixes (2026-12-17), one line per change:
  - `Interval` and `Bbox` have private fields, validating constructors and a validating `Deserialize`, with Python's positive-size rule; zero-size planes are refused.
  - `MaskedImage` requires its three planes to share one box, and the variance to carry no unit when the image has none, as `MaskedImage.__init__` does; `MaskedImage::new` lets product crates build one with that check.
  - `Image` and `MaskedImage` have private fields and accessors, and every node keeps its `metadata` and `butler_info`.
  - The archive's schema URL is checked with a port of Python's `ArchiveInfo.from_schema_url` (`urllib.parse` rules included), and every node must carry `schema_version`, as Python requires of trees read from an archive.
  - Masks are laid out as Python lays them out for every declared integer dtype (`MaskArray`, `MaskSchema`, `MaskPlaneBit`), and the stored chunks are unpacked as `Mask.update` does.
  - Every array is read through `InputArchive::get_array`, which takes a borrowed `ArrayModel`; the FITS backend refuses inline arrays and the JSON backend references, with Python's messages.
  - `parse_tree` refuses trees nesting deeper than 201 levels, the limit of Python's JSON parser before parsing, so hostile JSON cannot exhaust the stack.
  - File-sized buffers are reserved fallibly after checked size arithmetic, so an impossible size is `Error::Invalid`, not a panic or an abort.
  - FITS array sources are parsed with Python's `FITS_SOURCE_REGEX` grammar, with its Unicode `\w` and `\d` classes as generated tables.
  - The GRID FrameSet's pixel frame has the unit `pix`, as Python sets it, and a test checks every frame's `Ident`, `Domain`, `Unit` and `Label` against Python's.
  - One table of nodes drives the tests for missing `schema_version`, missing `schema_url` and a too-new `min_read_version` on every node.
  - MSRV is 1.88, `starlink-ast` is pinned to rev `190f103` in the manifest, backend-dependent tests are gated by feature, and CI runs the tests with no backend, each backend alone, and the MSRV toolchain.

---

## File Structure

`tadpl` (`/Users/timj/work/lsst/pipelines/tadpl`):

- Modify `python/tadpl/_transforms/_sky_projection.py`: `SkyProjection.linear_approx`.
- Modify `python/tadpl/tests/_minify_for_fixtures.py`: `minify()` gains `linearize_projection`.
- Modify `python/tadpl/cli/_minify.py`: `--keep-projection` flag.
- Modify `tests/test_transforms.py`, `tests/test_serialization_backends.py`, `tests/test_cli.py`: tests for the above.
- Create `doc/changes/DM-NNNNN.feature.md`.

`lsst/images` (`/Users/timj/work/lsst/pipelines/images`):

- Modify `python/lsst/images/tests/_minify_for_fixtures.py`: use `SkyProjection.linear_approx`; remove the local copy of the fit.
- Create `doc/changes/DM-NNNNN.misc.md`.

`tadpl-rs` (this repository):

| Path | Responsibility |
|---|---|
| `Cargo.toml`, `README.md`, `.github/workflows/ci.yml` | Package, docs, CI (test, clippy, fmt, doc, wasm32 build). |
| `.pre-commit-config.yaml`, `rust-toolchain.toml`, `rustfmt.toml`, `.cargo/config.toml` | Hooks run by `prek`, toolchain pin, formatter edition, cargo aliases; modeled on starlink-ast-rs. |
| `src/lib.rs` | Module declarations and public re-exports. |
| `src/error.rs` | `Error` (`#[non_exhaustive]`), `Result`. |
| `src/geom.rs` | `Interval`, `Bbox`. |
| `src/model/mod.rs` | `parse_tree`, `SchemaId`, `parse_schema_url`, `Opaque`. |
| `src/model/array.rs` | `NumberType`, `ArraySource`, `ArrayReference`, `InlineArray`, `Nested`, `ArrayData`, `PlainArray`. |
| `src/model/image.rs`, `src/model/mask.rs`, `src/model/transform.rs` | Serde types for the core nodes, `PointerModel`. |
| `src/model/masked_image.rs` | `MaskedImageModel`, `MaskedImageTree`. |
| `src/version.rs` | `check_stamp`, `check_core`, `DataModel`. |
| `src/archive/mod.rs` | `InputArchive`, `ArchiveInfo`, `ArchiveFormat`, `TreeSource`, `NdArray`, `open_archive`, inline-array decoding. |
| `src/archive/fits.rs` | `FitsArchive` (feature `fits`): HDU index, JSON rows, image pixels. |
| `src/archive/json.rs` | `JsonArchive` (feature `json`). |
| `src/image.rs` | `ImageArray`, `Image`. |
| `src/mask.rs` | `MaskPlane`, `MaskSchema`, `Mask`, `unpack_chunks`. |
| `src/projection.rs` | `Transform`, `SkyProjection`. |
| `src/masked_image.rs` | `MaskedImage`. |
| `scripts/make_fixtures.py` | Writes `tests/data/{json,fits,reference}`. |
| `tests/common/mod.rs` | Reference loading and comparison helpers. |
| `tests/json_models.rs`, `tests/masked_image.rs` | Integration tests of public items; `pub(crate)` items are unit-tested in their own modules. |
| `tests/product_crate.rs` | A stand-in product type built only from the public API, as `lsst-images-rs` would build `VisitImage`. |

---

### Task 1: Crate scaffold, errors, geometry, CI

**Files:**
- Create: `Cargo.toml`, `src/lib.rs`, `src/error.rs`, `src/geom.rs`, `.github/workflows/ci.yml`, `README.md`, `.gitignore` (`/target`, `/.superpowers`), `.pre-commit-config.yaml`, `rust-toolchain.toml`, `rustfmt.toml`, `.cargo/config.toml`

**Interfaces:**
- Produces:

```rust
// src/error.rs
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("FITS error: {0}")] Fits(String),
    #[error("JSON error: {0}")] Json(String),
    #[error("AST error: {0}")] Ast(String),
    #[error("{schema} needs reader major {min_read_version}; this reader supports {supported}")]
    UnsupportedVersion { schema: String, min_read_version: u64, supported: u64 },
    #[error("not a masked image: {0}")] NotAMaskedImage(String),
    #[error("unsupported: {0}")] Unsupported(String),
    #[error("invalid file: {0}")] Invalid(String),
    #[error(transparent)] Io(#[from] std::io::Error),
}
pub type Result<T> = std::result::Result<T, Error>;
impl From<starlink_ast::error::AstError> for Error { /* Error::Ast(e.to_string()) */ }

// src/geom.rs — stop is exclusive; serde shape {"start": i64, "stop": i64}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Interval { pub start: i64, pub stop: i64 }
impl Interval { pub fn size(&self) -> usize }
// serde shape {"y": Interval, "x": Interval}; named Bbox to avoid shadowing std's Box
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Bbox { pub y: Interval, pub x: Interval }
impl Bbox {
    pub fn from_shape(shape: [usize; 2], yx0: [i64; 2]) -> Bbox; // shape and origin ordered (y, x)
    pub fn shape(&self) -> [usize; 2];                         // (ny, nx)
    pub fn start(&self) -> [i64; 2];                           // (y0, x0)
}
```

- [ ] **Step 1: Create the repo.** `cd /Users/timj/work/lsst/pipelines/tadpl-rs && cargo init --lib --name tadpl --edition 2024`; set `rust-version = "1.85"`, `license = "BSD-3-Clause"`, `description`.

- [ ] **Step 2: Dependencies.**
`cargo add serde --features derive && cargo add json5 ndarray thiserror`
fitsrs master decodes quantized floating-point tiles wrongly (fitsrs issue #49), so depend on the local clone that carries PR #52 and the issue #49 fixes, pinned by revision (decided by the user, 2026-12-16):
`fitsrs = { git = "file:///Users/timj/work/lsst/pipelines/fitsrs", rev = "fd67ba5523a97403263beb548562e8d1d6c17432", optional = true }`.
CI cannot fetch that clone; switch to a public URL when the fixes are merged upstream or published on a fork.
As executed, the pin moved to rev `bc9616c159f8d02786e9ba93caee736a497b56c6` (branch `issue-49-pr53`), which adds PR #53 (see Execution notes).
`cargo add starlink-ast --git https://github.com/Starlink/starlink-ast-rs`
Make `fitsrs` optional and declare the backend features in `Cargo.toml`: `[features] default = ["fits", "json"]`, `fits = ["dep:fitsrs"]`, `json = []`.

- [ ] **Step 3: Write the failing test** (unit test in `src/geom.rs`):

```rust
#[test]
fn bbox_json_round_trip_and_shape() {
    let b: Bbox = json5::from_str(r#"{"y": {"start": 48, "stop": 60}, "x": {"start": 36, "stop": 52}}"#).unwrap();
    assert_eq!(b.shape(), [12, 16]);
    assert_eq!(b.start(), [48, 36]);
    assert_eq!(Bbox::from_shape([12, 16], [48, 36]), b);
}
```

- [ ] **Step 4: Run it.** `cargo test bbox_json` → FAIL (types missing).

- [ ] **Step 5: Implement** `error.rs`, `geom.rs`, and `lib.rs` declaring them and re-exporting `Error`, `Result`, `Bbox`, `Interval`.

- [ ] **Step 6: Verify.** `cargo test` → PASS. `cargo check --lib --no-default-features` → success. `rustup target add wasm32-unknown-unknown --toolchain stable && rustup run stable cargo build --lib --target wasm32-unknown-unknown` → success. If a dependency fails to build for wasm32, stop and report which one.

- [ ] **Step 6a: Tooling.** Model each file on its starlink-ast-rs counterpart (`git -C /Users/timj/work/lsst/starlink-astrs show main:<file>`), keeping its explanatory comments where they apply to a single crate:
  - `rust-toolchain.toml`: `channel = "stable"`, `components = ["clippy", "rustfmt"]`, plus `targets = ["wasm32-unknown-unknown"]`.
  - `rustfmt.toml`: `edition = "2024"`.
  - `Cargo.toml` lints, as starlink-ast-rs's `[workspace.lints.*]` but for one crate: `[lints.rust] warnings = "deny"`, `[lints.clippy] all = { level = "deny", priority = -1 }`, `[lints.rustdoc] all = { level = "deny", priority = -1 }`.
  - `.cargo/config.toml`: aliases `lint = "clippy --all-targets"` and `fmt-check = "fmt --all -- --check"`.
  - `.pre-commit-config.yaml`: the `pre-commit/pre-commit-hooks` hooks (`trailing-whitespace`, `end-of-file-fixer`, `check-yaml`, `check-toml`, `check-merge-conflict`, `check-added-large-files` with `--maxkb=2048`) with a top-level `exclude` of `^tests/data/.*$`, because fixtures and references must stay byte-exact; and local `language: system`, `pass_filenames: false`, `types: [rust]` hooks `cargo fmt --all --`, `cargo clippy --all-targets --` and `cargo doc --no-deps`.
    The starlink-ast-specific `reanchor-citations` hook is not copied.
  - Install the hooks with `prek install`, then run `prek run --all-files` → all hooks pass.
- [ ] **Step 7: CI and README.** `.github/workflows/ci.yml`: one job on `ubuntu-latest` with `dtolnay/rust-toolchain@stable` (components `clippy, rustfmt`, target `wasm32-unknown-unknown`) and `env: RUSTFLAGS: "-D warnings"`, running `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo doc --no-deps`, `cargo test`, `cargo check --lib --no-default-features`, `cargo build --lib --target wasm32-unknown-unknown`. `README.md`: one paragraph on purpose and a link to the spec.

- [ ] **Step 8: Commit.** `git add -A && git commit -m "Scaffold tadpl crate with errors and geometry"`.

---

### Task 2: Fixture and reference generator

**Files:**
- Create: `scripts/make_fixtures.py`, `tests/data/json/**`, `tests/data/fits/*.fits`, `tests/data/reference/*.json`

**Interfaces:**
- Produces: `python scripts/make_fixtures.py --tadpl-repo PATH --images-repo PATH [--real FILE ...]` and these files, which later tasks read:
  - `tests/data/json/<schema>/<file>.json`: verbatim copies of every file under `<tadpl-repo>/tests/data/schemas/{masked_image,image,mask,sky_projection,transform}/` and `<images-repo>/tests/data/schemas/{visit_image,difference_image,cell_coadd,camera_frame_set}/`.
  - `tests/data/fits/<stem>.fits`: each product fixture (`visit_image`, `difference_image`, `cell_coadd`, `masked_image`) read with `tadpl.serialization.read_archive` and written with `tadpl.fits.write` using default compression.
  `read_archive` finds the `lsst.images` product types through the `tadpl.schemas` entry points, so `lsst.images` must be set up as well as `tadpl`.
  `FitsCompressionOptions` and the other compression option types below come from `tadpl.fits`.
  - Extra variants of `visit_image-1.1.0-dp2` only: `<stem>-uncompressed.fits` (`compression_options` mapping each of `"image"`, `"mask"`, `"variance"` to `None`; the script asserts the `IMAGE` HDU's `XTENSION` is `IMAGE`), `<stem>-tiled.fits` (`FitsCompressionOptions(tile_shape=(5, 7))` for the same three names; the script asserts `ZTILE1 == 7` and `ZTILE2 == 5`), `<stem>-nan.fits` (image array `[:3, :3] = nan` before writing), `<stem>-lossy.fits` (`FitsCompressionOptions(algorithm=FitsCompressionAlgorithm.RICE_1, quantization=FitsQuantizationOptions(dither=FitsDitherAlgorithm.SUBTRACTIVE_DITHER_2, level=16.0, seed=1226))` for `"image"` and `"variance"`, image array `[0, :4] = 0.0` before writing so the zero marker is used; the script asserts the `IMAGE` HDU's `ZQUANTIZ` is `SUBTRACTIVE_DITHER_2`).
  The `lossy` variant's reference `image` and `variance` values come from reading the written file back with `read_archive`, because quantization changes them.
  Its reference also records each plane's largest `ZSCALE` (read with astropy from the `IMAGE` and `VARIANCE` HDUs' `ZSCALE` columns) as `image.zscale_max` and `variance.zscale_max`; other references omit them.
  - `--real FILE`: run `tadpl.tests._minify_for_fixtures.minify(FILE, tmp, linearize_projection=False)` and write `tests/data/fits/real-<stem>.fits`.
    This option needs the Python change in Task 9, and only Task 10 uses it; Task 2 implements it without running it.
  - `tests/data/reference/<fits-stem>.json`, one per FITS file, written with Python `json.dump` (NaN allowed; Rust reads it with `json5`):

```json
{
  "fits": "visit_image-1.1.0-dp2.fits",
  "data_model": {"name": "visit_image", "version": "1.1.0"},
  "bbox": {"y": {"start": 0, "stop": 16}, "x": {"start": 0, "stop": 16}},
  "image": {"unit": "nJy", "dtype": "float32", "values": [[0.0, ...], ...]},
  "variance": {"unit": "nJy**2", "dtype": "float32", "values": [[...]]},
  "mask": {"planes": [{"name": "BAD", "description": "..."}, null], "bits": {"BAD": [[0, 1, ...]]}},
  "sky": {"x": [...], "y": [...], "ra": [...], "dec": [...], "x_back": [...], "y_back": [...]}
}
```

  `data_model` comes from the written file's JSON tree `schema_url`; units come from that tree's `image`/`variance` `data.unit` (absent → `null`); `values` from `obj.image.array.tolist()`; `bits` from `obj.mask.get(name).astype(int).tolist()` for every non-null plane; `sky` is `null` when there is no projection, otherwise a 5×5 grid from `numpy.linspace(start, stop - 1, 5)` on each axis of the projection's input-frame `bbox` (`obj.sky_projection.pixel_to_sky_transform.in_frame.bbox` when that frame has one, else `obj.bbox`), with `ra`/`dec` from `obj.sky_projection.pixel_to_sky(x=..., y=...)` in radians and `x_back`/`y_back` from `sky_to_pixel` of those sky points.

- [ ] **Step 1: Write the script.** Plain functions, `argparse`, top-level imports, no globals beyond constants; it overwrites `tests/data/` outputs it owns.

- [ ] **Step 2: Run it** in the stack environment: `python scripts/make_fixtures.py --tadpl-repo /Users/timj/work/lsst/pipelines/tadpl --images-repo /Users/timj/work/lsst/pipelines/images`.
Expected: one FITS file per product fixture (15 on 2026-12-16) plus 4 variants, one reference file per FITS file, and the JSON copies; exits 0.

- [ ] **Step 3: Check one by hand.** `python -c "from astropy.io import fits; fits.info('tests/data/fits/visit_image-1.1.0-dp2-tiled.fits')"` lists `IMAGE`, `MASK`, `VARIANCE`, `JSON`, `INDEX`.

- [ ] **Step 4: Commit.** `git add scripts tests/data && git commit -m "Add fixture and reference generator with generated fixtures"`.

---

### Task 3: Serde models for the masked-image core

**Files:**
- Create: `src/model/mod.rs`, `src/model/array.rs`, `src/model/image.rs`, `src/model/mask.rs`, `src/model/transform.rs`, `src/model/masked_image.rs`
- Test: `tests/json_models.rs`; unit tests in `src/model/mod.rs`

**Interfaces:**
- Produces (all `#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]`; every `Option` field also has `skip_serializing_if = "Option::is_none"`, mirroring pydantic's `exclude_if=is_none`; no `#[serde(flatten)]` anywhere — the `typify` spike showed flattened optionals misread silently):

```rust
// model/mod.rs
pub fn parse_tree<T: serde::de::DeserializeOwned>(text: &str) -> Result<T>; // json5; errors → Error::Json
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaId { pub name: String, pub version: String, pub major: u64 }
pub fn parse_schema_url(url: &str) -> Result<SchemaId>; // last path segment, split at the last '-'
// A JSON value the crate keeps without interpreting: lossless, NaN- and Infinity-tolerant, key order preserved.
// Deserialize and Serialize are written by hand (a visitor accepting every serde data type); serde_json::Value
// cannot be used because it turns NaN into null.  Not PartialEq-derived: floats compare bitwise.
pub enum Opaque { Null, Bool(bool), Int(i64), UInt(u64), Float(f64), String(String),
                  Array(Vec<Opaque>), Object(Vec<(String, Opaque)>) }

// model/array.rs
#[serde(rename_all = "lowercase")]
pub enum NumberType { Bool, Uint8, Uint16, Uint32, Uint64, Int8, Int16, Int32, Int64, Float32, Float64 }
#[serde(untagged)] pub enum ArraySource { Name(String), Block(u64) } // Python allows `str | int`; ints are ASDF block numbers
pub struct ArrayReference { pub source: ArraySource, pub shape: Vec<usize>, pub datatype: NumberType,
                            #[serde(default)] pub byteorder: Option<String> }
#[serde(untagged)] pub enum Nested { Bool(bool), Num(f64), List(Vec<Nested>) }
pub struct InlineArray { pub data: Vec<Nested>, pub datatype: NumberType }
#[serde(untagged)] pub enum ArrayData {          // variant order is the match order
    ReferenceQuantity { value: ArrayReference, unit: String },
    InlineQuantity { value: InlineArray, unit: String },
    Reference(ArrayReference),
    Inline(InlineArray),
}
#[serde(untagged)] pub enum PlainArray { Reference(ArrayReference), Inline(InlineArray) }

// Every node marked /* stamp */ is a Python ArchiveTree (tadpl/python/tadpl/serialization/_common.py) and has its fields:
//   first:  #[serde(default)] pub schema_version: Option<String>,
//           #[serde(default = "one")] pub min_read_version: u64 (absent means 1),
//           #[serde(default)] pub metadata: Option<Opaque>, #[serde(default)] pub butler_info: Option<Opaque>,
//           #[serde(default)] pub indirect: Option<Opaque>   (each omitted by Python when empty)
//   then the node's own fields, in the order listed;
//   last:   #[serde(default)] pub schema_url: Option<String>  (a computed field in Python, written after the others)
// That is the order Python writes, so serializing in declaration order reproduces it.
// model/image.rs
pub struct ImageModel { /* stamp */, pub data: ArrayData, pub yx0: [i64; 2],
                        #[serde(default)] pub sky_projection: Option<SkyProjectionModel> }
// model/mask.rs
pub struct MaskPlaneModel { pub name: String, pub description: String }
pub struct MaskModel { /* stamp */, pub data: Vec<PlainArray>, pub yx0: [i64; 2],
                       pub planes: Vec<Option<MaskPlaneModel>>, pub dtype: NumberType,
                       #[serde(default)] pub sky_projection: Option<SkyProjectionModel> }
// model/transform.rs
pub enum SkyFrameName { #[serde(rename = "ICRS")] Icrs }
#[serde(tag = "frame_type")] pub enum PixelFrame {
    #[serde(rename = "DETECTOR")] Detector { instrument: String, #[serde(default)] visit: Option<i64>, detector: i64, bbox: Bbox },
    #[serde(rename = "FOCAL_PLANE")] FocalPlane { instrument: String, #[serde(default)] visit: Option<i64>, unit: String },
    #[serde(rename = "FIELD_ANGLE")] FieldAngle { instrument: String, #[serde(default)] visit: Option<i64> },
    #[serde(rename = "TRACT")] Tract { skymap: String, tract: i64, bbox: Bbox },
    #[serde(rename = "GENERAL")] General { unit: String },
}
#[serde(untagged)] pub enum FrameModel { Sky(SkyFrameName), Pixel(PixelFrame) }
pub struct AstMapping { pub ast: String }
// One variant per archive's pointer model; the key sets are disjoint (spec, Can serde represent these models?).
// `column` is a Python TableColumnModel, kept uninterpreted until tables are modeled.
#[non_exhaustive] #[serde(untagged)]
pub enum PointerModel { Fits { column: Opaque, row: usize },
                        Json { #[serde(rename = "$ref")] reference: String },
                        Ndf { path: String } }
#[serde(untagged)] pub enum MappingModel { Ast(AstMapping), Pointer(PointerModel) }
// bounds entries are Python's BoundsSerializationModel union or null; kept uninterpreted
pub struct TransformModel { /* stamp */, #[serde(default)] pub frames: Vec<FrameModel>,
                            #[serde(default)] pub bounds: Vec<Opaque>,
                            #[serde(default)] pub mappings: Vec<MappingModel> }
pub struct SkyProjectionModel { /* stamp */, pub pixel_to_sky: TransformModel,
                                #[serde(default)] pub fits_approximation: Option<TransformModel> }
// model/masked_image.rs — the masked_image schema; reading another product's tree with it ignores the product's other keys
pub struct MaskedImageModel { /* stamp */, pub image: ImageModel, pub mask: MaskModel,
                              pub variance: ImageModel,
                              #[serde(default)] pub sky_projection: Option<SkyProjectionModel> }
// What the crate needs from any product's tree model; lsst-images-rs implements it for VisitImageModel and others.
pub trait MaskedImageTree {
    fn schema_url(&self) -> Option<&str>;
    fn min_read_version(&self) -> u64;
    fn image(&self) -> &ImageModel;
    fn mask(&self) -> &MaskModel;
    fn variance(&self) -> &ImageModel;
    fn sky_projection(&self) -> Option<&SkyProjectionModel>;
}
impl MaskedImageTree for MaskedImageModel { /* field accessors */ }
```

The node types (everything except `MaskedImageModel`) carry `#[cfg_attr(test, serde(deny_unknown_fields))]`, so the crate's own unit tests fail on any field the models would drop, while library builds keep ignoring fields that newer Python versions add.
If serde rejects that attribute on an untagged or internally tagged enum, put it on the structs those enums contain instead.

- [ ] **Step 1: Write the failing tests** in `tests/json_models.rs` (read files via `concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/json/...")`):

```rust
#[test]
fn every_product_fixture_parses_its_core() {
    // every file under tests/data/json/{visit_image,difference_image,cell_coadd,masked_image}/
    // parses as MaskedImageModel; assert image.yx0 == mask.yx0 == variance.yx0
}
#[test]
fn pointer_forms_parse_to_their_variants() {
    // {"column": {"name": "JSON", "data": {...}}, "row": 3} → Fits{row: 3, ..}
    // {"$ref": "#/indirect/0"} → Json{..}; {"path": "/MORE/TADPL/PSF"} → Ndf{..}; {"other": 1} → Err
}
#[test]
fn opaque_keeps_nan_order_and_integers() {
    // parse_tree::<Opaque>(r#"{"b": NaN, "a": [1, -2, 2.5, 18446744073709551615]}"#):
    // keys in order b, a; b is Float(NaN); integers stay Int/UInt; serialized back with json5 and parsed again it is unchanged
}
#[test]
fn image_data_variants_are_not_silently_empty() {
    // visit_image-1.1.0-dp2.json → image.data is ArrayData::InlineQuantity with unit "nJy"
    // masked_image-1.0.0.json   → image.data is ArrayData::Inline
}
#[test]
fn frames_parse_to_expected_variants() {
    // visit_image-1.1.0-dp2.json: frames == [Pixel(Detector{detector: 118, ..}), Sky(Icrs)]
    // cell_coadd-1.0.0-canonical.json: frames[0] is Pixel(Tract{skymap: "lsst_cells_v2", tract: 9813, ..})
    // cell_coadd mapping[0] is Ast whose text starts with " Begin FrameSet"
}
#[test]
fn mask_planes_match_reference() {
    // for visit_image-1.1.0-dp2: planes names equal reference/visit_image-1.1.0-dp2.json mask.planes names
}
#[test]
fn schema_url_parsing() {
    let id = parse_schema_url("https://images.lsst.io/schemas/sky_projection-1.0.0").unwrap();
    assert_eq!((id.name.as_str(), id.version.as_str(), id.major), ("sky_projection", "1.0.0", 1));
    assert!(parse_schema_url("https://example/nodash").is_err());
}
#[test]
fn unknown_frame_type_is_an_error() {
    assert!(parse_tree::<FrameModel>(r#"{"frame_type": "MYSTERY"}"#).is_err());
}
#[test]
fn nan_tokens_parse() {
    let a: InlineArray = parse_tree(r#"{"data": [[NaN, 1.0]], "datatype": "float32"}"#).unwrap();
    // first element is Nested::Num with is_nan()
}
```

Unit tests in `src/model/mod.rs` (they see the test-only `deny_unknown_fields`):

```rust
#[test] fn core_nodes_have_no_unknown_fields()  // every JSON fixture with a masked-image core: image, mask, variance and
                                                 // sky_projection parse as their node types; standalone image, mask,
                                                 // transform and sky_projection fixtures parse whole
#[test] fn core_nodes_serialize_back()           // for the same nodes: parse, json5::to_string, parse again, json5::to_string;
                                                 // the two strings are equal (string comparison is NaN-safe)
```

- [ ] **Step 2: Run.** `cargo test --test json_models` → FAIL (types missing).

- [ ] **Step 3: Implement** the model modules; `lib.rs` adds `pub mod model;` and re-exports `MaskedImageTree`.
  If `json5::to_string` cannot write `NaN` or `Infinity`, record that in the spec's writer notes (Designing for later work) and compare the serialized forms with a NaN-free subset of the fixtures instead.

- [ ] **Step 4: Run.** `cargo test model:: && cargo test --test json_models` → PASS; wasm build and `--no-default-features` check still succeed.

- [ ] **Step 5: Commit.** `git commit -am "Add serde models for the masked-image core"` (add new files first).

---

### Task 4: Version and product policy

**Files:**
- Create: `src/version.rs`
- Test: unit tests in `src/version.rs`

**Interfaces:**
- Consumes: `MaskedImageModel`, `MaskedImageTree`, `parse_schema_url`, `SchemaId` (Task 3).
- Produces:

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataModel { pub name: String, pub version: String, pub known: bool } // known: the product-level version was checked here
// Public so that product crates check their own nodes the same way.
pub fn check_stamp(expected: &str, schema_url: Option<&str>, min_read_version: u64, supported_major: u64) -> Result<SchemaId>;
pub(crate) fn check_core(tree: &dyn MaskedImageTree) -> Result<DataModel>;
```

`check_stamp`: missing URL → `Error::Invalid`; name ≠ `expected` → `Error::NotAMaskedImage`; `min_read_version` > `supported_major` → `Error::UnsupportedVersion`.
`check_core` (spec, "Which products open"): checks `image` and `variance` as `image`, `mask` as `mask`, each present `sky_projection` (top level and nested in `image`/`mask`/`variance`) as `sky_projection`, and its `pixel_to_sky` and `fits_approximation` as `transform`, all with supported major 1.
Then the product: `masked_image` → also check its `min_read_version`, `known: true`; any other name → `known: false`, no product-level check.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn all_product_fixtures_pass()                // every product JSON fixture → Ok, with name and version from its file;
                                                     // known is true for masked_image and false for the others
#[test] fn too_new_node_is_rejected()                  // dp2 text with mask "min_read_version": 1 → 2: Err(UnsupportedVersion{schema: "mask", min_read_version: 2, supported: 1})
#[test] fn wrong_node_schema_is_not_a_masked_image()   // dp2 text with image schema_url "…/mask-1.0.0": Err(NotAMaskedImage(_))
#[test] fn other_products_open_on_node_checks()        // dp2 text with top-level min_read_version 3: Ok(DataModel{name: "visit_image", version: "1.1.0", known: false});
                                                     // also with top-level schema_url "…/novel_image-3.0.0": name "novel_image"
#[test] fn too_new_masked_image_is_rejected()          // masked_image-1.0.0.json with top-level min_read_version 2: Err(UnsupportedVersion{schema: "masked_image", ..})
#[test] fn check_stamp_for_product_crates()            // check_stamp("visit_image", Some("https://images.lsst.io/schemas/visit_image-1.1.0"), 2, 1) → Err(UnsupportedVersion{..});
                                                     // with min_read_version 1 → Ok(SchemaId{name: "visit_image", version: "1.1.0", major: 1})
```

Each test parses its fixture into `MaskedImageModel` and mutates the `pub` stamp fields (`schema_url`, `min_read_version`) before calling `check_core`.

- [ ] **Step 2: Run.** `cargo test version::` → FAIL.
- [ ] **Step 3: Implement** `src/version.rs`; re-export `DataModel` and `check_stamp` from `lib.rs`.
- [ ] **Step 4: Run.** `cargo test` → PASS.
- [ ] **Step 5: Commit.** `git commit -am "Add schema stamp checks and product policy"`.

---

### Task 5: Archive trait and FITS backend

**Files:**
- Create: `src/archive/mod.rs`, `src/archive/tiles.rs`, `src/archive/fits.rs`
- Test: unit tests in `src/archive/mod.rs`, `src/archive/tiles.rs` and `src/archive/fits.rs` (reading `tests/data/fits/*` via `CARGO_MANIFEST_DIR`).

**Interfaces:**
- Consumes: `ArrayReference`, `PlainArray`, `InlineArray`, `PointerModel`, `SchemaId`, `parse_schema_url`, `parse_tree` (Task 3).
- Produces:

```rust
// src/archive/mod.rs — format-neutral; mirrors Python's InputArchive (spec, Designing for later work)
#[non_exhaustive] #[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveFormat { Fits, Json }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveInfo { pub format: ArchiveFormat, pub schema: SchemaId }
#[non_exhaustive] #[derive(Clone, Debug)]
pub enum TreeSource { Json(String) }
impl TreeSource { pub fn parse<T: serde::de::DeserializeOwned>(&self) -> Result<T>; } // Json → parse_tree
#[non_exhaustive] #[derive(Clone, Debug, PartialEq)]
pub enum NdArray { U8(ArrayD<u8>), I16(ArrayD<i16>), I32(ArrayD<i32>), F32(ArrayD<f32>), F64(ArrayD<f64>) }
impl NdArray { pub fn shape(&self) -> &[usize]; }
pub trait InputArchive {
    fn info(&self) -> &ArchiveInfo;
    fn tree(&self) -> Result<TreeSource>;
    fn pointer(&self, pointer: &PointerModel) -> Result<TreeSource>;
    fn read_array(&self, reference: &ArrayReference) -> Result<NdArray>;
    fn get_array(&self, array: &PlainArray) -> Result<NdArray> { /* Inline → decode_inline; Reference → read_array */ }
}
pub fn open_archive(bytes: &[u8]) -> Result<Box<dyn InputArchive + '_>>;
pub(crate) fn decode_inline(a: &InlineArray) -> Result<NdArray>; // any rank, rectangular; uint8/int16/int32/float32/float64

// src/archive/tiles.rs — pixels arrive tile by tile, tiles in row-major order, pixels row-major within a tile
pub(crate) fn untile<T: Copy + Default>(tiled: impl IntoIterator<Item = T>,
    width: usize, height: usize, tile_w: usize, tile_h: usize) -> Result<Vec<T>>;

// src/archive/fits.rs (feature "fits")
pub(crate) fn parse_source(source: &str) -> Result<(String, i64)>; // fits:<extname>[,<extver>][[n]]
pub(crate) struct HduInfo { pub index: usize, pub extname: String, pub extver: i64,
    pub data_offset: usize, pub naxis1: usize, pub naxis2: usize, pub theap: Option<usize>,
    pub tform1: Option<String>, pub zimage: bool, pub ztile: Option<[usize; 2]> /* (ZTILE1, ZTILE2) */,
    pub znaxis: Option<[usize; 2]> /* (ZNAXIS1, ZNAXIS2) */ }
pub(crate) struct FitsArchive<'a> { bytes: &'a [u8], hdus: Vec<HduInfo>, info: ArchiveInfo }
impl<'a> FitsArchive<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Self>;
    pub fn hdu(&self, extname: &str, extver: i64) -> Result<&HduInfo>;
    pub fn json_row(&self, row: usize) -> Result<String>;
    pub fn read_image(&self, extname: &str, extver: i64) -> Result<NdArray>; // always 2-D
}
impl InputArchive for FitsArchive<'_> {
    // tree: json_row(0); pointer: Fits{row, ..} → json_row(row), other forms → Error::Invalid;
    // read_array: ArraySource::Name parsed by parse_source, ArraySource::Block → Error::Invalid; checks shape == reference.shape
}
```

Decisions:
- `open_archive` follows Python's `backend_for_stream`: bytes starting `SIMPLE  =` → `FitsArchive`; first non-whitespace byte `{` → the JSON backend (Task 6; until then `Error::Unsupported`); anything else → `Error::Invalid`.
  A recognized format whose feature is disabled → `Error::Unsupported`.
- `open` walks every HDU once with `fitsrs::Fits::from_reader(std::io::Cursor::new(bytes))`, recording header values with `get_parsed` and `get_data_unit_byte_offset()`. The primary HDU is `("", 1)`; `EXTVER` defaults to 1.
- `open` reads `DATAMODL` and `FMTVER` from the primary header, as Python's `FitsInputArchive` does.
  No `DATAMODL` → `Error::Invalid` (not a `tadpl` FITS archive); no `FMTVER` → `Error::Invalid`; `FMTVER` > 1 → `Error::UnsupportedVersion { schema: "fits container", .. }`.
  `info.schema` is `parse_schema_url(DATAMODL)`.
- `json_row` reads the `JSON` HDU directly from `bytes`, not through fitsrs. `TFORM1` must start with `PB` or `1PB`, else `Error::Unsupported`. The row's descriptor is two big-endian `i32` (count, offset) at `data_offset + row * naxis1`. The cell is `bytes[heap + offset .. heap + offset + count]` with `heap = data_offset + theap.unwrap_or(naxis1 * naxis2)`, decoded as UTF-8. A row ≥ `naxis2` → `Error::Invalid`.
- `read_image` re-walks to `index` and calls `get_data`.
  - `XImage` pixels are already in image order.
  - Tile-compressed `XBinaryTable` pixels (`BinaryTableData::TileCompressed`) go through `untile` with `ZTILE1` (default `ZNAXIS1`) and `ZTILE2` (default 1).
  - The result is reshaped to `(NAXIS2|ZNAXIS2, NAXIS1|ZNAXIS1)`.
  - Pixel types other than the five `NdArray` variants → `Error::Unsupported`.

- [ ] **Step 1: Write the failing tests:**

```rust
// tiles.rs
#[test] fn untile_partial_edge_tiles() {
    // 5 wide × 3 high, tiles 2×2: tiles are [0,1,5,6], [2,3,7,8], [4,9], [10,11], [12,13], [14]
    let tiled = [0,1,5,6, 2,3,7,8, 4,9, 10,11, 12,13, 14];
    assert_eq!(untile(tiled, 5, 3, 2, 2).unwrap(), (0..15).collect::<Vec<_>>());
}
#[test] fn untile_wrong_count_is_an_error() { assert!(untile([0, 1, 2], 2, 2, 2, 1).is_err()); }
// fits.rs
#[test] fn parse_source_forms() {
    assert_eq!(parse_source("fits:IMAGE").unwrap(), ("IMAGE".into(), 1));
    assert_eq!(parse_source("fits:PSF/PIFF/INTERP/SOLUTION[1]").unwrap(), ("PSF/PIFF/INTERP/SOLUTION".into(), 1));
    assert_eq!(parse_source("fits:MASK,2").unwrap(), ("MASK".into(), 2));
    assert!(parse_source("hdf5:IMAGE").is_err());
}
#[test] fn json_row_zero_is_the_tree() {
    // visit_image-1.1.0-dp2.fits: tree() parses as MaskedImageModel; json_row(1) → Err(Invalid);
    // info() == ArchiveInfo{format: Fits, schema: visit_image 1.1.0}
}
#[test] fn fits_tree_core_nodes_have_no_unknown_fields() {
    // every FITS fixture: the tree's image, mask, variance and sky_projection parse as their node types
    // under the test-only deny_unknown_fields (covers array references, which the JSON fixtures lack)
}
#[test] fn container_checks() {
    // DATAMODL removed (overwrite the card's keyword in a copy of the bytes) → Err(Invalid);
    // FMTVER = 2 → Err(UnsupportedVersion{..})
}
#[test] fn images_match_reference_in_every_variant() {
    // for "", "-uncompressed", "-tiled", "-nan": read_image("IMAGE", 1) == reference image values
    // (F32; compare bitwise so NaN == NaN), read_image("MASK", 1) is I32 with shape [16, 16];
    // for "-lossy": IMAGE and VARIANCE within the quantized-pixel tolerance, reference zeros read as exactly 0.0
}
// archive/mod.rs
#[test] fn open_archive_sniffs_the_format() {
    // FITS fixture bytes → info().format == Fits; b"not a tadpl file" → Err(Invalid)
}
#[test] fn decode_inline_keeps_rank() {
    // {"data": [[[1, 2]], [[3, 4]]], "datatype": "uint8"} → U8 with shape [2, 1, 2]; ragged rows → Err(Invalid)
}
```

- [ ] **Step 2: Run.** `cargo test` → FAIL.
- [ ] **Step 3: Implement** `archive/mod.rs`, `tiles.rs`, `fits.rs`; `lib.rs` declares `pub mod archive` and re-exports `InputArchive`, `ArchiveInfo`, `ArchiveFormat`, `TreeSource`, `NdArray`, `open_archive`.
- [ ] **Step 4: Run.** `cargo test` → PASS; wasm build and `--no-default-features` check succeed.
- [ ] **Step 5: Commit.** `git commit -am "Add the archive trait and the FITS backend"`.

---

### Task 6: JSON backend, Image and Mask

**Files:**
- Create: `src/archive/json.rs`, `src/image.rs`, `src/mask.rs`
- Modify: `src/archive/mod.rs` (`open_archive` dispatches JSON)
- Test: unit tests in `src/archive/json.rs`, `src/mask.rs` and `src/image.rs`

**Interfaces:**
- Consumes: `InputArchive`, `NdArray`, `ArchiveInfo` (Task 5); `ImageModel`, `MaskModel`, `ArrayData`, `PlainArray` (Task 3).
- Produces:

```rust
// archive/json.rs (feature "json") — the whole file is the tree, as in Python's JsonInputArchive
pub(crate) struct JsonArchive<'a> { text: &'a str, info: ArchiveInfo }
impl<'a> JsonArchive<'a> { pub fn open(bytes: &'a [u8]) -> Result<Self>; } // UTF-8, else Invalid; info from the top-level schema_url
impl InputArchive for JsonArchive<'_> {
    // tree: the whole document; read_array → Error::Invalid (JSON archives hold inline arrays only, as Python requires);
    // pointer: Json form → Error::Unsupported("JSON archive pointers"), other forms → Error::Invalid
}

// image.rs
#[derive(Clone, Debug, PartialEq)]
pub enum ImageArray { U8(Array2<u8>), I16(Array2<i16>), I32(Array2<i32>), F32(Array2<f32>), F64(Array2<f64>) }
impl ImageArray { pub fn shape(&self) -> [usize; 2]; }
impl TryFrom<NdArray> for ImageArray { type Error = Error; } // rank ≠ 2 → Error::Invalid
#[derive(Clone, Debug)]
pub struct Image { pub array: ImageArray, pub unit: Option<String>, pub bbox: Bbox }
impl Image { pub fn from_model(m: &ImageModel, archive: &dyn InputArchive) -> Result<Image>; } // unit from the quantity forms of ArrayData

// mask.rs
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaskPlane { pub name: String, pub description: String }
#[derive(Clone, Debug)]
pub struct MaskSchema { /* planes: Vec<Option<MaskPlane>>, never empty */ }
impl MaskSchema {
    pub fn new(planes: Vec<Option<MaskPlane>>) -> MaskSchema;   // empty → vec![None]
    pub fn planes(&self) -> &[Option<MaskPlane>];
    pub fn mask_size(&self) -> usize;                            // ceil(len / 8)
    pub fn bit(&self, name: &str) -> Option<(usize, u8)>;        // (n / 8, 1 << (n % 8)), n = index in planes
}
#[derive(Clone, Debug)]
pub struct Mask { /* array: Array3<u8> (ny, nx, mask_size), schema, bbox */ }
impl Mask {
    pub fn planes(&self) -> &[Option<MaskPlane>];
    pub fn schema(&self) -> &MaskSchema;
    pub fn array(&self) -> &Array3<u8>;
    pub fn bbox(&self) -> &Bbox;
    pub fn get(&self, name: &str) -> Option<Array2<bool>>;
    pub fn from_model(m: &MaskModel, archive: &dyn InputArchive) -> Result<Mask>;
}
pub(crate) fn unpack_chunks(chunks: &[Array2<i32>], schema: &MaskSchema) -> Result<Array3<u8>>;
```

Rules (spec, Masks):
- The in-memory layout is always `u8`, whatever the model `dtype` says; plane index `n` counts `null` placeholders.
- On disk, the non-null planes in order are split into chunks of 31. Non-null plane `m` is chunk `m / 31`, bit `m % 31`.
- The chunk count must be `max(1, ceil(non_null / 31))`, else `Error::Invalid`.
- Every chunk must be a 2-D `I32` with the bbox shape; any other type is `Error::Invalid`.
- A single three-dimensional `data` entry → `Error::Unsupported("native 3-D mask layout")`.
  That is the layout the NDF backend writes (spec, Archive formats); a later NDF backend adds it here.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn unpack_forty_planes_with_placeholder() {
    // planes: P0..P4, None, P5..P38 → 40 entries, 39 non-null; plane Pk has non-null index m = k
    // and plane index n = k for k ≤ 4, n = k + 1 for k ≥ 5.
    // chunks (1×1 each): chunk0 = [[1 << 30]] (P30: m = 30 → chunk 0, bit 30), chunk1 = [[1 << 7]] (P38: m = 38 → chunk 1, bit 7)
    // expect: schema.mask_size() == 5; array[[0, 0, 3]] == 0x80 (P30: n = 31 → byte 3, bit 7);
    //         array[[0, 0, 4]] == 0x80 (P38: n = 39 → byte 4, bit 7); all other bytes 0;
    //         get("P30") and get("P38") are [[true]], get("P5") is [[false]].
}
#[test] fn wrong_chunk_count_is_invalid()       // 39 non-null planes with 1 chunk → Err(Invalid)
#[test] fn empty_plane_list_has_one_byte()      // MaskSchema::new(vec![]).mask_size() == 1
#[test] fn inline_fixture_matches_reference() {
    // tests/data/json/visit_image/visit_image-1.1.0-dp2.json → JsonArchive::open → tree().parse::<MaskedImageModel>()
    // → Mask::from_model(&model.mask, &archive): every plane's get(name) equals reference/visit_image-1.1.0-dp2.json mask.bits[name];
    // Image::from_model(&model.image, &archive) values equal reference image values, unit "nJy"
}
#[test] fn three_d_mask_is_unsupported()               // inline uint8 mask data of shape [ny, nx, 1] → Err(Unsupported(_))
// archive/json.rs
#[test] fn json_archive_info_and_tree()                 // dp2 fixture: info() == (Json, visit_image 1.1.0); open_archive on its bytes gives format Json
#[test] fn array_reference_in_json_archive_is_invalid() // read_array(&any reference) → Err(Invalid(_))
```

- [ ] **Step 2: Run.** `cargo test` → FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run.** `cargo test` → PASS; wasm build succeeds.
- [ ] **Step 5: Commit.** `git commit -am "Add the JSON backend and build Image and Mask from the models"` (add new files first).

---

### Task 7: SkyProjection

**Files:**
- Create: `src/projection.rs`
- Test: unit tests in `src/projection.rs`.

**Interfaces:**
- Consumes: `SkyProjectionModel`, `TransformModel`, `FrameModel`, `PixelFrame`, `MappingModel`, `Opaque` (Task 3); `InputArchive` (Task 5); `Bbox` (Task 1).
- Produces:

```rust
// Everything the stored transform holds, so that a later writer can reproduce it (spec, A writer).
pub struct Transform { /* frames: Vec<FrameModel>, bounds: Vec<Opaque>, steps: Vec<DynMapping>, composed: DynMapping */ }
impl Transform {
    pub fn from_model(m: &TransformModel, archive: &dyn InputArchive) -> Result<Transform>;
    pub fn frames(&self) -> &[FrameModel];
    pub fn bounds(&self) -> &[Opaque];
    pub fn steps(&self) -> &[starlink_ast::mappings::DynMapping];
    pub fn mapping(&self) -> &starlink_ast::mappings::DynMapping; // the steps composed in series
}
pub struct SkyProjection { /* pixel_to_sky: Transform, fits_approximation: Option<Transform>, in_frame: PixelFrame */ }
impl SkyProjection {
    pub fn from_model(m: &SkyProjectionModel, archive: &dyn InputArchive) -> Result<SkyProjection>;
    pub fn transform(&self) -> &Transform;
    pub fn fits_approximation(&self) -> Option<&Transform>;
    pub fn in_frame(&self) -> &PixelFrame;
    pub fn pixel_to_sky(&self, x: &[f64], y: &[f64]) -> Result<(Vec<f64>, Vec<f64>)>; // radians, RA in [0, 2π)
    pub fn sky_to_pixel(&self, ra: &[f64], dec: &[f64]) -> Result<(Vec<f64>, Vec<f64>)>;
    pub fn grid_frame_set(&self, bbox: &Bbox) -> Result<starlink_ast::frames::FrameSet>;
}
```

Rules (spec, Sky projection):
- `from_model` builds `pixel_to_sky` and, when present, `fits_approximation`, as Python's `SkyProjectionSerializationModel.deserialize` does; the coordinate methods use `pixel_to_sky` only.
  For each transform, frame, bounds and mapping counts must agree, else `Error::Invalid`.
  The first frame must be `Pixel`, the last `Sky(Icrs)`, and there must be at least one mapping, else `Error::NotAMaskedImage`.
- `MappingModel::Ast`: `starlink_ast::from_native_string`. `AnyObject::FrameSet(fs)` becomes `fs.mapping(FrameRef::Base, FrameRef::Current)?`; anything else uses `into_mapping()`; a non-mapping object → `Error::Ast`.
- `MappingModel::Pointer` → `Error::Unsupported("archive pointer mappings")`.
- Steps compose with `CmpMap::new(acc, next, Composition::Series)`.
- `pixel_to_sky`/`sky_to_pixel` use `Mapping::tran2(…, true/false)`, then wrap RA with `rem_euclid(TAU)`.
- `grid_frame_set` mirrors Python `_get_ast_frame_set` + `_prepend_ast_shift(…, 1 − x0, 1 − y0, "GRID")`:
  1. `FrameSet::new(in)`, where `in = BasicFrame::new(2)` with `set_ident(ident)`, `set_unit(1|2, unit)` and `set_label(1, "x")`, `set_label(2, "y")`.
  2. `add_frame(FrameRef::Base, pixel_to_sky.mapping().clone(), SkyFrame::new(SkySystem::Icrs))`.
  3. Record `current_index()`, then `add_frame(FrameRef::Base, ShiftMap::new(vec![1.0 - x0, 1.0 - y0]), grid)` with `grid = BasicFrame::new(2)` and `set_domain("GRID")`.
  4. `set_base(FrameRef::Current)`, then `set_current(FrameRef::Index(recorded))`.
- `ident`:

  | Frame | `Ident` |
  |---|---|
  | Detector | `"{camera}/DETECTOR_{detector:03}"` |
  | FocalPlane | `"{camera}/FOCAL_PLANE"` |
  | FieldAngle | `"{camera}/FIELD_ANGLE"` |
  | Tract | `"{skymap}@{tract}"` |
  | General | `"GENERAL"` |

  Here `camera` is `"{instrument}@{visit}"`, or just `instrument` when `visit` is absent.
- `unit` is `"pixel"` for Detector and Tract and `"rad"` for FieldAngle. FocalPlane and General use the model's unit string verbatim.
  Python passes these through astropy's FITS formatter. That isn't ported, because the masked-image path only meets Detector and Tract frames.

- [ ] **Step 1: Write the failing tests** (load models from `tests/data/json/...`, references from `tests/data/reference/...`; `common`-style helpers may live in a `#[cfg(test)]` module):

```rust
#[test] fn cell_coadd_frameset_matches_python()     // cell_coadd-1.0.0-canonical: pixel_to_sky at reference x,y within 1 mas of reference ra,dec
#[test] fn visit_polymap_matches_python()           // visit_image-1.1.0-dp2: same check
#[test] fn inverse_matches_python()                 // both: sky_to_pixel(reference ra,dec) within 0.005 px of reference x_back,y_back
#[test] fn ra_is_wrapped_non_negative()             // every returned ra in [0, TAU)
#[test] fn pointer_mapping_is_unsupported()         // model with mappings[0] = Pointer → Err(Unsupported(_))
#[test] fn transform_keeps_its_parts()              // visit dp2: transform().frames().len() == 2, bounds().len() == 2, steps().len() == 1;
                                                    // a copy of the model with fits_approximation = pixel_to_sky → fits_approximation() is Some
#[test] fn grid_frame_set_honors_origin() {
    // cell coadd (yx0 = (48, 36)): fs = grid_frame_set(&image bbox);
    // fs.nframe() == 3; fs.base().domain() == "GRID";
    // fs.tran2(&[1.0], &[1.0], true) equals pixel_to_sky(&[36.0], &[48.0]) to 1e-12 rad
}
```

Angle comparison: `|Δdec| < tol` and `|wrap(Δra)·cos(dec)| < tol`, where `wrap` maps into `[-π, π)`.

- [ ] **Step 2: Run.** `cargo test projection::` → FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run.** `cargo test` → PASS; wasm build succeeds.
- [ ] **Step 5: Commit.** `git commit -am "Rebuild the AST sky projection"`.

---

### Task 8: MaskedImage and end-to-end reference tests

**Files:**
- Create: `src/masked_image.rs`, `tests/common/mod.rs`, `tests/masked_image.rs`, `tests/product_crate.rs`
- Modify: `src/lib.rs` (public re-exports), `README.md` (usage example)

**Interfaces:**
- Consumes: everything above.
- Produces (public API):

```rust
pub struct MaskedImage {
    pub image: Image, pub mask: Mask, pub variance: Image,
    pub sky_projection: Option<SkyProjection>, pub data_model: DataModel,
}
impl MaskedImage {
    pub fn from_bytes(bytes: &[u8]) -> Result<MaskedImage>;
    pub fn from_reader<R: std::io::Read>(reader: R) -> Result<MaskedImage>; // reads to end, then from_bytes
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read(path: impl AsRef<std::path::Path>) -> Result<MaskedImage>;
    pub fn from_model(tree: &dyn MaskedImageTree, archive: &dyn InputArchive) -> Result<MaskedImage>;
}
```

`from_model`:
1. `check_core(tree)`.
2. Build `image`, `variance` and `mask`.
3. The projection is the top-level `sky_projection`, falling back to `image.sky_projection` when the top-level one is absent.

`from_bytes` = `open_archive` + `tree()?.parse::<MaskedImageModel>()` + `from_model`.
`lib.rs` re-exports `MaskedImage`, `DataModel`, `Image`, `ImageArray`, `Mask`, `MaskPlane`, `MaskSchema`, `Transform`, `SkyProjection`, `Bbox`, `Interval`, `Error`, `Result`, besides the archive and model items of earlier tasks; `model` and `archive` stay public for callers who want other parts of the tree.

- [ ] **Step 1: Write the failing tests.** `tests/common/mod.rs` has `Reference` (serde, mirroring the Task 2 JSON), `references() -> Vec<Reference>` over `tests/data/reference/*.json`, `assert_f32_bits_eq`, `assert_f32_quantized_close` (the quantized-pixel tolerance), `assert_angles_close`. `tests/masked_image.rs`:

```rust
#[test] fn every_fits_fixture_matches_its_reference() {
    // for each reference: MaskedImage::read(fits path)
    // data_model name/version equal; image.bbox, mask.bbox(), variance.bbox == reference bbox
    // image/variance values bitwise-equal (NaN-aware), or quantized-close for the lossy reference; units equal
    // mask.planes() names/descriptions equal; mask.get(name) equals bits for every non-null plane
    // sky: None ⇔ reference null; else pixel_to_sky within 1 mas, sky_to_pixel within 0.005 px
}
#[test] fn every_json_fixture_matches_its_reference() {
    // for each product JSON fixture: MaskedImage::from_bytes(json bytes) equals the reference of the FITS file
    // written from it (the variant-free <stem>), with the same checks as above, except that data_model.version
    // comes from the JSON file's name: Python writes the FITS file at the current schema version
}
#[test] fn from_reader_equals_read()                 // visit_image-1.1.0-dp2.fits through both paths: same image values
#[test] fn unknown_bytes_are_an_error()             // from_bytes(b"not a tadpl file") → Err(Invalid(_))
```

`tests/product_crate.rs` uses only the public API, as `lsst-images-rs` would (spec, Product crates):

```rust
// A stand-in for lsst-images-rs: the product model re-declares the core fields, as Python's does, plus one of its own.
#[derive(serde::Deserialize)]
struct VisitImageModel {
    schema_url: Option<String>, #[serde(default = "one")] min_read_version: u64,
    image: tadpl::model::ImageModel, mask: tadpl::model::MaskModel, variance: tadpl::model::ImageModel,
    sky_projection: tadpl::model::SkyProjectionModel, band: String,
}
impl tadpl::MaskedImageTree for VisitImageModel { /* field accessors */ }
struct VisitImage { masked_image: tadpl::MaskedImage, band: String }
impl AsRef<tadpl::MaskedImage> for VisitImage { /* &self.masked_image */ }

#[test] fn product_crate_can_wrap_masked_image() {
    // for visit_image-1.1.0-dp2.fits and visit_image-1.1.0-dp2.json:
    // open_archive(bytes) → tree()?.parse::<VisitImageModel>() → check_stamp("visit_image", .., 1)
    // → VisitImage{masked_image: MaskedImage::from_model(&model, &*archive)?, band: model.band};
    // band == "i"; masked_image.image values equal MaskedImage::from_bytes(bytes) image values
}
```

- [ ] **Step 2: Run.** `cargo test` → FAIL.
- [ ] **Step 3: Implement**; add a README example:

```rust
let mi = tadpl::MaskedImage::read("visit.fits")?;
let (ra, dec) = mi.sky_projection.as_ref().unwrap().pixel_to_sky(&[100.0], &[200.0])?;
let saturated = mi.mask.get("SATURATED");
```

- [ ] **Step 4: Run.** `cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --check && cargo check --lib --no-default-features && rustup run stable cargo build --lib --target wasm32-unknown-unknown` → all pass.
- [ ] **Step 5: Commit.** `git commit -am "Add MaskedImage reader with end-to-end reference tests"`.

---

### Task 9: `SkyProjection.linear_approx` and `tadpl-admin minify --keep-projection`

This task changes the Python packages, not this crate.
Tasks 2 and 10 need minified FITS files that keep the real pixel-to-sky FrameSet, so that the Rust AST code is tested on real mappings (spec, Testing).
Today `tadpl-admin minify` calls the registered minifier with the object alone, and the visit-image and difference-image minifiers in `lsst.images` always replace the projection with an affine fit, so the real one cannot be kept.
The fit uses only `tadpl` and AST (and reaches into `tadpl` private code to do it), so it moves to `tadpl` as a public method.
Putting the fitted projection into a product needs the product rebuilt from its components, so that stays in the per-type minifiers.

Part A works in `/Users/timj/work/lsst/pipelines/tadpl`; part B in `/Users/timj/work/lsst/pipelines/images`.
Paths in each part are relative to its repository.

**Files (part A, `tadpl`):**
- Modify: `python/tadpl/_transforms/_sky_projection.py`: add `SkyProjection.linear_approx`.
- Modify: `python/tadpl/tests/_minify_for_fixtures.py`: `minify()` gains `linearize_projection`, and the module docstring's description of a minifier says how it is passed.
- Modify: `python/tadpl/cli/_minify.py`: `--keep-projection` flag.
- Test: `tests/test_transforms.py`, `tests/test_serialization_backends.py` (which holds the `minify` tests), `tests/test_cli.py`.
- Create: `doc/changes/DM-NNNNN.feature.md`.

**Files (part B, `lsst/images`):**
- Modify: `python/lsst/images/tests/_minify_for_fixtures.py`: `_subset_visit_image` calls `SkyProjection.linear_approx`; delete `_linear_approx_projection`, `_affine_polymap_coeffs` and the `tadpl._transforms._ast` import.
- Create: `doc/changes/DM-NNNNN.misc.md`.

**Interfaces:**
- Produces: `SkyProjection.linear_approx(self, bbox: Box, *, tol: float) -> SkyProjection`.
  It returns the best affine approximation of the pixel-to-sky mapping over `bbox`, as a `PolyMap` with an exact inverse and no FITS approximation.
  It raises `RuntimeError` (from AST) when no affine fit is within `tol` radians.
  It is `_linear_approx_projection` and `_affine_polymap_coeffs` from `images/python/lsst/images/tests/_minify_for_fixtures.py`, moved with their behavior unchanged.
- Produces: `minify(in_path: str, out_path: str, *, linearize_projection: bool = True) -> None`.
  It passes `linearize_projection` to a minifier only when the minifier's signature has a parameter of that name (`inspect.signature`), so minifiers that never approximate the projection, such as the cell coadd's, need no change.
- Produces: CLI `tadpl-admin minify [--keep-projection] [--overwrite] INPUT OUTPUT`, where `--keep-projection` means `linearize_projection=False`.

- [ ] **Step 1: Branch `tadpl`.** `git checkout -b tickets/DM-NNNNN` (ticket number from the user; part B uses the same ticket).

- [ ] **Step 2: Write the failing tests.**
  - `tests/test_transforms.py`: take a projection from `tadpl.tests.make_random_sky_projection` over a 16 × 16 box.
    `linear_approx(bbox, tol=1e-8)` must agree with it at the box corners and center to within 1e-8 rad of angular separation.
    Its `sky_to_pixel` must return those points to within 1e-6 pixel.
    Its pixel-to-sky mapping must be a `PolyMap`, and it must have no FITS approximation.
    A tolerance the projection cannot meet (for example `tol=1e-12` over a 4000 × 4000 box) must raise `RuntimeError`.
  - `tests/test_serialization_backends.py`, following `test_minify_uses_registered_minifier` and its `_FakeMinifierEntryPoint`: a fake minifier with a keyword-only `linearize_projection` parameter receives `False` from `minify(src, out, linearize_projection=False)` and `True` from `minify(src, out)`; `_take_corner`, which has no such parameter, still works with `linearize_projection=False`.
  - `tests/test_cli.py`: `minify --keep-projection INPUT OUTPUT` calls the driver with `linearize_projection=False`, and plain `minify INPUT OUTPUT` with `True` (patch `tadpl.tests._minify_for_fixtures.minify`, which the command imports when it runs).

- [ ] **Step 3: Run them.** `pytest tests/test_transforms.py tests/test_serialization_backends.py tests/test_cli.py -k "linear_approx or minify" -v` → FAIL.

- [ ] **Step 4: Implement part A.** Move the fit into `SkyProjection.linear_approx`, using the private AST helpers from inside `tadpl`.
  Add the `inspect.signature` check to `minify()`.
  Add `@click.option("--keep-projection", is_flag=True, default=False, help="Keep the real pixel-to-sky projection instead of an affine approximation, for minifiers that make one.")` and call `_minify(input, output, linearize_projection=not keep_projection)`.

- [ ] **Step 5: Run the `tadpl` tests.** `pytest tests -v` → PASS; `ruff check python tests && ruff format --check python tests && mypy python` → clean.

- [ ] **Step 6: News fragment** `doc/changes/DM-NNNNN.feature.md`: "Added `SkyProjection.linear_approx`, and a `--keep-projection` option to `tadpl-admin minify` so that minified fixtures can keep the real sky projection."

- [ ] **Step 7: Commit `tadpl`.** `git add -A python tests doc/changes && git commit -m "Add SkyProjection.linear_approx and minify --keep-projection"`.

- [ ] **Step 8: Branch `lsst/images`.** `git checkout -b tickets/DM-NNNNN`, with part A's `tadpl` set up and `lsst/images` set up with `setup -k`.

- [ ] **Step 9: Implement part B.** In `_subset_visit_image`, replace `_linear_approx_projection(subset.sky_projection, subset.image.bbox, tol=projection_tol)` with `subset.sky_projection.linear_approx(subset.image.bbox, tol=projection_tol)`, and delete the two moved functions and the now-unused imports.
  Its `linearize_projection` keyword already exists, so `minify` passes it through without further change.

- [ ] **Step 10: Run the `lsst/images` tests.** `pytest tests -v` → PASS (this includes `tests/test_legacy_fixtures.py`, which reads fixtures that this module produced); `ruff check python tests && ruff format --check python tests && mypy python` → clean.

- [ ] **Step 11: Check end to end.** Run `tadpl-admin minify --keep-projection tests/data/schemas/visit_image/visit_image-1.1.0-dp2.json OUT.json` and `tadpl-admin minify` on the same input to a second file, with the outputs in a temporary directory.
  With the flag, the output's `sky_projection.pixel_to_sky.mappings` equals the input's; without it, it is a single `PolyMap` fitted over the 16 × 16 box.

- [ ] **Step 12: News fragment and commit `lsst/images`.** `doc/changes/DM-NNNNN.misc.md`: "The visit-image and difference-image minifiers use `SkyProjection.linear_approx` from `tadpl`."
  Then `git add -A python doc/changes && git commit -m "Use SkyProjection.linear_approx in the minifiers"`.

---

### Task 10: Real data-release fixtures

Needs files only the user has.
Ask the user for the paths to one real visit image and one real cell coadd, and confirm that minified versions may be committed.

**Files:**
- Create: `tests/data/fits/real-*.fits`, `tests/data/reference/real-*.json`

- [ ] **Step 1: Generate.** With Task 9's branches set up in the stack: `python scripts/make_fixtures.py --tadpl-repo /Users/timj/work/lsst/pipelines/tadpl --images-repo /Users/timj/work/lsst/pipelines/images --real VISIT.fits COADD.fits`.
- [ ] **Step 2: Confirm the real projection was kept.** The visit fixture's JSON tree mapping text contains `Begin FrameSet` and is longer than 10 000 characters.
- [ ] **Step 3: Run.** `cargo test --test masked_image` → PASS (the data-driven test picks the new references up). A failure here is a real finding; report it with the failing coordinates before changing code.
- [ ] **Step 4: Commit.** `git add tests/data && git commit -m "Add minified real data-release fixtures"`.
