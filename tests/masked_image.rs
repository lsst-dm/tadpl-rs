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
    assert_eq!(by_path.image().array(), by_reader.image().array());
    assert_eq!(by_path.variance().array(), by_reader.variance().array());
    assert_eq!(by_path.data_model(), by_reader.data_model());
}

#[test]
fn unknown_bytes_are_an_error() {
    assert!(matches!(
        MaskedImage::from_bytes(b"not a tadpl file"),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn subset_keeps_projection_and_pixels() {
    use ndarray::s;
    use tadpl::{Bbox, ImageArray, Interval};

    let mi = MaskedImage::read(data_dir().join("fits/visit_image-1.1.0-dp2.fits")).unwrap();
    let [y0, x0] = mi.image().bbox().start();
    let bbox = Bbox::new(
        Interval::new(y0 + 3, y0 + 11).unwrap(),
        Interval::new(x0 + 2, x0 + 13).unwrap(),
    );
    let sub = mi.subset(&bbox).unwrap();
    for (full, part) in [
        (&mi.image(), &sub.image()),
        (&mi.variance(), &sub.variance()),
    ] {
        assert_eq!(part.bbox(), &bbox);
        assert_eq!(part.unit(), full.unit());
        let (ImageArray::F32(f), ImageArray::F32(p)) = (&full.array(), &part.array()) else {
            panic!("expected F32");
        };
        assert_eq!(p, f.slice(s![3..11, 2..13]));
    }
    assert_eq!(sub.mask().bbox(), &bbox);
    for plane in mi.mask().planes().iter().flatten() {
        assert_eq!(
            sub.mask().get(&plane.name).unwrap(),
            mi.mask().get(&plane.name).unwrap().slice(s![3..11, 2..13])
        );
    }
    assert_eq!(sub.data_model(), mi.data_model());
    let (x, y) = ([(x0 + 7) as f64], [(y0 + 6) as f64]);
    let want = mi.sky_projection().unwrap().pixel_to_sky(&x, &y).unwrap();
    let got = sub.sky_projection().unwrap().pixel_to_sky(&x, &y).unwrap();
    assert_eq!(want.0[0].to_bits(), got.0[0].to_bits());
    assert_eq!(want.1[0].to_bits(), got.1[0].to_bits());

    let too_big = Bbox::from_shape([100, 100], [y0, x0]).unwrap();
    assert!(matches!(mi.subset(&too_big), Err(Error::OutOfBounds(_))));
}

#[test]
fn deeply_nested_json_is_an_error() {
    let path = data_dir().join("json/visit_image/visit_image-1.1.0-dp2.json");
    let text = fs::read_to_string(&path).unwrap();
    let levels = 10_000;
    let deep = format!("{}{}", "[".repeat(levels), "]".repeat(levels));
    let body = text.trim_start().strip_prefix('{').unwrap();
    let nested = format!("{{\"ignored\": {deep}, {body}");
    assert!(matches!(
        MaskedImage::from_bytes(nested.as_bytes()),
        Err(Error::Json(_))
    ));
}

/// The dp2 visit-image fixture's text with `edit` applied, read as a masked image.
fn read_edited(edit: impl FnOnce(String) -> String) -> Result<MaskedImage, Error> {
    let path = data_dir().join("json/visit_image/visit_image-1.1.0-dp2.json");
    let text = fs::read_to_string(path).unwrap();
    assert_eq!(text.matches("\"unit\": \"nJy\"").count(), 1);
    assert_eq!(text.matches("\"unit\": \"nJy**2\"").count(), 1);
    MaskedImage::from_bytes(edit(text).as_bytes())
}

/// `text` with the quantity holding `unit_entry` replaced by the bare array inside it.
fn without_unit(text: &str, unit_entry: &str) -> String {
    let unit_at = text.find(unit_entry).unwrap();
    let value_at = text[..unit_at].rfind("\"value\":").unwrap();
    let wrapper_at = text[..value_at].rfind('{').unwrap();
    let wrapper_end = unit_at + text[unit_at..].find('}').unwrap() + 1;
    let array = text[value_at + "\"value\":".len()..unit_at].trim_end();
    let array = array.strip_suffix(',').unwrap();
    format!("{}{}{}", &text[..wrapper_at], array, &text[wrapper_end..])
}

fn invalid_message(result: Result<MaskedImage, Error>) -> String {
    match result {
        Err(Error::Invalid(message)) => message,
        other => panic!("expected Error::Invalid, got {other:?}"),
    }
}

#[test]
fn variance_unit_must_be_the_square_of_the_image_unit() {
    let message = invalid_message(read_edited(|t| {
        t.replace("\"unit\": \"nJy**2\"", "\"unit\": \"Jy**2\"")
    }));
    assert_eq!(
        message,
        "Variance unit (Jy**2) should be the square of the image unit (nJy)."
    );
}

#[test]
fn variance_unit_needs_an_image_unit() {
    let message = invalid_message(read_edited(|t| without_unit(&t, "\"unit\": \"nJy\"")));
    assert_eq!(message, "Image has no units but variance does (nJy**2).");
}

#[test]
fn missing_variance_unit_is_filled_in() {
    let mi = read_edited(|t| without_unit(&t, "\"unit\": \"nJy**2\"")).unwrap();
    assert_eq!(mi.image().unit(), Some("nJy"));
    assert_eq!(mi.variance().unit(), Some("nJy**2"));
}

#[test]
fn equivalent_variance_unit_spellings_read_unchanged() {
    let mi = read_edited(|t| t.replace("\"unit\": \"nJy**2\"", "\"unit\": \"nJy2\"")).unwrap();
    assert_eq!(mi.variance().unit(), Some("nJy2"));
}

/// The masked-image fixture with an ignored top-level entry nesting arrays so that the whole tree is
/// `depth` levels deep, counting the top-level object as the first.
fn with_nesting(depth: usize) -> String {
    let path = data_dir().join("json/masked_image/masked_image-1.0.0.json");
    let text = fs::read_to_string(path).unwrap();
    let body = text.trim_start().strip_prefix('{').unwrap();
    let levels = depth - 1;
    format!(
        "{{\"ignored\": {}{}, {body}",
        "[".repeat(levels),
        "]".repeat(levels)
    )
}

/// Python's JSON parser reads a tree 201 levels deep and refuses 202.
#[test]
fn nesting_limit_is_the_one_python_applies() {
    assert!(MaskedImage::from_bytes(with_nesting(201).as_bytes()).is_ok());
    assert!(matches!(
        MaskedImage::from_bytes(with_nesting(202).as_bytes()),
        Err(Error::Json(_))
    ));
}

#[test]
fn empty_units_are_dimensionless() {
    let mi = read_edited(|t| {
        t.replace("\"unit\": \"nJy\"", "\"unit\": \"\"")
            .replace("\"unit\": \"nJy**2\"", "\"unit\": \"\"")
    })
    .unwrap();
    assert_eq!(mi.image().unit(), Some(""));
    assert_eq!(mi.variance().unit(), Some(""));
}

#[test]
fn missing_variance_unit_beside_an_empty_image_unit_is_empty() {
    let mi = read_edited(|t| {
        without_unit(&t, "\"unit\": \"nJy**2\"").replace("\"unit\": \"nJy\"", "\"unit\": \"\"")
    })
    .unwrap();
    assert_eq!(mi.variance().unit(), Some(""));
}

#[test]
fn inf_and_nan_units_are_accepted_as_names() {
    // astropy refuses these as units; the reader treats them as unit names.
    for name in ["inf", "nan"] {
        let mi = read_edited(|t| {
            t.replace("\"unit\": \"nJy\"", &format!("\"unit\": \"{name}\""))
                .replace("\"unit\": \"nJy**2\"", &format!("\"unit\": \"{name}**2\""))
        })
        .unwrap();
        assert_eq!(mi.image().unit(), Some(name));
        assert_eq!(mi.variance().unit(), Some(format!("{name}**2").as_str()));

        let message = invalid_message(read_edited(|t| {
            t.replace("\"unit\": \"nJy\"", &format!("\"unit\": \"{name}\""))
                .replace("\"unit\": \"nJy**2\"", &format!("\"unit\": \"{name}\""))
        }));
        assert_eq!(
            message,
            format!("Variance unit ({name}) should be the square of the image unit ({name}).")
        );

        let filled = read_edited(|t| {
            without_unit(&t, "\"unit\": \"nJy**2\"")
                .replace("\"unit\": \"nJy\"", &format!("\"unit\": \"{name}\""))
        })
        .unwrap();
        assert_eq!(
            filled.variance().unit(),
            Some(format!("{name}**2").as_str())
        );
    }
}
