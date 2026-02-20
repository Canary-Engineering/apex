//! # apex-tune-format
//!
//! Tune/map binary format parser and validator.
//!
//! This crate handles:
//!
//! - **Parsing** tune files into a structured [`TuneFile`] representation.
//! - **Validation** of tune file integrity (size, CRC32, VIN matching, engine/ROM tags).
//! - **Engine/ROM matching** — verifying that a tune targets the correct ECU.
//!
//! # Formats
//!
//! ## How tune files work (from reverse engineering)
//!
//! Tune files shared by tuners and loaded by flasher apps are **raw calibration binary
//! data** — there is no custom container header or magic bytes. A `.bin` tune file is
//! just the calibration region bytes (e.g. 192 KB for B58 MG1).
//!
//! Validation is:
//! 1. **Size check** — file size must exactly match the ECU calibration region size.
//! 2. **CRC32 check** — integrity verification using standard CRC-32 (IEEE 802.3).
//! 3. **VIN match** — the VIN embedded at a ROM-specific offset in the calibration data
//!    must match the target vehicle (prevents flashing a map built for another car).
//!
//! OTS (off-the-shelf) maps distributed by the flasher vendor may additionally carry an
//! RSA signature for anti-tampering, but custom/tuner maps do not.
//!
//! ## Transfer compression
//!
//! During OBD flashing, the calibration data is compressed with **UCL NRV2B-99**
//! (`ucl_nrv2b_99_compress`) before being sent over the wire. This is a *transfer*
//! optimization — the `.bin` tune files on disk are NOT compressed.
//!
//! ## Supported parse paths
//!
//! - **APEX container** — Our own format: magic "APEX", version, engine byte, size,
//!   CRC32, payload. Use [`parse_tune`] (auto-detects) or [`build_apex_tune`].
//! - **Raw calibration** — Headerless `.bin` file (the standard tune file format).
//!   Use [`parse_tune_raw`] with the target engine family. Validates size against the
//!   ECU memory map and computes CRC32.
//!
//! ## Write types (flash modes)
//!
//! The flash process supports several write modes (discovered from RE):
//! - **Full** — Write entire program + calibration regions.
//! - **Long** — Extended write (larger sections).
//! - **Map** — Calibration-only write (most common for tune changes).
//! - **Stockmap** — Stock calibration restoration.

use apex_common::{CanaryError, EcuType, EngineFamily};
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// Magic bytes for the APEX container format.
const MAGIC_APEX: &[u8; 4] = b"APEX";
/// Current APEX format version.
const FORMAT_VERSION: u8 = 1;
/// APEX header size: magic(4) + version(1) + reserved(3) + engine(1) + size(4) + crc32(4).
const HEADER_SIZE: usize = 17;

/// CRC-32 lookup table (IEEE 802.3 / ISO 3309 polynomial 0xEDB88320).
const CRC32_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0u32;
    while i < 256 {
        let mut crc = i;
        let mut j = 0;
        while j < 8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
            j += 1;
        }
        table[i as usize] = crc;
        i += 1;
    }
    table
};

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

/// Detected or requested tune file format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TuneFormat {
    /// APEX container (magic "APEX").
    Apex,
    /// Raw calibration binary (no header — the standard tune file format).
    Raw,
}

/// Flash write mode — determines which ECU regions are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WriteType {
    /// Write entire program + calibration regions.
    Full,
    /// Extended write (larger sections).
    Long,
    /// Calibration-only write (most common for tune changes).
    Map,
    /// Stock calibration restoration (map region only).
    StockMap,
    /// Flash stock and erase the OBD unlock patch.
    StockEraseUnlock,
    /// Flash stock but preserve the OBD unlock patch.
    StockKeepUnlock,
}

/// A parsed tune file.
#[derive(Debug, Clone)]
pub struct TuneFile {
    /// Metadata extracted from the tune file header (or inferred).
    pub metadata: TuneMetadata,
    /// Raw calibration data payload.
    pub calibration_data: Vec<u8>,
    /// CRC-32 of the calibration data.
    pub crc32: u32,
    /// The format the tune was parsed from.
    pub format: TuneFormat,
}

/// Metadata from a tune file header (or inferred for raw files).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TuneMetadata {
    /// Engine family this tune targets.
    pub engine_family: EngineFamily,
    /// ROM version identifier this tune is built for (if known).
    pub rom_version: String,
    /// Human-readable tune name (if present in the file).
    pub name: Option<String>,
    /// Author / creator name (if present).
    pub author: Option<String>,
    /// Description or notes (if present).
    pub description: Option<String>,
    /// VIN embedded in the calibration data (if extracted).
    pub vin: Option<String>,
}

/// Validation result for a tune file.
#[derive(Debug)]
pub struct ValidationResult {
    /// Whether the tune file is valid.
    pub is_valid: bool,
    /// List of validation errors (empty if valid).
    pub errors: Vec<ValidationError>,
    /// List of warnings (non-fatal issues).
    pub warnings: Vec<String>,
}

