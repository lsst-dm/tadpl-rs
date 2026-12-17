//! Pixel-grid geometry.

use serde::{Deserialize, Serialize};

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
        usize::try_from(self.stop - self.start).unwrap_or(0)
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
}
