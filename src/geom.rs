//! Pixel-grid geometry.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// Half-open integer range `[start, stop)` with positive size.
///
/// Construction and deserialization refuse an empty or inverted range, as Python's `Interval` does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "IntervalFields")]
pub struct Interval {
    start: i64,
    stop: i64,
}

/// The serialized fields of an [`Interval`], before the size check.
#[derive(Deserialize)]
struct IntervalFields {
    start: i64,
    stop: i64,
}

impl TryFrom<IntervalFields> for Interval {
    type Error = Error;

    fn try_from(fields: IntervalFields) -> Result<Interval> {
        Interval::new(fields.start, fields.stop)
    }
}

impl Interval {
    /// The interval `[start, stop)`.
    ///
    /// Fails with [`Error::Invalid`] unless `stop > start`.
    pub fn new(start: i64, stop: i64) -> Result<Interval> {
        if stop > start {
            Ok(Interval { start, stop })
        } else {
            Err(Error::Invalid(format!(
                "Interval must have positive size; got [{start}, {stop})"
            )))
        }
    }

    /// The interval of `size` indices starting at `start`.
    ///
    /// Fails with [`Error::Invalid`] if `size` is zero or the interval does not fit in `i64`.
    pub fn from_size(size: usize, start: i64) -> Result<Interval> {
        let stop = i64::try_from(size)
            .ok()
            .and_then(|n| start.checked_add(n))
            .ok_or_else(|| Error::Invalid("array extent overflows the pixel grid".into()))?;
        Interval::new(start, stop)
    }

    /// First included index.
    pub fn start(&self) -> i64 {
        self.start
    }

    /// One past the last included index.
    pub fn stop(&self) -> i64 {
        self.stop
    }

    /// Number of indices in the interval, which is always positive.
    pub fn size(&self) -> u64 {
        self.stop.abs_diff(self.start)
    }

    /// Whether `other` lies entirely within this interval.
    pub fn contains(&self, other: &Interval) -> bool {
        self.start <= other.start && self.stop >= other.stop
    }

    /// The index range of this interval within a container whose items correspond to `other`.
    ///
    /// Fails with [`Error::OutOfBounds`] unless `other` contains this interval
    /// and the range fits in `usize`.
    pub fn slice_within(&self, other: &Interval) -> Result<std::ops::Range<usize>> {
        let out_of_bounds = || {
            Error::OutOfBounds(format!(
                "interval [{}, {}) is not within [{}, {})",
                self.start, self.stop, other.start, other.stop
            ))
        };
        if !other.contains(self) {
            return Err(out_of_bounds());
        }
        let offset = |v: i64| {
            v.checked_sub(other.start)
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(out_of_bounds)
        };
        Ok(offset(self.start)?..offset(self.stop)?)
    }
}

impl fmt::Display for Interval {
    /// Formats as `start:stop`, as Python's `Interval.__str__` does.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.start, self.stop)
    }
}

/// Pixel bounding box, ordered `(y, x)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Bbox {
    y: Interval,
    x: Interval,
}

impl Bbox {
    /// The box spanning `y` rows and `x` columns.
    pub fn new(y: Interval, x: Interval) -> Bbox {
        Bbox { y, x }
    }

    /// Box with the given `(ny, nx)` shape whose first pixel is at `yx0`.
    ///
    /// Fails with [`Error::Invalid`] if either size is zero or the box does not fit in `i64`.
    pub fn from_shape(shape: [usize; 2], yx0: [i64; 2]) -> Result<Bbox> {
        Ok(Bbox {
            y: Interval::from_size(shape[0], yx0[0])?,
            x: Interval::from_size(shape[1], yx0[1])?,
        })
    }

    /// Range along the y (row) axis.
    pub fn y(&self) -> Interval {
        self.y
    }

    /// Range along the x (column) axis.
    pub fn x(&self) -> Interval {
        self.x
    }

    /// Shape as `(ny, nx)`.
    pub fn shape(&self) -> [u64; 2] {
        [self.y.size(), self.x.size()]
    }

    /// Whether `other` lies entirely within this box.
    pub fn contains(&self, other: &Bbox) -> bool {
        self.y.contains(&other.y) && self.x.contains(&other.x)
    }

    /// The `[y, x]` index ranges of this box within a container whose items correspond to `other`.
    ///
    /// Fails with [`Error::OutOfBounds`] unless `other` contains this box.
    pub fn slice_within(&self, other: &Bbox) -> Result<[std::ops::Range<usize>; 2]> {
        Ok([
            self.y.slice_within(&other.y)?,
            self.x.slice_within(&other.x)?,
        ])
    }

    /// Origin as `(y0, x0)`.
    pub fn start(&self) -> [i64; 2] {
        [self.y.start, self.x.start]
    }
}

impl fmt::Display for Bbox {
    /// Formats as `[y=start:stop, x=start:stop]`, as Python's `Box.__str__` does.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[y={}, x={}]", self.y, self.x)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::parse_tree;

