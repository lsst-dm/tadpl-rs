# tadpl Rust Reader Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A standalone, read-only, wasm-compatible Rust crate `tadpl` that opens Rubin image-product FITS files and returns a `MaskedImage` (image, mask with named planes, variance, AST sky projection), plus the one Python change in `lsst/images` its test fixtures need.

**Architecture:**
The crate reads the whole file into memory.
fitsrs walks the HDUs and decompresses pixels.
The JSON tree is read straight from the `JSON` HDU's heap and parsed with `json5` into hand-written serde types for the masked-image core only.
Per-node schema stamps gate what is read.
The sky projection is rebuilt with the pure-Rust `starlink-ast`.
Tests are data-driven: a Python script, run in the LSST stack, writes FITS fixtures and reference JSON (pixels, mask bits, sky coordinates) that the Rust tests compare against.

**Tech Stack:** Rust 2024 edition (MSRV 1.85), `fitsrs` (git branch `lsst-fits-data`), `starlink-ast` (git `Starlink/starlink-ast-rs`), `serde`, `json5`, `ndarray`, `thiserror`; Python 3 with `lsst.images` in the EUPS stack for fixtures.

**Spec:** `docs/superpowers/specs/2026-11-06-tadpl-rust-reader-design.md` (in this repository). Read it before any task; it holds the file-format facts this plan cites.

## Global Constraints

