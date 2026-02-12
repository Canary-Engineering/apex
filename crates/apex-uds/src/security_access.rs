//! UDS Security Access (0x27) — seed/key exchange for ECU unlock.
//!
//! BMW DMEs require security access before allowing write operations
//! (flash, calibration). The process is:
//!
//! 1. Client sends **RequestSeed** (0x27, odd sub-function).
//! 2. ECU responds with a random seed.
//! 3. Client computes the **key** from the seed using the correct algorithm.
//! 4. Client sends **SendKey** (0x27, even sub-function = seed sub + 1).
//! 5. ECU validates the key and grants or denies access.
//!
//! # BMW Security Model — Two Layers
//!
//! BMW ECUs have **two independent** security mechanisms:
//!
//! ## Layer 1 — UDS 0x27 Seed/Key (this module)
//!
//! Authenticates the diagnostic tester to gain ECU write access.
//! The algorithm varies by ECU type:
//!
//! | ECU Type | Engine(s) | Algorithm | Seed/Key Size |
//! |----------|-----------|-----------|---------------|
//! | MSD80/81 | N54 | XOR | 2 bytes |
//! | MEVD17.2 | N55, S55 | CRC | 4 bytes |
//! | MG1 | B58, B48 | CRC | 4 bytes |
//! | MD1 | S58 | CRC | 4 bytes |
//!
//! ## Layer 2 — RSA Firmware Signature (bootloader)
//!
//! The ECU's bootloader (CBOOT) verifies RSA signatures on firmware
//! images before writing them to flash. This is **not** part of UDS
//! security access — it is handled by a "bench unlock" (one-time
//! physical modification) for MG1/MD1 ECUs, or by an RSA bypass
//! patch flashed via OBD for MSD80/81 ECUs.
//!
//! **This module only handles Layer 1 (UDS seed/key).**
//!
//! # Safety
//!
//! Exceeding the allowed number of failed key attempts will **lock out**
//! the ECU for a time delay (NRC 0x37). Implementations must track attempt
//! counts and respect lockout periods.

use apex_common::CanaryError;

/// Security access level (determines which sub-function pair to use).
///
/// Different ECU families use different access levels:
/// - `Programming` (0x01/0x02) — standard programming access for
///   bench-unlocked MG1/MD1 ECUs and MEVD17.2 ECUs.
/// - `Extended` (0x05/0x06) — extended diagnostic access.
/// - `Supplier` (0x11/0x12) — BMW supplier-level access, associated
///   with RSA-based bootloader authentication on non-unlocked ECUs.
///   Not needed on bench-unlocked units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecurityLevel {
    /// Programming access (sub-functions 0x01/0x02).
    ///
    /// Used for standard flash operations on bench-unlocked MG1/MD1
    /// and for all operations on MSD80/81 after RSA bypass.
    Programming,
    /// Extended diagnostic access (sub-functions 0x05/0x06).
    Extended,
    /// Supplier / OEM access (sub-functions 0x11/0x12).
    ///
    /// Used by BMW's own tooling. On non-bench-unlocked ECUs, this
    /// level requires RSA-1024 signature as the key (128 bytes).
    /// **Not needed** when ECU has been bench-unlocked.
    Supplier,
}

impl SecurityLevel {
    /// UDS sub-function for the RequestSeed step (odd number).
    pub fn request_seed_sub(&self) -> u8 {
        match self {
            Self::Programming => 0x01,
            Self::Extended => 0x05,
            Self::Supplier => 0x11,
        }
    }

    /// UDS sub-function for the SendKey step (even number = seed sub + 1).
    pub fn send_key_sub(&self) -> u8 {
        self.request_seed_sub() + 1
    }
}

/// Describes the seed/key algorithm type used by an ECU family.
///
/// This information is derived from reverse engineering of the RFTX
/// flasher and community documentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecurityAlgorithm {
    /// XOR-based algorithm with 2-byte seed/key.
    ///
    /// Used by older BMW ECUs (MSD80, MSD81 — N54 engine).
    /// The key is computed by XOR-ing the seed with a constant.
    Xor,
    /// CRC-based algorithm with 4-byte seed/key.
    ///
    /// Used by newer BMW ECUs (MEVD17.2, MG1, MD1).
    /// The key is computed using a CRC transform on the seed.
    Crc,
}

impl SecurityAlgorithm {
    /// Expected seed length in bytes for this algorithm.
    pub fn seed_length(&self) -> usize {
        match self {
            Self::Xor => 2,
            Self::Crc => 4,
        }
    }

    /// Expected key length in bytes for this algorithm.
    pub fn key_length(&self) -> usize {
        match self {
            Self::Xor => 2,
            Self::Crc => 4,
        }
    }
}

/// Trait for implementing ECU-family-specific key derivation algorithms.
///
/// Each engine family (B58, N54, N55, etc.) may have a different algorithm
/// for computing the security access key from the ECU's seed. Implement
/// this trait for each supported family.
///
/// # Two algorithm families
///
/// - **XOR-based** (MSD80/MSD81, N54): 2-byte seed → 2-byte key via XOR.
/// - **CRC-based** (MEVD17.2, MG1, MD1): 4-byte seed → 4-byte key via CRC.
///
/// The exact constants and transforms must be reverse-engineered from ECU
/// firmware or captured traffic.
///
/// # Example
///
/// ```rust
/// use apex_uds::security_access::{KeyDerivation, SecurityAlgorithm};
///
/// struct Msd80KeyDerivation;
///
/// impl KeyDerivation for Msd80KeyDerivation {
///     fn derive_key(&self, seed: &[u8]) -> Result<Vec<u8>, apex_common::CanaryError> {
///         if seed.len() != 2 {
///             return Err(apex_common::CanaryError::Internal(
///                 "MSD80 expects 2-byte seed".into(),
///             ));
///         }
///         // XOR-based: key = seed XOR constant (placeholder)
///         let key = vec![seed[0] ^ 0xAB, seed[1] ^ 0xCD];
///         Ok(key)
///     }
///
///     fn algorithm(&self) -> SecurityAlgorithm {
///         SecurityAlgorithm::Xor
///     }
///
///     fn engine_family(&self) -> apex_common::EngineFamily {
///         apex_common::EngineFamily::N54
///     }
/// }
/// ```
pub trait KeyDerivation: Send + Sync {
    /// Derive the security access key from the ECU's seed.
    ///
    /// # Parameters
    ///
    /// - `seed`: The raw seed bytes received from the ECU in the
    ///   RequestSeed response.
    ///
    /// # Returns
    ///
    /// The computed key bytes to send back to the ECU, or an error
    /// if the seed is invalid or the algorithm fails.
    fn derive_key(&self, seed: &[u8]) -> Result<Vec<u8>, CanaryError>;

    /// The security algorithm type this derivation implements.
    fn algorithm(&self) -> SecurityAlgorithm;

    /// The engine family this key derivation algorithm is for.
    fn engine_family(&self) -> apex_common::EngineFamily;
}
