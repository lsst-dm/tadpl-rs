"""Generate the Rust test fixtures and their reference values.

The script copies the JSON schema fixtures of the Python ``tadpl`` and
``lsst.images`` packages, writes each product fixture as a FITS file with
``tadpl.fits.write``, and records reference values (pixels, mask bits and sky
coordinates) computed by the Python implementation.  It must be run in an
environment where both packages are importable.
"""

import argparse
import json
import re
import shutil
from pathlib import Path

import astropy.io.fits
import numpy as np

import tadpl.fits
from tadpl.fits import (
    FitsCompressionAlgorithm,
    FitsCompressionOptions,
    FitsDitherAlgorithm,
    FitsQuantizationOptions,
)
from tadpl import Image, Mask, MaskedImage, MaskedImageSerializationModel, MaskPlane, MaskSchema
from tadpl.serialization import read_archive
from tadpl.tests._minify_for_fixtures import minify

TADPL_SCHEMAS = ("masked_image", "image", "mask", "sky_projection", "transform")
IMAGES_SCHEMAS = ("visit_image", "difference_image", "cell_coadd", "camera_frame_set")
PRODUCT_SCHEMAS = ("visit_image", "difference_image", "cell_coadd", "masked_image")
VARIANT_BASE = "visit_image-1.1.0-dp2"
PLANE_NAMES = ("image", "mask", "variance")
SKY_GRID_SIZE = 5
HIGH_BIT_PLANE_COUNT = 31
_SCHEMA_URL = re.compile(r"/(?P<name>[a-z_]+)-(?P<version>\d+\.\d+\.\d+)$")
_DATE_CARD = re.compile(rb"(DATE    = ')\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}(')")
_FIXED_DATE = b"\\g<1>2000-01-01T00:00:00.000\\g<2>"
LOSSY = FitsCompressionOptions(
    algorithm=FitsCompressionAlgorithm.RICE_1,
    quantization=FitsQuantizationOptions(
        dither=FitsDitherAlgorithm.SUBTRACTIVE_DITHER_2, level=16.0, seed=1226
    ),
)
"""Quantized compression of the lossy fixtures, with a fixed dither seed."""


def copy_json(repo: Path, schemas: tuple[str, ...], out_dir: Path) -> int:
    """Copy the JSON fixtures of the given schemas into ``out_dir``.

    Returns the number of files copied.
    """
    count = 0
    for schema in schemas:
        target = out_dir / schema
        target.mkdir(parents=True, exist_ok=True)
        for source in sorted((repo / "tests" / "data" / "schemas" / schema).glob("*.json")):
            shutil.copyfile(source, target / source.name)
            count += 1
    return count


def product_fixtures(tadpl_repo: Path, images_repo: Path) -> list[Path]:
    """Return the JSON fixture of every product type."""
    paths = []
    for repo in (images_repo, tadpl_repo):
        for schema in PRODUCT_SCHEMAS:
            paths.extend(sorted((repo / "tests" / "data" / "schemas" / schema).glob("*.json")))
    return paths


def plane_unit(tree: dict, name: str) -> str | None:
    """Return the unit recorded in the JSON tree for the named plane."""
    return tree.get(name, {}).get("data", {}).get("unit")


def sky_reference(obj) -> dict | None:
    """Evaluate the sky projection of ``obj`` on a grid of pixels."""
    projection = getattr(obj, "sky_projection", None)
    if projection is None:
        return None
    bbox = getattr(projection.pixel_to_sky_transform.in_frame, "bbox", None)
    if bbox is None:
        bbox = obj.bbox
    x_axis = np.linspace(bbox.x.start, bbox.x.stop - 1, SKY_GRID_SIZE)
    y_axis = np.linspace(bbox.y.start, bbox.y.stop - 1, SKY_GRID_SIZE)
    x, y = (a.ravel() for a in np.meshgrid(x_axis, y_axis))
    sky = projection.pixel_to_sky(x=x, y=y)
    back = projection.sky_to_pixel(sky)
    return {
        "x": x.tolist(),
        "y": y.tolist(),
        "ra": sky.ra.radian.tolist(),
        "dec": sky.dec.radian.tolist(),
        "x_back": np.asarray(back.x).tolist(),
        "y_back": np.asarray(back.y).tolist(),
    }


