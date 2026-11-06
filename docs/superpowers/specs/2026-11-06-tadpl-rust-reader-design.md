# tadpl: a read-only Rust reader for Rubin masked images

Status: experimental design, 2026-11-06.

Repository paths such as `python/...`, `schemas/`, `tests/data/schemas/` and `doc/` refer to the Python `lsst/images` repository (`../images` beside this one), not to `tadpl-rs`.

## Intent

Rubin data releases ship image products (visit images, difference images, cell coadds) as FITS files written by the Python `lsst.images` package.
A Rust viewer that opens one of these files today sees three unrelated HDUs called `IMAGE`, `MASK` and `VARIANCE`.
It does not know they belong together, it does not know what the mask bits mean, and it can only use the FITS-WCS approximation in the headers.

The files carry much more than that.
A JSON data model (defined with pydantic, published as JSON schemas) ties the HDUs together, names and describes every mask plane, and stores the true pixel-to-sky transform as Starlink AST objects.

`tadpl` is a standalone Rust crate that reads that data model and hands the caller a `MaskedImage` object, shaped like the Python one: image, mask, variance and sky projection.
The first consumer is a standalone Rust prototype of the Starlink GAIA image viewer.
Firefly may use it later.

The work is also an experiment to learn how much of the Python models Rust can represent, and whether serde is an adequate stand-in for pydantic when reading.

The name follows an upcoming split of the Python package: `tadpl` will hold the core models (Image, Mask, MaskedImage, SkyProjection, transforms, serialization) and `lsst.images` will hold Rubin-specific models such as `VisitImage` and `DifferenceImage`.
The Rust crate mirrors the core.

## Goals

- Open any product whose JSON tree contains the masked-image core and return a `MaskedImage`.
- Expose mask planes by name, with their descriptions.
- Provide the full AST sky projection stored in the file, not the FITS-WCS approximation in the headers.
- Compile for `wasm32-unknown-unknown` from the first commit.
- Honor the schema-versioning rules so that files the crate is too old for are rejected rather than misread.

## Non-goals

These are calls made in the design discussion, not requirements from the data.

- Writing files.
- Formats other than FITS (HDF5, NDF, JSON-only archives).
- PSFs, aperture corrections, backgrounds, summary statistics, `obs_info`, provenance, noise realizations, mask fractions, and other product-specific components.
- Partial or cutout reads; whole images are read.
- Full JSON-schema validation, or re-implementing pydantic validators beyond what the core needs.
- Rubin-specific product types (`VisitImage`, `DifferenceImage`, `CellCoadd`).
  These could later wrap a `MaskedImage`, mirroring the `tadpl` / `lsst.images` split.
- Viewer integration; the GAIA prototype is a separate project that depends on this crate.

## Anti-goals

The crate fails even if it otherwise works when any of these happen:

- Sky coordinates disagree with Python `lsst.images` reading the same file.
- A dependency or code path breaks the wasm32 build.
- A file is silently misread, for example one whose `min_read_version` is newer than the crate supports, or one with a structure the crate does not understand.

## Decided

These were decided by the project owner during the discussion.