- Crate repository at `/Users/timj/work/lsst/pipelines/tadpl-rs` (already `git init`ed; this plan and the spec live in it), crate name `tadpl`; no remote; never push.
- The Python repository `lsst/images` is at `/Users/timj/work/lsst/pipelines/images`; its paths in this plan and the spec are relative to it.
- Pure Rust; `cargo build --lib --target wasm32-unknown-unknown` must succeed after every task from Task 2 on.
- No threads; no `std::fs` outside `MaskedImage::read`, which is `#[cfg(not(target_arch = "wasm32"))]`.
- `cargo clippy --all-targets -- -D warnings` and `cargo fmt --check` clean after every task; run `cargo check` after edits before trusting rust-analyzer.
- Python changes in `lsst/images` must be ruff- and mypy-clean; use a branch, never `main` (ask the user for the `DM-` ticket number for the branch name and news fragment).
- Code comments and docstrings describe the code, never the plan or its history.
- One sentence per line in Markdown; American spelling.
- Commit messages end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`; fixups use `git commit --fixup`.
- Version rule (spec, Versioning): reject a node when its `min_read_version` exceeds the supported major of its schema; supported majors are 1 for `image`, `mask`, `sky_projection`, `transform`, `visit_image`, `difference_image`, `cell_coadd`, `masked_image`.
- Sky-coordinate tolerance against Python: 1 milliarcsecond = `4.848_136_811_095_36e-9` rad; inverse (sky to pixel) tolerance 0.005 pixel.
- Pixel output of `pixel_to_sky` is ICRS radians with RA wrapped into `[0, 2π)` (`rem_euclid(TAU)`), Dec unchanged.
- Rust toolchain: Homebrew `cargo` is on `PATH`; the wasm target lives in rustup's `stable` toolchain, so wasm builds use `rustup run stable cargo …`.
- Python scripts run in the EUPS stack environment with this `lsst/images` checkout set up (see the `lsst-eups` skill).

## Review Focus

Failure modes the spec implies but its tests would not exercise, most likely first.
Each has a test in the task named.

1. Images with `NaN` pixels (NO_DATA regions) must read back as `NaN`, not error or zero — fixture variant `nan` (Task 3), compared NaN-aware (Task 9).
2. Masks with more than 31 planes are split over several int32 HDUs, and `null` placeholders shift bit positions — synthetic 40-plane unpack test (Task 7).
3. Non-zero image origin (`yx0`) must shift both pixel indices and the GRID frame correctly — cell coadd fixture has `yx0 = (48, 36)`; GRID test (Task 8).
4. Tile shapes other than one row, with partial edge tiles, must reassemble in image order — fixture variant `tiled` with tile shape (5, 7) on 16×16 (Task 3), `untile` unit test (Task 6).
5. Uncompressed `IMAGE` HDUs (compression disabled at write time) must read like compressed ones — fixture variant `uncompressed` (Task 3), read in Task 6 and Task 9.

---

## File Structure

`lsst/images` (`/Users/timj/work/lsst/pipelines/images`):

- Modify `python/lsst/images/tests/_minify_for_fixtures.py`: `minify()` gains `linearize_projection`.
- Modify `python/lsst/images/cli/_minify.py`: `--keep-projection` flag.
- Modify `tests/test_cli.py`: test for the flag.
- Create `doc/changes/DM-NNNNN.feature.rst`.

`tadpl-rs` (this repository):

| Path | Responsibility |
|---|---|
| `Cargo.toml`, `README.md`, `.github/workflows/ci.yml` | Package, docs, CI (test, clippy, fmt, wasm32 build). |
| `src/lib.rs` | Module declarations and public re-exports. |
| `src/error.rs` | `Error`, `Result`. |
| `src/geom.rs` | `Interval`, `Bbox`. |
| `src/model/mod.rs` | `parse_tree`, `SchemaId`, `parse_schema_url`. |
| `src/model/array.rs` | `NumberType`, `ArrayReference`, `InlineArray`, `Nested`, `ArrayData`, `PlainArray`. |
| `src/model/image.rs`, `src/model/mask.rs`, `src/model/transform.rs`, `src/model/product.rs` | Serde types for the core nodes. |
| `src/version.rs` | Stamp checks and product policy; `DataModel`. |
| `src/archive.rs` | `ArchiveSource` trait, `InlineOnly`, inline-array decoding. |
| `src/tiles.rs` | `untile`. |
| `src/fits.rs` | `FitsArchive`: HDU index, JSON rows, image pixels. |
| `src/image.rs` | `ImageArray`, `Image`. |
| `src/mask.rs` | `MaskPlane`, `MaskSchema`, `Mask`, `unpack_chunks`. |
| `src/projection.rs` | `SkyProjection`. |
| `src/masked_image.rs` | `MaskedImage`. |
| `scripts/make_fixtures.py` | Writes `tests/data/{json,fits,reference}`. |
| `tests/common/mod.rs` | Reference loading and comparison helpers. |
| `tests/json_models.rs`, `tests/masked_image.rs` | Integration tests of public items; `pub(crate)` items are unit-tested in their own modules. |

---

### Task 1: `minify --keep-projection` in `lsst/images`

Work in `/Users/timj/work/lsst/pipelines/images`; all paths in this task are relative to it.

**Files:**
- Modify: `python/lsst/images/tests/_minify_for_fixtures.py` (`minify`, around line 124)
- Modify: `python/lsst/images/cli/_minify.py`
- Test: `tests/test_cli.py`
- Create: `doc/changes/DM-NNNNN.feature.rst`

**Interfaces:**
- Produces: `minify(in_path: str, out_path: str, *, linearize_projection: bool = True) -> None`; CLI `lsst-images-admin minify [--keep-projection] INPUT OUTPUT`.

- [ ] **Step 1: Branch.** `git checkout -b tickets/DM-NNNNN` (ticket number from the user).

- [ ] **Step 2: Write the failing test** in `tests/test_cli.py`:

```python
def test_minify_keep_projection(tmp_path: Path) -> None:
    """Verify --keep-projection preserves the stored pixel-to-sky mapping."""
    src = TEST_DATA / "schemas" / "visit_image" / "visit_image-1.1.0-dp2.json"
    out = tmp_path / "kept.json"
    result = CliRunner().invoke(main, ["minify", "--keep-projection", str(src), str(out)])
    assert result.exit_code == 0, result.output
    before = json.loads(src.read_text())["sky_projection"]["pixel_to_sky"]["mappings"]
    after = json.loads(out.read_text())["sky_projection"]["pixel_to_sky"]["mappings"]
    assert after == before
