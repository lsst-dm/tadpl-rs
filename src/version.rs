//! Schema stamp checks that decide whether a tree's masked-image core may be read.

use crate::error::{Error, Result};
use crate::model::{
    ImageModel, MaskedImageTree, SchemaId, SkyProjectionModel, TransformModel, parse_schema_url,
};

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
/// Fails if the node has no `schema_version`, as Python refuses an unstamped tree it reads
/// from an archive, if it has no schema URL or one naming a schema other than `expected`,
/// or if it needs a reader major version above `supported_major`.
/// Product crates call this for their own nodes.
pub fn check_stamp(
    expected: &str,
    schema_url: Option<&str>,
    schema_version: Option<&str>,
    min_read_version: u64,
    supported_major: u64,
) -> Result<SchemaId> {
    let id = check_stamped(expected, schema_url, schema_version)?;
    check_min_read_version(&id.name, min_read_version, supported_major)?;
    Ok(id)
}

/// Check what Python checks before reading a node's fields: the `schema_version` stamp,
/// and here also that the schema URL names `expected`.
fn check_stamped(
    expected: &str,
    schema_url: Option<&str>,
    schema_version: Option<&str>,
) -> Result<SchemaId> {
    require_schema_version(expected, schema_version)?;
    let url =
        schema_url.ok_or_else(|| Error::Invalid(format!("{expected} node has no schema URL")))?;
    let id = parse_schema_url(url)?;
    if id.name != expected {
        return Err(Error::NotAMaskedImage(format!(
            "expected a {expected} node but found {}",
            id.name
        )));
    }
    Ok(id)
}

/// Refuse a tree without `schema_version`, with the message of Python's
/// `ArchiveTree._migrate_from_older_major`.
fn require_schema_version(name: &str, schema_version: Option<&str>) -> Result<()> {
    if schema_version.is_none() {
        return Err(Error::Invalid(format!(
            "{name}: archive tree has no schema_version; unstamped archive data is not supported."
        )));
    }
    Ok(())
}

/// Refuse a tree that needs a reader major version above `supported`.
fn check_min_read_version(name: &str, min_read_version: u64, supported: u64) -> Result<()> {
    if min_read_version > supported {
        return Err(Error::UnsupportedVersion {
            schema: name.to_owned(),
            min_read_version,
            supported,
        });
    }
    Ok(())
}

/// Check a transform node, which nests no other node.
fn check_transform(node: &TransformModel) -> Result<()> {
    check_stamp(
        "transform",
        node.schema_url.as_deref(),
        node.schema_version.as_deref(),
        node.min_read_version,
        SUPPORTED_MAJOR,
    )?;
    Ok(())
}

/// Check a sky projection node and its transforms, in Python's validation order.
fn check_sky_projection(node: &SkyProjectionModel) -> Result<()> {
    let id = check_stamped(
        "sky_projection",
        node.schema_url.as_deref(),
        node.schema_version.as_deref(),
    )?;
    check_transform(&node.pixel_to_sky)?;
    if let Some(transform) = &node.fits_approximation {
        check_transform(transform)?;
    }
    check_min_read_version(&id.name, node.min_read_version, SUPPORTED_MAJOR)
}

fn check_optional_sky_projection(node: Option<&SkyProjectionModel>) -> Result<()> {
    node.map_or(Ok(()), check_sky_projection)
}

/// Check an image or mask node and the sky projection it may nest, in Python's validation order.
fn check_plane(
    expected: &str,
    schema_url: Option<&str>,
    schema_version: Option<&str>,
    min_read_version: u64,
    sky_projection: Option<&SkyProjectionModel>,
) -> Result<()> {
    let id = check_stamped(expected, schema_url, schema_version)?;
    check_optional_sky_projection(sky_projection)?;
    check_min_read_version(&id.name, min_read_version, SUPPORTED_MAJOR)
}

fn check_image(node: &ImageModel) -> Result<()> {
    check_plane(
        "image",
        node.schema_url.as_deref(),
        node.schema_version.as_deref(),
        node.min_read_version,
        node.sky_projection.as_ref(),
    )
}

