//! Pixel-grid geometry.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// Half-open integer range `[start, stop)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Interval {
    /// First included index.
    pub start: i64,
    /// One past the last included index.
    pub stop: i64,
}

impl Interval {
    /// Number of indices in the interval.
    pub fn size(&self) -> usize {
        self.stop
            .checked_sub(self.start)
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0)
    }

    /// Whether `other` lies entirely within this interval.
    ///
    /// Only the endpoints are compared, so an empty `other` is contained
    /// whenever its (equal) endpoints fall inside `[start, stop]`.
    pub fn contains(&self, other: &Interval) -> bool {
        self.start <= other.start && self.stop >= other.stop
    }

    /// The index range of this interval within a container whose items correspond to `other`.
    ///
    /// Fails with [`Error::OutOfBounds`] unless `other` contains this interval.
    /// Both intervals must have positive size, as in the Python `Interval`.
    pub fn slice_within(&self, other: &Interval) -> Result<std::ops::Range<usize>> {
        for interval in [self, other] {
            if interval.stop <= interval.start {
                return Err(Error::OutOfBounds(format!(
                    "Interval must have positive size; got [{}, {})",
                    interval.start, interval.stop
                )));
            }
        }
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

/// Pixel bounding box, ordered `(y, x)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Bbox {
    /// Range along the y (row) axis.
    pub y: Interval,
    /// Range along the x (column) axis.
    pub x: Interval,
}

impl Bbox {
    /// Box with the given `(ny, nx)` shape whose first pixel is at `yx0`.
    pub fn from_shape(shape: [usize; 2], yx0: [i64; 2]) -> Bbox {
        let interval = |n: usize, start: i64| Interval {
            start,
            stop: start + n as i64,
        };
        Bbox {
            y: interval(shape[0], yx0[0]),
            x: interval(shape[1], yx0[1]),
        }
    }

    /// Shape as `(ny, nx)`.
    pub fn shape(&self) -> [usize; 2] {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bbox_json_round_trip_and_shape() {
        let b: Bbox =
            json5::from_str(r#"{"y": {"start": 48, "stop": 60}, "x": {"start": 36, "stop": 52}}"#)
                .unwrap();
        assert_eq!(b.shape(), [12, 16]);
        assert_eq!(b.start(), [48, 36]);
        assert_eq!(Bbox::from_shape([12, 16], [48, 36]), b);
    }

    fn iv(start: i64, stop: i64) -> Interval {
        Interval { start, stop }
    }

    #[test]
    fn interval_slice_within_offsets_by_origin() {
        assert_eq!(iv(50, 60).slice_within(&iv(48, 60)).unwrap(), 2..12);
        assert_eq!(iv(48, 60).slice_within(&iv(48, 60)).unwrap(), 0..12);
        assert!(matches!(
            iv(52, 52).slice_within(&iv(48, 60)),
            Err(Error::OutOfBounds(_))
        ));
        assert!(matches!(
            iv(5, 3).slice_within(&iv(0, 10)),
            Err(Error::OutOfBounds(_))
        ));
        assert!(matches!(
            iv(5, 6).slice_within(&iv(10, 10)),
            Err(Error::OutOfBounds(_))
        ));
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
    fn interval_slice_within_extreme_values_do_not_panic() {
        let all = iv(i64::MIN, i64::MAX);
        assert!(matches!(
            all.slice_within(&all),
            Err(Error::OutOfBounds(_)) | Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn bbox_slice_within_and_contains() {
        let outer = Bbox::from_shape([12, 16], [48, 36]);
        let inner = Bbox::from_shape([4, 5], [50, 40]);
        assert_eq!(inner.slice_within(&outer).unwrap(), [2..6, 4..9]);
        assert_eq!(outer.slice_within(&outer).unwrap(), [0..12, 0..16]);
        assert!(outer.contains(&outer));
        assert!(outer.contains(&inner));
        assert!(!inner.contains(&outer));
        let overlapping = Bbox::from_shape([4, 5], [46, 40]);
        assert!(!outer.contains(&overlapping));
        let disjoint = Bbox::from_shape([4, 5], [100, 100]);
        assert!(!outer.contains(&disjoint));
        for sticking_out in [
            Bbox::from_shape([4, 5], [46, 40]),
            Bbox::from_shape([14, 5], [50, 40]),
            Bbox::from_shape([4, 5], [50, 30]),
            Bbox::from_shape([4, 20], [50, 40]),
        ] {
            assert!(matches!(
                sticking_out.slice_within(&outer),
                Err(Error::OutOfBounds(_))
            ));
        }
    }
}