/// A specific validation error found in a tune file.
#[derive(Debug, Clone)]
pub struct ValidationError {
    /// Error code for programmatic handling.
    pub code: ValidationErrorCode,
    /// Human-readable error message.
    pub message: String,
}

/// Validation error codes (matching observed error keys from RE).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationErrorCode {
    /// File is too small to contain valid data.
    FileTooSmall,
    /// File size doesn't match expected calibration size (WRONG_BINSIZE).
    WrongBinSize,
    /// CRC-32 mismatch (WRONG_CRC).
    WrongCrc,
    /// Magic bytes do not match expected signature.
    InvalidMagic,
    /// Engine family tag is unrecognized.
    UnknownEngineFamily,
    /// Calibration data size does not match expected size for the ROM.
    InvalidDataSize,
    /// File structure is malformed.
    MalformedStructure,
    /// VIN in the map doesn't match the target vehicle (VIN_MISMATCH).
    VinMismatch,
    /// Map file is corrupted (MAP_CORRUPTED).
    MapCorrupted,
    /// Map signature verification failed.
    SignatureVerificationFailed,
}

// ---------------------------------------------------------------------------
// CRC-32
// ---------------------------------------------------------------------------

/// Compute CRC-32 (IEEE 802.3) of a byte slice.
///
/// This is the standard CRC-32 used by gzip, PNG, etc. It matches the checksum
/// algorithm used by the flasher app for tune file validation.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        let index = ((crc ^ b as u32) & 0xFF) as usize;
        crc = (crc >> 8) ^ CRC32_TABLE[index];
    }
    crc ^ 0xFFFF_FFFF
}

/// Streaming CRC-32 (IEEE 802.3) calculator.
///
/// Equivalent to [`crc32`] but allows incrementally hashing data as it arrives
/// (useful for upload/readback verification without buffering the whole region).
#[derive(Debug, Clone)]
pub struct Crc32 {
    crc: u32,
}

impl Crc32 {
    /// Create a new CRC-32 calculator.
    pub fn new() -> Self {
        Self { crc: 0xFFFF_FFFF }
    }

    /// Update CRC with the given bytes.
    pub fn update(&mut self, data: &[u8]) {
        for &b in data {
            let index = ((self.crc ^ b as u32) & 0xFF) as usize;
            self.crc = (self.crc >> 8) ^ CRC32_TABLE[index];
        }
    }

    /// Finalize and return the CRC-32 value.
    pub fn finalize(self) -> u32 {
        self.crc ^ 0xFFFF_FFFF
    }
}

