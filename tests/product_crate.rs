//! A product crate wraps `MaskedImage` through the public API alone.

use std::fs;

use serde::Deserialize;
use tadpl::model::{ImageModel, MaskModel, SkyProjectionModel};
use tadpl::{MaskedImage, MaskedImageTree, check_stamp, open_archive};

fn one() -> u64 {
    1
}

/// Stand-in for a product crate's tree model: the core fields, as Python's does, plus its own.
#[derive(Deserialize)]
struct VisitImageModel {
    schema_url: Option<String>,
    #[serde(default = "one")]
    min_read_version: u64,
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
    fn min_read_version(&self) -> u64 {
        self.min_read_version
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
        assert_eq!(wrapped.image.array, direct.image.array, "{path}");
        assert_eq!(wrapped.mask.array(), direct.mask.array(), "{path}");
    }
}
