//! Schema stamp checks that decide whether a tree's masked-image core may be read.

use crate::error::{Error, Result};
use crate::model::{MaskedImageTree, SchemaId, SkyProjectionModel, parse_schema_url};

/// Major version of every schema this crate can read.
const SUPPORTED_MAJOR: u64 = 1;

/// The data model a file declares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataModel {
    /// Schema name of the file's top-level product, such as `visit_image`.
    pub name: String,
    /// Full version string of the product's schema, such as `1.1.0`.
    pub version: String,
    /// Whether the product-level `min_read_version` was checked against this crate.
    pub known: bool,
}

/// Check a node's schema stamp against the schema and reader major version it must have.
///
/// Fails if the node has no schema URL, names a schema other than `expected`,
/// or needs a reader major version above `supported_major`.
/// Product crates call this for their own nodes.
pub fn check_stamp(
    expected: &str,
    schema_url: Option<&str>,
    min_read_version: u64,
    supported_major: u64,
) -> Result<SchemaId> {
    let url =
        schema_url.ok_or_else(|| Error::Invalid(format!("{expected} node has no schema URL")))?;
    let id = parse_schema_url(url)?;
    if id.name != expected {
        return Err(Error::NotAMaskedImage(format!(
            "expected a {expected} node but found {}",
            id.name
        )));
    }
    if min_read_version > supported_major {
        return Err(Error::UnsupportedVersion {
            schema: id.name,
            min_read_version,
            supported: supported_major,
        });
    }
    Ok(id)
}

fn check_transform(schema_url: Option<&str>, min_read_version: u64) -> Result<SchemaId> {
    check_stamp("transform", schema_url, min_read_version, SUPPORTED_MAJOR)
}

fn check_sky_projection(node: &SkyProjectionModel) -> Result<()> {
    check_stamp(
        "sky_projection",
        node.schema_url.as_deref(),
        node.min_read_version,
        SUPPORTED_MAJOR,
    )?;
    let transform = &node.pixel_to_sky;
    check_transform(transform.schema_url.as_deref(), transform.min_read_version)?;
    if let Some(transform) = &node.fits_approximation {
        check_transform(transform.schema_url.as_deref(), transform.min_read_version)?;
    }
    Ok(())
}

fn check_optional_sky_projection(node: Option<&SkyProjectionModel>) -> Result<()> {
    node.map_or(Ok(()), check_sky_projection)
}

/// Check every node of the masked-image core and the product that holds it.
///
/// The image, mask, variance, every sky projection and every transform must
/// have the schema they are used as and a supported major version.
/// Only the `masked_image` product is known here, so its own
/// `min_read_version` is checked too; any other product opens on the node
/// checks alone.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "crate-internal check used by tests")
)]
pub(crate) fn check_core(tree: &dyn MaskedImageTree) -> Result<DataModel> {
    let image = tree.image();
    check_stamp(
        "image",
        image.schema_url.as_deref(),
        image.min_read_version,
        SUPPORTED_MAJOR,
    )?;
    check_optional_sky_projection(image.sky_projection.as_ref())?;
    let variance = tree.variance();
    check_stamp(
        "image",
        variance.schema_url.as_deref(),
        variance.min_read_version,
        SUPPORTED_MAJOR,
    )?;
    check_optional_sky_projection(variance.sky_projection.as_ref())?;
    let mask = tree.mask();
    check_stamp(
        "mask",
        mask.schema_url.as_deref(),
        mask.min_read_version,
        SUPPORTED_MAJOR,
    )?;
    check_optional_sky_projection(mask.sky_projection.as_ref())?;
    check_optional_sky_projection(tree.sky_projection())?;

    let product = parse_schema_url(
        tree.schema_url()
            .ok_or_else(|| Error::Invalid("tree has no schema URL".to_owned()))?,
    )?;
    let known = product.name == "masked_image";
    if known {
        check_stamp(
            "masked_image",
            tree.schema_url(),
            tree.min_read_version(),
            SUPPORTED_MAJOR,
        )?;
    }
    Ok(DataModel {
        name: product.name,
        version: product.version,
        known,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;
    use crate::error::Error;
    use crate::model::{MaskedImageModel, parse_tree};

    const SCHEMAS: &str = "https://images.lsst.io/schemas";

    fn fixture_dir(schema: &str) -> PathBuf {
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/json")).join(schema)
    }

    fn load(schema: &str, file: &str) -> MaskedImageModel {
        let text = fs::read_to_string(fixture_dir(schema).join(file)).unwrap();
        parse_tree(&text).unwrap()
    }

    fn dp2() -> MaskedImageModel {
        load("visit_image", "visit_image-1.1.0-dp2.json")
    }

    #[test]
    fn all_product_fixtures_pass() {
        for schema in [
            "visit_image",
            "difference_image",
            "cell_coadd",
            "masked_image",
        ] {
            for entry in fs::read_dir(fixture_dir(schema)).unwrap() {
                let path = entry.unwrap().path();
                let stem = path.file_stem().unwrap().to_str().unwrap().to_owned();
                let mut parts = stem.splitn(3, '-');
                let name = parts.next().unwrap();
                let version = parts.next().unwrap();
                let text = fs::read_to_string(&path).unwrap();
                let tree: MaskedImageModel = parse_tree(&text).unwrap();
                let model = check_core(&tree).unwrap_or_else(|e| panic!("{stem}: {e}"));
                assert_eq!(
                    model,
                    DataModel {
                        name: name.to_owned(),
                        version: version.to_owned(),
                        known: name == "masked_image",
                    },
                    "{stem}"
                );
            }
        }
    }

    #[test]
    fn too_new_node_is_rejected() {
        let mut tree = dp2();
        tree.mask.min_read_version = 2;
        match check_core(&tree) {
            Err(Error::UnsupportedVersion {
                schema,
                min_read_version: 2,
                supported: 1,
            }) => assert_eq!(schema, "mask"),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn wrong_node_schema_is_not_a_masked_image() {
        let mut tree = dp2();
        tree.image.schema_url = Some(format!("{SCHEMAS}/mask-1.0.0"));
        assert!(matches!(check_core(&tree), Err(Error::NotAMaskedImage(_))));
    }

    #[test]
    fn other_products_open_on_node_checks() {
        let mut tree = dp2();
        tree.min_read_version = 3;
        assert_eq!(
            check_core(&tree).unwrap(),
            DataModel {
                name: "visit_image".to_owned(),
                version: "1.1.0".to_owned(),
                known: false,
            }
        );
        tree.schema_url = Some(format!("{SCHEMAS}/novel_image-3.0.0"));
        let model = check_core(&tree).unwrap();
        assert_eq!(model.name, "novel_image");
        assert!(!model.known);
    }

    #[test]
    fn too_new_masked_image_is_rejected() {
        let mut tree = load("masked_image", "masked_image-1.0.0.json");
        tree.min_read_version = 2;
        match check_core(&tree) {
            Err(Error::UnsupportedVersion { schema, .. }) => assert_eq!(schema, "masked_image"),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn check_stamp_for_product_crates() {
        let url = format!("{SCHEMAS}/visit_image-1.1.0");
        assert!(matches!(
            check_stamp("visit_image", Some(&url), 2, 1),
            Err(Error::UnsupportedVersion { .. })
        ));
        assert_eq!(
            check_stamp("visit_image", Some(&url), 1, 1).unwrap(),
            SchemaId {
                name: "visit_image".to_owned(),
                version: "1.1.0".to_owned(),
                major: 1,
            }
        );
    }
}