- A standalone crate named `tadpl`.
- FITS reading uses the CDS [`fitsrs`](https://github.com/cds-astro/fitsrs) crate.
  [PR #48](https://github.com/cds-astro/fitsrs/pull/48) (branch `lsst-fits-data`) fixes reading of these files' tile-compressed HDUs; depend on that branch until it is released.
- AST uses the `starlink-ast` crate from the pure-Rust port (`Starlink/starlink-ast-rs` on GitHub, crate `crates/starlink-ast`), which already builds for wasm32 and provides `serial::from_native_string`.
- The public result is a `MaskedImage`-like object mirroring the Python class, not loose components.
- The viewer works from AST `GRID` coordinates, so the image origin is applied with a `ShiftMap` in front of the pixel-to-sky transform.
- Read-only and FITS-only for now.
- Wasm compatibility is required from the start even though the first consumer is a native app.

## Designer's calls

These were made while writing the design and have not been confirmed by the project owner.

- The crate lives in its own new repository.
  It keeps copies of the JSON fixtures from `tests/data/schemas/` and of small FITS files written by the Python package, with a script that refreshes them from a Python checkout.
- Hand-written serde types for the core rather than code generated from the JSON schemas (see below).
- The mask mirrors the Python in-memory layout.
- Pointer-form mappings parse but are reported as unsupported.
- The non-goals above.

## The file format

Everything below was confirmed against the Python source in `lsst/images` and the example file `x.fits` (a minified DP2 visit image).

### Primary header

| Keyword | Meaning |
|---|---|
| `DATAMODL` | Schema URL of the top-level tree, e.g. `https://images.lsst.io/schemas/visit_image-1.1.0`. |
| `FMTVER` | Container layout version (currently `1`). |
| `JSONADDR`, `JSONSIZE` | Byte offset and size of the `JSON` HDU (header plus data). |
| `INDXADDR`, `INDXSIZE` | Byte offset and size of the `INDEX` HDU. |

The `INDEX` HDU is a binary table with one row per HDU and columns `EXTNAME`, `EXTVER`, `XTENSION`, `ZIMAGE`, `HDRADDR`, `DATADDR`, `DATSIZE`.
It lets a reader seek straight to any HDU without walking the file.

The schema URL host and path may change after the package split, so identify the schema by the trailing `<name>-<version>` rather than the full URL.

### The JSON HDU

`EXTNAME = 'JSON'`, a binary table with a single column `JSON` of type `PB(n)` (variable-length bytes, stored in the heap).
Row 0 is the top-level tree as UTF-8 JSON.
Rows 1 onward are pointer targets: separately serialized objects (such as camera FrameSets) referenced from the tree by row number.

Python writes the non-standard tokens `NaN`, `Infinity` and `-Infinity` (for example in `summary_stats` in `x.fits`).
`serde_json` rejects these anywhere in the document, including in fields the crate ignores, so the JSON layer has to tolerate them without corrupting values in the parts the crate does read.

### The masked-image core of every product

The top-level trees of `visit_image-1.1.0`, `difference_image-1.2.0`, `cell_coadd-1.0.0` and `masked_image-1.0.0` all have the keys `image`, `mask`, `variance` and `sky_projection`, and all four reference the same schema definitions.
Deserializing only those keys, plus `schema_version` and `min_read_version`, and ignoring everything else, is how one `MaskedImage::read` serves every product.

Every model node that is an "archive tree" carries `schema_version` (semver string), `min_read_version` (integer) and `schema_url`.

### Images (`image`, `variance`)

```json
{
  "schema_version": "1.0.0", "min_read_version": 1,
  "data": {
    "value": {"source": "fits:IMAGE", "shape": [16, 16], "datatype": "float32", "byteorder": "big"},
    "unit": "nJy"
  },
  "yx0": [0, 0],
  "schema_url": "https://images.lsst.io/schemas/image-1.0.0"
}
```

- `data` is one of four shapes:
  - an array reference with a unit (`{value: <ref>, unit}`, as above);
  - a bare array reference;
  - an inline array (`{data: [...], datatype}`);
  - an inline array with a unit.
- An array reference is `{source, shape, datatype, byteorder}`.
  `datatype` is one of `bool`, `uint8`, `uint16`, `uint32`, `uint64`, `int8`, `int16`, `int32`, `int64`, `float32`, `float64`.
  `byteorder` is always `"big"`.
- `source` matches `fits:(?P<extname>[\w/\-]+)(,(?P<extver>\d+))?(\[\d+\])?`; `EXTVER` defaults to 1, and the trailing `[n]` (used for table columns) is ignored when locating the HDU.
- `yx0` is the logical coordinate of the first array pixel, ordered (y, x).
- Units are astropy unit strings (`nJy`, `nJy**2`); keep them as strings.
- A nested `sky_projection` may appear on an image or mask node.
  The top-level one is the projection for the `MaskedImage`; like Python, fall back to the `image` node's nested one when the top-level one is absent.

Pixel HDUs are tile-compressed images (binary tables with `ZIMAGE = T`).
The writer defaults to lossless `GZIP_2` with one-row tiles, and also supports `GZIP_1`, `RICE_1` and quantization with `NO_DITHER`, `SUBTRACTIVE_DITHER_1` or `SUBTRACTIVE_DITHER_2`.
The pixel headers also contain a FITS-WCS approximation and an `A` linear WCS from the FITS array to logical pixels; the crate does not need either.

### Masks (`mask`)

```json
{
  "data": [{"source": "fits:MASK", "shape": [16, 16], "datatype": "int32", "byteorder": "big"}],
  "yx0": [0, 0],
  "planes": [{"name": "BAD", "description": "Bad pixel in the instrument, ..."}, ...],
  "dtype": "uint8"
}
```

- `planes` is an ordered list; entries may be `null`, which are placeholders occupying a slot.
- `dtype` is the Python in-memory element type.
  In memory, the mask is a `(ny, nx, mask_size)` array of `dtype`, and the plane at overall index `n` (counting placeholders) lives in element `n / bits` at bit `n % bits`.
  `bits` is the element width for unsigned types and the width minus one for signed types, so 8 for `uint8`.
- On disk in FITS, the non-null planes, in order, are split into chunks of 31 (an `int32` minus its sign bit).
  Chunk `k` is the `k`-th entry of `data`, a 2-D `int32` HDU, and plane `j` within a chunk is bit `j` (value `1 << j`).
  A mask with no planes is written as one array.
- The mask HDU headers duplicate the plane list as `MSKNnnnn` (name), `MSKMnnnn` (bit value) and `MSKDnnnn` (description, using `CONTINUE`).
  The JSON is authoritative.
- A `data` entry with a 3-D shape is the native layout used by non-FITS archives; FITS files written by the Python package never contain one.

Python reference: `MaskSchema.split`, `MaskPlaneBit.compute`, `MaskSerializationModel.deserialize` in `python/lsst/images/_mask.py`.

### Sky projection (`sky_projection`)

```json
{
  "pixel_to_sky": {
    "frames": [{"frame_type": "DETECTOR", "instrument": "LSSTCam", "visit": 2025052300201, "detector": 118,
                "bbox": {"y": {"start": 0, "stop": 4004}, "x": {"start": 0, "stop": 4096}}},
               "ICRS"],
    "bounds": [{"y": {...}, "x": {...}}, null],
    "mappings": [{"ast": " Begin PolyMap ... End PolyMap\n"}]
  },
  "fits_approximation": { ...same shape, optional... }
}
```

- A transform has `frames`, `bounds` and `mappings`, with `len(frames) == len(bounds) == len(mappings) + 1`.
  Step `i` maps `frames[i]` to `frames[i + 1]`.
- A frame is either the string `"ICRS"` or an object tagged by `frame_type`:
  - `DETECTOR`: `instrument`, `visit` (optional), `detector`, `bbox`.
  - `FOCAL_PLANE`: `instrument`, `visit` (optional), `unit`.
  - `FIELD_ANGLE`: `instrument`, `visit` (optional).
  - `TRACT`: `skymap`, `tract`, `bbox`.
  - `GENERAL`: `unit`, plus other fields.
- A box is `{"y": {"start", "stop"}, "x": {"start", "stop"}}` with exclusive `stop`.
- A mapping is either:
  - inline: `{"ast": "<AST native encoding>"}`.
    The object may be a bare Mapping or a whole FrameSet; a FrameSet is used as its base-to-current mapping, as AST itself does.
  - a pointer: `{"column": {"name": "JSON", "data": <array reference to fits:JSON[1]>}, "row": N}`, meaning row `N` of the JSON table, which holds a separately serialized FrameSet (for example a `camera_frame_set` model whose frames are identified by AST `Ident` values `FOCAL_PLANE`, `FIELD_ANGLE` and `DETECTOR_<id>`).
- Real data-release files use the inline form with a whole FrameSet.
  - Visit images carry a TAN-SIP FrameSet of roughly 100 KB.
  - The cell coadd fixture's FrameSet has frames with domains `PIXEL` (base, the logical pixel frame), `GRID`, `IWC` and `SKY` (current).
    Python builds these by reading the FITS-WCS through a FitsChan and adding the `PIXEL` frame with `ShiftMap(x0 − 1, y0 − 1)` (`Transform.from_fits_wcs`).
  - The committed visit-image fixtures and `x.fits` replace the real FrameSet with a minified `PolyMap`.
- The pointer form is defined but no production writer emits it: it is only produced with `use_frame_sets=True`, which only the Python tests pass.
  Designer's call: model it in the serde types so such files parse, and return a clear "unsupported" error if one is met, until a real writer uses it.
- The steps compose in series.
- Input coordinates are logical pixel coordinates `(x, y)`: pixel centers at integer values, the first array pixel at `(x0, y0)` from `yx0`.
  Output is ICRS `(RA, Dec)` in radians; Python wraps RA into `[0, 2π)` and does not check bounds when applying a transform.
- AST `GRID` coordinates put the first pixel's center at 1, so `GRID → logical` is `ShiftMap(x0 − 1, y0 − 1)`.
  The `A` WCS in the pixel headers (`CRPIX = 1`, `CRVAL = 0` for `yx0 = (0, 0)`) agrees.
  Python's `Transform.as_fits_wcs` builds the GRID-based FrameSet in two steps (`_get_ast_frame_set`, `_prepend_ast_shift`, `_make_ast_frame`).
  First it makes a two-frame FrameSet: a 2-axis Frame for the input frame (`Ident` from the frame, e.g. `LSSTCam@2025052300201/DETECTOR_118` or `lsst_cells_v2@9813`, units from the frame in FITS form, labels `x`/`y`) joined by the composed mapping to an ICRS SkyFrame.
  Then it adds a `GRID` frame at the base with `ShiftMap(1 − x0, 1 − y0)` and makes it the new base.
  A stored FrameSet's intermediate frames (`IWC` and so on) are collapsed into the mapping, not kept; the Rust equivalent does the same.

Python reference: `TransformSerializationModel.deserialize`, `Transform.from_fits_wcs`, `Transform.as_fits_wcs` and `_prepend_ast_shift` in `_transforms/_transform.py`, `SkyProjection.pixel_to_sky` in `_transforms/_sky_projection.py`, `CameraFrameSet` in `cameras/_camera_frame_set.py`.

### Versioning

The rule from `doc/schema-versioning.rst`: reject a node when its on-disk `min_read_version` is greater than the major version of that schema the reader supports.
The on-disk `schema_version` major is deliberately not checked.
No migrations are registered for any of these schemas today.

Every core node carries its own stamp, in every product fixture including the as-shipped cell coadd: `image` and `variance` declare `image-1.0.0`, `mask` declares `mask-1.0.0`, `sky_projection` declares `sky_projection-1.0.0`, and its `pixel_to_sky` declares `transform-1.0.0`.
That lets the crate find a masked image inside any product without modeling the whole product.

Which products open (decided by the project owner):

- A product opens, whatever its name, when its top-level `image` and `variance` nodes declare the `image` schema, its `mask` node declares the `mask` schema, its `sky_projection` (if present) declares `sky_projection`, and every one of those nodes, and the transforms inside the projection, passes the `min_read_version` check for its own schema.
- For a product the crate knows by name (`visit_image`, `difference_image`, `cell_coadd`, `masked_image`), the product-level `min_read_version` is checked too.
- For a product the crate does not know, it opens on the strength of the node checks, and the result reports the product's schema name and version so the caller can tell it is unrecognized.
- Accepted residual risk: a future product could reuse the `image` key for something semantically different while carrying a valid stamp.

## Can serde represent these models?

For reading, yes.
The models are plain records, optional fields, lists, and discriminated unions, all of which serde expresses directly:

- Structs with `Option` fields cover the records.
- Serde ignores unknown fields by default, so the crate can read just the core of a larger product and keep working when Python adds fields.
- `frame_type`-tagged frames map to an internally tagged enum, wrapped in an untagged enum to admit the bare `"ICRS"` string.
- Inline-versus-pointer mappings and the four `data` shapes map to untagged enums.
- Python's generic models (`ImageSerializationModel[P]`) have one concrete form per archive type; for FITS, `P` is always the pointer model (`{column, row}`), so no generics are needed.
  The published schemas instead instantiate `P` with `ArrayReferenceModel`, so they do not exactly describe the pointer fields of a FITS file.

What serde does not provide is pydantic's validators: the version-compatibility check, cross-field consistency checks (lengths of `frames`/`bounds`/`mappings`), and normalization of older spellings.
Those are written by hand, and only for the core.

Generating Rust types from the JSON schemas (for example with `typify`) is possible, but the schemas contain about seventy definitions per product with generic-instantiation names such as `ImageSerializationModel_ArrayReferenceModel_`.
The design calls for hand-written types for the core instead.

## Proposed API

This shape is the designer's proposal, not something the project owner has reviewed in detail.

```rust
// Core entry points; wasm-safe.
MaskedImage::from_bytes(bytes: &[u8]) -> Result<MaskedImage>
MaskedImage::from_reader<R: Read + Seek>(r: R) -> Result<MaskedImage>
// Native only.
MaskedImage::read(path: impl AsRef<Path>) -> Result<MaskedImage>

pub struct MaskedImage {
    pub image: Image,
    pub mask: Mask,
    pub variance: Image,
    pub sky_projection: Option<SkyProjection>,
    pub data_model: DataModel,      // schema name and version, e.g. ("visit_image", "1.1.0")
}

pub struct Image { /* pixels, unit: Option<String>, bbox: Box */ }
pub struct Mask  { /* packed planes, schema: MaskSchema, bbox: Box */ }
impl Mask {
    pub fn planes(&self) -> &[Option<MaskPlane>];        // name + description, in order
    pub fn get(&self, name: &str) -> Option<Array2<bool>>;
}

pub struct SkyProjection { /* composed AST mapping, frames */ }
impl SkyProjection {
    pub fn pixel_to_sky(&self, x: &[f64], y: &[f64]) -> (Vec<f64>, Vec<f64>);  // radians
    pub fn sky_to_pixel(&self, ra: &[f64], dec: &[f64]) -> (Vec<f64>, Vec<f64>);
    // GRID base frame, logical pixel frame, ICRS SkyFrame current frame;
    // for AST-aware viewers.  Mirrors Python's Transform.as_fits_wcs.
    pub fn grid_frame_set(&self, bbox: &Box) -> FrameSet;
}
```

- Names mirror the Python classes so that someone who knows `lsst.images` can read the Rust API.
- The mask mirrors the Python in-memory layout (plane schema plus packed bits) so that plane indices match Python; the on-disk int32 chunking stays private.
- Pixel arrays use the `ndarray` crate.
- The JSON-model types are public in a `serialization` module, so a caller can read other parts of the tree without the crate modeling them.

## Testing

- **Serde layer.**
  Deserialize the core of every committed fixture in `tests/data/schemas/`, including the `visit_image` `dp1`/`dp2` variants, `difference_image`, both `cell_coadd` variants, and the standalone `image`, `mask`, `transform`, `sky_projection` and `camera_frame_set` fixtures.
  Their AST strings are minified dummies, which is fine for parsing.
- **FITS layer.**
  Real data-release files are proprietary and cannot go into CI.
  CI uses minified real files instead, made the same way as the JSON fixtures with `lsst-images-admin minify` (`python/lsst/images/tests/_minify_for_fixtures.py`), which subsets a real visit image, difference image or cell coadd and can write FITS.
  Compare pixel values and mask plane membership to what Python reads from the same file.
- **AST layer.**
  The minifier replaces a visit or difference image's projection with an affine `PolyMap` by default (`linearize_projection=True`), which would leave the real TAN-SIP FrameSet untested.
  A prerequisite is a small change to `lsst/images`: expose `linearize_projection=False` as a `minify` command-line option, so that the FITS fixtures keep the real FrameSet (about 100 KB, acceptable in a FITS fixture).
  Cell coadd fixtures already keep their real FrameSet.
  Reference coordinates come from Python on the same minified files: pixel to sky at the corners, the center and a coarse grid, plus the round trip.
  Agreement to better than 1 milliarcsecond (about 0.005 pixel) is the proposed tolerance.
- **Wasm.**
  `cargo build --target wasm32-unknown-unknown` runs in CI.
- **End-to-end success.**
  The GAIA prototype opens a real visit image and a cell coadd, shows mask planes by name, and reports a cursor RA/Dec that matches Python.

## Future directions

Neither of these is part of the first build, but the first build should not close them off.

### Models generated from the JSON schemas

The frozen schemas in `schemas/` could later be turned into Rust serde types, one module per frozen version, covering every field of every product (PSF, `obs_info`, summary statistics and so on).
The generated types would describe structure only; behavior such as mask bit handling and AST composition stays hand-written.

What the first build does to keep this open: the hand-written core serde types match the corresponding schema definitions field for field, so a generator can substitute them for its own versions of those definitions (`typify`, for example, supports replacing a named definition with an existing type).

A throwaway spike (2026-11-06, `cargo-typify` 0.8.0) ran `typify` on `visit_image-1.1.0.json` and deserialized the committed `visit_image-1.1.0` fixtures and the tree from `x.fits` with the result.

- The schemas are not strict JSON: `visit_image-1.1.0.json` has 62 `"default": NaN` values, so `typify` (and any standard JSON Schema tool) fails to parse it.
  The spike stripped them first.
  This should be fixed in the Python schema generation regardless of Rust.
- The generated code (about 2,700 lines) compiles with `serde`, `serde_json` and `uuid`.
- Records, optional fields, string enums, lists and the `frame_type`-discriminated frame objects all came out usable.
- Data files contain `NaN`, so `serde_json` cannot read any of them; the `json5` crate read them all.
- Pydantic's plain unions (`anyOf` of object or array shapes) are the real problem.
  When `typify` cannot prove the alternatives exclusive, it emits a struct of flattened `Option` fields instead of an enum, and serde's `flatten` consumes the keys on a failed attempt.
  Three such unions in `visit_image` broke:
  - the frame list's `"ICRS"`-or-frame union failed to parse;
  - polygon coordinates failed to parse;
  - the image `data` union (four shapes) parsed **silently wrong**: inline image pixels became an empty value with no error.
  Each was fixed by hand-replacing the generated type with an untagged enum, after which every fixture read.
- `prefixItems` tuples became `[serde_json::Value; 2]`, losing the element type.
- Anonymous inline schemas get context-free names (`Data`, `DataItem`, `Source`, `Type`, `Parameters`, `CoordinatesItemItem`) that would collide between schemas, and generic definitions keep their instantiation names (`ImageSerializationModelArrayReferenceModel`).
- The archive-pointer slot is typed as `ArrayReferenceModel`, as expected from the schemas.

Conclusion: generation with `typify` is viable for the periphery of each product, but only when driven from a build script through its library API, with named replacements for the plain unions.
The unions that broke include core types (image `data`, frames) that the first build hand-writes anyway, which supports the substitution approach above.
Because a broken union can parse silently, tests of generated types must deserialize each fixture, serialize it again and compare it with the original JSON; checking that a fixture parses is not enough.
Two changes on the Python side would make generation easier: strict-JSON schemas, and discriminators (or other exclusivity markers) on the plain unions.
The fallback remains a Rust emitter in the `lsst-images-admin schemas` tooling of `lsst/images`.

### Schema migrations

Python handles a breaking change to a schema with a migration: a function from the raw JSON tree at one major to the next, registered by `(schema name, from major)`, chained across larger gaps, and run before validation (`python/lsst/images/serialization/_migrations.py`).
Additive changes need no migration.

The Rust equivalent mirrors that: a registry of `serde_json::Value → serde_json::Value` functions keyed the same way, applied per node (each node carries its own stamp) before typed deserialization.
Because Python's migrations are plain transforms of the JSON tree, they port to Rust one for one.
When the crate adds support for a new major of a core schema, it ports the Python migrations for that schema at the same time; until then, `min_read_version` makes the crate reject the newer files rather than misread them.
The committed fixtures give a cross-language check: migrating an older-version fixture in Rust must produce what Python produces, and the `as_shipped` / `canonical` pairs pin read-time normalization.

## Left to the builder

- Module layout, error types, and how pixel element types are represented (generic `Image<T>` or an enum over `datatype`).
- How to tolerate `NaN`/`Infinity` in the JSON (the `typify` spike found the `json5` crate reads every fixture; `serde_json::Value` cannot hold `NaN`, so any untyped fallback needs care).
- Whether to locate HDUs through `INDEX`/`JSONADDR` or by walking HDUs with fitsrs, and whether to read the `PB` column through fitsrs or directly from the heap.
- Whether the reader is synchronous only, or also async for HTTP range reads.

## Risks and unknowns

- `fitsrs` PR #48 is not yet merged.
- The `fitsrs` README does not mention variable-length array columns, which the JSON HDU uses.
  The byte offsets in the primary header make reading that one cell directly straightforward if needed.
- Data-release files may use quantized or dithered compression.
  This is not treated as a planning risk: CDS are actively fixing `fitsrs` for LSST files, so decompression problems are reported upstream rather than worked around in `tadpl`.
- The `starlink-ast` port has not yet been exercised on the mapping types in real data-release FrameSets.
- The Python package split may move the schema URLs and rename schemas.
