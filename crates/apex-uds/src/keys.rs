//! Concrete key derivation implementations per ECU family.
//!
//! Verification status:
//! - **MG1 supplier access (0x11/0x12): VERIFIED** from managed IL recovery
//!   (`GetL3Key` + `ComputeRSAKeyBigIntegerModPow` pipeline). The BTLD-major
//!   key table itself is BMW-recovered material and is **not distributed in
//!   this repository** — see [`mg1_l3_key_table`] for how to supply your own.
//! - **MSD80 XOR** and **CRC programming-level flows** remain unverified
//!   without hardware acceptance tests.

use crate::security_access::{KeyDerivation, SecurityAlgorithm};
use apex_common::{CanaryError, EngineFamily};
use std::sync::OnceLock;
use rsa::BigUint;

// --- XOR algorithm (MSD80 / MSD81, N54) --------------------------------------
// key = ((seed ^ 0x5A3C) + 0x7F1B) & 0xFFFF, output 2 bytes big-endian. UNVERIFIED.
const XOR_SEED_XOR: u16 = 0x5A3C;
const XOR_ADD: u16 = 0x7F1B;

/// MSD80 / MSD81 (N54) — XOR-based 2-byte seed/key.
///
/// `key = ((seed ^ 0x5A3C) + 0x7F1B) & 0xFFFF`, output as 2 bytes big-endian.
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

// --- CRC-style algorithm (MEVD17.2, MG1 programming-level placeholder, MD1) --
// 32-bit LFSR, polynomial 0x04C11DB7, 32 rounds. UNVERIFIED — hardware test required.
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

/// CRC-style 4-byte seed/key derivation used by MEVD17.2 and MD1 ECU families.
///
/// This implementation is also currently used as a programming-level placeholder
/// for MG1 `0x01/0x02` until hardware acceptance confirms exact behavior.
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

/// Create a [`Crc32KeyDerivation`] for MG1 programming-level placeholder flow.
pub fn mg1_key_derivation() -> Crc32KeyDerivation {
    Crc32KeyDerivation::new(EngineFamily::B58)
}

/// Create a [`Crc32KeyDerivation`] for MD1 (S58).
pub fn md1_key_derivation() -> Crc32KeyDerivation {
    Crc32KeyDerivation::new(EngineFamily::S58)
}

// --- MG1 supplier RSA algorithm (verified from managed IL) --------------------

/// Default 4-byte tester ID used in MG1 supplier-level security access request.
const MG1_SUPPLIER_TESTER_ID: [u8; 4] = [0xFF, 0xFF, 0xFF, 0xFF];
const MG1_SUPPLIER_SEED_LEN: usize = 8;
const WORD_BYTES: usize = 4;

/// Loads the BTLD-major -> `(modulus_hex, private_exponent_hex)` table used by
/// `GetL3Key`. This table is BMW's own recovered cryptographic key material
/// and is intentionally **not shipped in this repository** — you need to
/// source it yourself (e.g. by recovering it from your own licensed copy of
/// the vendor flasher) and point `APEX_MG1_L3_KEY_TABLE_PATH` at a CSV in the
/// format `major_hex,modulus_hex,private_exponent_hex` (header row skipped).
fn mg1_l3_key_table() -> Result<&'static str, CanaryError> {
    static TABLE: OnceLock<Option<String>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        std::env::var("APEX_MG1_L3_KEY_TABLE_PATH")
            .ok()
            .and_then(|path| std::fs::read_to_string(path).ok())
    });
    table.as_deref().ok_or_else(|| {
        CanaryError::Internal(
            "MG1 L3 key table not found. This repository does not include BMW's \
             recovered seed/key table — set APEX_MG1_L3_KEY_TABLE_PATH to your own \
             CSV (format: major_hex,modulus_hex,private_exponent_hex)."
                .to_string(),
        )
    })
}

fn parse_u32_hex(input: &str) -> Option<u32> {
    let s = input.trim();
    let s = s
        .strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .unwrap_or(s);
    u32::from_str_radix(s, 16).ok()
}