```

Use whatever constant `tests/test_cli.py` already uses for the test-data directory; add one if none exists.

- [ ] **Step 3: Run it.** `pytest tests/test_cli.py -k keep_projection -v` → FAIL (`no such option: --keep-projection`).

- [ ] **Step 4: Implement.** Add `linearize_projection` to `minify()` and pass it to `_subset_visit_image` / `_subset_difference_image` only (the cell-coadd subsetter has no such option and already keeps its projection). Add `@click.option("--keep-projection", is_flag=True, default=False, help="Keep the real pixel-to-sky projection instead of an affine approximation (visit and difference images).")` and call `_minify(input, output, linearize_projection=not keep_projection)`.

- [ ] **Step 5: Run tests.** `pytest tests/test_cli.py tests/test_serialization_backends.py -v` → PASS; `ruff check python tests && ruff format --check python tests && mypy python` → clean.

- [ ] **Step 6: News fragment** `doc/changes/DM-NNNNN.feature.rst`: "Added ``--keep-projection`` to ``lsst-images-admin minify`` so minified fixtures can keep the real sky projection."

- [ ] **Step 7: Commit.** `git add -A python tests doc/changes && git commit -m "Add --keep-projection option to minify"`.

---

### Task 2: Crate scaffold, errors, geometry, CI

**Files:**
- Create: `Cargo.toml`, `src/lib.rs`, `src/error.rs`, `src/geom.rs`, `.github/workflows/ci.yml`, `README.md`, `.gitignore` (`/target`)

**Interfaces:**
- Produces:

```rust
// src/error.rs
#[derive(Debug, thiserror::Error)]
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
`cargo add fitsrs --git https://github.com/cds-astro/fitsrs --branch lsst-fits-data`
`cargo add starlink-ast --git https://github.com/Starlink/starlink-ast-rs`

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

- [ ] **Step 6: Verify.** `cargo test` → PASS. `rustup target add wasm32-unknown-unknown --toolchain stable && rustup run stable cargo build --lib --target wasm32-unknown-unknown` → success. If a dependency fails to build for wasm32, stop and report which one.

