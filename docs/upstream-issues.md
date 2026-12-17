# Upstream Issues and Feature Requests

Running list of bugs, gaps, quirks and feature requests in the packages this crate depends on or ports: `fitsrs`, `starlink-ast`, `json5`, and the Python `tadpl` and `lsst.images`.
Each entry is a candidate for an upstream conversation.
Where the crate has to accommodate a behavior, its code comment describes the behavior itself, not this file.

The file is in three sections, open items first, so that reading it for outstanding work does not mean reading the history:

1. [Open for upstream](#open-for-upstream): behavior that is still unresolved upstream, whether or not this crate works around it.
2. [Addressed here, not going upstream](#addressed-here-not-going-upstream): settled questions where the upstream behavior stands and the crate's answer is a documented decision.
3. [Resolved upstream](#resolved-upstream): kept for history, each naming the upstream change that fixed it.

When you add an entry, head it with the package name and a one-line statement of the behavior, then give:
- the upstream location (file and line, or issue or pull request link) at a named revision, read at that revision;
- what was observed;
- the consequence for this crate or its users;
- the code in this crate that handles it (file and function);
- the status: reported or not, and where.

Put a new entry in "Open for upstream" unless you can name the upstream change that fixes it ("Resolved upstream") or the reason it will not be fixed ("Addressed here, not going upstream").
When an entry moves between sections, say in the entry what moved it, an upstream commit or a decision, because the section alone does not record why.
Where an entry says a location was not found or not traced, nothing was read at that place.

Revisions checked, as of 2026-12-17:

| Package | Revision |
| --- | --- |
| `fitsrs` | master `07481d8`; the crate pins branch `issue-49-pr53`, `bc9616c`, in a local clone |
| `starlink-ast` (the Rust port) | `190f103`; the C library it ports is `reference/starlink-ast` in that checkout, and C behavior below was checked with `pyast` 9.6.0 (`starlink.Ast.version()` 9006000) |
| `json5` | 1.3.8 (`Cargo.lock`) |
| `tadpl` | `7908e75`, branch `tickets/DM-57505`, not merged |
| `lsst.images` | `f969abf`, branch `tickets/DM-57505`, not merged |

## Contents

### [Open for upstream](#open-for-upstream)

- [fitsrs: SUBTRACTIVE_DITHER_2 zero-marker pixels decode to ZZERO since PR 55](#fitsrs-subtractive_dither_2-zero-marker-pixels-decode-to-zzero-since-pr-55)
- [fitsrs: quantized float64 tiles are returned as f32](#fitsrs-quantized-float64-tiles-are-returned-as-f32)
- [fitsrs: a tile that fails to decompress silently ends the pixel iteration](#fitsrs-a-tile-that-fails-to-decompress-silently-ends-the-pixel-iteration)
- [fitsrs: the README does not say variable-length array columns are supported](#fitsrs-the-readme-does-not-say-variable-length-array-columns-are-supported)
- [starlink-ast: no public way to normalize or validate a unit string](#starlink-ast-no-public-way-to-normalize-or-validate-a-unit-string)
- [starlink-ast: unknown unit names are accepted as new base units](#starlink-ast-unknown-unit-names-are-accepted-as-new-base-units)
- [starlink-ast-rs: converting inf to 2*(inf) gives a mapping, where C gives none](#starlink-ast-rs-converting-inf-to-2inf-gives-a-mapping-where-c-gives-none)
- [starlink-ast: a dimensionless unit with a scale cannot be expressed](#starlink-ast-a-dimensionless-unit-with-a-scale-cannot-be-expressed)
- [starlink-ast: a negative constant beside a unit name is refused](#starlink-ast-a-negative-constant-beside-a-unit-name-is-refused)
- [json5: no nesting limit, so deep input overflows the stack](#json5-no-nesting-limit-so-deep-input-overflows-the-stack)
- [json5: an integral float is written without a fraction](#json5-an-integral-float-is-written-without-a-fraction)
- [tadpl: frozen product schemas are not strict JSON](#tadpl-frozen-product-schemas-are-not-strict-json)
- [tadpl: plain unions have no discriminators](#tadpl-plain-unions-have-no-discriminators)
- [tadpl: the JSON tree uses non-standard NaN and Infinity tokens](#tadpl-the-json-tree-uses-non-standard-nan-and-infinity-tokens)
- [tadpl: published schemas do not describe FITS pointer fields](#tadpl-published-schemas-do-not-describe-fits-pointer-fields)
- [tadpl: tadpl-admin minify cannot pass options to minifiers](#tadpl-tadpl-admin-minify-cannot-pass-options-to-minifiers)
- [lsst.images: the minifier uses tadpl private code](#lsstimages-the-minifier-uses-tadpl-private-code)
- [lsst.images: no public way to replace a product's sky projection](#lsstimages-no-public-way-to-replace-a-products-sky-projection)
- [tadpl: core schemas are frozen in both repositories](#tadpl-core-schemas-are-frozen-in-both-repositories)
- [tadpl: files do not declare the models they extend](#tadpl-files-do-not-declare-the-models-they-extend)
- [tadpl: the unit writer does not round-trip a pure-number scale](#tadpl-the-unit-writer-does-not-round-trip-a-pure-number-scale)
- [tadpl: FITS_SOURCE_REGEX uses Unicode character classes](#tadpl-fits_source_regex-uses-unicode-character-classes)
- [tadpl: duplicate mask plane names are accepted](#tadpl-duplicate-mask-plane-names-are-accepted)
- [tadpl: the FITS reader checks neither datatype nor shape against the tree](#tadpl-the-fits-reader-checks-neither-datatype-nor-shape-against-the-tree)

### [Addressed here, not going upstream](#addressed-here-not-going-upstream)

- [starlink-ast: conversion from nJy to nJy**2 exists and squares the value](#starlink-ast-conversion-from-njy-to-njy2-exists-and-squares-the-value)
- [starlink-ast: NormUnit renders compound squares differently from astropy](#starlink-ast-normunit-renders-compound-squares-differently-from-astropy)

### [Resolved upstream](#resolved-upstream)

- [fitsrs: the dither sequence of SUBTRACTIVE_DITHER_1 and 2 tiles was wrong](#fitsrs-the-dither-sequence-of-subtractive_dither_1-and-2-tiles-was-wrong)
- [fitsrs: tile-compressed integers were scaled through f32](#fitsrs-tile-compressed-integers-were-scaled-through-f32)
- [fitsrs: float de-quantization in f64 and a fused multiply-add for ZSCALE and ZZERO](#fitsrs-float-de-quantization-in-f64-and-a-fused-multiply-add-for-zscale-and-zzero)

## Open for upstream

### fitsrs: SUBTRACTIVE_DITHER_2 zero-marker pixels decode to ZZERO since PR 55

- Location: `src/hdu/data/bintable/tile_compressed/mod.rs` at `07481d8`, `F64Keywords::unquantize` (lines 119-120) and `F32Keywords::unquantize` (lines 160-161).
  The `ZERO_VALUE` branch of the `SubtractiveDither2` arm is the expression `0.0`, where the fix proposed in [issue #49](https://github.com/cds-astro/fitsrs/issues/49#issuecomment-7793662634) was `return 0.0;`.
- Observed: the `0.0` is not returned but flows into `value.mul_add(self.scale, self.zero)`, so a zero-marker pixel decodes to the tile's `ZZERO`.
  Reproduction: build this crate's tests against fitsrs at `dd2c31f` (the merge of [PR #55](https://github.com/cds-astro/fitsrs/pull/55)) or at `07481d8`.
  `lossy_images_agree_within_the_quantization_step` fails because `IMAGE[0][0]` reads as 54912108.0, and with `return 0.0;` restored every test passes.
- Consequence: pixels astropy writes as exact zero in a quantized, dithered image come back as a large offset.
  The crate cannot move from the pinned branch to master until this is fixed.
- Handled in: the pinned branch `bc9616c` has `return 0.0;` (commit `4febbf7`), so the crate is unaffected; `Cargo.toml` carries the pin.
  After the fix the crate can depend on the public repository, which also lets CI fetch it.
- Status: not yet reported.
  Suggested text for a report:

  > After #55 a `SUBTRACTIVE_DITHER_2` zero-marker pixel decodes to `ZZERO` instead of 0.0.
  > In `F64Keywords::unquantize` and `F32Keywords::unquantize` (`src/hdu/data/bintable/tile_compressed/mod.rs`, at 07481d8) the `if value == ZERO_VALUE` branch is now the expression `0.0`, so it feeds `value.mul_add(self.scale, self.zero)` and the result is `ZZERO`.
  > Patch 1 of the #49 comment had `return 0.0;`.
  > With that restored, the lossy `ZBITPIX = -32` RICE_1 + `SUBTRACTIVE_DITHER_2` DP2 files read bit for bit as astropy reads them, and a regression test should check a zero-marker pixel in a tile whose `ZZERO` is not zero.

### fitsrs: quantized float64 tiles are returned as f32

- Location: `src/hdu/data/bintable/tile_compressed/mod.rs` at `07481d8`, `F64Keywords::unquantize` (line 95), which computes `value.mul_add(self.scale, self.zero) as f32`; and `src/hdu/data/bintable/tile_compressed/pixels.rs:695`, `impl Iterator for It<R, F64Keywords>`, whose `type Item = (usize, f32)`.
  The same holds on the pinned branch.
- Observed: a quantized `ZBITPIX = -64` image is de-quantized in `f64` and then narrowed to `f32`.
  Measured against master `07481d8` on a 16 by 16 float64 image of `1e8 + 0.001*i`, `RICE_1` with a quantization step of 0.001: astropy reads it back within 0.000255, and fitsrs yields 100000000.0 for all 256 pixels, an error of up to 0.255.
- Consequence: `tadpl` would return values far less precise than Python's.
- Handled in: `src/archive/fits.rs`, `FitsArchive::read_array`, whose `TiledPixels::F64` arm returns `Error::Unsupported("tile-compressed float64 images")`.
- Status: not yet reported.
  The fitsrs issue list (read 2026-12-17, all states) has no issue or pull request about it.

### fitsrs: a tile that fails to decompress silently ends the pixel iteration

- Location: `src/hdu/data/bintable/tile_compressed/pixels.rs` at `07481d8`: each tile iterator's `next` ends its `jump_to_location(...)` call with `.ok()?` (lines 308, 409, 510, 663 and 816), which turns an error into the end of iteration.
  `decompress_tile` (line 198) returns an error for a GZIP tile whose width is not 1, 2 or 4 bytes per pixel (lines 214-218).
- Observed: a lossless float64 tile (`GZIP_2`, 8 bytes per pixel) decompresses to an error, which `next` drops, so the iterator yields no pixels and no error.
  The same happens for a decompression error in any tile of any pixel type.
  Measured against `07481d8`.
- Consequence: a caller that does not count the pixels takes a truncated or empty image for a complete one.
- Handled in: `src/archive/fits.rs`, `place_pixels`, refuses missing pixels as `Error::Invalid`, so a truncated iterator is caught for the integer and `f32` images the crate reads.
  Compressed float64 images are refused as unsupported before the pixels are placed (`FitsArchive::read_array`).
- Status: not yet reported.

### fitsrs: the README does not say variable-length array columns are supported

- Location: `README.md` at `07481d8`, line 13, which mentions variable-length arrays only as the storage of tile-compressed images.
- Observed: nothing in the README says whether binary tables in general read variable-length array (`P`/`Q`) columns, which the `JSON` HDU of a `tadpl` file uses.
  Whether the API reads such a column was not checked.
- Consequence: a reader of the README cannot tell whether fitsrs can read the `JSON` HDU.
- Handled in: `src/archive/fits.rs`, `HduInfo::json_row`, reads the cell directly through the heap offset in the header.
- Status: not yet reported.

### starlink-ast: no public way to normalize or validate a unit string

- Location: `crates/starlink-ast/src/lib.rs:75` (`pub(crate) mod units`) and `crates/starlink-ast/src/units/mod.rs:52` (`unit_normaliser`) at `190f103`.
  The C functions `astUnitMapper`, `astUnitNormaliser` and `astNormUnit` are declared in `reference/starlink-ast/src/unit.h:62-81` under `#if defined(astCLASS)`, so they are protected there too.
- Observed: the only public unit operations are the `Frame` attributes, so `Frame::norm_unit` returns an unparseable string unchanged and gives no sign that parsing failed.
  Whether a unit parses is found by converting it to `2*(unit)`.
- Consequence: the crate builds frames to test a string.
- Handled in: `src/units.rs`, `frame`.
- Request: a public function that normalizes a unit string and reports failure, as `unit_normaliser` does (`Ok(None)` for an unparseable string).
  The Rust port follows `unit.c`, so C has the same limitation.
- Status: not yet reported.

### starlink-ast: unknown unit names are accepted as new base units

- Location: `crates/starlink-ast/src/units/parser.rs:699`, "Branch H: unknown user-defined unit", at `190f103`; C `reference/starlink-ast/src/unit.c:4147-4173` and the documentation at line 5519.
- Observed: any name AST does not know becomes a base unit, so `foo` and `nJyy` parse and normalize to themselves.
  Strings astropy refuses are accepted.
  `inf` and `nan` are parsed as unknown names too, so they convert and square like any name.
  Only the normalized text of a bare `inf` or `nan` is blanked, because the final test that blanks a result consisting only of a number reads it with `%lg` (`scan_double`, `units/mod.rs:72`; C `unit.c:5965`), which accepts `inf` and `nan`.
  The Rust port and C behave the same for these, apart from the divergence in the next entry.
- Consequence: the crate is more lenient than Python about unit names, and the check that `src/units.rs` makes cannot catch a typo.
- Handled in: `src/units.rs`, `is_square_of` and `squared`, which refuse only strings AST cannot parse.
  End to end the crate accepts lowercase `inf` and `nan` as unit names, although astropy refuses them with a `ValueError` in both the `vounit` and the default format: an image unit `inf` with a variance unit `inf**2` reads, a variance unit `inf` is refused as not the square, and a missing variance unit becomes `inf**2`.
  `inf_and_nan_units_are_accepted_as_names` in `tests/masked_image.rs` covers that.
  The unit-level check in `src/units.rs`, `inf_and_nan_are_accepted_as_unit_names`, also accepts `INF` and `infinity`.
  It differs from Python, which would refuse the file; the crate keeps it until AST can validate strictly.
- Request: an option for strict validation against VOUnit or a similar list, for the crate to refuse what Python refuses.
- Status: not yet reported.

### starlink-ast-rs: converting inf to 2*(inf) gives a mapping, where C gives none

- Location: the unit mapper at `190f103`, `crates/starlink-ast/src/units/mapper.rs:199` (`unit_mapper`) and the simplification of constants in `units/simplify.rs`; the C counterpart is `astUnitMapper_` at `reference/starlink-ast/src/unit.c:5358`.
  The line responsible was not found.
- Observed: with `ActiveUnit` set, a one-axis frame with the unit `inf` converted to one with the unit `2*(inf)` gives no mapping in C (checked with `pyast`, `starlink.Ast` 9006000) and a mapping in the port.
  `nan` to `2*(nan)` gives a mapping in both, and `inf` to `inf` is a `UnitMap` in both.
  The cause has not been traced.
- Consequence: the port is meant to follow `unit.c`, and here it does not.
- Handled in: `src/units.rs`, `frame`, treats a missing conversion of a unit to twice itself as an unparseable unit, so it relies on the port's behavior: the port lets `inf` through where C would refuse it.
- Status: not yet reported.

### starlink-ast: a dimensionless unit with a scale cannot be expressed

- Location: `units/mod.rs:52-76` (`unit_normaliser`) and `units/mapper.rs:199-222` (`unit_mapper`) at `190f103`; C `unit.c:5893` (`astUnitNormaliser_`), `unit.c:5358` (`astUnitMapper_`).
- Observed: `NormUnit` of any pure number is the empty string, and the empty unit converts only to an empty unit: `""` to `"1"` and `"2"` to `"4"` give no mapping, while `"2"` to `"2"` is a `UnitMap`.
  The port and C give the same results (checked with `pyast`).
- Consequence: astropy reads `"2"` as dimensionless with scale 2, which AST cannot represent, so a variance unit of `100` or an image unit of `1e-18` cannot be compared through AST.
- Handled in: `src/units.rs`, `dimensionless_scale`, `squared_scale` and `is_effectively_unity`, which do the scale arithmetic with astropy's tolerance.
- Status: not yet reported.

### starlink-ast: a negative constant beside a unit name is refused

- Location: `units/simplify.rs:240-258` (`Oper::Sqrt` and `Oper::Pow` of `fix_constants`) at `190f103`; C `unit.c:2032` and `2042`.
  Which operation raises the error for `-2 nJy` was not traced.
- Observed: `-2 nJy` and `-2*nJy` set and normalize (to `-2.0000000000000001e-33*YJy`) but converting them to anything fails with "Illegal negative constant value '-2e-32' encountered".
  C gives the same error.
  astropy reads `-2 nJy`.
- Consequence: a unit with a negative scale is refused where Python reads it.
- Handled in: `src/units.rs`, `is_square_of`, passes the AST error on as `Error::Ast`.
  The spec's Risks and unknowns records the refusal.
- Status: not yet reported.

### json5: no nesting limit, so deep input overflows the stack

- Location: `json5` 1.3.8, `src/de.rs`, which has no depth counter or limit (searched for `depth`, `limit` and `recursion`).
- Observed: nesting in any field, including fields the crate ignores, recurses until the stack overflows and the process aborts.
  To repeat it, pass `json5::from_str` text made of `[` repeated n times and `]` repeated n times with n in the tens of thousands, without the crate's pre-pass; the stack overflows at a smaller depth in a debug build and on wasm32, whose default stack is 1 MiB.
  `parse_tree_limits_nesting` in `src/model/mod.rs` shows the limit the crate applies in front of the parser.
- Consequence: hostile or corrupt JSON aborts a native process or traps a wasm module.
- Handled in: `src/model/mod.rs`, `parse_tree`, whose pre-pass `nesting_depth` refuses trees nested deeper than 201 levels, the limit of Python's JSON parser.
- Status: not yet reported.

### json5: an integral float is written without a fraction

- Location: `json5` 1.3.8, `src/ser.rs:70-82`, the `serialize_float!` macro, which writes finite values with `write!(self.w, "{v}")`.
- Observed: `json5::to_string(&1.0f64)` gives `1`, which reads back as an integer; `1.5` gives `1.5`.
- Consequence: a writer built on `json5` would change the type of integral floats.
  The reader does not write JSON, so it is unaffected.
- Handled in: nothing; `src/model/mod.rs` documents it on `Opaque`, which keeps integers and floats apart as parsed.
- Status: not yet reported.

### tadpl: frozen product schemas are not strict JSON

- Location: `tadpl-admin schemas` output for `lsst.images` models; `images/schemas/visit_image/visit_image-1.1.0.json` and `images/schemas/difference_image/difference_image-1.3.0.json` each contain 61 `"default": NaN` values (counted 2026-12-16).
- Observed: standard JSON Schema tools, including `typify`, cannot parse the files.
- Consequence: the `typify` code generator needed them stripped first (spec, Models generated from the JSON schemas).
- Handled in: nothing; the crate hand-writes its models.
- Status: open; found 2026-11-06 with the `typify` code generator.

### tadpl: plain unions have no discriminators

- Location: pydantic plain unions (`anyOf` of object or array shapes) in `tadpl` and `lsst.images`, such as the `"ICRS"`-or-frame list entries, polygon coordinates and the four shapes of image `data`.
- Observed: code generators cannot tell the alternatives apart; `typify` parsed inline image `data` silently wrong.
- Consequence: no generated models.
- Handled in: the hand-written untagged enums of `src/model`.
- Status: open; found 2026-11-06 with the `typify` code generator.

### tadpl: the JSON tree uses non-standard NaN and Infinity tokens

- Location: `ArchiveTree` in `tadpl/python/tadpl/serialization/_common.py`, the base of every archive tree, sets pydantic's `ser_json_inf_nan="constants"`; the `JSON` HDU holds them, for example in `summary_stats` of visit images.
- Observed: strict JSON parsers such as `serde_json` reject the whole document.
- Consequence: the crate parses with `json5`.
- Handled in: `src/model/mod.rs`, `parse_tree`.
- Status: to confirm (set deliberately; the question is whether non-Python readers should get strict JSON); found 2026-11-06.

### tadpl: published schemas do not describe FITS pointer fields

- Location: generic models such as `ImageSerializationModel[P]` are published with `P = ArrayReferenceModel`, but FITS files use the `{column, row}` pointer model for `P`.
- Observed: types generated from the schemas would mistype those fields when reading FITS files.
- Consequence: the crate's models are hand-written.
- Handled in: `src/model`.
- Status: to confirm; found 2026-11-06.

### tadpl: tadpl-admin minify cannot pass options to minifiers

- Location: `tadpl/python/tadpl/tests/_minify_for_fixtures.py`, `minify()`, which calls the registered minifier with the object alone.
- Observed: the real sky projection cannot be kept when minifying visit and difference images.
- Consequence: fixtures needed a different route.
- Handled in: nothing in this crate; the fix is on the local `tickets/DM-57505` branch of `tadpl` (not merged).
- Status: fixed on the local branch, not merged, so not yet resolved upstream; found 2026-12-16.

### lsst.images: the minifier uses tadpl private code

- Location: `_linear_approx_projection` in `images/python/lsst/images/tests/_minify_for_fixtures.py` uses `Transform._ast_mapping` and `tadpl._transforms._ast.PolyMap`.
- Observed: a private change in `tadpl` can break `lsst.images`.
- Consequence: none for this crate.
- Handled in: nothing in this crate; the local `tickets/DM-57505` branches (not merged) use the public `SkyProjection.linear_approx`.
- Status: fixed on the local branches, not merged, so not yet resolved upstream; found 2026-12-16.

### lsst.images: no public way to replace a product's sky projection

- Location: `Image.view(sky_projection=...)` exists, but `MaskedImage` and products such as `VisitImage` have no equivalent, so `_subset_visit_image` rebuilds the whole `VisitImage` from its components.
- Observed: any code that swaps a projection must know every component of the product type.
- Consequence: none for this crate.
- Handled in: nothing.
- Status: open; found 2026-12-16.

### tadpl: core schemas are frozen in both repositories

- Location: `images/schemas/{image,mask,masked_image,sky_projection,transform}/` hold byte-identical copies of the frozen schemas in `tadpl/schemas/` (checked 2026-12-16).
- Observed: the two copies can drift apart.
- Consequence: none; the crate copies its JSON fixtures, not these schemas.
- Handled in: nothing.
- Status: to confirm (the copies may be intended); found 2026-12-16.

### tadpl: files do not declare the models they extend

- Location: `DATAMODL` and the top-level `schema_url` name only the product schema, and `tree_class_for_info` in `tadpl/python/tadpl/serialization/_io.py` rejects a schema that no installed package registers.
- Observed: a reader that does not know a product cannot tell that it extends `masked_image` without fetching its JSON schema, and Python cannot open a visit image without `lsst.images` installed.
- Consequence: the crate finds the core from the node stamps instead (spec, Which products open).
- Handled in: `src/version.rs` (the stamp checks) and the spec's "Which products open".
- Proposal: a FITS primary-header keyword `TADPLMDL` with the schema URL of the nearest `tadpl` model the product extends, mirrored in the tree for JSON and NDF.
  Open points, including how a reader learns the base's `min_read_version`, are in the spec (A declared `tadpl` base model).
- Status: open; found 2026-12-16.

### tadpl: the unit writer does not round-trip a pure-number scale

- Location: `_UnitSerialization.to_str` in `tadpl/python/tadpl/serialization/_asdf_utils.py:74-81` at `7908e75`: it tries `unit.to_string("vounit")` and falls back to `unit.to_string()`.
- Observed: run on 2026-12-17, `to_str(Unit("123456789"))` gives `1.23457e+08`, and `from_str` of that is not equal to the unit; `1234567` gives `1.23457e+06` and `0.000123456789` gives `0.000123457`, also unequal.
  `1e8` (`1e+08`) and `100` round-trip.
  The generic format writes a scale to six significant digits.
- Consequence: a file can hold a unit whose scale differs from the one written.
- Handled in: `src/units.rs`, `dimensionless_scale`, reads the forms the writer emits, including `1.23457e+08`, and does not repair the lost digits.
- Status: not yet reported.

### tadpl: FITS_SOURCE_REGEX uses Unicode character classes

- Location: `tadpl/python/tadpl/fits/_common.py:66`, `FITS_SOURCE_REGEX = re.compile(r"fits:(?P<extname>[\w/\-]+)(,(?P<extver>\d+))?(\[\d+\])?")`, used by `ExtensionKey.from_str` (line 130) at `7908e75`.
- Observed: `\w` and `\d` match Unicode letters and digits in a `str` pattern, although FITS header values are ASCII.
  Run on 2026-12-17: the regex matches `fits:IMAGE,٣` and `ExtensionKey.from_str` gives version 3.
- Consequence: the source strings of the JSON tree and of FITS differ in what they accept.
  Whether source strings may hold Unicode is an open question for both packages, because the JSON tree allows Unicode and an HDF5 backend may too.
- Handled in: `src/archive/fits/source.rs`, `parse_source`, uses ASCII classes, so a non-ASCII `EXTNAME` cannot name an HDU and `fits:IMAGE,٣` is refused with Python's message.
  This is the only outcome that differs from Python.
- Status: not yet reported.

### tadpl: duplicate mask plane names are accepted

- Location: `MaskSchema.__init__` in `tadpl/python/tadpl/_mask.py:155-190` at `7908e75`.
- Observed: the name-keyed dictionaries (`_descriptions`, `_bits`) keep the later of two planes with the same name, while `_planes` keeps both, so iteration and the name lookup disagree.
  Nothing rejects the schema.
  This crate also keeps the later plane.
- Consequence: a file with duplicate names is read as undefined by both.
- Handled in: `src/mask.rs`, `MaskSchema::new`, which keeps the later plane as Python does.
- Status: not yet reported.

### tadpl: the FITS reader checks neither datatype nor shape against the tree

- Location: `InputArchive.get_array` in `tadpl/python/tadpl/fits/_input_archive.py:402-424` at `7908e75`: it reads `reader.section[slices]` and returns it, without comparing it with `model.datatype` or `model.shape`.
- Observed: a file whose HDU disagrees with the tree is read without complaint.
- Consequence: a mismatched file becomes a downstream failure or a silently wrong plane.
- Handled in: `src/archive/fits.rs`, `read_array`, refuses a datatype or shape that differs from the reference; that is stricter than Python.
- Status: not yet reported.

## Addressed here, not going upstream

### starlink-ast: conversion from nJy to nJy**2 exists and squares the value

- Location: observed with the port at `190f103` and with C (`pyast`): converting `nJy` to `nJy**2` gives a `MathMap`, and 3.0 becomes 9.0.
- Observed: AST converts between any two units whose dimensions are compatible, and a unit and its square are, by its dimension analysis, reachable by squaring.
  `nJy2` to `(nJy)**2` is a `UnitMap`; `Jy**2` to `(nJy)**2` is a `ZoomMap`.
- Consequence: convertibility alone does not mean the units are equal.
- Handled in: `src/units.rs`, `is_square_of`, tests that the simplified mapping is a `UnitMap`.
- Moved here because: the behavior is what the C library documents and follows from its design, so the crate's test is the answer; the spec's Risks and unknowns records the decision.

### starlink-ast: NormUnit renders compound squares differently from astropy

- Location: `units/to_expr.rs` at `190f103`; C `unit.c` `astNormUnit_` (line 5984).
- Observed: `NormUnit` of `(nJy / electron)**2` is `(nJy**2)*electron**-2`, where astropy writes `nJy2 / electron2`; both compare equal as units.
- Consequence: a variance without a unit gets the square of the image unit in AST's rendering, which can differ textually from Python's.
- Handled in: `src/units.rs`, `squared`.
- Moved here because: the form is valid and compares equal, so the difference is cosmetic; the spec's Risks and unknowns records the decision.

## Resolved upstream

### fitsrs: the dither sequence of SUBTRACTIVE_DITHER_1 and 2 tiles was wrong

- Location: [PR #52](https://github.com/cds-astro/fitsrs/pull/52), merged 2026-12-17 as `2059db2`.
- Observed: quantized float tiles from astropy decoded to wrong values ([issue #49](https://github.com/cds-astro/fitsrs/issues/49)).
- Consequence: the crate pinned a branch carrying the fix.
- Handled in: `Cargo.toml` pins `bc9616c`, which carries the fix, in a local clone, so CI cannot fetch it.
  The pin stays until the zero-marker regression above is fixed, and then it can move to the public URL.
- Moved here because: PR #52 merged on master.

### fitsrs: tile-compressed integers were scaled through f32

- Location: [PR #53](https://github.com/cds-astro/fitsrs/pull/53), merged 2026-12-17 as `9f665be`.
- Observed: integer pixels went through `f32` and lost bits above 2^24; `tadpl` packs 31 mask planes into each `int32`.
- Consequence: mask planes 24 to 30 read wrongly.
- Handled in: the pin, as above; the test is `high_bit_mask_planes_read_exactly` in `src/archive/fits.rs`.
- Moved here because: PR #53 merged on master.

### fitsrs: float de-quantization in f64 and a fused multiply-add for ZSCALE and ZZERO

- Location: [PR #55](https://github.com/cds-astro/fitsrs/pull/55), "patch 1-3" (`b46c04f`, `74dc011`, `2c0ee16`), merged as `dd2c31f`; `value.mul_add(self.scale, self.zero)` in `tile_compressed/mod.rs` at `07481d8`.
- Observed: the three patches proposed in the [comment on issue #49](https://github.com/cds-astro/fitsrs/issues/49#issuecomment-7793662634) are on master, and on 2026-12-16 their equivalents matched astropy bit for bit on a DP2 visit image.
  The zero-marker part came in with a regression, the first entry of "Open for upstream".
- Consequence: after that regression is fixed the crate can use master.
- Handled in: the pin, as above.
- Moved here because: PR #55 merged on master; [issue #49](https://github.com/cds-astro/fitsrs/issues/49) was still open on 2026-12-17.
