//! Unit arithmetic for the variance-unit rules, following AST's unit rules.
//!
//! AST accepts unknown names as new base units, so these helpers are more lenient than
//! astropy about names it does not recognize.
//! Dimensionless units, which AST cannot express, are compared by their scale.

use starlink_ast::frames::{BasicFrame, BasicFrameBuilder, Frame, FrameRef, FrameSearch};
use starlink_ast::mappings::UnitMap;

use crate::error::{Error, Result};

/// The scale of a dimensionless unit, if `unit` is one: one for the empty unit, or the value of
/// a pure number.
///
/// astropy reads `""` as dimensionless and a number such as `"2"` as dimensionless with that
/// scale; dimensionless squared is dimensionless, and a number squares to its square.
/// AST cannot express these: it normalizes every pure number to the empty unit, and refuses to
/// convert the empty unit to anything, even `"1"`, so they are handled here.
///
/// The number is in the form the Python writer emits (`str(float)`-style or `%g`-style decimal
/// text), possibly signed, with surrounding blanks.
/// The scale may be negative or infinite, as in astropy; a scale of zero, which includes a
/// number that underflows, is an error, as astropy's `sanitize_scale` makes it
/// (`UnitScaleError`: "cannot create a unit with a scale of 0").
/// astropy also reads numbers written only on input, such as `10**2`, `10^2`, `10-2` and
/// `1.5x10+3`; those are refused here with an error naming the string.
/// `inf` and `nan` are not numbers to astropy, which refuses them as units; they are left to AST,
/// which accepts them as unit names, as it does any unknown name.
fn dimensionless_scale(unit: &str) -> Result<Option<f64>> {
    let unit = unit.trim();
    if unit.is_empty() {
        return Ok(Some(1.0));
    }
    let number_like = unit.starts_with(|c: char| c.is_ascii_digit() || "+-.".contains(c))
        && unit
            .chars()
            .all(|c| c.is_ascii_digit() || "+-.eE*^xX".contains(c));
    if !number_like {
        return Ok(None);
    }
    match unit.parse::<f64>() {
        Ok(0.0) => Err(Error::Invalid(format!(
            "The unit '{unit}' has a scale of zero."
        ))),
        Ok(scale) if !scale.is_nan() => Ok(Some(scale)),
        _ => Err(Error::Invalid(format!(
            "The unit '{unit}' is a number in a notation this reader does not support."
        ))),
    }
}

/// The square of a dimensionless scale, which astropy computes as a float power.
///
/// The power raises `OverflowError` for a finite scale whose square overflows, and the
/// result must not underflow to zero (`UnitScaleError`).
fn squared_scale(scale: f64) -> Result<f64> {
    let square = scale * scale;
    if (scale.is_finite() && square.is_infinite()) || square == 0.0 {
        return Err(Error::Invalid(format!(
            "The square of the unit scale {scale:e} is out of range."
        )));
    }
    Ok(square)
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
    if let Some(scale) = dimensionless_scale(unit)? {
        let square = squared_scale(scale)?;
        return Ok(if unit.trim().is_empty() {
            String::new()
        } else if square.is_infinite() {
            // Written as a number that overflows to infinity when read back.
            "1e400".to_string()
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
        dimensionless_scale(variance_unit)?,
        dimensionless_scale(image_unit)?,
    ) {
        (Some(variance), Some(image)) => {
            return Ok(is_effectively_unity(variance / squared_scale(image)?));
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

    /// Outcomes measured with astropy: the scale may be negative or overflow to infinity,
    /// and a scale that is zero, or becomes zero or infinite when squared, is an error.
    #[test]
    fn scale_edge_cases_follow_astropy() {
        for (variance, image, equal) in [
            ("4", "-2", true),
            ("-4", "-2", false),
            ("-2", "4", false),
            ("4", " 2 ", true),
            ("1e400", "1e400", false),
            ("1e400", "2", false),
            ("1e200", "1e400", false),
            ("1e-320", "1e-160", true),
        ] {
            assert_eq!(
                is_square_of(variance, image).unwrap(),
                equal,
                "{variance:?} {image:?}"
            );
        }
        for (variance, image) in [
            ("1e400", "1e200"),
            ("1e-320", "1e-200"),
            ("1e-200", "1e-400"),
            ("0", "0"),
            ("-0", "2"),
        ] {
            assert!(
                matches!(is_square_of(variance, image), Err(Error::Invalid(_))),
                "{variance:?} {image:?}"
            );
        }
    }

    /// Notations astropy reads only on input are refused with a message naming the string.
    #[test]
    fn input_only_number_notations_are_refused() {
        for unit in ["10**2", "10^2", "10-2", "1.5x10+3", "2*3"] {
            let Err(Error::Invalid(message)) = squared(unit) else {
                panic!("{unit}: expected Error::Invalid");
            };
            assert!(message.contains(unit), "{message}");
            assert!(message.contains("notation"), "{message}");
            assert!(is_square_of(unit, "2").is_err());
            assert!(is_square_of("4", unit).is_err());
        }
    }

    /// astropy refuses `inf` and `nan` as units.
    /// Here they are accepted as unit names, whatever their case, and compared like any other
    /// name; AST's `NormUnit` of a bare `inf` is empty, but the square of one is `inf**2`.
    #[test]
    fn inf_and_nan_are_accepted_as_unit_names() {
        for name in ["inf", "nan", "INF", "infinity"] {
            let square = format!("{name}**2");
            assert_eq!(squared(name).unwrap(), square);
            assert!(is_square_of(&square, name).unwrap(), "{name}");
            assert!(!is_square_of(name, name).unwrap(), "{name}");
            assert!(!is_square_of(&square, "nJy").unwrap(), "{name}");
        }
        assert!(!is_square_of("inf", "nan").unwrap());
        // A sign makes it a number beside a name, which AST cannot parse here.
        assert!(squared("-inf").is_err());
    }

    #[test]
    fn numbers_beside_names_go_through_ast() {
        assert!(is_square_of("4 nJy**2", "2 nJy").unwrap());
        assert!(!is_square_of("2 nJy**2", "2 nJy").unwrap());
        // AST refuses a negative constant beside a name; astropy reads it.
        assert!(matches!(
            is_square_of("2 nJy", "-2 nJy"),
            Err(Error::Ast(_))
        ));
    }

    /// astropy reads each text as the scale of the squared unit, which it renders to
    /// six digits when writing, so the text here is the exact value instead.
    #[test]
    fn squared_scales_are_written_exactly() {
        assert_eq!(squared("0.1").unwrap(), "0.010000000000000002");
        assert_eq!(squared("-2").unwrap(), "4");
        assert_eq!(squared("1e8").unwrap(), "1e16");
        assert_eq!(squared("1e-18").unwrap(), "1.0000000000000001e-36");
        assert!(squared("1e200").is_err());
        assert!(squared("1e-200").is_err());
        assert!(is_square_of(&squared("1e400").unwrap(), "1e400").is_ok());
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