- [ ] **Step 7: CI and README.** `.github/workflows/ci.yml`: one job on `ubuntu-latest` with `dtolnay/rust-toolchain@stable` (components `clippy, rustfmt`, target `wasm32-unknown-unknown`) running `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `cargo build --lib --target wasm32-unknown-unknown`. `README.md`: one paragraph on purpose and a link to the spec.

- [ ] **Step 8: Commit.** `git add -A && git commit -m "Scaffold tadpl crate with errors and geometry"`.

---

### Task 3: Fixture and reference generator

**Files:**
- Create: `scripts/make_fixtures.py`, `tests/data/json/**`, `tests/data/fits/*.fits`, `tests/data/reference/*.json`

**Interfaces:**
- Produces: `python scripts/make_fixtures.py --images-repo PATH [--real FILE ...]` and these files, which later tasks read:
  - `tests/data/json/<schema>/<file>.json`: verbatim copies of every file under `<images-repo>/tests/data/schemas/{visit_image,difference_image,cell_coadd,masked_image,image,mask,sky_projection,transform,camera_frame_set}/`.
  - `tests/data/fits/<stem>.fits`: each product fixture (`visit_image`, `difference_image`, `cell_coadd`, `masked_image`) read with `lsst.images.serialization.read_archive` and written with `lsst.images.fits.write` using default compression.
  - Extra variants of `visit_image-1.1.0-dp2` only: `<stem>-uncompressed.fits` (`compression_options` mapping each of `"image"`, `"mask"`, `"variance"` to `None`; the script asserts the `IMAGE` HDU's `XTENSION` is `IMAGE`), `<stem>-tiled.fits` (`FitsCompressionOptions(tile_shape=(5, 7))` for the same three names; the script asserts `ZTILE1 == 7` and `ZTILE2 == 5`), `<stem>-nan.fits` (image array `[:3, :3] = nan` before writing).
  - `--real FILE`: run `minify(FILE, tmp, linearize_projection=False)` (Task 1) and write `tests/data/fits/real-<stem>.fits`.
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

- [ ] **Step 2: Run it** in the stack environment: `python scripts/make_fixtures.py --images-repo /Users/timj/work/lsst/pipelines/images`.
Expected: 12 product FITS files plus 3 variants, 15 reference files, and the JSON copies; exits 0.

- [ ] **Step 3: Check one by hand.** `python -c "from astropy.io import fits; fits.info('tests/data/fits/visit_image-1.1.0-dp2-tiled.fits')"` lists `IMAGE`, `MASK`, `VARIANCE`, `JSON`, `INDEX`.

- [ ] **Step 4: Commit.** `git add scripts tests/data && git commit -m "Add fixture and reference generator with generated fixtures"`.

---

### Task 4: Serde models for the masked-image core

**Files:**
- Create: `src/model/mod.rs`, `src/model/array.rs`, `src/model/image.rs`, `src/model/mask.rs`, `src/model/transform.rs`, `src/model/product.rs`
- Test: `tests/json_models.rs`

**Interfaces:**
- Produces (all `#[derive(Debug, Clone, serde::Deserialize)]`; no `#[serde(flatten)]` anywhere — the `typify` spike showed flattened optionals misread silently):

```rust
// model/mod.rs
pub fn parse_tree<T: serde::de::DeserializeOwned>(text: &str) -> Result<T>; // json5; errors → Error::Json
pub struct SchemaId { pub name: String, pub version: String, pub major: u64 }
pub fn parse_schema_url(url: &str) -> Result<SchemaId>; // last path segment, split at the last '-'

// model/array.rs
#[serde(rename_all = "lowercase")]
pub enum NumberType { Bool, Uint8, Uint16, Uint32, Uint64, Int8, Int16, Int32, Int64, Float32, Float64 }
pub struct ArrayReference { pub source: String, pub shape: Vec<usize>, pub datatype: NumberType }
#[serde(untagged)] pub enum Nested { Bool(bool), Num(f64), List(Vec<Nested>) }
pub struct InlineArray { pub data: Vec<Nested>, pub datatype: NumberType }
#[serde(untagged)] pub enum ArrayData {          // variant order is the match order
    ReferenceQuantity { value: ArrayReference, unit: String },
    InlineQuantity { value: InlineArray, unit: String },
    Reference(ArrayReference),
    Inline(InlineArray),
}
#[serde(untagged)] pub enum PlainArray { Reference(ArrayReference), Inline(InlineArray) }

// Every node marked /* stamp */ has: pub schema_url: Option<String>,
// #[serde(default = "one")] pub min_read_version: u64   (absent means 1)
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
pub struct PointerColumn { pub name: String }
pub struct PointerModel { pub column: PointerColumn, pub row: usize }
#[serde(untagged)] pub enum MappingModel { Ast(AstMapping), Pointer(PointerModel) }
pub struct TransformModel { /* stamp */, #[serde(default)] pub frames: Vec<FrameModel>,
                            #[serde(default)] pub bounds: Vec<serde::de::IgnoredAny>,
                            #[serde(default)] pub mappings: Vec<MappingModel> }
pub struct SkyProjectionModel { /* stamp */, pub pixel_to_sky: TransformModel,
                                #[serde(default)] pub fits_approximation: Option<TransformModel> }
// model/product.rs — the top-level keys every product shares; other keys are ignored
pub struct MaskedImageCore { /* stamp */, pub image: ImageModel, pub mask: MaskModel,
                             pub variance: ImageModel,
                             #[serde(default)] pub sky_projection: Option<SkyProjectionModel> }
```

- [ ] **Step 1: Write the failing tests** in `tests/json_models.rs` (read files via `concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/json/...")`):

```rust
#[test]
fn every_product_fixture_parses_its_core() {
    // every file under tests/data/json/{visit_image,difference_image,cell_coadd,masked_image}/
    // parses as MaskedImageCore; assert image.yx0 == mask.yx0 == variance.yx0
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

- [ ] **Step 2: Run.** `cargo test --test json_models` → FAIL (types missing).

- [ ] **Step 3: Implement** the model modules; `lib.rs` adds `pub mod model;`.

- [ ] **Step 4: Run.** `cargo test --test json_models` → PASS; wasm build still succeeds.

- [ ] **Step 5: Commit.** `git commit -am "Add serde models for the masked-image core"` (add new files first).

---

### Task 5: Version and product policy

**Files:**
- Create: `src/version.rs`
- Test: unit tests in `src/version.rs`

**Interfaces:**
- Consumes: `MaskedImageCore`, `parse_schema_url`, `SchemaId` (Task 4).
- Produces:

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataModel { pub name: String, pub version: String, pub known: bool }
pub(crate) fn check_node(expected: &str, schema_url: Option<&str>, min_read_version: u64) -> Result<SchemaId>;
pub(crate) fn check_core(core: &MaskedImageCore) -> Result<DataModel>;
```

`check_node`: missing URL → `Error::Invalid`; name ≠ `expected` → `Error::NotAMaskedImage`; `min_read_version` > supported major → `Error::UnsupportedVersion`.
`check_core` (spec, "Which products open"): checks `image` and `variance` as `image`, `mask` as `mask`, each present `sky_projection` (top level and nested in `image`/`mask`/`variance`) as `sky_projection`, and its `pixel_to_sky` and `fits_approximation` as `transform`; then the product: known name (Global Constraints list) → also check its `min_read_version`, `known: true`; unknown name → `known: false`, no product-level check.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn all_product_fixtures_pass_and_are_known()   // every product JSON fixture → Ok(DataModel{known: true, ..}) with name from its file
#[test] fn too_new_node_is_rejected()                  // dp2 text with mask "min_read_version": 1 → 2: Err(UnsupportedVersion{schema: "mask", min_read_version: 2, supported: 1})
#[test] fn wrong_node_schema_is_not_a_masked_image()   // dp2 text with image schema_url "…/mask-1.0.0": Err(NotAMaskedImage(_))
#[test] fn unknown_product_opens_unrecognized()        // dp2 text with top-level schema_url "…/novel_image-3.0.0" and min_read_version 3: Ok(DataModel{name: "novel_image", version: "3.0.0", known: false})
#[test] fn too_new_known_product_is_rejected()         // dp2 text with top-level min_read_version 2: Err(UnsupportedVersion{schema: "visit_image", ..})
```

Each test parses `visit_image-1.1.0-dp2.json` into `MaskedImageCore` and mutates the `pub` stamp fields (`schema_url`, `min_read_version`) before calling `check_core`.

- [ ] **Step 2: Run.** `cargo test version::` → FAIL.
- [ ] **Step 3: Implement** `src/version.rs`; re-export `DataModel` from `lib.rs`.
- [ ] **Step 4: Run.** `cargo test` → PASS.
- [ ] **Step 5: Commit.** `git commit -am "Add schema stamp checks and product policy"`.

---

### Task 6: FITS archive and tile reassembly

**Files:**
- Create: `src/archive.rs` (trait only in this task), `src/tiles.rs`, `src/fits.rs`, `src/image.rs` (`ImageArray` only in this task)
- Test: unit tests in `src/tiles.rs` and `src/fits.rs` (reading `tests/data/fits/*` via `CARGO_MANIFEST_DIR`).

**Interfaces:**
- Produces:

```rust
// src/image.rs
#[derive(Clone, Debug, PartialEq)]
pub enum ImageArray { U8(Array2<u8>), I16(Array2<i16>), I32(Array2<i32>), F32(Array2<f32>), F64(Array2<f64>) }
impl ImageArray { pub fn shape(&self) -> [usize; 2]; }

// src/archive.rs
pub(crate) trait ArchiveSource {
    fn read_array(&self, reference: &ArrayReference) -> Result<ImageArray>;
    fn json_row(&self, row: usize) -> Result<String>;
}

// src/tiles.rs — pixels arrive tile by tile, tiles in row-major order, pixels row-major within a tile
pub(crate) fn untile<T: Copy + Default>(tiled: impl IntoIterator<Item = T>,
    width: usize, height: usize, tile_w: usize, tile_h: usize) -> Result<Vec<T>>;

// src/fits.rs
pub(crate) fn parse_source(source: &str) -> Result<(String, i64)>; // fits:<extname>[,<extver>][[n]]
pub(crate) struct HduInfo { pub index: usize, pub extname: String, pub extver: i64,
    pub data_offset: usize, pub naxis1: usize, pub naxis2: usize, pub theap: Option<usize>,
    pub tform1: Option<String>, pub zimage: bool, pub ztile: Option<[usize; 2]> /* (ZTILE1, ZTILE2) */,
    pub znaxis: Option<[usize; 2]> /* (ZNAXIS1, ZNAXIS2) */ }
pub(crate) struct FitsArchive<'a> { bytes: &'a [u8], hdus: Vec<HduInfo> }
impl<'a> FitsArchive<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Self>;
    pub fn hdu(&self, extname: &str, extver: i64) -> Result<&HduInfo>;
    pub fn read_image(&self, extname: &str, extver: i64) -> Result<ImageArray>;
}
impl ArchiveSource for FitsArchive<'_> { /* read_array checks shape == reference.shape */ }
```

Decisions:
- `open` walks every HDU once with `fitsrs::Fits::from_reader(std::io::Cursor::new(bytes))`, recording header values with `get_parsed` and `get_data_unit_byte_offset()`. The primary HDU is `("", 1)`; `EXTVER` defaults to 1.
- `json_row` reads the `JSON` HDU directly from `bytes`, not through fitsrs. `TFORM1` must start with `PB` or `1PB`, else `Error::Unsupported`. The row's descriptor is two big-endian `i32` (count, offset) at `data_offset + row * naxis1`. The cell is `bytes[heap + offset .. heap + offset + count]` with `heap = data_offset + theap.unwrap_or(naxis1 * naxis2)`, decoded as UTF-8. A row ≥ `naxis2` → `Error::Invalid`.
- `read_image` re-walks to `index` and calls `get_data`.
  - `XImage` pixels are already in image order.
  - Tile-compressed `XBinaryTable` pixels (`BinaryTableData::TileCompressed`) go through `untile` with `ZTILE1` (default `ZNAXIS1`) and `ZTILE2` (default 1).
  - The result is reshaped to `(NAXIS2|ZNAXIS2, NAXIS1|ZNAXIS1)`.
  - Pixel types other than the five `ImageArray` variants → `Error::Unsupported`.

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
    // visit_image-1.1.0-dp2.fits: json_row(0) parses as MaskedImageCore; json_row(1) → Err(Invalid)
}
#[test] fn images_match_reference_in_every_variant() {
    // for "", "-uncompressed", "-tiled", "-nan": read_image("IMAGE", 1) == reference image values
    // (F32; compare bitwise so NaN == NaN), read_image("MASK", 1) is I32 with shape [16, 16]
}
```

