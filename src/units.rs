//! Unit arithmetic for the variance-unit rules, following AST's unit rules.
//!
//! AST accepts unknown names as new base units, so these helpers are more lenient than
//! astropy about names it does not recognize.

use starlink_ast::frames::{BasicFrame, BasicFrameBuilder, Frame, FrameRef, FrameSearch};
use starlink_ast::mappings::UnitMap;

use crate::error::{Error, Result};

/// A one-axis frame whose axis has the unit `unit`.
///
/// AST keeps a unit string it cannot parse as it is, and only a conversion shows that it
/// cannot use it, so the unit is checked by converting it to twice itself.
fn frame(unit: &str) -> Result<BasicFrame> {
    let build = |unit: &str| -> Result<BasicFrame> {
        let mut frame = BasicFrameBuilder::new(1).build()?;
        frame.set_unit(1, unit)?;
        frame.set_active_unit(true);
        Ok(frame)
    };
    let invalid = || Error::Invalid(format!("Cannot parse the unit '{unit}'."));
    let mut frame = build(unit)?;
    let mut doubled = build(&format!("2*({unit})"))?;
    if frame.convert_to(&mut doubled, &[])?.is_none() {
        return Err(invalid());
    }
    Ok(frame)
}

/// The text AST gives the square of `unit`.
pub(crate) fn squared(unit: &str) -> Result<String> {
    frame(unit)?;
    Ok(frame(&format!("({unit})**2"))?.norm_unit(1)?)
}

/// Whether `variance_unit` is exactly the square of `image_unit`: same dimensions and a scale of one.
///
/// AST converts between any two units of the same dimensions, so the conversion must also
/// simplify to a `UnitMap`, which is the case only when it neither scales nor transforms the values.
pub(crate) fn is_square_of(variance_unit: &str, image_unit: &str) -> Result<bool> {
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

    #[test]
    fn unparseable_units_are_named() {
        let Err(Error::Invalid(message)) = squared("(((") else {
            panic!("expected Error::Invalid");
        };
        assert!(message.contains("((("), "{message}");
        assert!(is_square_of("nJy", "(((").is_err());
    }
}