fn lookup_mg1_l3_key(table_csv: &str, btld_major_id: u32) -> Option<(String, String)> {
    for line in table_csv.lines().skip(1) {
        let mut parts = line.splitn(3, ',');
        let major_hex = parts.next()?;
        let modulus_hex = parts.next()?;
        let private_exponent_hex = parts.next()?;

        let Some(major) = parse_u32_hex(major_hex) else {
            continue;
        };
        if major == btld_major_id {
            return Some((modulus_hex.to_string(), private_exponent_hex.to_string()));
        }
    }
    None
}

fn parse_biguint_hex(label: &str, input: &str) -> Result<BigUint, CanaryError> {
    BigUint::parse_bytes(input.as_bytes(), 16).ok_or_else(|| {
        CanaryError::Internal(format!(
            "failed to parse {label} as hex big integer (len={})",
            input.len()
        ))
    })
}

fn btld_major_bytes_of(btld_id: &[u8]) -> Result<[u8; 4], CanaryError> {
    if btld_id.len() < 5 {
        return Err(CanaryError::Internal(format!(
            "MG1 supplier RSA requires btld_id length >= 5, got {}",
            btld_id.len()
        )));
    }
    Ok([btld_id[1], btld_id[2], btld_id[3], btld_id[4]])
}

fn btld_major_id_of(btld_id: &[u8]) -> Result<u32, CanaryError> {
    Ok(u32::from_be_bytes(btld_major_bytes_of(btld_id)?))
}

fn reverse_word_order_4(input: &[u8]) -> Result<Vec<u8>, CanaryError> {
    if !input.len().is_multiple_of(WORD_BYTES) {
        return Err(CanaryError::Internal(format!(
            "word-swap requires len divisible by {WORD_BYTES}, got {}",
            input.len()
        )));
    }
    let words = input.len() / WORD_BYTES;
    let mut out = vec![0u8; input.len()];
    for word in 0..words {
        let src_start = input.len() - (word + 1) * WORD_BYTES;
        let dst_start = word * WORD_BYTES;
        out[dst_start..dst_start + WORD_BYTES]
            .copy_from_slice(&input[src_start..src_start + WORD_BYTES]);
    }
    Ok(out)
}

/// Derive MG1 supplier-level key (SecurityAccess 0x11/0x12) with explicit tester ID.
///
/// Verified algorithm (managed IL):
/// 1. `btld_major = (btld[1] << 24) | (btld[2] << 16) | (btld[3] << 8) | btld[4]`
/// 2. Lookup `(modulus, private_exponent)` from `GetL3Key(btld_major)`
/// 3. Build 16-byte hash input: `[tester_id(4) | btld_major_bytes(4) | seed(8)]`
/// 4. `m = BigInt(reverse(MD5(hash_input)))`
/// 5. `sig = m^d mod n`
/// 6. Left-pad `sig` to 4-byte boundary if needed
/// 7. Reverse order of 4-byte words in `sig`
/// 8. Return `[0x00, 0x00, 0x00, sig_words, sig...]`
pub fn mg1_supplier_rsa_key_with_tester_id(
    tester_id: [u8; 4],
    btld_id: &[u8],
    seed: &[u8],
) -> Result<Vec<u8>, CanaryError> {
    let table = mg1_l3_key_table()?;
    mg1_supplier_rsa_key_with_table(table, tester_id, btld_id, seed)
}