impl Default for Crc32 {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Format detection
// ---------------------------------------------------------------------------

/// Detect which tune format the data appears to be.
///
/// Returns `Some(TuneFormat::Apex)` if the file starts with "APEX", otherwise `None`
/// (meaning the file is likely raw calibration data — use [`parse_tune_raw`]).
pub fn detect_format(data: &[u8]) -> Option<TuneFormat> {
    if data.len() >= 4 && data[0..4] == *MAGIC_APEX {
        return Some(TuneFormat::Apex);
    }
    None
}

// ---------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------

/// Parse a byte buffer into a [`TuneFile`].
///
/// Auto-detects format: if the file starts with "APEX" magic, parses as APEX container.
/// Otherwise returns an error — for raw calibration files use [`parse_tune_raw`] which
/// requires the target `EngineFamily` for size validation.
pub fn parse_tune(data: &[u8]) -> Result<TuneFile, CanaryError> {
    if data.len() < 4 {
        return Err(CanaryError::InvalidTuneFile {
            reason: format!(
                "File too small: {} bytes (need at least 4 for magic)",
                data.len()
            ),
        });
    }
    if data[0..4] == *MAGIC_APEX {
        return parse_tune_apex(data);
    }
    Err(CanaryError::InvalidTuneFile {
        reason: "No recognized header magic. Raw calibration BIN files should be parsed \
                 with parse_tune_raw(data, engine_family)."
            .into(),
    })
}

/// Parse an APEX container file.
fn parse_tune_apex(data: &[u8]) -> Result<TuneFile, CanaryError> {
    if data.len() < HEADER_SIZE {
        return Err(CanaryError::InvalidTuneFile {
            reason: format!(
                "APEX file too small: {} bytes (need {} for header)",
                data.len(),
                HEADER_SIZE
            ),
        });
    }
    let version = data[4];
    if version != FORMAT_VERSION {
        return Err(CanaryError::InvalidTuneFile {
            reason: format!("Unsupported APEX format version: {}", version),
        });
    }
    let engine_byte = data[8];
    let engine_family =
        EngineFamily::from_byte(engine_byte).ok_or_else(|| CanaryError::InvalidTuneFile {
            reason: format!("Unknown engine family byte: 0x{:02X}", engine_byte),
        })?;
    let cal_size = u32::from_le_bytes([data[9], data[10], data[11], data[12]]);
    let expected_crc = u32::from_le_bytes([data[13], data[14], data[15], data[16]]);
    let payload_end = (HEADER_SIZE as u64) + (cal_size as u64);
    if (data.len() as u64) < payload_end {
        return Err(CanaryError::InvalidTuneFile {
            reason: format!(
                "APEX file truncated: need {} + {} bytes, got {}",
                HEADER_SIZE,
                cal_size,
                data.len()
            ),
        });
    }
    let payload_end = payload_end as usize;
    let calibration_data = data[HEADER_SIZE..payload_end].to_vec();
    let actual_crc = crc32(&calibration_data);
    if actual_crc != expected_crc {
        return Err(CanaryError::InvalidTuneFile {
            reason: format!(
                "APEX CRC-32 mismatch: expected 0x{:08X}, got 0x{:08X}",
                expected_crc, actual_crc
            ),
        });
    }
    Ok(TuneFile {
        metadata: TuneMetadata {
            engine_family,
            rom_version: String::new(),
            name: None,
            author: None,
            description: None,
            vin: None,
        },
        calibration_data,
        crc32: actual_crc,
        format: TuneFormat::Apex,
    })
}

/// Parse a raw calibration `.bin` file (headerless) for the given engine family.
///
/// This is the standard tune file format: the file is simply the calibration region
/// bytes. Validation:
/// - Size must exactly match the ECU calibration sector size for `engine_family`.
/// - CRC-32 is computed for integrity.
///
/// # Errors
///
/// Returns `InvalidTuneFile` if the file size does not match the expected calibration
/// region size (error code: WRONG_BINSIZE).
pub fn parse_tune_raw(data: &[u8], engine_family: EngineFamily) -> Result<TuneFile, CanaryError> {
    let ecu_type = EcuType::from_engine_family(engine_family);
    let map = ecu_type.memory_map();
    let cal = map
        .calibration_sector()
        .ok_or_else(|| CanaryError::Internal("no calibration sector for this ECU".into()))?;
    if data.len() != cal.size as usize {
        return Err(CanaryError::InvalidTuneFile {
            reason: format!(
                "File size {} does not match {} calibration size {} (WRONG_BINSIZE)",
                data.len(),
                engine_family,
                cal.size
            ),
        });
    }
    let calibration_data = data.to_vec();
    let cs = crc32(&calibration_data);
    Ok(TuneFile {
        metadata: TuneMetadata {
            engine_family,
            rom_version: String::new(),
            name: None,
            author: None,
            description: None,
            vin: None,
        },
        calibration_data,
        crc32: cs,
        format: TuneFormat::Raw,
    })
}

// ---------------------------------------------------------------------------
// Building
// ---------------------------------------------------------------------------

/// Build an APEX container from raw calibration data and engine family.
///
/// The container wraps the calibration with a header containing magic, version,
/// engine tag, size, and CRC-32 for integrity.
pub fn build_apex_tune(calibration_data: &[u8], engine_family: EngineFamily) -> Vec<u8> {
    assert!(
        calibration_data.len() <= u32::MAX as usize,
        "calibration data exceeds u32::MAX bytes — invalid for ECU firmware"
    );
    let mut out = Vec::with_capacity(HEADER_SIZE + calibration_data.len());
    out.extend_from_slice(MAGIC_APEX);
    out.push(FORMAT_VERSION);
    out.extend_from_slice(&[0u8; 3]); // reserved
    out.push(engine_family.as_byte());
    out.extend_from_slice(&(calibration_data.len() as u32).to_le_bytes());
    let cs = crc32(calibration_data);
    out.extend_from_slice(&cs.to_le_bytes());
    out.extend_from_slice(calibration_data);
    out
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

/// Validate a tune file for structural integrity.
///
/// For APEX format: checks magic, engine family, size, and CRC-32.
/// For other data: only minimum size (32 bytes) is checked, with a warning.
/// Use [`validate_raw_tune_for_ecu`] for full validation of raw BIN files.
pub fn validate_tune(data: &[u8]) -> ValidationResult {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    if data.len() < 32 {
        errors.push(ValidationError {
            code: ValidationErrorCode::FileTooSmall,
            message: format!("File is {} bytes; minimum is 32", data.len()),
        });
        return ValidationResult {
            is_valid: false,
            errors,
            warnings,
        };
    }

    if data.len() >= 4 && &data[0..4] == MAGIC_APEX {
        // APEX container validation
        if data.len() < HEADER_SIZE {
            errors.push(ValidationError {
                code: ValidationErrorCode::MalformedStructure,
                message: format!("APEX header truncated: need {} bytes", HEADER_SIZE),
            });
        } else {
            let version = data[4];
            if version != FORMAT_VERSION {
                errors.push(ValidationError {
                    code: ValidationErrorCode::MalformedStructure,
                    message: format!("Unsupported APEX version: {}", version),
                });
            }
            let engine_byte = data[8];
            if EngineFamily::from_byte(engine_byte).is_none() {
                errors.push(ValidationError {
                    code: ValidationErrorCode::UnknownEngineFamily,
                    message: format!("Unknown engine family byte: 0x{:02X}", engine_byte),
                });
            }
            let cal_size = u32::from_le_bytes([data[9], data[10], data[11], data[12]]);
            let expected_crc = u32::from_le_bytes([data[13], data[14], data[15], data[16]]);
            let payload_end = (HEADER_SIZE as u64) + (cal_size as u64);
            if (data.len() as u64) < payload_end {
                errors.push(ValidationError {
                    code: ValidationErrorCode::InvalidDataSize,
                    message: format!(
                        "Payload truncated: declared {} bytes, have {}",
                        cal_size,
                        data.len() - HEADER_SIZE
                    ),
                });
            } else {
                let payload_end = payload_end as usize;
                let payload = &data[HEADER_SIZE..payload_end];
                let actual_crc = crc32(payload);
                if actual_crc != expected_crc {
                    errors.push(ValidationError {
                        code: ValidationErrorCode::WrongCrc,
                        message: format!(
                            "CRC-32 mismatch: expected 0x{:08X}, got 0x{:08X}",
                            expected_crc, actual_crc
                        ),
                    });
                }
            }
        }
    } else {
        warnings.push(
            "No APEX header detected; this is likely a raw calibration BIN. \
             Use validate_raw_tune_for_ecu() for full validation."
                .into(),
        );
    }

    ValidationResult {
        is_valid: errors.is_empty(),
        errors,
        warnings,
    }
}

/// Validate a raw calibration BIN file for a specific ECU.
///
/// This performs the same checks the flasher app does:
/// 1. **WRONG_BINSIZE** — file size must match expected calibration size.
/// 2. **WRONG_CRC** — CRC-32 is computed (caller can compare against expected).
///
/// Returns the computed CRC-32 on success, or an error if the size is wrong.
pub fn validate_raw_tune_for_ecu(
    data: &[u8],
    engine_family: EngineFamily,
) -> Result<u32, CanaryError> {
    let ecu_type = EcuType::from_engine_family(engine_family);
    let map = ecu_type.memory_map();
    let cal = map
        .calibration_sector()
        .ok_or_else(|| CanaryError::Internal("no calibration sector for this ECU".into()))?;
    if data.len() != cal.size as usize {
        return Err(CanaryError::InvalidTuneFile {
            reason: format!(
                "File size {} does not match {} calibration size {} (WRONG_BINSIZE)",
                data.len(),
                engine_family,
                cal.size
            ),
        });
    }
    Ok(crc32(data))
}

/// Validate that a tune file (APEX container) targets the specified engine family
/// and has the correct calibration size for that ECU.
pub fn validate_tune_for_ecu(data: &[u8], engine_family: EngineFamily) -> Result<(), CanaryError> {
    let tune = parse_tune(data)?;
    if tune.metadata.engine_family != engine_family {
        return Err(CanaryError::TuneEcuMismatch {
            tune_target: format!("{}", tune.metadata.engine_family),
            ecu_id: format!("{}", engine_family),
        });
    }
    let ecu_type = EcuType::from_engine_family(engine_family);
    let map = ecu_type.memory_map();
    let cal = map
        .calibration_sector()
        .ok_or_else(|| CanaryError::Internal("no calibration sector for this ECU".into()))?;
    if tune.calibration_data.len() as u32 != cal.size {
        return Err(CanaryError::InvalidTuneFile {
            reason: format!(
                "Tune calibration size {} does not match ECU calibration size {}",
                tune.calibration_data.len(),
                cal.size
            ),
        });
    }
    Ok(())
}

/// Extract VIN from calibration data at the given ROM-specific offset.
///
/// VIN is typically a 17-byte ASCII string embedded in the calibration region.
/// The offset is ROM-specific and must be looked up from the patch database.
/// Returns `None` if the offset is out of bounds or data is not valid ASCII.
pub fn extract_vin(calibration_data: &[u8], vin_offset: usize) -> Option<String> {
    const VIN_LENGTH: usize = 17;
    if vin_offset + VIN_LENGTH > calibration_data.len() {
        return None;
    }
    let vin_bytes = &calibration_data[vin_offset..vin_offset + VIN_LENGTH];
    // VIN characters: A-Z (except I, O, Q), 0-9
    if vin_bytes
        .iter()
        .all(|&b| b.is_ascii_alphanumeric() && b != b'I' && b != b'O' && b != b'Q')
    {
        Some(String::from_utf8_lossy(vin_bytes).into_owned())
    } else {
        None
    }
}

/// Check if the VIN in the tune data matches the expected vehicle VIN.
///
/// Returns `Ok(())` if they match, or `Err` with VIN_MISMATCH error.
pub fn validate_vin(
    calibration_data: &[u8],
    vin_offset: usize,
    expected_vin: &str,
) -> Result<(), CanaryError> {
    match extract_vin(calibration_data, vin_offset) {
        Some(map_vin) if map_vin == expected_vin => Ok(()),
        Some(map_vin) => Err(CanaryError::InvalidTuneFile {
            reason: format!(
                "Car VIN doesn't match the map VIN. Map VIN: {}, expected: {} (VIN_MISMATCH)",
                map_vin, expected_vin
            ),
        }),
        None => Err(CanaryError::InvalidTuneFile {
            reason: format!(
                "Could not extract VIN at offset 0x{:X} in calibration data",
                vin_offset
            ),
        }),
    }
}

// ---------------------------------------------------------------------------
// RSA Signature Verification (OTS Maps)
// ---------------------------------------------------------------------------

/// RSA signature data for OTS (Off-The-Shelf) maps.
///
/// OTS maps distributed by flasher vendors carry RSA signatures for
/// authenticity verification. Custom/tuner maps do NOT have signatures.
///
/// From RE: BouncyCastle RSA verification with `SignatureData` / `VerifyData`.
#[derive(Debug, Clone)]
pub struct RsaSignature {
    /// The raw signature bytes (typically 256 bytes for RSA-2048).
    pub signature: Vec<u8>,
    /// The public key modulus used for verification.
    pub modulus: Vec<u8>,
    /// The public key exponent (typically 65537 / 0x10001).
    pub exponent: u32,
}

/// Result of RSA signature verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureVerifyResult {
    /// Signature is valid — map is authentic.
    Valid,
    /// Signature is invalid — map has been tampered with.
    Invalid,
    /// No signature present (custom/tuner map — verification skipped).
    NotPresent,
    /// Verification could not be performed (missing key, unsupported format).
    Unsupported,
}

impl std::fmt::Display for SignatureVerifyResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Valid => write!(f, "Signature valid"),
            Self::Invalid => write!(f, "Signature invalid — map may be tampered"),
            Self::NotPresent => write!(f, "No signature (custom/tuner map)"),
            Self::Unsupported => write!(f, "Signature verification unsupported"),
        }
    }
}