- [ ] **Step 2: Run.** `cargo test` → FAIL.
- [ ] **Step 3: Implement** `tiles.rs`, `fits.rs`, `ImageArray`, the trait.
- [ ] **Step 4: Run.** `cargo test` → PASS; wasm build succeeds.
- [ ] **Step 5: Commit.** `git commit -am "Read HDUs, JSON rows and tile-compressed pixels"`.

---

### Task 7: Image and Mask from the models

**Files:**
- Modify: `src/archive.rs` (add `InlineOnly`, `decode_inline`, `resolve_plain`, `resolve_data`), `src/image.rs` (add `Image`)
- Create: `src/mask.rs`
- Test: unit tests in `src/mask.rs` and `src/image.rs`

**Interfaces:**
- Consumes: `ArchiveSource`, `ImageArray` (Task 6); `ImageModel`, `MaskModel`, `ArrayData`, `PlainArray`, `InlineArray` (Task 4).
- Produces:

```rust
// archive.rs
pub(crate) struct InlineOnly; // ArchiveSource whose read_array/json_row return Error::Unsupported
pub(crate) fn decode_inline(a: &InlineArray) -> Result<ImageArray>; // 2-D rectangular only; uint8/int16/int32/float32/float64
pub(crate) fn resolve_plain(a: &PlainArray, src: &dyn ArchiveSource) -> Result<ImageArray>;
pub(crate) fn resolve_data(a: &ArrayData, src: &dyn ArchiveSource) -> Result<(ImageArray, Option<String>)>; // with unit

// image.rs
#[derive(Clone, Debug)]
pub struct Image { pub array: ImageArray, pub unit: Option<String>, pub bbox: Bbox }
impl Image { pub(crate) fn from_model(m: &ImageModel, src: &dyn ArchiveSource) -> Result<Image>; }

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
    pub(crate) fn from_model(m: &MaskModel, src: &dyn ArchiveSource) -> Result<Mask>;
}
pub(crate) fn unpack_chunks(chunks: &[Array2<i32>], schema: &MaskSchema) -> Result<Array3<u8>>;
```

