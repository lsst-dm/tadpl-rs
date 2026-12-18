# tadpl: a read-only Rust reader for Rubin masked images

Status: experimental design, 2026-11-06; updated 2026-12-16 for the Python package split, the `fitsrs` findings, and extensibility (other archive formats, a writer, product crates).

Paths that start with `tadpl/` refer to the Python `tadpl` repository (`../tadpl` beside this one), and paths that start with `images/` refer to the Python `lsst/images` repository (`../images`).
Neither means this repository, `tadpl-rs`.

## Intent

Rubin data releases ship image products (visit images, difference images, cell coadds) as FITS files written by the Python `lsst.images` package, which builds its products on the generic models of the Python `tadpl` package.
A Rust viewer that opens one of these files today sees three unrelated HDUs called `IMAGE`, `MASK` and `VARIANCE`.
It does not know they belong together, it does not know what the mask bits mean, and it can only use the FITS-WCS approximation in the headers.

The files carry much more than that.
A JSON data model (defined with pydantic, published as JSON schemas) ties the HDUs together, names and describes every mask plane, and stores the true pixel-to-sky transform as Starlink AST objects.

`tadpl` is a standalone Rust crate that reads that data model and hands the caller a `MaskedImage` object, shaped like the Python one: image, mask, variance and sky projection.
The first consumer is a standalone Rust prototype of the Starlink GAIA image viewer.
Firefly may use it later.

The work is also an experiment to learn how much of the Python models Rust can represent, and whether serde is an adequate stand-in for pydantic when reading.

The name follows the Python `tadpl` package.
The original Python `lsst.images` package has been split in two.
`tadpl` holds the generic models (Image, Mask, MaskedImage, SkyProjection, transforms, serialization) and the `tadpl-admin` tooling.
`lsst.images` holds the Rubin-specific models such as `VisitImage`, `DifferenceImage` and `CellCoadd`, built on `tadpl`.
The Rust crate mirrors the Python `tadpl` core.
If it works, a second crate, `lsst-images-rs`, will mirror `lsst.images` on top of it, with native `VisitImage` and `DifferenceImage` types.

## Goals

- Open any product whose JSON tree contains the masked-image core and return a `MaskedImage`, without knowing the product.
- Read FITS and JSON archives through one format-neutral archive interface, as Python does.
- Expose mask planes by name, with their descriptions.
- Provide the full AST sky projection stored in the file, not the FITS-WCS approximation in the headers.
- Compile for `wasm32-unknown-unknown` from the first commit.
- Honor the schema-versioning rules so that files the crate is too old for are rejected rather than misread.

## Non-goals

These are calls made in the design discussion, not requirements from the data.

- Writing files.
  The design must not make a later writer hard (see Designing for later work).
- HDF5 (NDF) and ASDF archives.
  The archive interface must admit them as further backends.
- PSFs, aperture corrections, backgrounds, summary statistics, `obs_info`, provenance, noise realizations, mask fractions, and other product-specific components.
- Partial or cutout reads from a file; whole images are read.
  Subsets of an image already in memory, as Python's `image[bbox]`, are supported.
- Full JSON-schema validation, or re-implementing pydantic validators beyond what the core needs.
- Rubin-specific product types (`VisitImage`, `DifferenceImage`, `CellCoadd`).
  They belong in `lsst-images-rs`, and this crate's public API must let that crate build them (see Designing for later work).
- Viewer integration; the GAIA prototype is a separate project that depends on this crate.

## Anti-goals

The crate fails even if it otherwise works when any of these happen:

- Sky coordinates disagree with the Python packages (`tadpl` with `lsst.images`) reading the same file.
- A dependency or code path breaks the wasm32 build.
- A file is silently misread, for example one whose `min_read_version` is newer than the crate supports, or one with a structure the crate does not understand.

## Decided

These were decided by the project owner during the discussion.

