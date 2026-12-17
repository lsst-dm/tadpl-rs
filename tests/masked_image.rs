//! End-to-end checks of `MaskedImage` against the references the Python writer recorded.

mod common;

use std::fs;

use common::{check_against_reference, data_dir, load_reference, references};
use tadpl::{Error, MaskedImage};

#[test]
fn every_fits_fixture_matches_its_reference() {
    let references = references();
    assert!(references.len() >= 20);
    for reference in &references {
        let path = data_dir().join("fits").join(&reference.fits);
        let mi = MaskedImage::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        check_against_reference(&mi, reference, &reference.data_model.version);
    }
}

#[test]
fn every_json_fixture_matches_its_reference() {
    let mut count = 0;
    for schema in [
        "visit_image",
        "difference_image",
        "cell_coadd",
        "masked_image",
    ] {
        for entry in fs::read_dir(data_dir().join("json").join(schema)).unwrap() {
            let path = entry.unwrap().path();
            let stem = path.file_stem().unwrap().to_str().unwrap().to_owned();
            // `<schema>-<version>[-variant]`; the FITS file is written at the
            // current version, so only the name's version is expected here.
            let version = stem.split('-').nth(1).unwrap().to_owned();
            let reference = load_reference(&stem);
            let bytes = fs::read(&path).unwrap();
            let mi = MaskedImage::from_bytes(&bytes)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            check_against_reference(&mi, &reference, &version);
            count += 1;
        }
    }
    assert!(count >= 15);
}

#[test]
fn from_reader_equals_read() {
    let path = data_dir().join("fits/visit_image-1.1.0-dp2.fits");
    let by_path = MaskedImage::read(&path).unwrap();
    let by_reader = MaskedImage::from_reader(fs::File::open(&path).unwrap()).unwrap();
    assert_eq!(by_path.image.array, by_reader.image.array);
    assert_eq!(by_path.variance.array, by_reader.variance.array);
    assert_eq!(by_path.data_model, by_reader.data_model);
}

#[test]
fn unknown_bytes_are_an_error() {
    assert!(matches!(
        MaskedImage::from_bytes(b"not a tadpl file"),
        Err(Error::Invalid(_))
    ));
}