Rules (spec, Masks):
- The in-memory layout is always `u8`, whatever the model `dtype` says; plane index `n` counts `null` placeholders.
- On disk, the non-null planes in order are split into chunks of 31. Non-null plane `m` is chunk `m / 31`, bit `m % 31`.
- The chunk count must be `max(1, ceil(non_null / 31))`, else `Error::Invalid`.
- Every chunk must be `I32` with the bbox shape; any other type is `Error::Invalid`.
- A `PlainArray` reference with three dimensions → `Error::Unsupported` (the native 3-D layout of non-FITS archives).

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
    // tests/data/json/visit_image/visit_image-1.1.0-dp2.json → MaskedImageCore → Mask::from_model(&core.mask, &InlineOnly)
    // every plane's get(name) equals reference/visit_image-1.1.0-dp2.json mask.bits[name];
    // Image::from_model(&core.image, &InlineOnly) values equal reference image values, unit "nJy"
}
#[test] fn reference_array_with_inline_only_is_unsupported()
```

- [ ] **Step 2: Run.** `cargo test` → FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run.** `cargo test` → PASS; wasm build succeeds.
- [ ] **Step 5: Commit.** `git commit -am "Build Image and Mask from the serialized models"`.

---

### Task 8: SkyProjection

**Files:**
- Create: `src/projection.rs`
- Test: unit tests in `src/projection.rs`.

**Interfaces:**
- Consumes: `SkyProjectionModel`, `TransformModel`, `FrameModel`, `PixelFrame`, `MappingModel` (Task 4); `ArchiveSource` (Task 6); `Bbox` (Task 2).
- Produces:

```rust
pub struct SkyProjection { /* pixel_to_sky: starlink_ast::mappings::DynMapping, in_frame: PixelFrame */ }
impl SkyProjection {
    pub(crate) fn from_model(m: &SkyProjectionModel, src: &dyn ArchiveSource) -> Result<SkyProjection>;
    pub fn in_frame(&self) -> &PixelFrame;
    pub fn pixel_to_sky(&self, x: &[f64], y: &[f64]) -> Result<(Vec<f64>, Vec<f64>)>; // radians, RA in [0, 2π)
    pub fn sky_to_pixel(&self, ra: &[f64], dec: &[f64]) -> Result<(Vec<f64>, Vec<f64>)>;
    pub fn grid_frame_set(&self, bbox: &Bbox) -> Result<starlink_ast::frames::FrameSet>;
}
```

Rules (spec, Sky projection):
- `from_model` uses `pixel_to_sky` only. Frame, bounds and mapping counts must agree, else `Error::Invalid`. The first frame must be `Pixel`, the last `Sky(Icrs)`, and there must be at least one mapping, else `Error::NotAMaskedImage`.
- `MappingModel::Ast`: `starlink_ast::from_native_string`. `AnyObject::FrameSet(fs)` becomes `fs.mapping(FrameRef::Base, FrameRef::Current)?`; anything else uses `into_mapping()`; a non-mapping object → `Error::Ast`.
- `MappingModel::Pointer` → `Error::Unsupported("archive pointer mappings")`.
- Steps compose with `CmpMap::new(acc, next, Composition::Series)`.
- `pixel_to_sky`/`sky_to_pixel` use `Mapping::tran2(…, true/false)`, then wrap RA with `rem_euclid(TAU)`.
- `grid_frame_set` mirrors Python `_get_ast_frame_set` + `_prepend_ast_shift(…, 1 − x0, 1 − y0, "GRID")`:
  1. `FrameSet::new(in)`, where `in = BasicFrame::new(2)` with `set_ident(ident)`, `set_unit(1|2, unit)` and `set_label(1, "x")`, `set_label(2, "y")`.
  2. `add_frame(FrameRef::Base, pixel_to_sky.clone(), SkyFrame::new(SkySystem::Icrs))`.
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

### Task 9: MaskedImage and end-to-end reference tests

**Files:**
- Create: `src/masked_image.rs`, `tests/common/mod.rs`, `tests/masked_image.rs`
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
    pub(crate) fn from_tree(tree: &str, src: &dyn ArchiveSource) -> Result<MaskedImage>;
}
```