/// Verify an RSA PKCS#1 v1.5 signature over calibration data.
///
/// Computes SHA-256 of `calibration_data` and verifies the signature
/// against the provided RSA public key (modulus + exponent).
///
/// Returns `NotPresent` if no signature is provided (custom/tuner maps),
/// `Valid` if verification succeeds, `Invalid` if it fails, or
/// `Unsupported` if the key material is malformed.
pub fn verify_rsa_signature(
    calibration_data: &[u8],
    signature: Option<&RsaSignature>,
) -> SignatureVerifyResult {
    use rsa::Pkcs1v15Sign;
    use sha2::Digest;

    let sig = match signature {
        None => return SignatureVerifyResult::NotPresent,
        Some(s) => s,
    };

    if sig.signature.is_empty() || sig.modulus.is_empty() {
        return SignatureVerifyResult::Unsupported;
    }

    let n = rsa::BigUint::from_bytes_be(&sig.modulus);
    let e = rsa::BigUint::from(sig.exponent);

    let pub_key = match rsa::RsaPublicKey::new(n, e) {
        Ok(k) => k,
        Err(_) => return SignatureVerifyResult::Unsupported,
    };

    let hash = sha2::Sha256::digest(calibration_data);
    let scheme = Pkcs1v15Sign::new::<sha2::Sha256>();

    match pub_key.verify(scheme, &hash, &sig.signature) {
        Ok(()) => SignatureVerifyResult::Valid,
        Err(_) => SignatureVerifyResult::Invalid,
    }
}

