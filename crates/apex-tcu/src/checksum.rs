//! TCU calibration checksums.
//!
//! A valid transmission flash needs two checksums recomputed after editing
//! (xHP: `TcuChecksum` + `CodingChecksum`; Aisin uses a separate native
//! algorithm, `aisin_sum.dll`). The exact algorithms are **not yet reverse
//! engineered** — they must be recovered from a stock-vs-edited TCU diff, the
//! same way the Bosch ERCOSEK engine checksums were (`apex-common/src/checksum.rs`,
//! `docs/BOSCH_CHECKSUMS.md`).
//!
//! These functions are deliberate stubs that return a clear error rather than a
//! wrong value: flashing a TCU with an invalid checksum can brick the module, so
//! apex must never emit a guessed checksum.

use apex_common::CanaryError;

/// Which TCU checksum to compute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChecksumKind {
    /// Main TCU calibration checksum (xHP `TcuChecksum`).
    Tcu,
    /// Coding/variant checksum (xHP `CodingChecksum`).
    Coding,
    /// Aisin calibration checksum (native `aisin_sum.dll`).
    Aisin,
}

impl std::fmt::Display for ChecksumKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Tcu => write!(f, "TCU"),
            Self::Coding => write!(f, "coding"),
            Self::Aisin => write!(f, "Aisin"),
        }
    }
}

/// Compute a TCU checksum over `cal`.
///
/// **Not yet implemented.** Returns an error so no guessed checksum is ever
/// written. Implement by RE of a stock-vs-edited TCU pair (see module docs).
pub fn compute(kind: ChecksumKind, _cal: &[u8]) -> Result<u32, CanaryError> {
    Err(CanaryError::Internal(format!(
        "{kind} checksum algorithm not yet reverse-engineered — apex does not \
         guess TCU checksums (a wrong checksum can brick the module). Recover it \
         from a stock-vs-edited TCU diff first."
    )))
}

/// Verify a TCU checksum region against an expected value.
///
/// Also stubbed until [`compute`] exists; surfaces the same error.
pub fn verify(kind: ChecksumKind, cal: &[u8], expected: u32) -> Result<(), CanaryError> {
    let actual = compute(kind, cal)?;
    if actual == expected {
        Ok(())
    } else {
        Err(CanaryError::ChecksumMismatch { expected, actual })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_is_stubbed_but_explicit() {
        let err = compute(ChecksumKind::Tcu, &[0u8; 16]).unwrap_err();
        assert!(err.to_string().contains("not yet reverse-engineered"));
    }
}