`from_tree`:
1. Parse `MaskedImageCore`, then `check_core`.
2. Build `image`, `variance` and `mask`.
3. The projection is the top-level `sky_projection`, falling back to `image.sky_projection` when the top-level one is absent.

`from_bytes` = `FitsArchive::open` + `json_row(0)` + `from_tree`.
`lib.rs` re-exports `MaskedImage`, `DataModel`, `Image`, `ImageArray`, `Mask`, `MaskPlane`, `MaskSchema`, `SkyProjection`, `Bbox`, `Interval`, `Error`, `Result`; `model` stays public for callers who want other parts of the tree.

- [ ] **Step 1: Write the failing tests.** `tests/common/mod.rs` has `Reference` (serde, mirroring the Task 3 JSON), `references() -> Vec<Reference>` over `tests/data/reference/*.json`, `assert_f32_bits_eq`, `assert_angles_close`. `tests/masked_image.rs`:

```rust
#[test] fn every_fits_fixture_matches_its_reference() {
    // for each reference: MaskedImage::read(fits path)
    // data_model name/version equal; image.bbox, mask.bbox(), variance.bbox == reference bbox
    // image/variance values bitwise-equal (NaN-aware), units equal
    // mask.planes() names/descriptions equal; mask.get(name) equals bits for every non-null plane
    // sky: None ⇔ reference null; else pixel_to_sky within 1 mas, sky_to_pixel within 0.005 px
}
#[test] fn from_reader_equals_read()                 // visit_image-1.1.0-dp2.fits through both paths: same image values
#[test] fn non_fits_bytes_are_an_error()            // from_bytes(b"not a fits file") → Err(Fits(_) | Invalid(_))
```