- A standalone crate named `tadpl`.
- FITS reading uses the CDS [`fitsrs`](https://github.com/cds-astro/fitsrs) crate.
  [PR #48](https://github.com/cds-astro/fitsrs/pull/48) (merged 2026-11-09) fixed reading these files' tile-compressed HDUs.
  Master still decodes quantized floating-point tiles wrongly ([issue #49](https://github.com/cds-astro/fitsrs/issues/49); see Risks and unknowns).
  Depend on fitsrs from git at `timj/fitsrs` `f6f09e4`, the branch of [cds-astro/fitsrs PR #57](https://github.com/cds-astro/fitsrs/pull/57), until that is merged and released.
  The branch builds on master, which has [PR #52](https://github.com/cds-astro/fitsrs/pull/52), the issue #49 fixes and [PR #53](https://github.com/cds-astro/fitsrs/pull/53).
  PR #53 returns tile-compressed integers unscaled; without it, int32 mask values above 2^24 are rounded through `f32`.
- AST uses the `starlink-ast` crate from the pure-Rust port (`Starlink/starlink-ast-rs` on GitHub, crate `crates/starlink-ast`), which already builds for wasm32 and provides `serial::from_native_string`.
- The public result is a `MaskedImage`-like object mirroring the Python class, not loose components.
- The viewer works from AST `GRID` coordinates, so the image origin is applied with a `ShiftMap` in front of the pixel-to-sky transform.
- Read-only for now.
- FITS and JSON archives in the first build (2026-12-16).
  HDF5 (NDF) comes later, and ASDF once the `tadpl` ASDF interface is stable and STScI formally adopts a Rust ASDF crate.
- The crate must be designed so that other archive formats, a writer, and product crates can be added without reworking it (2026-12-16).
- Rubin product types go in a separate crate, `lsst-images-rs`, that depends on this one (2026-12-16).
  Its `VisitImage` holds a `MaskedImage` by composition, and its tree model hands this crate the masked-image core through a trait.
- The crate keeps no list of product schemas (2026-12-16).
  It reads any product with a masked-image core as a `MaskedImage`, so that viewers such as Firefly and Aladin Lite get the mask planes and the true sky projection without depending on a crate for every mission's product types.
- Wasm compatibility is required from the start even though the first consumer is a native app.

## Designer's calls

These were made while writing the design and have not been confirmed by the project owner.

- The crate lives in its own new repository.
  It keeps copies of the JSON fixtures from `tadpl/tests/data/schemas/` (core schemas) and `images/tests/data/schemas/` (products), and of small FITS files written by the Python packages, with a script that refreshes them from the two Python checkouts.
- Hand-written serde types for the core rather than code generated from the JSON schemas (see below).
- The mask mirrors the Python in-memory layout.
- Pointer-form mappings parse but are reported as unsupported.
- The archive interface, the pointer and tree types, the cargo features and the writer-readiness rules in Designing for later work.
- The non-goals above.

## The file format

Everything below was confirmed against the Python source and the example file `x.fits` (a minified DP2 visit image).
The source was checked in `lsst/images` before the split; the core code it cites now lives in `tadpl`, and the references below give the current locations.

### Primary header

| Keyword | Meaning |
|---|---|
| `DATAMODL` | Schema URL of the top-level tree, e.g. `https://images.lsst.io/schemas/visit_image-1.1.0`. |
| `FMTVER` | Container layout version (currently `1`). |
| `JSONADDR`, `JSONSIZE` | Byte offset and size of the `JSON` HDU (header plus data). |
| `INDXADDR`, `INDXSIZE` | Byte offset and size of the `INDEX` HDU. |

The `INDEX` HDU is a binary table with one row per HDU and columns `EXTNAME`, `EXTVER`, `XTENSION`, `ZIMAGE`, `HDRADDR`, `DATADDR`, `DATSIZE`.
It lets a reader seek straight to any HDU without walking the file.

A published schema version never changes its URL, so existing files, and the core schemas that moved to `tadpl`, still use `https://images.lsst.io/schemas/`.
New versions of the `tadpl` core schemas will use `https://tadpl.lsst.io/schemas/`, and other packages mint URLs under their own sites.
So identify the schema by the trailing `<name>-<version>`, never by the host.
Python checks only the `https://{host}/.../schemas/{name}-{version}` form (`ArchiveInfo.from_schema_url` in `tadpl/python/tadpl/serialization/_input_archive.py`), on `DATAMODL` and on the top-level `schema_url` of a JSON archive.
The crate's `ArchiveInfo::from_schema_url` ports that check, including the parsing `lsst.resources.ResourcePath` and `urllib.parse` apply to the URL, and `ArchiveInfo` holds the fields Python's does: the schema URL, name and version, and the container format version.

### The JSON HDU

`EXTNAME = 'JSON'`, a binary table with a single column `JSON` of type `PB(n)` (variable-length bytes, stored in the heap).
Row 0 is the top-level tree as UTF-8 JSON.
Rows 1 onward are pointer targets: separately serialized objects (such as camera FrameSets) referenced from the tree by row number.

Python writes the non-standard tokens `NaN`, `Infinity` and `-Infinity` (for example in `summary_stats` in `x.fits`).
`serde_json` rejects these anywhere in the document, including in fields the crate ignores, so the JSON layer has to tolerate them without corrupting values in the parts the crate does read.

### The masked-image core of every product

The top-level trees of `visit_image-1.1.0`, `difference_image-1.3.0`, `cell_coadd-1.0.0` and `masked_image-1.0.0` all have the keys `image`, `mask`, `variance` and `sky_projection`, and all four reference the same schema definitions.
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
DP2 visit images use lossy `RICE_1` with `SUBTRACTIVE_DITHER_2` for `IMAGE` and `VARIANCE` (one-row tiles, per-tile `ZSCALE`/`ZZERO` columns, no `ZBLANK`), and lossless `GZIP_2` for `MASK`.
In these tiles `ZZERO` is about 3e9 and the quantized integers sit near `i32::MIN`, so de-quantization must be done in double precision.
`SUBTRACTIVE_DITHER_2` stores pixels that are exactly zero as `-2147483646`, which decodes to `0.0`.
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

Python reference: `MaskSchema.split`, `MaskPlaneBit.compute`, `MaskSerializationModel.deserialize` in `tadpl/python/tadpl/_mask.py`.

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
  - `GENERAL`: `unit`.
- A box is `{"y": {"start", "stop"}, "x": {"start", "stop"}}` with exclusive `stop`.
- A mapping is either:
  - inline: `{"ast": "<AST native encoding>"}`.
    The object may be a bare Mapping or a whole FrameSet; a FrameSet is used as its base-to-current mapping, as AST itself does, and is kept whole as its step so that a writer can write it back.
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
  First it makes a two-frame FrameSet: a 2-axis Frame for the input frame (`Ident` from the frame, e.g. `LSSTCam@2025052300201/DETECTOR_118` or `lsst_cells_v2@9813`, units from the frame in FITS form, which for a projection's pixel frame is always `pix`, labels `x`/`y`) joined by the composed mapping to an ICRS SkyFrame.
  Then it adds a `GRID` frame at the base with `ShiftMap(1 − x0, 1 − y0)` and makes it the new base.
  A stored FrameSet's intermediate frames (`IWC` and so on) are collapsed into the mapping, not kept; the Rust equivalent does the same.

Python reference: `TransformSerializationModel.deserialize`, `Transform.from_fits_wcs`, `Transform.as_fits_wcs` and `_prepend_ast_shift` in `tadpl/python/tadpl/_transforms/_transform.py`, `SkyProjection.pixel_to_sky` in `tadpl/python/tadpl/_transforms/_sky_projection.py`, `CameraFrameSet` in `images/python/lsst/images/cameras/_camera_frame_set.py`.

### Versioning

The rule from `tadpl/doc/schema-versioning.rst`: reject a node when its on-disk `min_read_version` is greater than the major version of that schema the reader supports.
The on-disk `schema_version` major is deliberately not checked, but every archive tree must carry a `schema_version`: Python refuses an unstamped tree read from an archive (`ArchiveTree._migrate_from_older_major` in `tadpl/python/tadpl/serialization/_common.py`), and so does the crate, for the product and every image, mask, sky projection and transform node, in Python's validation order.
No migrations are registered for any of these schemas today.

Each backend also stamps its container layout: `FMTVER` in the FITS primary header, `FORMAT_VERSION` in NDF, nothing in JSON.
Python rejects a file whose container version is newer than it knows (`_check_format_version` in `tadpl/python/tadpl/serialization/_common.py`), and so does the crate; the FITS layout it reads is version 1.

Every core node carries its own stamp, in every product fixture including the as-shipped cell coadd: `image` and `variance` declare `image-1.0.0`, `mask` declares `mask-1.0.0`, `sky_projection` declares `sky_projection-1.0.0`, and its `pixel_to_sky` declares `transform-1.0.0`.
That lets the crate find a masked image inside any product without modeling the whole product.

Which products open (decided by the project owner; revised 2026-12-16 to drop the list of known products):

- A product opens, whatever its name, when its top-level `image` and `variance` nodes declare the `image` schema, its `mask` node declares the `mask` schema, its `sky_projection` (if present) declares `sky_projection`, and every one of those nodes, and the transforms inside the projection, passes the `min_read_version` check for its own schema.
- The only product schema this crate knows is its own `masked_image`, whose product-level `min_read_version` is checked too.
- Any other product opens on the strength of the node checks, and the result reports the product's schema name and version so the caller can tell what it is.
  Checking a product's own version is the job of the crate that models it, such as `lsst-images-rs`.
- Accepted residual risks:
  - a future product could reuse the `image` key for something semantically different while carrying a valid stamp;
  - a product could raise its own `min_read_version` for a change that also alters how its core should be read, and this crate would not see it.
  A file that declares its `tadpl` base model would remove both (see Future directions, A declared `tadpl` base model).

`DATAMODL` names only the top-level schema, and a reader cannot be expected to download a product's JSON schema to learn that it extends `masked_image`.
Python has the same gap: without `lsst.images` installed, `tadpl` cannot open a visit image at all, because `tree_class_for_info` (`tadpl/python/tadpl/serialization/_io.py`) rejects a schema that no installed package registers.

## Can serde represent these models?

For reading, yes.
The models are plain records, optional fields, lists, and discriminated unions, all of which serde expresses directly:

- Structs with `Option` fields cover the records.
- Serde ignores unknown fields by default, so the crate can read just the core of a larger product and keep working when Python adds fields.
- `frame_type`-tagged frames map to an internally tagged enum, wrapped in an untagged enum to admit the bare `"ICRS"` string.
- Inline-versus-pointer mappings and the four `data` shapes map to untagged enums.
- Python's generic models (`ImageSerializationModel[P]`) take the archive's pointer model as `P`: `{column, row}` for FITS (`PointerModel` in `tadpl/python/tadpl/fits/_common.py`), `{"$ref": "#/indirect/<n>"}` for JSON (`JsonRef` in `tadpl/python/tadpl/serialization/_common.py`), and `{path}` for NDF (`NdfPointerModel` in `tadpl/python/tadpl/ndf/_common.py`).
  The three forms have disjoint keys, so one untagged enum covers them, and the models need no type parameter (see Designing for later work).
  The published schemas instead instantiate `P` with `ArrayReferenceModel`, so they do not exactly describe the pointer fields of any archive.
- Serde types are independent of the data format, so the same models can later read an ASDF tree, which is YAML, with a YAML deserializer.

What serde does not provide is pydantic's validators: the version-compatibility check, cross-field consistency checks (lengths of `frames`/`bounds`/`mappings`), and normalization of older spellings.
Those are written by hand, and only for the core.

Generating Rust types from the JSON schemas (for example with `typify`) is possible, but the schemas contain about seventy definitions per product with generic-instantiation names such as `ImageSerializationModel_ArrayReferenceModel_`.
The design calls for hand-written types for the core instead.

## Proposed API

This shape is the designer's proposal, not something the project owner has reviewed in detail.

```rust
// Core entry points; wasm-safe.  The format (FITS or JSON) is detected from the leading bytes.
MaskedImage::from_bytes(bytes: &[u8]) -> Result<MaskedImage>
MaskedImage::from_reader<R: Read + Seek>(r: R) -> Result<MaskedImage>
// Native only.
MaskedImage::read(path: impl AsRef<Path>) -> Result<MaskedImage>

// Building blocks for product crates such as lsst-images-rs.
pub fn open_archive(bytes: &[u8]) -> Result<Box<dyn InputArchive + '_>>;
pub trait InputArchive { /* see Designing for later work */ }
pub trait MaskedImageTree { /* the core nodes of any product's tree model */ }
MaskedImage::from_model(tree: &dyn MaskedImageTree, archive: &dyn InputArchive) -> Result<MaskedImage>
Image::from_model(..), Mask::from_model(..), SkyProjection::from_model(..)  // same pattern

pub struct MaskedImage { /* image, mask, variance, sky_projection, data_model, metadata, butler_info */ }
impl MaskedImage {
    // Fails unless the three planes share one Bbox, as Python's MaskedImage.__init__ does.
    pub fn new(image: Image, mask: Mask, variance: Image, sky_projection: Option<SkyProjection>,
               metadata: Option<Opaque>, data_model: DataModel) -> Result<MaskedImage>;
    pub fn image(&self) -> &Image;
    pub fn mask(&self) -> &Mask;
    pub fn variance(&self) -> &Image;
    pub fn sky_projection(&self) -> Option<&SkyProjection>;
    pub fn data_model(&self) -> &DataModel;  // schema name and version, e.g. ("visit_image", "1.1.0")
    pub fn metadata(&self) -> Option<&Opaque>;     // the node's metadata, kept as Python's _finish_deserialize does
    pub fn butler_info(&self) -> Option<&Opaque>;  // likewise; Image and Mask have both too
}

pub struct Image { /* pixels, unit: Option<String>, bbox: Bbox */ }  // array(), unit(), bbox()
pub struct Mask  { /* array: MaskArray, schema: MaskSchema, bbox: Bbox */ }
impl Mask {
    pub fn planes(&self) -> &[Option<MaskPlane>];        // name + description, in order
    pub fn get(&self, name: &str) -> Option<Array2<bool>>;
    pub fn array(&self) -> &MaskArray;                    // (ny, nx, mask_size) in the schema's dtype
    pub fn schema(&self) -> &MaskSchema;
}

// Python's in-memory layout: one enum variant per integer dtype the file may declare.
pub enum MaskArray { U8(Array3<u8>), U16(..), U32(..), U64(..), I8(..), I16(..), I32(..), I64(..) }
pub struct MaskSchema { /* planes, dtype */ }
impl MaskSchema {
    pub fn new(planes: Vec<Option<MaskPlane>>, dtype: NumberType) -> Result<MaskSchema>;  // dtype must be an integer
    pub fn bits_per_element(dtype: NumberType) -> Result<usize>;  // 8 for uint8, 31 for int32
    pub fn mask_size(&self) -> usize;
    pub fn bit(&self, name: &str) -> Option<MaskPlaneBit>;   // element index and bit value
    pub fn split(&self, dtype: NumberType) -> Result<Vec<MaskSchema>>;
}

pub struct SkyProjection { /* composed AST mapping, frames */ }
impl SkyProjection {
    pub fn pixel_to_sky(&self, x: &[f64], y: &[f64]) -> (Vec<f64>, Vec<f64>);  // radians
    pub fn sky_to_pixel(&self, ra: &[f64], dec: &[f64]) -> (Vec<f64>, Vec<f64>);
    // GRID base frame, logical pixel frame, ICRS SkyFrame current frame;
    // for AST-aware viewers.  Mirrors Python's Transform.as_fits_wcs.
    pub fn grid_frame_set(&self, bbox: &Bbox) -> FrameSet;
}
```

The Rust name of Python's `Box` is `Bbox`, because `Box` is Rust's heap pointer.

- Fields are private and read through accessors, as Python's are read-only properties, so the invariants checked at construction hold.
  `Interval::new` and its deserialization refuse an empty or inverted interval, `Bbox::from_shape` refuses a zero size or an overflow, and an image's box always has its array's shape.

- Names mirror the Python classes so that someone who knows the Python `tadpl` package can read the Rust API.
- The mask mirrors the Python in-memory layout (plane schema plus packed bits) so that plane indices match Python; the on-disk int32 chunking stays private.
- Pixel arrays use the `ndarray` crate.
- The serde model types are public in a `model` module, so a caller can read other parts of the tree without the crate modeling them.

## Designing for later work

The first build reads FITS and JSON archives and returns a `MaskedImage`.
Three later pieces of work must fit without reworking it: more archive formats, a writer, and product crates such as `lsst-images-rs`.
This section is the designer's proposal for how.

### Archive formats

Python separates the tree from the archive that holds its binary parts: `InputArchive` in `tadpl/python/tadpl/serialization/_input_archive.py` resolves array references, tables and pointers, and each backend (`tadpl/python/tadpl/fits`, `json`, `ndf`) implements it.
The crate mirrors that split with a public, object-safe trait:

```rust
pub trait InputArchive {
    fn info(&self) -> &ArchiveInfo;                              // format, schema URL, name and version, format version
    fn tree(&self) -> Result<TreeSource>;                        // the top-level tree
    fn pointer(&self, pointer: &PointerModel) -> Result<TreeSource>;  // a separately stored subtree
    fn read_array(&self, reference: &ArrayReference) -> Result<NdArray>;
    fn get_array(&self, array: ArrayModel<'_>) -> Result<NdArray> { /* provided: inline arrays decoded here, references sent to read_array */ }
}

#[non_exhaustive] pub enum TreeSource { Json(String) }      // later: Yaml(String) for ASDF
impl TreeSource { pub fn parse<T: DeserializeOwned>(&self) -> Result<T>; }

#[non_exhaustive] #[serde(untagged)]
pub enum PointerModel {
    Fits { column: Opaque, row: usize },                   // column: a table-column model, kept uninterpreted
    Json { #[serde(rename = "$ref")] reference: String },  // "#/indirect/<n>"
    Ndf { path: String },
}

#[non_exhaustive] pub enum NdArray { U8(ArrayD<u8>), I16(ArrayD<i16>), I32(ArrayD<i32>), F32(ArrayD<f32>), F64(ArrayD<f64>) }
```

- Each format is a backend behind a cargo feature: `fits` (default, needs `fitsrs`) and `json` (default, no extra dependency) in the first build; `hdf5` and `asdf` later.
  The core (models, `MaskedImage`, the trait) builds with no backend at all, and CI checks that.
- `open_archive` detects the format from the leading bytes, as Python's `backend_for_stream` does (`tadpl/python/tadpl/serialization/_backends.py`): `SIMPLE  =` for FITS, `{` after whitespace for JSON, and later the HDF5 signature.
  Gzip and zstd compressed files, which Python accepts, are left for later.
- Every array, inline or referenced, is read through `get_array`, as in Python, so each backend decides what it accepts: the FITS backend refuses inline arrays and the JSON backend refuses references, with Python's messages.
- Arrays come back with any number of dimensions, as Python's `get_array` does.
  `Image` requires two; `Mask` requires two-dimensional chunks, cast to `int32` as Python casts them, in the first build.
  NDF stores masks in their native three-dimensional `uint8` layout (`_prefer_native_mask_arrays` in `tadpl/python/tadpl/ndf/_output_archive.py`), so the NDF backend adds that branch to `Mask` without changing the trait.
- The JSON backend is the whole file: the tree is the document, arrays are inline only (Python's JSON archive rejects references too), and pointers name entries of the top-level `indirect` list.
- The NDF backend stores the tree as JSON text at `/MORE/TADPL/JSON` and arrays at HDF5 paths named by `ndf:` sources.
  The candidate HDF5 library is [`hdf5-pure`](https://docs.rs/hdf5-pure/) (0.48.0 on 2026-12-16, MIT or Apache-2.0), a pure-Rust HDF5 reader and writer.
  Its documentation says it builds for `wasm32-unknown-unknown` with no C dependencies, reads a file from a byte vector (`File::from_bytes`), and decodes deflate-compressed chunks in pure Rust, so the NDF backend could stay wasm-safe and a writer could use the same crate.
  It has not yet been tried on files written by Python's NDF backend.
  The older `hdf5` crates bind the C library, which does not build for `wasm32-unknown-unknown`.
- An ASDF backend parses a YAML tree into the same serde models through `TreeSource::Yaml`; the Python models already use the ASDF schemas for arrays, units and times (`tadpl/python/tadpl/serialization/_asdf_utils.py`), and the Rust models mirror them.
- Python archives cache the object each pointer resolves to, so a shared object is built once.
  The first build resolves FITS pointers to their JSON rows but builds nothing from them, because pointer-form mappings are unsupported, so the cache arrives with the first code that does.
- A method added to the trait later gets a provided implementation that returns `Error::Unsupported`, so existing backends keep compiling.
  Tables (`get_table` in Python), needed by product crates for PSFs and similar components, are expected to arrive that way.
  `Error` is `#[non_exhaustive]` for the same reason.

### A writer

A writer would mirror Python's `OutputArchive` (`tadpl/python/tadpl/serialization/_output_archive.py`) as a second trait, implemented per backend beside the input side, and would turn the in-memory types back into the same serde models.
What the first build does so that this stays easy:

- The in-memory types hold only format-independent data: pixels as `ndarray` arrays, units as strings, the bounding box, the mask in Python's in-memory layout with its plane schema.
  The mask array keeps the integer `dtype` the file declares, so a file written from an `int32` mask reads back as a `(ny, nx, 1)` `int32` array with plane 30 at bit 30, exactly as Python reads it.
  The 31-plane `int32` chunking belongs to the serialized mask model, not the in-memory `Mask`: it is undone when the model is read, by ORing each chunk's planes into the in-memory array as Python's `Mask.update` does, and a writer adds the reverse, as Python's `MaskSchema.split` does.
  Tile compression and other FITS details stay inside the FITS backend.
- The serde models derive `Serialize` as well as `Deserialize`, and the core node models hold every field Python writes for those nodes, including the `ArchiveTree` base fields (`schema_version`, `metadata` and the others in `tadpl/python/tadpl/serialization/_common.py`), `byteorder`, and the transform `bounds`.
  A field the crate does not interpret, such as `bounds` (a union of boxes, cell-grid bounds, regions and intersections in `tadpl/python/tadpl/_concrete_bounds.py`), is kept as an `Opaque` value: a lossless, `NaN`-tolerant JSON value that preserves key order.
  `serde_json::Value` cannot do this, because it turns `NaN` into `null`.
  A test checks that every core node of every fixture parses with no unknown fields.
- `SkyProjection` keeps the frames, bounds and per-step mappings of the transform it was built from, and the `fits_approximation`, not only the composed mapping.
  The `starlink-ast` port can write AST objects back with `to_native_string`.
- Two things are left to the writer itself: formatting numbers the way Python does, and recomputing `fits_approximation` after an edit.
  `serde_json` cannot write `NaN` or `Infinity`.
  The `json5` crate writes them as Python does and reads them back, but it writes an integral float such as `1.0` as `1`, which reads back as an integer.

### Product crates (`lsst-images-rs`)

In Python, `VisitImage` subclasses `MaskedImage`, and `VisitImageSerializationModel` subclasses `MaskedImageSerializationModel`, re-declaring `image`, `mask`, `variance` and `sky_projection` and adding the product's own fields (`images/python/lsst/images/_visit_image.py`).
`DifferenceImage` in turn extends `VisitImage`, adding a convolution kernel and template information.
Rust has no inheritance, so the crates use composition plus a trait (decided 2026-12-16):

```rust
// in tadpl
pub trait MaskedImageTree {
    fn schema_url(&self) -> Option<&str>;
    fn min_read_version(&self) -> u64;
    fn metadata(&self) -> Option<&Opaque>;
    fn butler_info(&self) -> Option<&Opaque>;
    fn image(&self) -> &ImageModel;
    fn mask(&self) -> &MaskModel;
    fn variance(&self) -> &ImageModel;
    fn sky_projection(&self) -> Option<&SkyProjectionModel>;
}
impl MaskedImageTree for MaskedImageModel { .. }

// in lsst-images-rs
pub struct VisitImageModel { /* stamp */ pub image: ImageModel, pub mask: MaskModel, pub variance: ImageModel,
                             pub sky_projection: SkyProjectionModel, pub psf: PsfModel, pub obs_info: ObsInfoModel, .. }
impl tadpl::MaskedImageTree for VisitImageModel { .. }
pub struct VisitImage { pub masked_image: tadpl::MaskedImage, pub psf: Psf, pub obs_info: ObsInfo, .. }
impl AsRef<tadpl::MaskedImage> for VisitImage { .. }
pub struct DifferenceImage { pub visit_image: VisitImage, pub kernel: Option<Kernel>, .. }
```

- `VisitImage::read` opens the archive with `tadpl::open_archive`, parses its own model from `archive.tree()`, checks its own stamp with the public `tadpl` version check, builds the core with `MaskedImage::from_model(&model, &*archive)`, and reads its own components through the same archive.
- The product model re-declares the core fields, as the Python model does, rather than embedding `MaskedImageModel` with `#[serde(flatten)]`: the `typify` spike showed flattened fields misread silently.
- `tadpl` never names a product crate, and a product crate needs nothing from `tadpl` beyond its public API: the archive trait, the models, the version check, and the `from_model` constructors.
  A test in this crate builds a stand-in `VisitImage` from the public API alone, to keep that true.
- `lsst-images-rs` registers nothing at run time; a caller who wants a `VisitImage` asks for one.
  A caller who does not know the product uses `tadpl::MaskedImage`, which reads the core of any product.

## Testing

- **Serde layer.**
  Deserialize the core of every committed fixture in `tadpl/tests/data/schemas/` and `images/tests/data/schemas/`.
  These include the `visit_image` `dp1`/`dp2` variants, `difference_image`, the `cell_coadd` variants and `masked_image`, and the standalone `image`, `mask`, `transform`, `sky_projection` and `camera_frame_set` fixtures.
  Their AST strings are minified dummies, which is fine for parsing.
- **JSON layer.**
  Every product JSON fixture opens through `MaskedImage::from_bytes` with the JSON backend, and matches the reference values Python reads from the FITS file written from it.
- **FITS layer.**
  Real data-release files are proprietary and cannot go into CI.
  CI uses minified real files instead, made the same way as the JSON fixtures with `tadpl-admin minify`, which can write FITS.
  Its driver (`tadpl/python/tadpl/tests/_minify_for_fixtures.py`) reads the file and calls the minifier registered for the file's schema in the `tadpl.minifiers` entry-point group.
  The minifiers for visit images, difference images and cell coadds are in `images/python/lsst/images/tests/_minify_for_fixtures.py`.
  Compare pixel values and mask plane membership to what Python reads from the same file.
- **AST layer.**
  The `lsst.images` minifiers replace a visit or difference image's projection with an affine `PolyMap` by default (`linearize_projection=True`), which would leave the real TAN-SIP FrameSet untested.
  The `tadpl-admin minify` driver calls a minifier with the object alone, so there is no way to ask for the real projection.
  A prerequisite is a change to the Python packages, so that the FITS fixtures keep the real FrameSet (about 100 KB, acceptable in a FITS fixture).
  That change is on the `tickets/DM-57505` branches of `tadpl` and `lsst.images`.
  The affine fit uses only `tadpl` and AST, so it moves to `tadpl` as a public `SkyProjection.linear_approx(bbox, tol)`.
  `tadpl-admin minify` gains `--keep-projection`, which passes `linearize_projection=False` to minifiers that accept it.
  The `lsst.images` minifiers keep installing the fitted projection, because that needs each product rebuilt from its components.
  Cell coadd fixtures already keep their real FrameSet.
  Reference coordinates come from Python on the same minified files: pixel to sky at the corners, the center and a coarse grid, plus the round trip.
  Agreement to better than 1 milliarcsecond (about 0.005 pixel) is the proposed tolerance.
- **Wasm.**
  `cargo build --target wasm32-unknown-unknown` runs in CI.
- **End-to-end success.**
  The GAIA prototype opens a real visit image and a cell coadd, shows mask planes by name, and reports a cursor RA/Dec that matches Python.

## Future directions

None of these is part of the first build, but the first build should not close them off.

### A declared `tadpl` base model

A file could say which `tadpl` model its top-level tree extends, so that a reader that does not know the product still knows what it can read.
Python knows this from the class hierarchy: `VisitImageSerializationModel` and `DifferenceImageSerializationModel` both have `MaskedImageSerializationModel` as their nearest `tadpl` ancestor.

The proposal under discussion (2026-12-16) is a FITS primary-header keyword `TADPLMDL` holding the full schema URL of that `tadpl` model, beside `DATAMODL`, for example `TADPLMDL = 'https://images.lsst.io/schemas/masked_image-1.0.0'` in a visit image.
For a `tadpl` model itself, `TADPLMDL` would equal `DATAMODL`, so that readers have one place to look.
It would let Python `tadpl` read the core of a visit image without `lsst.images` installed, and would let this crate and header-scanning tools such as Firefly and Aladin Lite know what a file is without fetching its schema.

Points to settle before it is adopted:

- The URL gives the base's `schema_version` but not a `min_read_version`, and the versioning rule gates on `min_read_version` alone.
  A file's top-level `min_read_version` belongs to the product (for example `visit_image`), so it cannot stand in.
  Without a base `min_read_version`, a reader can only refuse a base whose major is newer than its own, which also refuses files that a newer major left readable.
  A second keyword, or a value in the tree, would carry it, and would let a product block base-type readers after a change that breaks reading its core, closing the residual risks in Versioning.
- JSON and NDF archives have no FITS header, so the tree needs the same information, which `TADPLMDL` would mirror, as `DATAMODL` mirrors the tree's `schema_url`.
- In Python, reading a product tree as `MaskedImageSerializationModel` works for the extra keys (pydantic ignores them by default), but `_check_and_normalize_schema_version` and `_migrate_from_older_major` (`tadpl/python/tadpl/serialization/_common.py`) would apply the product's top-level `schema_version` and `min_read_version` to `masked_image`.
  The fallback has to give them the base's stamp instead.

This needs a change in the Python `tadpl` writers, and is recorded with the plan's issues for upstreaming.
When files carry it, this crate checks the declared base first and falls back to the node checks for older files.

### Models generated from the JSON schemas

The frozen schemas in `tadpl/schemas/` (core) and `images/schemas/` (products) could later be turned into Rust serde types, one module per frozen version, covering every field of every product (PSF, `obs_info`, summary statistics and so on).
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
The fallback remains a Rust emitter in the `tadpl-admin schemas` tooling of `tadpl`.

### Schema migrations

Python handles a breaking change to a schema with a migration: a function from the raw JSON tree at one major to the next, registered by `(schema name, from major)`, chained across larger gaps, and run before validation (`tadpl/python/tadpl/serialization/_migrations.py`).
Additive changes need no migration.

The Rust equivalent mirrors that: a registry of `serde_json::Value → serde_json::Value` functions keyed the same way, applied per node (each node carries its own stamp) before typed deserialization.
Because Python's migrations are plain transforms of the JSON tree, they port to Rust one for one.
When the crate adds support for a new major of a core schema, it ports the Python migrations for that schema at the same time; until then, `min_read_version` makes the crate reject the newer files rather than misread them.
The committed fixtures give a cross-language check: migrating an older-version fixture in Rust must produce what Python produces, and the `as_shipped` / `canonical` pairs pin read-time normalization.

### Cutout reads

Reading only the part of a file inside a bounding box, as Python's `read(..., bbox=...)` does, would let viewers open small regions of large images quickly.
It needs tile-level access to compressed HDUs, which `fitsrs` decodes whole, so it needs planning with `fitsrs` first.

### Every `tadpl` model

The crate should eventually represent every `tadpl` model, not only those inside a masked image: fields, PSFs and the other components a product carries.
PSFs are the hardest, because PSFEx is C++ and Piff is Python, so evaluating them needs a port or another approach.
The archive and model layers do not assume a masked image, so new node types can be added beside it.

### Strict unit validation

An option in AST for strict unit validation, matching VOUnit or similar, would let the crate refuse the unit strings that Python refuses.
See [docs/upstream-issues.md](../../upstream-issues.md), "starlink-ast: unknown unit names are accepted as new base units".

## Left to the builder

- Module layout, error types, and how pixel element types are represented (generic `Image<T>` or an enum over `datatype`).
- How to tolerate `NaN`/`Infinity` in the JSON (the `typify` spike found the `json5` crate reads every fixture; `serde_json::Value` cannot hold `NaN`, so any untyped fallback needs care).
- Whether to locate HDUs through `INDEX`/`JSONADDR` or by walking HDUs with fitsrs, and whether to read the `PB` column through fitsrs or directly from the heap.
- Whether the reader is synchronous only, or also async for HTTP range reads.

## Risks and unknowns

- `fitsrs` master (127bdd1, 2026-12-12) decodes the quantized `IMAGE` and `VARIANCE` planes of DP2 visit images wrongly, with errors as large as the pixel values ([issue #49](https://github.com/cds-astro/fitsrs/issues/49)).
  It needs three fixes: the dither-seed fix in [PR #52](https://github.com/cds-astro/fitsrs/pull/52), de-quantization in `f64`, and decoding the `SUBTRACTIVE_DITHER_2` zero marker to exactly `0.0`.
  On 2026-12-16, with all three applied and a fused multiply-add for `ZSCALE`/`ZZERO`, fitsrs matched astropy bit for bit on a DP2 visit image.
  Without the fused multiply-add, the differences were at most two f32 ULPs, and below 2.4e-7 for values under 1 (`ZSCALE` about 1.45).
  The `f64`, zero-marker and fused multiply-add changes were proposed as patches on top of PR #52 in [a comment on issue #49](https://github.com/cds-astro/fitsrs/issues/49#issuecomment-7793662634) (2026-12-17).
  Entries: [docs/upstream-issues.md](../../upstream-issues.md), "fitsrs: SUBTRACTIVE_DITHER_2 zero-marker pixels decode to ZZERO since PR 55" and the resolved fitsrs entries.
  Master (`07481d8`) has PRs #52, #53 and #55.
  The crate pins the branch of [PR #57](https://github.com/cds-astro/fitsrs/pull/57) until it is merged, for its three fixes on top of master: `SUBTRACTIVE_DITHER_2` zero-marker pixels decode to exactly `0.0`, `float64` tiles, quantized or lossless, are returned as `f64`, and tiles stored in `GZIP_COMPRESSED_DATA` are read rather than decoded as zeros.
- `fitsrs` returns tile-compressed integer pixels after scaling them through `f32` unless [PR #53](https://github.com/cds-astro/fitsrs/pull/53) is applied, which loses bits above 2^24; `tadpl` packs 31 mask planes into each `int32` element.
  Entry: [docs/upstream-issues.md](../../upstream-issues.md), "fitsrs: tile-compressed integers were scaled through f32" (merged as PR #53).
- `fitsrs` master returns quantized `float64` tiles as `f32` (an error of up to 0.255 on a test image of `1e8 + 0.001*i`), and yields no pixels and no error for lossless float64 tiles, because a tile iterator drops decompression errors.
  `tadpl` reads both at double precision through the pinned PR #57 branch, which `float64_tiles_read_at_double_precision` and `quantized_float64_tiles_agree_within_the_quantization_step` in `src/archive/fits.rs` check, and `place_pixels` refuses the missing pixels of a truncated iterator.
  Entry: [docs/upstream-issues.md](../../upstream-issues.md), "fitsrs: quantized float64 tiles are returned as f32" and "fitsrs: a tile that fails to decompress silently ends the pixel iteration".
- `fitsrs` without [PR #57](https://github.com/cds-astro/fitsrs/pull/57) returns tiles stored in `GZIP_COMPRESSED_DATA`, which writers use for tiles they cannot quantize, as zeros with no error.
  `tiles_stored_in_gzip_compressed_data_read_exactly` in `src/archive/fits.rs` guards it with the fixture `visit_image-1.1.0-dp2-gzip-tile`, whose `VARIANCE` has one such tile.
  Entry: [docs/upstream-issues.md](../../upstream-issues.md), "fitsrs: tiles stored in GZIP_COMPRESSED_DATA decode as zeros".
- The `fitsrs` README does not mention variable-length array columns, which the JSON HDU uses.
  The byte offsets in the primary header make reading that one cell directly straightforward if needed.
  Entry: [docs/upstream-issues.md](../../upstream-issues.md), "fitsrs: the README does not say variable-length array columns are supported".
- Data-release files use quantized, dithered compression (see the Images section), so the `fitsrs` fixes above are needed to read real images.
  Decompression problems are still reported and fixed upstream rather than worked around in `tadpl`.
- The `starlink-ast` port has not yet been exercised on the mapping types in real data-release FrameSets.
- Python's `MaskedImage` requires the variance unit to be the square of the image unit, and supplies that unit when the variance has none.
  The `MaskedImage` constructor makes the same checks with the unit support of `starlink-ast`.
  A variance with a unit beside an image without one is refused.
  A variance without a unit gets the square of the image unit as AST normalizes it, which can differ from astropy's rendering for compound units, for example `(nJy**2)*electron**-2` for `nJy / electron`, while comparing equal.
  A variance with a unit is accepted only if AST converts it to the square of the image unit and the conversion simplifies to an identity mapping, so `nJy2` is accepted for `nJy` and `Jy**2` is refused.
  AST accepts unit names that astropy refuses, since it treats an unknown name as a new base unit, so the crate is more lenient than Python about unrecognized names; a string AST cannot parse at all is refused.
  AST cannot express dimensionless units: it normalizes every pure number to the empty unit and converts the empty unit to nothing.
  astropy reads `""` as dimensionless and a pure number such as `"2"` as dimensionless with that scale, so the crate compares those by scale itself, with astropy's tolerance of a few units of rounding, and the square of `""` is `""`.
  The numbers matched are those the Python writer emits, plain decimal text such as `100`, `-2`, `1e-18` and `1e+16`, with optional blanks and sign.
  The scale may be negative or overflow to infinity as in astropy, and a scale of zero, or a square that overflows or underflows, is refused as astropy refuses it.
  Notations astropy reads only on input, such as `10**2`, `10^2`, `10-2` and `1.5x10+3`, are not ported and are refused with an error naming the string.
  `inf` and `nan` are not numbers to astropy, which refuses them as units; the crate accepts them as unit names, as AST does for any unknown name, so an image unit `inf` needs a variance unit `inf**2` and a missing variance unit becomes `inf**2`.
  A unit that mixes a number with a name, such as `2 nJy`, goes through AST, which refuses a negative constant there although astropy reads it.
  The text written for a filled-in dimensionless unit is the exact square, for example `0.010000000000000002` for `0.1`, where astropy would render six digits (`0.01`) when writing.
  Entries: [docs/upstream-issues.md](../../upstream-issues.md), the `starlink-ast` entries (unit normalization, strict validation, dimensionless scales, negative constants, and the two settled here).
- Core schemas (in `tadpl`) and product schemas (in `lsst.images`) now evolve in separate packages, so a core node can gain a new version without a new product version.
  The per-node version checks cover this, but fixtures need refreshing from both Python checkouts.