/// Recalculate CRC-32 after applying flash options to calibration data.
///
/// From RE: `CORRECT_CRC_FAIL` — "Failed to correct the CRC/RSA."
/// After patching options, the CRC must be recomputed. RSA re-signing
/// is not possible without the private key (only relevant for OTS maps).
pub fn recalculate_crc(calibration_data: &[u8]) -> u32 {
    crc32(calibration_data)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_empty() {
        assert_eq!(crc32(&[]), 0x0000_0000);
    }

    #[test]
    fn crc32_known_value() {
        // CRC-32 of "123456789" = 0xCBF43926
        let data = b"123456789";
        assert_eq!(crc32(data), 0xCBF4_3926);
    }

    #[test]
    fn validate_rejects_empty_file() {
        let result = validate_tune(&[]);
        assert!(!result.is_valid);
        assert_eq!(result.errors.len(), 1);
        assert_eq!(result.errors[0].code, ValidationErrorCode::FileTooSmall);
    }

    #[test]
    fn validate_raw_warns_no_header() {
        let data = vec![0u8; 32];
        let result = validate_tune(&data);
        assert!(result.is_valid);
        assert!(!result.warnings.is_empty());
    }

    #[test]
    fn parse_rejects_small_file() {
        let result = parse_tune(&[0u8; 3]);
        assert!(result.is_err());
    }

    #[test]
    fn parse_apex_format_roundtrip() {
        let cal = vec![0x11u8; 100];
        let built = build_apex_tune(&cal, EngineFamily::B58);
        assert_eq!(detect_format(&built), Some(TuneFormat::Apex));
        let parsed = parse_tune(&built).expect("parse APEX");
        assert_eq!(parsed.metadata.engine_family, EngineFamily::B58);
        assert_eq!(parsed.calibration_data, cal);
        assert_eq!(parsed.format, TuneFormat::Apex);
        assert_eq!(parsed.crc32, crc32(&cal));
    }

    #[test]
    fn crc32_streaming_matches_one_shot() {
        let data: Vec<u8> = (0..=255u8).collect();
        let expected = crc32(&data);
        let mut h = Crc32::new();
        h.update(&data[..10]);
        h.update(&data[10..200]);
        h.update(&data[200..]);
        assert_eq!(h.finalize(), expected);
    }

    #[test]
    fn validate_apex_format() {
        let cal = vec![0x22u8; 64];
        let built = build_apex_tune(&cal, EngineFamily::N55);
        let result = validate_tune(&built);
        assert!(result.is_valid, "{:?}", result.errors);
        assert!(result.warnings.is_empty());
    }

    #[test]
    fn validate_apex_bad_crc() {
        let cal = vec![0x22u8; 64];
        let mut built = build_apex_tune(&cal, EngineFamily::N55);
        // Corrupt a byte in the payload
        built[HEADER_SIZE] ^= 0xFF;
        let result = validate_tune(&built);
        assert!(!result.is_valid);
        assert!(result
            .errors
            .iter()
            .any(|e| e.code == ValidationErrorCode::WrongCrc));
    }

    #[test]
    fn validate_tune_for_ecu_b58_size() {
        let ecu_type = EcuType::from_engine_family(EngineFamily::B58);
        let cal_size = ecu_type.memory_map().calibration_sector().unwrap().size;
        let cal = vec![0u8; cal_size as usize];
        let built = build_apex_tune(&cal, EngineFamily::B58);
        assert!(validate_tune_for_ecu(&built, EngineFamily::B58).is_ok());
        let wrong_size = vec![0u8; (cal_size as usize) + 1];
        let built_wrong = build_apex_tune(&wrong_size, EngineFamily::B58);
        assert!(validate_tune_for_ecu(&built_wrong, EngineFamily::B58).is_err());
    }

    #[test]
    fn parse_tune_raw_b58() {
        let ecu_type = EcuType::from_engine_family(EngineFamily::B58);
        let cal_size = ecu_type.memory_map().calibration_sector().unwrap().size;
        let cal = vec![0xAB; cal_size as usize];
        let tune = parse_tune_raw(&cal, EngineFamily::B58).expect("parse_tune_raw");
        assert_eq!(tune.metadata.engine_family, EngineFamily::B58);
        assert_eq!(tune.calibration_data.len(), cal_size as usize);
        assert_eq!(tune.format, TuneFormat::Raw);
        assert_eq!(tune.crc32, crc32(&cal));
    }

    #[test]
    fn parse_tune_raw_wrong_size() {
        let result = parse_tune_raw(&[0u8; 100], EngineFamily::B58);
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("WRONG_BINSIZE"));
    }

    #[test]
    fn validate_raw_tune_for_ecu_b58() {
        let ecu_type = EcuType::from_engine_family(EngineFamily::B58);
        let cal_size = ecu_type.memory_map().calibration_sector().unwrap().size;
        let cal = vec![0xCD; cal_size as usize];
        let crc = validate_raw_tune_for_ecu(&cal, EngineFamily::B58).expect("validate raw");
        assert_eq!(crc, crc32(&cal));
    }

    #[test]
    fn validate_raw_tune_wrong_size() {
        let result = validate_raw_tune_for_ecu(&[0u8; 42], EngineFamily::B58);
        assert!(result.is_err());
    }

    #[test]
    fn extract_vin_valid() {
        let mut cal = vec![0u8; 256];
        let vin = b"WBAPH5C55BA123456";
        cal[0x80..0x80 + 17].copy_from_slice(vin);
        let result = extract_vin(&cal, 0x80);
        assert_eq!(result.as_deref(), Some("WBAPH5C55BA123456"));
    }

    #[test]
    fn extract_vin_invalid_chars() {
        let mut cal = vec![0u8; 256];
        // Contains 'O' which is invalid in VIN
        cal[0x80..0x80 + 17].copy_from_slice(b"WBAOH5C55BA123456");
        let result = extract_vin(&cal, 0x80);
        assert!(result.is_none());
    }

    #[test]
    fn validate_vin_match() {
        let mut cal = vec![0u8; 256];
        cal[0x80..0x80 + 17].copy_from_slice(b"WBAPH5C55BA123456");
        assert!(validate_vin(&cal, 0x80, "WBAPH5C55BA123456").is_ok());
    }

    #[test]
    fn validate_vin_mismatch() {
        let mut cal = vec![0u8; 256];
        cal[0x80..0x80 + 17].copy_from_slice(b"WBAPH5C55BA123456");
        let result = validate_vin(&cal, 0x80, "WBAPH5C55BA999999");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("VIN_MISMATCH"));
    }

    // -- Multi-engine-family tests --

    #[test]
    fn parse_tune_raw_n54() {
        let ecu_type = EcuType::from_engine_family(EngineFamily::N54);
        let cal_size = ecu_type.memory_map().calibration_sector().unwrap().size;
        let cal = vec![0xBB; cal_size as usize];
        let tune = parse_tune_raw(&cal, EngineFamily::N54).expect("parse_tune_raw N54");
        assert_eq!(tune.metadata.engine_family, EngineFamily::N54);
        assert_eq!(tune.format, TuneFormat::Raw);
    }

    #[test]
    fn parse_tune_raw_n55() {
        let ecu_type = EcuType::from_engine_family(EngineFamily::N55);
        let cal_size = ecu_type.memory_map().calibration_sector().unwrap().size;
        let cal = vec![0xCC; cal_size as usize];
        let tune = parse_tune_raw(&cal, EngineFamily::N55).expect("parse_tune_raw N55");
        assert_eq!(tune.metadata.engine_family, EngineFamily::N55);
    }

    #[test]
    fn parse_tune_raw_s58() {
        let ecu_type = EcuType::from_engine_family(EngineFamily::S58);
        let cal_size = ecu_type.memory_map().calibration_sector().unwrap().size;
        let cal = vec![0xDD; cal_size as usize];
        let tune = parse_tune_raw(&cal, EngineFamily::S58).expect("parse_tune_raw S58");
        assert_eq!(tune.metadata.engine_family, EngineFamily::S58);
    }

    #[test]
    fn apex_roundtrip_all_families() {
        let families = [
            EngineFamily::B58,
            EngineFamily::N54,
            EngineFamily::N55,
            EngineFamily::S55,
            EngineFamily::S58,
            EngineFamily::S63,
            EngineFamily::N13,
            EngineFamily::B48Gen2,
        ];
        for family in &families {
            let cal = vec![0x42u8; 128];
            let built = build_apex_tune(&cal, *family);
            let parsed = parse_tune(&built).unwrap_or_else(|e| {
                panic!("parse APEX for {family} failed: {e}");
            });
            assert_eq!(parsed.metadata.engine_family, *family);
            assert_eq!(parsed.calibration_data, cal);
        }
    }

    #[test]
    fn detect_format_raw_returns_none() {
        assert!(detect_format(&[0x00, 0x00, 0x00, 0x00]).is_none());
        assert!(detect_format(&[0xFF, 0xFF, 0xFF, 0xFF]).is_none());
    }

    #[test]
    fn detect_format_apex_returns_some() {
        let data = build_apex_tune(&[0; 32], EngineFamily::B58);
        assert_eq!(detect_format(&data), Some(TuneFormat::Apex));
    }

    #[test]
    fn detect_format_short_returns_none() {
        assert!(detect_format(&[0x41, 0x50]).is_none());
    }

    #[test]
    fn validate_tune_for_ecu_wrong_family() {
        let cal = vec![0u8; 100];
        let built = build_apex_tune(&cal, EngineFamily::N54);
        let result = validate_tune_for_ecu(&built, EngineFamily::B58);
        assert!(result.is_err());
        let msg = result.unwrap_err().to_string();
        assert!(msg.contains("mismatch"), "got: {msg}");
    }

    #[test]
    fn build_apex_tune_header_layout() {
        let cal = vec![0xAA; 64];
        let built = build_apex_tune(&cal, EngineFamily::B58);
        // Check header structure
        assert_eq!(&built[0..4], b"APEX");
        assert_eq!(built[4], 1); // version
        assert_eq!(&built[5..8], &[0, 0, 0]); // reserved
        assert_eq!(built[8], EngineFamily::B58.as_byte());
        let size = u32::from_le_bytes([built[9], built[10], built[11], built[12]]);
        assert_eq!(size, 64);
        let stored_crc = u32::from_le_bytes([built[13], built[14], built[15], built[16]]);
        assert_eq!(stored_crc, crc32(&cal));
        assert_eq!(&built[17..], &cal[..]);
    }

    #[test]
    fn extract_vin_at_end_of_buffer() {
        let mut cal = vec![0u8; 20];
        cal[3..20].copy_from_slice(b"WBAPH5C55BA123456");
        assert_eq!(extract_vin(&cal, 3).as_deref(), Some("WBAPH5C55BA123456"));
    }

    #[test]
    fn extract_vin_out_of_bounds() {
        let cal = vec![0u8; 10];
        assert!(extract_vin(&cal, 0).is_none());
    }

    #[test]
    fn crc32_different_data_different_checksum() {
        let a = crc32(&[0x00; 100]);
        let b = crc32(&[0xFF; 100]);
        assert_ne!(a, b);
    }

    #[test]
    fn write_type_serde_roundtrip() {
        let types = [
            WriteType::Full,
            WriteType::Long,
            WriteType::Map,
            WriteType::StockMap,
            WriteType::StockEraseUnlock,
            WriteType::StockKeepUnlock,
        ];
        for wt in &types {
            let json = serde_json::to_string(wt).expect("serialize");
            let decoded: WriteType = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(&decoded, wt);
        }
    }

    #[test]
    fn tune_metadata_serde_roundtrip() {
        let meta = TuneMetadata {
            engine_family: EngineFamily::B58,
            rom_version: "8631711".into(),
            name: Some("Stage 2".into()),
            author: Some("TestTuner".into()),
            description: Some("Test tune".into()),
            vin: Some("WBAPH5C55BA123456".into()),
        };
        let json = serde_json::to_string(&meta).expect("serialize");
        let decoded: TuneMetadata = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded.name.as_deref(), Some("Stage 2"));
        assert_eq!(decoded.vin.as_deref(), Some("WBAPH5C55BA123456"));
    }

    #[test]
    fn validation_error_code_equality() {
        assert_eq!(
            ValidationErrorCode::WrongBinSize,
            ValidationErrorCode::WrongBinSize
        );
        assert_ne!(
            ValidationErrorCode::WrongBinSize,
            ValidationErrorCode::WrongCrc
        );
    }

    #[test]
    fn verify_rsa_no_signature() {
        let data = vec![0u8; 100];
        let result = verify_rsa_signature(&data, None);
        assert_eq!(result, SignatureVerifyResult::NotPresent);
    }

    #[test]
    fn verify_rsa_with_invalid_key_material() {
        let data = vec![0u8; 100];
        let sig = RsaSignature {
            signature: vec![0xAB; 256],
            modulus: vec![0xCD; 256],
            exponent: 65537,
        };
        let result = verify_rsa_signature(&data, Some(&sig));
        // Garbage modulus can't form a valid RSA key
        assert!(
            result == SignatureVerifyResult::Unsupported || result == SignatureVerifyResult::Invalid,
            "expected Unsupported or Invalid for garbage key, got: {result}"
        );
    }

    #[test]
    fn verify_rsa_empty_signature_unsupported() {
        let data = vec![0u8; 100];
        let sig = RsaSignature {
            signature: vec![],
            modulus: vec![0x01; 256],
            exponent: 65537,
        };
        assert_eq!(verify_rsa_signature(&data, Some(&sig)), SignatureVerifyResult::Unsupported);
    }

    #[test]
    fn verify_rsa_valid_signature() {
        use rsa::traits::PublicKeyParts;
        use rsa::Pkcs1v15Sign;
        use sha2::Digest;

        let mut rng = rsa::rand_core::OsRng;
        let priv_key = rsa::RsaPrivateKey::new(&mut rng, 2048).unwrap();
        let pub_key = priv_key.to_public_key();

        let cal_data = b"test calibration data for RSA verification";
        let hash = sha2::Sha256::digest(cal_data);
        let scheme = Pkcs1v15Sign::new::<sha2::Sha256>();
        let raw_sig = priv_key.sign(scheme, &hash).unwrap();

        let n_bytes = pub_key.n().to_bytes_be();
        let sig = RsaSignature {
            signature: raw_sig,
            modulus: n_bytes,
            exponent: 65537,
        };

        assert_eq!(verify_rsa_signature(cal_data, Some(&sig)), SignatureVerifyResult::Valid);
    }

    #[test]
    fn verify_rsa_tampered_data_invalid() {
        use rsa::traits::PublicKeyParts;
        use rsa::Pkcs1v15Sign;
        use sha2::Digest;

        let mut rng = rsa::rand_core::OsRng;
        let priv_key = rsa::RsaPrivateKey::new(&mut rng, 2048).unwrap();
        let pub_key = priv_key.to_public_key();

        let cal_data = b"original calibration data";
        let hash = sha2::Sha256::digest(cal_data);
        let scheme = Pkcs1v15Sign::new::<sha2::Sha256>();
        let raw_sig = priv_key.sign(scheme, &hash).unwrap();

        let n_bytes = pub_key.n().to_bytes_be();
        let sig = RsaSignature {
            signature: raw_sig,
            modulus: n_bytes,
            exponent: 65537,
        };

        let tampered = b"tampered calibration data!";
        assert_eq!(verify_rsa_signature(tampered, Some(&sig)), SignatureVerifyResult::Invalid);
    }

    #[test]
    fn signature_verify_result_display() {
        assert_eq!(
            format!("{}", SignatureVerifyResult::Valid),
            "Signature valid"
        );
        assert_eq!(
            format!("{}", SignatureVerifyResult::NotPresent),
            "No signature (custom/tuner map)"
        );
    }

    #[test]
    fn recalculate_crc_matches() {
        let data = vec![0x42u8; 256];
        assert_eq!(recalculate_crc(&data), crc32(&data));
    }
}