def stored_losslessly(row) -> bool:
    """Return whether a row holds its tile in ``GZIP_COMPRESSED_DATA``.

    A writer stores a tile of a quantized image there when it cannot quantize it.
    """
    return len(row["COMPRESSED_DATA"]) == 0 and len(row["GZIP_COMPRESSED_DATA"]) > 0


def quantization_reference(path: Path, extname: str) -> dict:
    """Describe the quantization of an image HDU for its reference.

    Returns an empty dictionary if the HDU is not a quantized compressed
    image.  Otherwise ``zscale_max`` is the largest ``ZSCALE``, and
    ``lossless_tiles``, present only if some tile is stored losslessly in
    ``GZIP_COMPRESSED_DATA``, holds the array-index bounds of each such tile
    in the form of the reference's ``bbox``.
    """
    with astropy.io.fits.open(path, disable_image_compression=True) as hdul:
        hdu = hdul[extname]
        if not hdu.header.get("ZIMAGE") or "ZSCALE" not in hdu.columns.names:
            return {}
        header = hdu.header
        result: dict = {"zscale_max": float(np.max(hdu.data["ZSCALE"]))}
        if "GZIP_COMPRESSED_DATA" not in hdu.columns.names:
            return result
        width, height = header["ZNAXIS1"], header["ZNAXIS2"]
        tile_width, tile_height = header["ZTILE1"], header["ZTILE2"]
        tiles_per_row = -(-width // tile_width)
        tiles = []
        for index, row in enumerate(hdu.data):
            if stored_losslessly(row):
                y, x = divmod(index, tiles_per_row)
                tiles.append(
                    {
                        "y": {"start": y * tile_height, "stop": min((y + 1) * tile_height, height)},
                        "x": {"start": x * tile_width, "stop": min((x + 1) * tile_width, width)},
                    }
                )
        if tiles:
            result["lossless_tiles"] = tiles
        return result


def make_reference(obj, tree_json: dict, fits_name: str) -> dict:
    """Build the reference dictionary for ``obj`` written as ``fits_name``.

    ``tree_json`` is the JSON tree stored in the file.
    """
    match = _SCHEMA_URL.search(tree_json["schema_url"])
    assert match is not None, tree_json["schema_url"]
    reference: dict = {
        "fits": fits_name,
        "data_model": {"name": match["name"], "version": match["version"]},
        "bbox": {
            "y": {"start": obj.bbox.y.start, "stop": obj.bbox.y.stop},
            "x": {"start": obj.bbox.x.start, "stop": obj.bbox.x.stop},
        },
    }
    for name in ("image", "variance"):
        array = getattr(obj, name).array
        reference[name] = {
            "unit": plane_unit(tree_json, name),
            "dtype": str(array.dtype),
            "values": array.tolist(),
        }
    planes = []
    bits = {}
    for plane in obj.mask.schema:
        if plane is None:
            planes.append(None)
        else:
            planes.append({"name": plane.name, "description": plane.description})
            bits[plane.name] = obj.mask.get(plane.name).astype(int).tolist()
    reference["mask"] = {"planes": planes, "bits": bits}
    reference["sky"] = sky_reference(obj)
    return reference


def freeze_dates(path: Path) -> None:
    """Replace the ``DATE`` header cards with a constant timestamp.

    The replacement has the same length as the original, so offsets recorded
    in the file are unchanged, and it makes regenerated files reproducible.
    """
    path.write_bytes(_DATE_CARD.sub(_FIXED_DATE, path.read_bytes()))


def write_fits(obj, path: Path, compression_options=None):
    """Write ``obj`` to ``path``, replacing any existing file."""
    path.unlink(missing_ok=True)
    tree = tadpl.fits.write(obj, path, compression_options=compression_options)
    freeze_dates(path)
    return tree


def write_reference(reference: dict, path: Path) -> None:
    """Write a reference dictionary as JSON, with NaN and infinities allowed."""
    with open(path, "w") as stream:
        json.dump(reference, stream, indent=1)
        stream.write("\n")


def make_variants(source: Path, fits_dir: Path, reference_dir: Path) -> list[Path]:
    """Write the compression and NaN variants of the base product fixture."""
    written = []

    def emit(label: str, compression_options=None, prepare=None, from_file: bool = False) -> Path:
        obj = read_archive(source)
        if prepare is not None:
            prepare(obj)
        path = fits_dir / f"{VARIANT_BASE}-{label}.fits"
        tree = write_fits(obj, path, compression_options)
        if from_file:
            obj = read_archive(path)
        reference = make_reference(obj, tree.model_dump(mode="json"), path.name)
        for name in ("image", "variance"):
            reference[name].update(quantization_reference(path, name.upper()))
        write_reference(reference, reference_dir / f"{path.stem}.json")
        written.append(path)
        return path

    path = emit("uncompressed", {name: None for name in PLANE_NAMES})
    with astropy.io.fits.open(path, disable_image_compression=True) as hdul:
        assert hdul["IMAGE"].header["XTENSION"] == "IMAGE"

    tiled = FitsCompressionOptions(tile_shape=(5, 7))
    path = emit("tiled", {name: tiled for name in PLANE_NAMES})
    with astropy.io.fits.open(path, disable_image_compression=True) as hdul:
        header = hdul["IMAGE"].header
        assert header["ZTILE1"] == 7 and header["ZTILE2"] == 5

    def add_nans(obj) -> None:
        obj.image.array[:3, :3] = np.nan

    emit("nan", prepare=add_nans)

    def add_zeros(obj) -> None:
        obj.image.array[0, :4] = 0.0

    path = emit("lossy", {"image": LOSSY, "variance": LOSSY}, prepare=add_zeros, from_file=True)
    with astropy.io.fits.open(path, disable_image_compression=True) as hdul:
        assert hdul["IMAGE"].header["ZQUANTIZ"] == "SUBTRACTIVE_DITHER_2"

    # A tile holding an infinity cannot be quantized, so the writer stores it
    # losslessly in GZIP_COMPRESSED_DATA; the NaN beside it is stored there too.
    # The tiles are large enough for every other tile to be quantized.
    def add_infinity(obj) -> None:
        obj.variance.array[7, 9] = np.inf
        obj.variance.array[8, 7] = np.nan

    gzip_tile = LOSSY.model_copy(update={"tile_shape": (6, 6)})
    path = emit(
        "gzip-tile", {"image": gzip_tile, "variance": gzip_tile}, prepare=add_infinity, from_file=True
    )
    with astropy.io.fits.open(path, disable_image_compression=True) as hdul:
        for extname, count in (("IMAGE", 0), ("VARIANCE", 1)):
            assert hdul[extname].header["ZQUANTIZ"] == "SUBTRACTIVE_DITHER_2"
            assert sum(stored_losslessly(row) for row in hdul[extname].data) == count
    return written


def make_float64(source: Path, fits_dir: Path, reference_dir: Path) -> list[Path]:
    """Write a masked image whose image and variance planes are float64.

    The planes hold the values of ``source`` divided by three, so that most of
    them need double precision.  One file is compressed losslessly with the
    default options and one is quantized with `LOSSY`; both references are
    taken from the file as Python reads it back.
    """
    base = read_archive(source)

    def to_float64(image: Image) -> Image:
        return Image(image.array.astype(np.float64) / 3.0, bbox=image.bbox, unit=image.unit)

    obj = MaskedImage(
        to_float64(base.image),
        mask=base.mask,
        variance=to_float64(base.variance),
        sky_projection=base.sky_projection,
    )
    for plane in (obj.image, obj.variance):
        assert np.any(plane.array != plane.array.astype(np.float32))
    stem = f"masked_image-{MaskedImageSerializationModel.SCHEMA_VERSION}-float64"
    written = []
    for suffix, options in (("", None), ("-lossy", LOSSY)):
        path = fits_dir / f"{stem}{suffix}.fits"
        compression_options = None if options is None else {"image": options, "variance": options}
        tree = write_fits(obj, path, compression_options)
        with astropy.io.fits.open(path, disable_image_compression=True) as hdul:
            for extname in ("IMAGE", "VARIANCE"):
                header = hdul[extname].header
                assert header["ZBITPIX"] == -64
                assert ("ZSCALE" in hdul[extname].columns.names) == (options is not None)
        reference = make_reference(read_archive(path), tree.model_dump(mode="json"), path.name)
        for name in ("image", "variance"):
            reference[name].update(quantization_reference(path, name.upper()))
        write_reference(reference, reference_dir / f"{path.stem}.json")
        written.append(path)
    return written


def make_product(source: Path, fits_dir: Path, reference_dir: Path) -> Path:
    """Write the FITS file and reference for one product JSON fixture."""
    obj = read_archive(source)
    path = fits_dir / f"{source.stem}.fits"
    tree = write_fits(obj, path)
    reference = make_reference(obj, tree.model_dump(mode="json"), path.name)
    write_reference(reference, reference_dir / f"{path.stem}.json")
    return path


def make_high_bit_mask(source: Path, fits_dir: Path, reference_dir: Path) -> Path:
    """Write a masked image whose mask uses every bit of an ``int32`` element.

    The mask has 31 planes, the capacity of one ``int32`` element, with planes
    ``P30``, ``P24`` and ``P00`` set at a few pixels.  Bits above 24 cannot be
    represented exactly by a single-precision float.
    """
    obj = read_archive(source)
    schema = MaskSchema(
        [MaskPlane(f"P{n:02d}", f"Plane {n}") for n in range(HIGH_BIT_PLANE_COUNT)], dtype=np.int32
    )
    mask = Mask(schema=schema, bbox=obj.bbox)
    for plane, (y, x) in (("P30", (1, 2)), ("P00", (1, 2)), ("P24", (0, 0))):
        boolean = np.zeros(mask.array.shape[:2], dtype=bool)
        boolean[y, x] = True
        mask.set(plane, boolean)
    obj.mask = mask
    path = fits_dir / f"{source.stem}-high-bits.fits"
    tree = write_fits(obj, path)
    reference = make_reference(obj, tree.model_dump(mode="json"), path.name)
    write_reference(reference, reference_dir / f"{path.stem}.json")
    expected = np.zeros(mask.array.shape[:2], dtype=np.int32)
    expected[1, 2] = (1 << 30) | 1
    expected[0, 0] = 1 << 24
    with astropy.io.fits.open(path, disable_image_compression=True) as hdul:
        assert [h.name for h in hdul].count("MASK") == 1
        header = hdul["MASK"].header
        assert header["ZCMPTYPE"] == "GZIP_2" and header["ZBITPIX"] == 32
    with astropy.io.fits.open(path) as hdul:
        np.testing.assert_array_equal(hdul["MASK"].data, expected)
    return path


def read_tree_json(path: Path) -> dict:
    """Read the main JSON tree from the ``JSON`` HDU of a FITS file."""
    with astropy.io.fits.open(path) as hdul:
        return json.loads(bytes(hdul["JSON"].data[0][0]).decode())


def make_real(real: Path, fits_dir: Path, reference_dir: Path) -> Path:
    """Minify a real FITS file into a fixture and write its reference."""
    path = fits_dir / f"real-{real.stem}.fits"
    path.unlink(missing_ok=True)
    minify(real, path, linearize_projection=False)
    obj = read_archive(path)
    reference = make_reference(obj, read_tree_json(path), path.name)
    write_reference(reference, reference_dir / f"{path.stem}.json")
    return path


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tadpl-repo", type=Path, required=True)
    parser.add_argument("--images-repo", type=Path, required=True)
    parser.add_argument("--real", type=Path, action="append", default=[], metavar="FILE")
    parser.add_argument(
        "--output", type=Path, default=Path(__file__).resolve().parent.parent / "tests" / "data"
    )
    args = parser.parse_args()

    json_dir = args.output / "json"
    fits_dir = args.output / "fits"
    reference_dir = args.output / "reference"
    for directory in (json_dir, fits_dir, reference_dir):
        directory.mkdir(parents=True, exist_ok=True)

    count = copy_json(args.tadpl_repo, TADPL_SCHEMAS, json_dir)
    count += copy_json(args.images_repo, IMAGES_SCHEMAS, json_dir)
    products = [
        make_product(source, fits_dir, reference_dir)
        for source in product_fixtures(args.tadpl_repo, args.images_repo)
    ]
    variant_base = args.images_repo / "tests" / "data" / "schemas" / "visit_image" / f"{VARIANT_BASE}.json"
    variants = make_variants(variant_base, fits_dir, reference_dir)
    variants.extend(make_float64(variant_base, fits_dir, reference_dir))
    variants.append(
        make_high_bit_mask(
            args.tadpl_repo / "tests" / "data" / "schemas" / "masked_image" / "masked_image-1.0.0.json",
            fits_dir,
            reference_dir,
        )
    )
    reals = [make_real(real, fits_dir, reference_dir) for real in args.real]
    print(
        f"copied {count} JSON files; wrote {len(products)} product, "
        f"{len(variants)} variant and {len(reals)} real FITS files"
    )


if __name__ == "__main__":
    main()
