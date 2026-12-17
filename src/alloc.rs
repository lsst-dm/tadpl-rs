//! Allocation of buffers whose size a file declares.

use crate::error::{Error, Result};

/// A vector of `len` copies of `value`.
///
/// Fails with [`Error::Invalid`] instead of aborting when the memory cannot be reserved.
pub(crate) fn filled<T: Clone>(value: T, len: usize) -> Result<Vec<T>> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(len)
        .map_err(|e| Error::Invalid(format!("cannot allocate {len} array elements: {e}")))?;
    values.resize(len, value);
    Ok(values)
}

/// Number of elements in an array of `shape`.
///
/// Fails with [`Error::Invalid`] if the count overflows `usize`.
pub(crate) fn element_count(shape: &[usize]) -> Result<usize> {
    shape
        .iter()
        .try_fold(1usize, |count, &n| count.checked_mul(n))
        .ok_or_else(|| Error::Invalid(format!("an array of shape {shape:?} is too large")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn impossible_sizes_are_errors() {
        assert!(matches!(filled(0u8, usize::MAX), Err(Error::Invalid(_))));
        assert!(matches!(
            filled(0u64, usize::MAX / 4),
            Err(Error::Invalid(_))
        ));
        assert_eq!(filled(7u8, 3).unwrap(), [7, 7, 7]);
        assert!(matches!(
            element_count(&[usize::MAX / 2, 3]),
            Err(Error::Invalid(_))
        ));
        assert_eq!(element_count(&[2, 3, 4]).unwrap(), 24);
        assert_eq!(element_count(&[]).unwrap(), 1);
    }
}
