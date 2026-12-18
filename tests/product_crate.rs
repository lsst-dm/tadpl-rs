//! A product crate wraps `MaskedImage` through the public API alone.

use std::fs;

use serde::Deserialize;
use tadpl::model::{ImageModel, MaskModel, Opaque, SkyProjectionModel};
use tadpl::{
    DataModel, Image, Mask, MaskedImage, MaskedImageTree, SkyProjection, check_stamp, open_archive,
};

fn one() -> u64 {
    1
}

/// Stand-in for a product crate's tree model: the core fields, as Python's does, plus its own.
#[derive(Deserialize)]
struct VisitImageModel {
    schema_url: Option<String>,
    schema_version: Option<String>,
    #[serde(default = "one")]
    min_read_version: u64,
    metadata: Option<Opaque>,
    butler_info: Option<Opaque>,
    image: ImageModel,
    mask: MaskModel,
    variance: ImageModel,
    sky_projection: SkyProjectionModel,
    band: String,
}

impl MaskedImageTree for VisitImageModel {
    fn schema_url(&self) -> Option<&str> {
        self.schema_url.as_deref()
    }
    fn schema_version(&self) -> Option<&str> {
        self.schema_version.as_deref()
    }
    fn min_read_version(&self) -> u64 {
        self.min_read_version
    }
    fn metadata(&self) -> Option<&Opaque> {
        self.metadata.as_ref()
    }
    fn butler_info(&self) -> Option<&Opaque> {
        self.butler_info.as_ref()
    }
    fn image(&self) -> &ImageModel {
        &self.image
    }
    fn mask(&self) -> &MaskModel {
        &self.mask
    }
    fn variance(&self) -> &ImageModel {
        &self.variance
    }
    fn sky_projection(&self) -> Option<&SkyProjectionModel> {
        Some(&self.sky_projection)
    }
}

struct VisitImage {
    masked_image: MaskedImage,
    band: String,
}

impl AsRef<MaskedImage> for VisitImage {
    fn as_ref(&self) -> &MaskedImage {
        &self.masked_image
    }
}

fn open_visit_image(bytes: &[u8]) -> tadpl::Result<VisitImage> {
    let archive = open_archive(bytes)?;
    let model = archive.tree()?.parse::<VisitImageModel>()?;
    check_stamp(
        "visit_image",
        model.schema_url.as_deref(),
        model.schema_version.as_deref(),
        model.min_read_version,
        1,
    )?;
    Ok(VisitImage {
        masked_image: MaskedImage::from_model(&model, &*archive)?,
        band: model.band,
    })
}

#[test]
fn product_crate_can_wrap_masked_image() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data");
    for path in [
        "fits/visit_image-1.1.0-dp2.fits",
        "json/visit_image/visit_image-1.1.0-dp2.json",
    ] {
        let bytes = fs::read(format!("{dir}/{path}")).unwrap();
        let visit = open_visit_image(&bytes).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert_eq!(visit.band, "i", "{path}");
        let direct = MaskedImage::from_bytes(&bytes).unwrap();
        let wrapped: &MaskedImage = visit.as_ref();
        assert_eq!(wrapped.image().array(), direct.image().array(), "{path}");
        assert_eq!(wrapped.mask().array(), direct.mask().array(), "{path}");
    }
}

#[test]
fn product_crate_can_assemble_masked_image_from_planes() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/fits/visit_image-1.1.0-dp2.fits"
    );
    let bytes = fs::read(path).unwrap();
    let archive = open_archive(&bytes).unwrap();
    let model = archive.tree().unwrap().parse::<VisitImageModel>().unwrap();
    let image = Image::from_model(&model.image, &*archive).unwrap();
    let mask = Mask::from_model(&model.mask, &*archive).unwrap();
    let variance = Image::from_model(&model.variance, &*archive).unwrap();
    let projection = SkyProjection::from_model(&model.sky_projection, &*archive).unwrap();
    let data_model = DataModel {
        name: "visit_image".into(),
        version: "1.1.0".into(),
        known: false,
    };
    let assembled = MaskedImage::new(
        image.clone(),
        mask.clone(),
        variance.clone(),
        Some(projection),
        model.metadata.clone(),
        data_model.clone(),
    )
    .unwrap();
    let direct = MaskedImage::from_bytes(&bytes).unwrap();
    assert_eq!(assembled.image().array(), direct.image().array());
    assert_eq!(assembled.mask().array(), direct.mask().array());
    assert_eq!(assembled.data_model(), direct.data_model());
    assert_eq!(assembled.metadata(), direct.metadata());
    assert!(direct.metadata().is_some());
    let corner = tadpl::Bbox::from_shape([2, 2], [0, 0]).unwrap();
    assert!(
        MaskedImage::new(
            image,
            mask.subset(&corner).unwrap(),
            variance,
            None,
            None,
            data_model
        )
        .is_err()
    );
}