fn mg1_supplier_rsa_key_with_table(
    table_csv: &str,
    tester_id: [u8; 4],
    btld_id: &[u8],
    seed: &[u8],
) -> Result<Vec<u8>, CanaryError> {
    if seed.len() != MG1_SUPPLIER_SEED_LEN {
        return Err(CanaryError::Internal(format!(
            "MG1 supplier RSA expects 8-byte seed, got {}",
            seed.len()
        )));
    }

    let btld_major_id = btld_major_id_of(btld_id)?;
    let btld_major_bytes = btld_major_bytes_of(btld_id)?;

    let (modulus_hex, private_exponent_hex) =
        lookup_mg1_l3_key(table_csv, btld_major_id).ok_or_else(|| {
            CanaryError::Internal(format!(
                "no MG1 L3 key for btld major id 0x{btld_major_id:08X}"
            ))
        })?;

    let modulus = parse_biguint_hex("modulus", &modulus_hex)?;
    let private_exponent = parse_biguint_hex("private exponent", &private_exponent_hex)?;

    let mut hash_input = [0u8; 16];
    hash_input[0..4].copy_from_slice(&tester_id);
    hash_input[4..8].copy_from_slice(&btld_major_bytes);
    hash_input[8..16].copy_from_slice(seed);

    let mut md5_bytes = md5::compute(hash_input).0;
    md5_bytes.reverse();

    let m = BigUint::from_bytes_be(&md5_bytes);
    let mut signature = m.modpow(&private_exponent, &modulus).to_bytes_be();

    if !signature.len().is_multiple_of(WORD_BYTES) {
        let new_len = (signature.len() / WORD_BYTES + 1) * WORD_BYTES;
        let mut padded = vec![0u8; new_len];
        let offset = WORD_BYTES - (signature.len() % WORD_BYTES);
        padded[offset..].copy_from_slice(&signature);
        signature = padded;
    }

    let signature = reverse_word_order_4(&signature)?;
    let words = signature.len() / WORD_BYTES;
    if words > u8::MAX as usize {
        return Err(CanaryError::Internal(format!(
            "MG1 supplier RSA signature too large: {} bytes",
            signature.len()
        )));
    }

    let mut key = vec![0u8; WORD_BYTES + signature.len()];
    key[3] = words as u8;
    key[WORD_BYTES..].copy_from_slice(&signature);
    Ok(key)
}

/// Derive MG1 supplier-level key using default tester ID `FF FF FF FF`.
pub fn mg1_supplier_rsa_key(btld_id: &[u8], seed: &[u8]) -> Result<Vec<u8>, CanaryError> {
    mg1_supplier_rsa_key_with_tester_id(MG1_SUPPLIER_TESTER_ID, btld_id, seed)
}

/// Key derivation implementation for MG1 supplier-level security access (0x11/0x12).
#[derive(Debug, Clone)]
pub struct Mg1SupplierRsaKeyDerivation {
    tester_id: [u8; 4],
    btld_id: Vec<u8>,
}

impl Mg1SupplierRsaKeyDerivation {
    /// Build derivation with default tester ID `FF FF FF FF`.
    pub fn new(btld_id: impl Into<Vec<u8>>) -> Self {
        Self {
            tester_id: MG1_SUPPLIER_TESTER_ID,
            btld_id: btld_id.into(),
        }
    }

    /// Build derivation with explicit tester ID.
    pub fn with_tester_id(btld_id: impl Into<Vec<u8>>, tester_id: [u8; 4]) -> Self {
        Self {
            tester_id,
            btld_id: btld_id.into(),
        }
    }
}

impl KeyDerivation for Mg1SupplierRsaKeyDerivation {
    fn derive_key(&self, seed: &[u8]) -> Result<Vec<u8>, CanaryError> {
        mg1_supplier_rsa_key_with_tester_id(self.tester_id, &self.btld_id, seed)
    }

    fn request_seed_payload(&self) -> Option<Vec<u8>> {
        Some(self.tester_id.to_vec())
    }

    fn algorithm(&self) -> SecurityAlgorithm {
        SecurityAlgorithm::Mg1SupplierRsa
    }

    fn engine_family(&self) -> EngineFamily {
        EngineFamily::B58
    }
}

