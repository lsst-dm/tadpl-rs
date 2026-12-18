//! Parsing of the JSON fixtures into the serde models.

use std::fs;
use std::path::PathBuf;

use tadpl::model::{
    ArrayData, FrameModel, InlineArray, MappingModel, MaskedImageModel, Nested, Opaque, PixelFrame,
    PointerModel, SkyFrameName, parse_schema_url, parse_tree,
};

fn data_path(relative: &str) -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data")).join(relative)
}

fn read(relative: &str) -> String {
    fs::read_to_string(data_path(relative)).unwrap()
}

#[test]
fn every_product_fixture_parses_its_core() {
    let mut count = 0;
    for product in [
        "visit_image",
        "difference_image",
        "cell_coadd",
        "masked_image",
    ] {
        for entry in fs::read_dir(data_path(&format!("json/{product}"))).unwrap() {
            let path = entry.unwrap().path();
            let model: MaskedImageModel = parse_tree(&fs::read_to_string(&path).unwrap())
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            assert_eq!(model.image.yx0, model.mask.yx0, "{}", path.display());
            assert_eq!(model.image.yx0, model.variance.yx0, "{}", path.display());
            count += 1;
        }
    }
    assert!(count >= 10);
}

#[test]
fn pointer_forms_parse_to_their_variants() {
    let fits: PointerModel =
        parse_tree(r#"{"column": {"name": "JSON", "data": {"a": 1}}, "row": 3}"#).unwrap();
    assert!(matches!(fits, PointerModel::Fits { row: 3, .. }));
    let json: PointerModel = parse_tree(r##"{"$ref": "#/indirect/0"}"##).unwrap();
    assert!(matches!(json, PointerModel::Json { ref reference } if reference == "#/indirect/0"));
    let ndf: PointerModel = parse_tree(r#"{"path": "/MORE/TADPL/PSF"}"#).unwrap();
    assert!(matches!(ndf, PointerModel::Ndf { ref path } if path == "/MORE/TADPL/PSF"));
    assert!(parse_tree::<PointerModel>(r#"{"other": 1}"#).is_err());
}

#[test]
fn opaque_keeps_nan_order_and_integers() {
    let text = r#"{"b": NaN, "a": [1, -2, 2.5, 18446744073709551615, 1.0]}"#;
    let value: Opaque = parse_tree(text).unwrap();
    let Opaque::Object(ref entries) = value else {
        panic!("not an object: {value:?}");
    };
    assert_eq!(entries[0].0, "b");
    assert_eq!(entries[1].0, "a");
    assert!(matches!(entries[0].1, Opaque::Float(f) if f.is_nan()));
    let Opaque::Array(ref items) = entries[1].1 else {
        panic!("not an array");
    };
    assert_eq!(items[0], Opaque::Int(1));
    assert_eq!(items[1], Opaque::Int(-2));
    assert_eq!(items[2], Opaque::Float(2.5));
    assert_eq!(items[3], Opaque::UInt(u64::MAX));
    assert_eq!(items[4], Opaque::Float(1.0));
    // json5 writes an integral float without a fractional part, so it reads
    // back as an integer; everything else is unchanged.
    let written = json5::to_string(&value).unwrap();
    let again: Opaque = parse_tree(&written).unwrap();
    let Opaque::Object(ref again_entries) = again else {
        panic!("not an object: {again:?}");
    };
    let Opaque::Array(ref again_items) = again_entries[1].1 else {
        panic!("not an array");
    };
    assert_eq!(again_entries[0], entries[0]);
    assert_eq!(again_items[..4], items[..4]);
    assert_eq!(again_items[4], Opaque::Int(1));
}

#[test]
fn image_data_variants_are_not_silently_empty() {
    let visit: MaskedImageModel =
        parse_tree(&read("json/visit_image/visit_image-1.1.0-dp2.json")).unwrap();
    assert!(matches!(
        visit.image.data,
        ArrayData::InlineQuantity { ref unit, .. } if unit == "nJy"
    ));
    let plain: MaskedImageModel =
        parse_tree(&read("json/masked_image/masked_image-1.0.0.json")).unwrap();
    assert!(matches!(plain.image.data, ArrayData::Inline(_)));
}

#[test]
fn frames_parse_to_expected_variants() {
    let visit: MaskedImageModel =
        parse_tree(&read("json/visit_image/visit_image-1.1.0-dp2.json")).unwrap();
    let frames = &visit.sky_projection.as_ref().unwrap().pixel_to_sky.frames;
    assert_eq!(frames.len(), 2);
    assert!(matches!(
        frames[0],
        FrameModel::Pixel(PixelFrame::Detector { detector: 118, .. })
    ));
    assert_eq!(frames[1], FrameModel::Sky(SkyFrameName::Icrs));

    let coadd: MaskedImageModel =
        parse_tree(&read("json/cell_coadd/cell_coadd-1.0.0-canonical.json")).unwrap();
    let transform = &coadd.sky_projection.as_ref().unwrap().pixel_to_sky;
    assert!(matches!(
        transform.frames[0],
        FrameModel::Pixel(PixelFrame::Tract { ref skymap, tract: 9813, .. }) if skymap == "lsst_cells_v2"
    ));
    assert!(matches!(
        transform.mappings[0],
        MappingModel::Ast(ref a) if a.ast.starts_with(" Begin FrameSet")
    ));
}

#[test]
fn mask_planes_match_reference() {
    let model: MaskedImageModel =
        parse_tree(&read("json/visit_image/visit_image-1.1.0-dp2.json")).unwrap();
    let reference: Opaque = parse_tree(&read("reference/visit_image-1.1.0-dp2.json")).unwrap();
    let get = |value: &Opaque, key: &str| -> Opaque {
        let Opaque::Object(entries) = value else {
            panic!("not an object");
        };
        entries.iter().find(|(k, _)| k == key).unwrap().1.clone()
    };
    let Opaque::Array(planes) = get(&get(&reference, "mask"), "planes") else {
        panic!("planes is not an array");
    };
    let expected: Vec<Option<String>> = planes
        .iter()
        .map(|p| match get(p, "name") {
            Opaque::String(s) => Some(s),
            _ => None,
        })
        .collect();
    let actual: Vec<Option<String>> = model
        .mask
        .planes
        .iter()
        .map(|p| p.as_ref().map(|p| p.name.clone()))
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn schema_url_parsing() {
    let id = parse_schema_url("https://images.lsst.io/schemas/sky_projection-1.0.0").unwrap();
    assert_eq!(
        (id.name.as_str(), id.version.as_str(), id.major),
        ("sky_projection", "1.0.0", 1)
    );
    assert!(parse_schema_url("https://example/nodash").is_err());
    for url in [
        "https://images.lsst.io/schemas/-1.0.0",
        "https://images.lsst.io/schemas/image-",
    ] {
        match parse_schema_url(url) {
            Err(tadpl::Error::Invalid(message)) => assert_eq!(
                message,
                format!("Cannot parse schema name/version from URL '{url}'.")
            ),
            other => panic!("{url}: {other:?}"),
        }
    }
}

#[test]
fn unknown_frame_type_is_an_error() {
    assert!(parse_tree::<FrameModel>(r#"{"frame_type": "MYSTERY"}"#).is_err());
}

#[test]
fn nan_tokens_parse() {
    let a: InlineArray = parse_tree(r#"{"data": [[NaN, 1.0]], "datatype": "float32"}"#).unwrap();
    let Nested::List(ref rows) = a.data[0] else {
        panic!("expected a row");
    };
    assert!(matches!(rows[0], Nested::Num(x) if x.is_nan()));
}