    #[test]
    fn bbox_json_round_trip_and_shape() {
        let text = r#"{"y":{"start":48,"stop":60},"x":{"start":36,"stop":52}}"#;
        let b: Bbox = parse_tree(text).unwrap();
        assert_eq!(b.shape(), [12, 16]);
        assert_eq!(b.start(), [48, 36]);
        assert_eq!(Bbox::from_shape([12, 16], [48, 36]).unwrap(), b);
        let written = json5::to_string(&b).unwrap();
        assert_eq!(parse_tree::<Bbox>(&written).unwrap(), b, "{written}");
        assert_eq!(b.to_string(), "[y=48:60, x=36:52]");
    }

    fn iv(start: i64, stop: i64) -> Interval {
        Interval::new(start, stop).unwrap()
    }

    fn shaped(shape: [usize; 2], yx0: [i64; 2]) -> Bbox {
        Bbox::from_shape(shape, yx0).unwrap()
    }

    #[test]
    fn interval_needs_positive_size() {
        for (start, stop) in [(52, 52), (5, 3), (i64::MAX, i64::MIN)] {
            match Interval::new(start, stop) {
                Err(Error::Invalid(message)) => assert_eq!(
                    message,
                    format!("Interval must have positive size; got [{start}, {stop})")
                ),
                other => panic!("[{start}, {stop}): {other:?}"),
            }
        }
        assert_eq!(iv(i64::MIN, i64::MAX).size(), u64::MAX);
        assert!(matches!(Interval::from_size(0, 3), Err(Error::Invalid(_))));
        assert!(matches!(
            Interval::from_size(2, i64::MAX),
            Err(Error::Invalid(_))
        ));
        assert_eq!(Interval::from_size(4, -2).unwrap(), iv(-2, 2));
    }

    #[test]
    fn from_shape_refuses_zero_size_and_overflow() {
        for (shape, yx0) in [([0, 4], [0, 0]), ([4, 0], [0, 0]), ([2, 2], [i64::MAX, 0])] {
            assert!(
                matches!(Bbox::from_shape(shape, yx0), Err(Error::Invalid(_))),
                "{shape:?} at {yx0:?}"
            );
        }
    }

    #[test]
    fn interval_slice_within_offsets_by_origin() {
        assert_eq!(iv(50, 60).slice_within(&iv(48, 60)).unwrap(), 2..12);
        assert_eq!(iv(48, 60).slice_within(&iv(48, 60)).unwrap(), 0..12);
        assert!(matches!(
            iv(47, 60).slice_within(&iv(48, 60)),
            Err(Error::OutOfBounds(_))
        ));
        assert!(matches!(
            iv(48, 61).slice_within(&iv(48, 60)),
            Err(Error::OutOfBounds(_))
        ));
    }

    #[test]
    fn deserialize_refuses_empty_and_inverted_intervals() {
        for text in [r#"{"start": 5, "stop": 5}"#, r#"{"start": 5, "stop": 3}"#] {
            let err = parse_tree::<Interval>(text).unwrap_err();
            assert!(
                err.to_string().contains("Interval must have positive size"),
                "{text}: {err}"
            );
        }
        let boxed = r#"{"y": {"start": 0, "stop": 0}, "x": {"start": 0, "stop": 4}}"#;
        assert!(parse_tree::<Bbox>(boxed).is_err());
    }

    #[test]
    fn interval_slice_within_extreme_values_do_not_panic() {
        let all = iv(i64::MIN, i64::MAX);
        assert!(matches!(all.slice_within(&all), Err(Error::OutOfBounds(_))));
    }

    #[test]
    fn bbox_slice_within_and_contains() {
        let outer = shaped([12, 16], [48, 36]);
        let inner = shaped([4, 5], [50, 40]);
        assert_eq!(inner.slice_within(&outer).unwrap(), [2..6, 4..9]);
        assert_eq!(outer.slice_within(&outer).unwrap(), [0..12, 0..16]);
        assert!(outer.contains(&outer));
        assert!(outer.contains(&inner));
        assert!(!inner.contains(&outer));
        let overlapping = shaped([4, 5], [46, 40]);
        assert!(!outer.contains(&overlapping));
        let disjoint = shaped([4, 5], [100, 100]);
        assert!(!outer.contains(&disjoint));
        for sticking_out in [
            shaped([4, 5], [46, 40]),
            shaped([14, 5], [50, 40]),
            shaped([4, 5], [50, 30]),
            shaped([4, 20], [50, 40]),
        ] {
            assert!(matches!(
                sticking_out.slice_within(&outer),
                Err(Error::OutOfBounds(_))
            ));
        }
        assert_eq!(Bbox::new(iv(1, 3), iv(4, 9)), shaped([2, 5], [1, 4]));
        assert_eq!(inner.y(), iv(50, 54));
        assert_eq!(inner.x(), iv(40, 45));
    }
}