/// Check every node of the masked-image core and the product that holds it.
///
/// The checks run in the order Python validates the tree: the product's `schema_version`
/// first, then the image, mask, variance and sky projection nodes, each with its nested
/// nodes before its own `min_read_version`, and the product's `min_read_version` last.
/// Every node must carry a `schema_version`, have the schema it is used as and need a
/// supported reader major version.
/// Only the `masked_image` product is known here, so only its own `min_read_version` is
/// checked; any other product opens on the other checks alone.
pub(crate) fn check_core(tree: &dyn MaskedImageTree) -> Result<DataModel> {
    let product = parse_schema_url(
        tree.schema_url()
            .ok_or_else(|| Error::Invalid("tree has no schema URL".to_owned()))?,
    )?;
    require_schema_version(&product.name, tree.schema_version())?;
    check_image(tree.image())?;
    let mask = tree.mask();
    check_plane(
        "mask",
        mask.schema_url.as_deref(),
        mask.schema_version.as_deref(),
        mask.min_read_version,
        mask.sky_projection.as_ref(),
    )?;
    check_image(tree.variance())?;
    check_optional_sky_projection(tree.sky_projection())?;
    let known = product.name == "masked_image";
    if known {
        check_min_read_version(&product.name, tree.min_read_version(), SUPPORTED_MAJOR)?;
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

    /// A node's `schema_url`, `schema_version` and `min_read_version`.
    type Stamp<'a> = (&'a mut Option<String>, &'a mut Option<String>, &'a mut u64);

    /// A way to edit the stamp of one node of a tree.
    type NodeEdit = fn(&mut MaskedImageModel, &dyn Fn(Stamp<'_>));

    /// Each node of a product tree, with the schema it is checked as, and a way to reach it.
    ///
    /// Nodes the dp2 tree lacks are added as copies of the top-level sky projection or of
    /// its `pixel_to_sky` transform before being edited.
    fn nodes() -> Vec<(&'static str, &'static str, NodeEdit)> {
        fn projection(tree: &mut MaskedImageModel) -> &mut SkyProjectionModel {
            tree.sky_projection.as_mut().unwrap()
        }
        vec![
            ("product", "visit_image", |t, f| {
                f((
                    &mut t.schema_url,
                    &mut t.schema_version,
                    &mut t.min_read_version,
                ))
            }),
            ("image", "image", |t, f| {
                let n = &mut t.image;
                f((
                    &mut n.schema_url,
                    &mut n.schema_version,
                    &mut n.min_read_version,
                ))
            }),
            ("mask", "mask", |t, f| {
                let n = &mut t.mask;
                f((
                    &mut n.schema_url,
                    &mut n.schema_version,
                    &mut n.min_read_version,
                ))
            }),
            ("variance", "image", |t, f| {
                let n = &mut t.variance;
                f((
                    &mut n.schema_url,
                    &mut n.schema_version,
                    &mut n.min_read_version,
                ))
            }),
            ("sky_projection", "sky_projection", |t, f| {
                let n = projection(t);
                f((
                    &mut n.schema_url,
                    &mut n.schema_version,
                    &mut n.min_read_version,
                ))
            }),
            ("pixel_to_sky", "transform", |t, f| {
                let n = &mut projection(t).pixel_to_sky;
                f((
                    &mut n.schema_url,
                    &mut n.schema_version,
                    &mut n.min_read_version,
                ))
            }),
            ("fits_approximation", "transform", |t, f| {
                let p = projection(t);
                let mut n = p.pixel_to_sky.clone();
                f((
                    &mut n.schema_url,
                    &mut n.schema_version,
                    &mut n.min_read_version,
                ));
                p.fits_approximation = Some(n);
            }),
            ("image.sky_projection", "sky_projection", |t, f| {
                let mut n = projection(t).clone();
                f((
                    &mut n.schema_url,
                    &mut n.schema_version,
                    &mut n.min_read_version,
                ));
                t.image.sky_projection = Some(n);
            }),
            ("mask.sky_projection", "sky_projection", |t, f| {
                let mut n = projection(t).clone();
                f((
                    &mut n.schema_url,
                    &mut n.schema_version,
                    &mut n.min_read_version,
                ));
                t.mask.sky_projection = Some(n);
            }),
            ("variance.sky_projection", "sky_projection", |t, f| {
                let mut n = projection(t).clone();
                f((
                    &mut n.schema_url,
                    &mut n.schema_version,
                    &mut n.min_read_version,
                ));
                t.variance.sky_projection = Some(n);
            }),
        ]
    }

    #[test]
    fn unstamped_nodes_are_refused() {
        for (node, schema, edit) in nodes() {
            let mut tree = dp2();
            edit(&mut tree, &|(_, version, _)| *version = None);
            match check_core(&tree) {
                Err(Error::Invalid(message)) => assert_eq!(
                    message,
                    format!(
                        "{schema}: archive tree has no schema_version; \
                         unstamped archive data is not supported."
                    ),
                    "{node}"
                ),
                other => panic!("{node}: {other:?}"),
            }
        }
    }

    #[test]
    fn nodes_without_a_schema_url_are_refused() {
        for (node, schema, edit) in nodes() {
            let mut tree = dp2();
            edit(&mut tree, &|(url, _, _)| *url = None);
            let expected = if node == "product" {
                "tree has no schema URL".to_owned()
            } else {
                format!("{schema} node has no schema URL")
            };
            match check_core(&tree) {
                Err(Error::Invalid(message)) => assert_eq!(message, expected, "{node}"),
                other => panic!("{node}: {other:?}"),
            }
        }
    }

    #[test]
    fn every_node_needing_a_newer_reader_is_refused() {
        for (node, schema, edit) in nodes() {
            // Only the masked_image product's own min_read_version is known here.
            let (mut tree, schema) = if node == "product" {
                (
                    load("masked_image", "masked_image-1.0.0.json"),
                    "masked_image",
                )
            } else {
                (dp2(), schema)
            };
            edit(&mut tree, &|(_, _, min_read_version)| *min_read_version = 2);
            match check_core(&tree) {
                Err(Error::UnsupportedVersion {
                    schema: refused,
                    min_read_version: 2,
                    supported: 1,
                }) => assert_eq!(refused, schema, "{node}"),
                other => panic!("{node}: {other:?}"),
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
            check_stamp("visit_image", Some(&url), Some("1.1.0"), 2, 1),
            Err(Error::UnsupportedVersion { .. })
        ));
        assert_eq!(
            check_stamp("visit_image", Some(&url), Some("1.1.0"), 1, 1).unwrap(),
            SchemaId {
                name: "visit_image".to_owned(),
                version: "1.1.0".to_owned(),
                major: 1,
            }
        );
    }
}
