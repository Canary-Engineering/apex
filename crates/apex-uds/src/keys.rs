//! Concrete key derivation implementations per ECU family.
//!
//! Algorithms taken from the RFTX flasher (github.com/RFTX-TUNING/RFTX_SOFTWARE)
//! for interoperability. RFTX uses:
//!
//! - **xor** (MSD80/MSD81): `key = ((seed ^ 0x5A3C) + 0x7F1B) & 0xFFFF`, 2 bytes.
//! - **crc** (MEVD17.2, MG1, MD1): 32-bit LFSR with polynomial 0x04C11DB7, 32 rounds.

use crate::security_access::{KeyDerivation, SecurityAlgorithm};
use apex_common::{CanaryError, EngineFamily};

// --- XOR algorithm (MSD80 / MSD81, N54) ---
// RFTX: key = ((seed ^ 0x5A3C) + 0x7F1B) & 0xFFFFFFFF; output key.to_bytes(2, 'big')
const XOR_SEED_XOR: u16 = 0x5A3C;
const XOR_ADD: u16 = 0x7F1B;

/// MSD80 / MSD81 (N54) — XOR-based 2-byte seed/key.
///
/// From RFTX: `key = ((seed ^ 0x5A3C) + 0x7F1B) & 0xFFFF`, output as 2 bytes big-endian.
pub struct Msd80KeyDerivation;

impl KeyDerivation for Msd80KeyDerivation {
    fn derive_key(&self, seed: &[u8]) -> Result<Vec<u8>, CanaryError> {
        if seed.len() != 2 {
            return Err(CanaryError::Internal(format!(
                "MSD80 expects 2-byte seed, got {}",
                seed.len()
            )));
        }
        let s = u16::from_be_bytes([seed[0], seed[1]]);
        let key = (s ^ XOR_SEED_XOR).wrapping_add(XOR_ADD);
        Ok(key.to_be_bytes().to_vec())
    }

    fn algorithm(&self) -> SecurityAlgorithm {
        SecurityAlgorithm::Xor
    }

    fn engine_family(&self) -> EngineFamily {
        EngineFamily::N54
    }
}

// --- CRC-style algorithm (MEVD17.2, MG1, MD1) ---
// RFTX: key = seed; for i in range(32): if key & 0x80000000: key = ((key<<1) ^ 0x4C11DB7) & 0xFFFFFFFF
//       else: key = (key<<1) & 0xFFFFFFFF. Polynomial 0x04C11DB7 (CRC-32).
const CRC_POLY: u32 = 0x04C11DB7;

fn crc32_style_key(seed: u32) -> u32 {
    let mut key = seed;
    for _ in 0..32 {
        if key & 0x8000_0000 != 0 {
            key = (key << 1) ^ CRC_POLY;
        } else {
            key <<= 1;
        }
    }
    key
}

/// CRC-style 4-byte seed/key derivation used by MEVD17.2, MG1, and MD1 ECU families.
///
/// All three families use an identical CRC-32 LFSR algorithm (polynomial 0x04C11DB7,
/// 32 rounds). Only the engine family label differs.
pub struct Crc32KeyDerivation {
    family: EngineFamily,
}

impl Crc32KeyDerivation {
    /// Create a new CRC-32 key derivation for the given engine family.
    pub fn new(family: EngineFamily) -> Self {
        Self { family }
    }
}

impl KeyDerivation for Crc32KeyDerivation {
    fn derive_key(&self, seed: &[u8]) -> Result<Vec<u8>, CanaryError> {
        if seed.len() != 4 {
            return Err(CanaryError::Internal(format!(
                "{:?} CRC key derivation expects 4-byte seed, got {}",
                self.family,
                seed.len()
            )));
        }
        let arr: [u8; 4] = seed.try_into().map_err(|_| {
            CanaryError::Internal(format!(
                "security seed length mismatch: expected 4 bytes, got {}",
                seed.len()
            ))
        })?;
        let s = u32::from_be_bytes(arr);
        let key = crc32_style_key(s);
        Ok(key.to_be_bytes().to_vec())
    }

    fn algorithm(&self) -> SecurityAlgorithm {
        SecurityAlgorithm::Crc
    }

    fn engine_family(&self) -> EngineFamily {
        self.family
    }
}

/// Create a [`Crc32KeyDerivation`] for MEVD17.2 (N55 / S55).
pub fn mevd172_key_derivation() -> Crc32KeyDerivation {
    Crc32KeyDerivation::new(EngineFamily::N55)
}

/// Create a [`Crc32KeyDerivation`] for MG1 (B58 / B48).
pub fn mg1_key_derivation() -> Crc32KeyDerivation {
    Crc32KeyDerivation::new(EngineFamily::B58)
}

/// Create a [`Crc32KeyDerivation`] for MD1 (S58).
pub fn md1_key_derivation() -> Crc32KeyDerivation {
    Crc32KeyDerivation::new(EngineFamily::S58)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn msd80_xor_roundtrip() {
        let d = Msd80KeyDerivation;
        let seed = [0x12u8, 0x34];
        let key = d.derive_key(&seed).unwrap();
        assert_eq!(key.len(), 2);
        let s = u16::from_be_bytes(seed);
        let k = u16::from_be_bytes(key.as_slice().try_into().unwrap());
        assert_eq!(k, (s ^ XOR_SEED_XOR).wrapping_add(XOR_ADD));
    }

    #[test]
    fn crc32_style_deterministic() {
        let seed = 0x1234_5678u32;
        let a = crc32_style_key(seed);
        let b = crc32_style_key(seed);
        assert_eq!(a, b);
    }

    #[test]
    fn crc32_key_derivation_all_families() {
        let seed = [0x12u8, 0x34, 0x56, 0x78];
        for factory in [mg1_key_derivation, mevd172_key_derivation, md1_key_derivation] {
            let d = factory();
            let key = d.derive_key(&seed).unwrap();
            assert_eq!(key.len(), 4);
        }
        let d = mg1_key_derivation();
        assert_eq!(d.engine_family(), EngineFamily::B58);
        let d = mevd172_key_derivation();
        assert_eq!(d.engine_family(), EngineFamily::N55);
        let d = md1_key_derivation();
        assert_eq!(d.engine_family(), EngineFamily::S58);
    }
}
