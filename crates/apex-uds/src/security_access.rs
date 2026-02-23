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
//! | ECU Type | Engine(s) | Access Level | Algorithm | Seed/Key Size |
//! |----------|-----------|--------------|-----------|---------------|
//! | MSD80/81 | N54 | 0x01/0x02 | XOR (needs HW confirmation) | 2 bytes |
//! | MEVD17.2 | N55, S55 | 0x01/0x02 | CRC (hypothesis, not HW-verified) | 4 bytes |
//! | MG1 | B58, B48 | 0x11/0x12 | RSA/MD5 modPow (L3) | 8-byte seed, variable key |
//! | MG1 (legacy/placeholder) | B58, B48 | 0x01/0x02 | CRC (hypothesis, not HW-verified) | 4 bytes |
//! | MD1 | S58 | 0x01/0x02 | CRC (hypothesis, not HW-verified) | 4 bytes |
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
/// - `Programming` (0x01/0x02) — programming/coding-level access used by
///   multiple flows (still hardware-unverified in apex for MEVD17.2/MD1/legacy MG1).
/// - `Extended` (0x05/0x06) — extended diagnostic access.
/// - `Supplier` (0x11/0x12) — OEM/supplier-level access. MG1 L3
///   security access (as implemented by commercial tooling) uses this
///   level with an RSA-derived key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecurityLevel {
    /// Programming access (sub-functions 0x01/0x02).
    ///
    /// Used by programming/coding flows on MEVD17.2 and some legacy
    /// MG1/MD1 paths, but hardware verification is still pending.
    Programming,
    /// Extended diagnostic access (sub-functions 0x05/0x06).
    Extended,
    /// Supplier / OEM access (sub-functions 0x11/0x12).
    ///
    /// Used by OEM/supplier tooling. MG1 L3 key derivation uses this
    /// level with an RSA-derived variable-length key payload.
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecurityAlgorithm {
    /// XOR-based algorithm with 2-byte seed/key.
    ///
    /// Used by older BMW ECUs (MSD80, MSD81 — N54 engine).
    /// The key is computed by XOR-ing the seed with a constant.
    Xor,
    /// CRC-based algorithm with 4-byte seed/key.
    ///
    /// Used as the current hypothesis for MEVD17.2/MD1 and legacy MG1
    /// programming-level flows. Hardware acceptance is still unverified.
    /// The key is computed using a CRC transform on the seed.
    Crc,
    /// MG1 supplier-level RSA algorithm (0x11/0x12).
    ///
    /// Seed: 8 bytes. Key: variable length with a 4-byte header.
    /// The key is computed as an MD5-derived integer raised with the
    /// BTLD-specific private exponent modulo BTLD-specific modulus.
    Mg1SupplierRsa,
}

impl SecurityAlgorithm {
    /// Expected seed length in bytes for this algorithm.
    pub fn seed_length(&self) -> usize {
        match self {
            Self::Xor => 2,
            Self::Crc => 4,
            Self::Mg1SupplierRsa => 8,
        }
    }

    /// Expected key length in bytes for this algorithm.
    pub fn key_length(&self) -> usize {
        match self {
            Self::Xor => 2,
            Self::Crc => 4,
            // Variable length based on BTLD key size.
            Self::Mg1SupplierRsa => 0,
        }
    }
}

/// Trait for implementing ECU-family-specific key derivation algorithms.
///
/// Each engine family (B58, N54, N55, etc.) may have a different algorithm
/// for computing the security access key from the ECU's seed. Implement
/// this trait for each supported family.
///
/// # Algorithm families
///
/// - **XOR-based** (MSD80/MSD81, N54): 2-byte seed → 2-byte key via XOR.
/// - **CRC-based** (MEVD17.2, MD1, legacy MG1 placeholder): 4-byte seed -> 4-byte key via CRC
///   (currently a hypothesis, not yet hardware-verified).
/// - **RSA-based** (MG1 supplier 0x11/0x12): 8-byte seed + context
///   (tester ID + BTLD ID) → variable-length key.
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

    /// Optional extra bytes appended to `RequestSeed` (0x27, odd sub-function).
    ///
    /// Most ECUs do not need this and return `None`. MG1 supplier-level
    /// access includes a 4-byte tester ID in the request payload.
    fn request_seed_payload(&self) -> Option<Vec<u8>> {
        None
    }

    /// The security algorithm type this derivation implements.
    fn algorithm(&self) -> SecurityAlgorithm;

    /// The engine family this key derivation algorithm is for.
    fn engine_family(&self) -> apex_common::EngineFamily;
}