/// Create a [`Mg1SupplierRsaKeyDerivation`] (MG1 0x11/0x12 flow).
pub fn mg1_supplier_key_derivation(btld_id: impl Into<Vec<u8>>) -> Mg1SupplierRsaKeyDerivation {
    Mg1SupplierRsaKeyDerivation::new(btld_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_hex(s: &str) -> Vec<u8> {
        let s = s.trim();
        assert!(s.len() % 2 == 0, "hex length must be even");
        let mut out = Vec::with_capacity(s.len() / 2);
        let bytes = s.as_bytes();
        for i in (0..bytes.len()).step_by(2) {
            let hi = (bytes[i] as char).to_digit(16).expect("invalid hex") as u8;
            let lo = (bytes[i + 1] as char).to_digit(16).expect("invalid hex") as u8;
            out.push((hi << 4) | lo);
        }
        out
    }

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
        for factory in [
            mg1_key_derivation,
            mevd172_key_derivation,
            md1_key_derivation,
        ] {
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

    #[test]
    fn mg1_btld_major_parsing() {
        let btld = [0xAA, 0x00, 0x00, 0x03, 0x0A, 0x11, 0x22, 0x33];
        assert_eq!(
            btld_major_bytes_of(&btld).unwrap(),
            [0x00, 0x00, 0x03, 0x0A]
        );
        assert_eq!(btld_major_id_of(&btld).unwrap(), 0x0000_030A);
    }

    #[test]
    fn word_swap_reverses_u32_word_order() {
        let input = decode_hex("0102030405060708090a0b0c0d0e0f10");
        let out = reverse_word_order_4(&input).unwrap();
        assert_eq!(out, decode_hex("0d0e0f10090a0b0c0506070801020304"));
    }

    /// Locally-generated 1024-bit test-only RSA keypair, unrelated to any
    /// real BMW key material. Used purely to exercise the derivation math
    /// (MD5 -> modpow -> pad -> word-swap) end to end.
    const TEST_L3_KEY_TABLE: &str = "major_hex,modulus_hex,private_exponent_hex\n\
        00001234,\
        bab8cd793175984554c38fd010f2a35e77a0a2e6b692b5266283c2fdacea7814edfe769a015a459c034941d4f32a1df75b4dd838894db277a80c37dc4ab882695955f5db9b9e6cdc85c2e40e4fb9ad8cb8a07fc1499b9ed0ea3bb2fdd154a340e2768045c0185fc792049765f41af15c19c68dc445466c57f29b1085ac95a879,\
        aca72adf705b5314709f6fc02d9b9e72405d59a3c997f846e8fafaf743c77e87a3d51267aeee80c514c8cd45921f149c5f61a8980665c0ab21c94271c0e9c132fee2ef304125a3568679a5b342e535410d20771582c6a3339ca57030618199809797bfd3ffe4a05425f3fc580a7f88dc0cb9700944fdfee37005d273b8435bf1\n";

    #[test]
    fn mg1_supplier_derivation_matches_test_vector() {
        let btld = [0x00, 0x00, 0x00, 0x12, 0x34, 0x00, 0x00, 0x00];
        let seed = decode_hex("0123456789abcdef");
        let key = mg1_supplier_rsa_key_with_table(
            TEST_L3_KEY_TABLE,
            [0xFF, 0xFF, 0xFF, 0xFF],
            &btld,
            &seed,
        )
        .unwrap();
        let expected = decode_hex(
            "0000002012b73bad7dc006ac2a71585841ee21483214116effa49e31c7e5486437ce\
             7633927bc47dea55387b1380934efa9b6f1bcd94a18e91ec1ad51a456f0be301e5ece\
             22b1c3d71d1708d379aa17c9b82780de6b1e4c2216b88766f7b19b3086a12c1e21e9e\
             8f21ad6b907d363202fead928443f08347c56fc60fe96cfbbc6ec3a5f0",
        );
        assert_eq!(key, expected);
    }

    #[test]
    fn mg1_supplier_missing_table_errors() {
        let btld = [0x00, 0x00, 0x00, 0x03, 0x0A, 0x00, 0x00, 0x00];
        let seed = decode_hex("0123456789abcdef");
        let err = mg1_supplier_rsa_key(&btld, &seed).unwrap_err();
        assert!(format!("{err}").contains("APEX_MG1_L3_KEY_TABLE_PATH"));
    }

    #[test]
    fn mg1_supplier_derivation_provides_request_payload() {
        let d = Mg1SupplierRsaKeyDerivation::new(vec![0x00, 0x00, 0x00, 0x03, 0x0A]);
        assert_eq!(d.request_seed_payload(), Some(vec![0xFF, 0xFF, 0xFF, 0xFF]));
    }
}
