//! Unit arithmetic for the variance-unit rules, following AST's unit rules.
//!
//! AST accepts unknown names as new base units, so these helpers are more lenient than
//! astropy about names it does not recognize.
//! Dimensionless units, which AST cannot express, are compared by their scale.

use starlink_ast::frames::{BasicFrame, BasicFrameBuilder, Frame, FrameRef, FrameSearch};
use starlink_ast::mappings::UnitMap;

use crate::error::{Error, Result};

/// The scale of a dimensionless unit: one for the empty unit, or the value of a pure number.
///
/// astropy reads `""` as dimensionless and a number such as `"2"` as dimensionless with that
/// scale; dimensionless squared is dimensionless, and a number squares to its square.
/// AST cannot express these: it normalizes every pure number to the empty unit, and refuses to
/// convert the empty unit to anything, even `"1"`, so they are handled here.
fn dimensionless_scale(unit: &str) -> Option<f64> {
    let unit = unit.trim();
    if unit.is_empty() {
        return Some(1.0);
    }
    unit.parse::<f64>()
        .ok()
        .filter(|scale| scale.is_finite() && *scale > 0.0)
}

/// Whether `ratio` is one as astropy's unit equality sees it, within four units of rounding.
fn is_effectively_unity(ratio: f64) -> bool {
    (1.0 - 4.0 * f64::EPSILON / 2.0..=1.0 + 4.0 * f64::EPSILON).contains(&ratio)
}

/// A one-axis frame whose axis has the unit `unit`, which is not dimensionless.
///
/// `unit_normaliser` is private in starlink-ast, and `norm_unit` returns a string it cannot
/// parse unchanged, so nothing else shows that AST can use the unit.
/// Converting the unit to twice itself fails for a unit AST cannot parse.
fn frame(unit: &str) -> Result<BasicFrame> {
    let build = |unit: &str| -> Result<BasicFrame> {
        let mut frame = BasicFrameBuilder::new(1).build()?;
        frame.set_unit(1, unit)?;
        frame.set_active_unit(true);
        Ok(frame)
    };
    let mut frame = build(unit)?;
    let mut doubled = build(&format!("2*({unit})"))?;
    if frame.convert_to(&mut doubled, &[])?.is_none() {
        return Err(Error::Invalid(format!("Cannot parse the unit '{unit}'.")));
    }
    Ok(frame)
}

/// The text of the square of `unit`: AST's normalized form for a unit with dimensions.
pub(crate) fn squared(unit: &str) -> Result<String> {
    if let Some(scale) = dimensionless_scale(unit) {
        let square = scale * scale;
        return Ok(if unit.trim().is_empty() {
            String::new()
        } else if (1e-5..1e15).contains(&square) {
            square.to_string()
        } else {
            format!("{square:e}")
        });
    }
    frame(unit)?;
    Ok(frame(&format!("({unit})**2"))?.norm_unit(1)?)
}

/// Whether `variance_unit` is exactly the square of `image_unit`: same dimensions and a scale of one.
///
/// AST converts between any two units of the same dimensions, so the conversion must also
/// simplify to a `UnitMap`, which is the case only when it neither scales nor transforms the values.
/// Dimensionless units compare by scale, as astropy does; see [`dimensionless_scale`].
pub(crate) fn is_square_of(variance_unit: &str, image_unit: &str) -> Result<bool> {
    match (
        dimensionless_scale(variance_unit),
        dimensionless_scale(image_unit),
    ) {
        (Some(variance), Some(image)) => {
            return Ok(is_effectively_unity(variance / (image * image)));
        }
        (Some(_), None) => {
            frame(image_unit)?;
            return Ok(false);
        }
        (None, Some(_)) => {
            frame(variance_unit)?;
            return Ok(false);
        }
        (None, None) => {}
    }
    let mut from = frame(variance_unit)?;
    frame(image_unit)?;
    let mut to = frame(&format!("({image_unit})**2"))?;
    let Some(conversion) = from.convert_to(&mut to, &[])? else {
        return Ok(false);
    };
    let mapping = conversion.mapping(FrameRef::Base, FrameRef::Current)?;
    let simplified = mapping.simplify()?;
    Ok((*simplified).as_any().is::<UnitMap>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn squares_are_recognized() {
        for (variance, image) in [
            ("nJy**2", "nJy"),
            ("nJy2", "nJy"),
            ("nJy**2 / electron**2", "nJy / electron"),
            ("1e-18 Jy**2", "nJy"),
        ] {
            assert!(is_square_of(variance, image).unwrap(), "{variance} {image}");
        }
    }

    #[test]
    fn non_squares_are_refused() {
        for (variance, image) in [("Jy**2", "nJy"), ("nJy", "nJy"), ("adu", "electron")] {
            assert!(
                !is_square_of(variance, image).unwrap(),
                "{variance} {image}"
            );
        }
    }

    #[test]
    fn squaring_gives_ast_normalized_text() {
        assert_eq!(squared("nJy").unwrap(), "nJy**2");
        assert_eq!(squared("nJy / electron").unwrap(), "(nJy**2)*electron**-2");
    }

    /// Outcomes measured with astropy, reading units as `tadpl` does and testing
    /// `variance.unit != image.unit**2`.
    #[test]
    fn dimensionless_and_numeric_units_follow_astropy() {
        for (variance, image, equal) in [
            ("", "", true),
            ("1", "", true),
            ("", "1", true),
            ("1", "1", true),
            ("4", "2", true),
            ("2", "4", false),
            ("2", "2", false),
            ("1e-36", "1e-18", true),
            ("1e-18", "1e-36", false),
            ("", "2", false),
            ("4", "", false),
            ("nJy", "", false),
            ("", "nJy", false),
        ] {
            assert_eq!(
                is_square_of(variance, image).unwrap(),
                equal,
                "{variance:?} {image:?}"
            );
        }
    }

    #[test]
    fn squares_of_dimensionless_units() {
        assert_eq!(squared("").unwrap(), "");
        assert_eq!(squared("1").unwrap(), "1");
        let four = squared("2").unwrap();
        assert!(is_square_of(&four, "2").unwrap(), "{four}");
        let tiny = squared("1e-18").unwrap();
        assert!(is_square_of(&tiny, "1e-18").unwrap(), "{tiny}");
    }

    #[test]
    fn unparseable_units_are_named() {
        let Err(Error::Invalid(message)) = squared("(((") else {
            panic!("expected Error::Invalid");
        };
        assert!(message.contains("((("), "{message}");
        assert!(is_square_of("nJy", "(((").is_err());
    }
}
