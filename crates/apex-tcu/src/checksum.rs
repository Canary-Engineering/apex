//! TCU calibration checksums.
//!
//! A valid transmission flash needs the image's checksum(s) recomputed after
//! editing (xHP: `TcuChecksum` + `CodingChecksum`; Aisin via `aisin_sum.dll`).
//! BMW/Bosch EGS units store a CRC per memory region (loader / program /
//! calibration) that the TCU verifies; editing the calibration means recomputing
//! its region CRC and writing it back at a fixed offset.
//!
//! This module provides the **proven primitive** (CRC-16/XMODEM + region
//! machinery), matching the community GS8.60 EGS reverse engineering
//! (`therudywolf/gs860-5hp19`, algorithm recovered from the TCU's own checksum
//! routine): CRC-16/XMODEM, poly `0x1021`, init `0`, MSB-first, no final XOR,
//! region bounds right-exclusive, sum stored big-endian outside its region.
//!
//! What is **not** provided is a per-TCU region *layout* for a modern 8HP: the
//! exact region bounds and stored-at offsets are firmware-specific and must be
//! recovered from that TCU (disassemble its checksum routine, or diff a
//! stock-vs-edited pair). [`compute`] therefore still errors for an unmapped
//! TCU rather than guess — a wrong checksum can brick the module. Once you have
//! the layout, build a [`RegionLayout`] and use [`apply_region_checksums`].
//!
//! See `dev/xHP/XHP_FLASHTOOL_RE.md` and the cloned `gs860-5hp19` toolchain.

use apex_common::CanaryError;

/// CRC-16/XMODEM: poly `0x1021`, init `0`, MSB-first, no reflection, no final
/// XOR. This is the algorithm BMW/Bosch GS8.60 EGS images use (table stored in
/// the image is the standard XMODEM table).
pub fn crc16_xmodem(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &b in data {
        let idx = ((crc >> 8) ^ b as u16) & 0xFF;
        crc = (crc << 8) ^ XMODEM_TABLE[idx as usize];
    }
    crc
}

const XMODEM_TABLE: [u16; 256] = build_xmodem_table();

const fn build_xmodem_table() -> [u16; 256] {
    let mut t = [0u16; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = (i as u16) << 8;
        let mut bit = 0;
        while bit < 8 {
            c = if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 };
            bit += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
}

/// One checksummed region of a TCU image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChecksumRegion {
    /// Human-readable name (e.g. "calibration").
    pub name: &'static str,
    /// Start file offset (inclusive).
    pub start: usize,
    /// End file offset (exclusive).
    pub end: usize,
    /// File offset where the 16-bit big-endian CRC is stored.
    pub stored_at: usize,
}

/// A TCU image's full region layout — the firmware-specific map that must be
/// recovered per TCU software before checksums can be computed for it.
#[derive(Debug, Clone)]
pub struct RegionLayout {
    /// Expected total image size in bytes (sanity check).
    pub image_size: usize,
    /// The checksummed regions (typically loader / program / calibration).
    pub regions: Vec<ChecksumRegion>,
}

impl RegionLayout {
    fn validate(&self, image: &[u8]) -> Result<(), CanaryError> {
        if image.len() != self.image_size {
            return Err(CanaryError::Internal(format!(
                "image size {} != expected {} for this TCU layout",
                image.len(),
                self.image_size
            )));
        }
        for r in &self.regions {
            if r.start > r.end || r.end > image.len() || r.stored_at + 2 > image.len() {
                return Err(CanaryError::Internal(format!(
                    "region {} out of bounds for image of {} bytes",
                    r.name,
                    image.len()
                )));
            }
        }
        Ok(())
    }
}

/// Recompute and write every region CRC into `image` in place (big-endian).
///
/// This is the proven GS8.60-style operation: after editing the calibration,
/// recompute each region's CRC-16/XMODEM and store it at its offset. The caller
/// supplies the [`RegionLayout`] for the specific TCU software.
pub fn apply_region_checksums(
    image: &mut [u8],
    layout: &RegionLayout,
) -> Result<(), CanaryError> {
    layout.validate(image)?;
    for r in &layout.regions {
        let crc = crc16_xmodem(&image[r.start..r.end]);
        image[r.stored_at] = (crc >> 8) as u8;
        image[r.stored_at + 1] = (crc & 0xFF) as u8;
    }
    Ok(())
}

/// Verify every region CRC in `image` against its stored value.
///
/// Returns the first mismatching region as a [`CanaryError::ChecksumMismatch`].
pub fn verify_region_checksums(
    image: &[u8],
    layout: &RegionLayout,
) -> Result<(), CanaryError> {
    layout.validate(image)?;
    for r in &layout.regions {
        let computed = crc16_xmodem(&image[r.start..r.end]);
        let stored = ((image[r.stored_at] as u16) << 8) | image[r.stored_at + 1] as u16;
        if computed != stored {
            return Err(CanaryError::ChecksumMismatch {
                expected: stored as u32,
                actual: computed as u32,
            });
        }
    }
    Ok(())
}

/// Which high-level TCU checksum to compute.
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

/// Compute a TCU checksum over a full image using a known [`RegionLayout`].
///
/// The CRC primitive is implemented and tested ([`crc16_xmodem`]); what is
/// missing is the per-TCU layout for a modern 8HP. Until you supply one (via
/// [`apply_region_checksums`]/[`verify_region_checksums`]), this returns a clear
/// error so no guessed checksum is ever written.
pub fn compute(kind: ChecksumKind, _image: &[u8]) -> Result<u32, CanaryError> {
    Err(CanaryError::Internal(format!(
        "{kind} region layout not yet mapped for this TCU — the CRC-16/XMODEM \
         primitive is implemented, but the per-software region bounds/offsets \
         must be recovered first (disassemble the TCU checksum routine or diff a \
         stock-vs-edited pair). Build a RegionLayout and use \
         apply_region_checksums(). apex never guesses TCU checksums."
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc16_xmodem_known_vector() {
        // Canonical CRC-16/XMODEM check value for "123456789" is 0x31C3.
        assert_eq!(crc16_xmodem(b"123456789"), 0x31C3);
        assert_eq!(crc16_xmodem(b""), 0x0000);
    }

    #[test]
    fn region_checksum_roundtrip() {
        // Tiny synthetic image: one "calibration" region [0,8), CRC stored at 8.
        let mut img = vec![0u8; 16];
        img[..8].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let layout = RegionLayout {
            image_size: 16,
            regions: vec![ChecksumRegion {
                name: "calibration",
                start: 0,
                end: 8,
                stored_at: 8,
            }],
        };
        // Stored value starts wrong; verify fails, apply fixes it, verify passes.
        assert!(verify_region_checksums(&img, &layout).is_err());
        apply_region_checksums(&mut img, &layout).unwrap();
        verify_region_checksums(&img, &layout).unwrap();
        // The stored CRC equals a direct CRC over the region.
        let direct = crc16_xmodem(&img[0..8]);
        let stored = ((img[8] as u16) << 8) | img[9] as u16;
        assert_eq!(direct, stored);
    }

    #[test]
    fn apply_rejects_wrong_size() {
        let mut img = vec![0u8; 10];
        let layout = RegionLayout {
            image_size: 16,
            regions: vec![],
        };
        assert!(apply_region_checksums(&mut img, &layout).is_err());
    }

    #[test]
    fn compute_is_gated_without_layout() {
        let err = compute(ChecksumKind::Tcu, &[0u8; 16]).unwrap_err();
        assert!(err.to_string().contains("region layout not yet mapped"));
    }
}