and a unit test in `src/masked_image.rs`:

```rust
#[test] fn json_fixtures_assemble_with_inline_only() // every product JSON fixture: from_tree(text, &InlineOnly) is Ok
```

- [ ] **Step 2: Run.** `cargo test` → FAIL.
- [ ] **Step 3: Implement**; add a README example:

```rust
let mi = tadpl::MaskedImage::read("visit.fits")?;
let (ra, dec) = mi.sky_projection.as_ref().unwrap().pixel_to_sky(&[100.0], &[200.0])?;
let saturated = mi.mask.get("SATURATED");
```

- [ ] **Step 4: Run.** `cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --check && rustup run stable cargo build --lib --target wasm32-unknown-unknown` → all pass.
- [ ] **Step 5: Commit.** `git commit -am "Add MaskedImage reader with end-to-end reference tests"`.

---

### Task 10: Real data-release fixtures

Needs files only the user has.
Ask the user for the paths to one real visit image and one real cell coadd, and confirm that minified versions may be committed.

**Files:**
- Create: `tests/data/fits/real-*.fits`, `tests/data/reference/real-*.json`

- [ ] **Step 1: Generate.** With Task 1's branch set up in the stack: `python scripts/make_fixtures.py --images-repo /Users/timj/work/lsst/pipelines/images --real VISIT.fits COADD.fits`.
- [ ] **Step 2: Confirm the real projection was kept.** The visit fixture's JSON tree mapping text contains `Begin FrameSet` and is longer than 10 000 characters.
- [ ] **Step 3: Run.** `cargo test --test masked_image` → PASS (the data-driven test picks the new references up). A failure here is a real finding; report it with the failing coordinates before changing code.
- [ ] **Step 4: Commit.** `git add tests/data && git commit -m "Add minified real data-release fixtures"`.
