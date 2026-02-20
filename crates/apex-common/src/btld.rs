//! Bootloader (BTLD) identification, version parsing, and security classification.
//!
//! BMW MG1/MD1 ECUs have a bootloader identified by DID 0xF180 (Boot Software
//! Identification). The BTLD version determines the ECU's security level and
//! what kind of unlock is required before OBD flashing.
//!
//! # Security Waves (from MG Flasher documentation)
//!
//! | Wave | Unlock method | Description |
//! |------|---------------|-------------|
//! | 1 | OBD (in-app) | Low-security bootloader, unlockable directly over OBD |
//! | 2 | Bench tools | High-security bootloader, requires bench unlock hardware |
//! | 3 | Specialized service | Newest boot control versions, requires FEMTO / AutoTuner / TAS / 1769 |
//!
//! # Boot Control Version Thresholds (Wave 3)
//!
//! - Gen 1 (SPC / MPC5777M): boot control >= v03.00.81
//! - Gen 2 (Aurix / TC298): boot control >= v04.00.03
//!
//! # Sources
//!
//! - MG Flasher documentation (supported bootloader versions, wave classification)
//! - BM3 `libgojni.so` RE: `checkKnownBtld`, `checkUnlockStatus`, `rBootCtrlVer`,
//!   `bootCtrlVerInt`, `fl5777.isPatched`, SGBM IDs `00001a91` / `00005ba6`
//! - MHD RE: `CheckUnlock_*` string table, `OPS_WIP_*_BTLD` operations

use serde::{Deserialize, Serialize};

/// Parsed bootloader version triplet (e.g., `BTLD-000.001.030` -> `(0, 1, 30)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BootloaderVersion {
    pub major: u16,
    pub minor: u16,
    pub patch: u16,
}

impl BootloaderVersion {
    /// Pack into a single integer: `major * 1_000_000 + minor * 1_000 + patch`.
    ///
    /// Only valid when all components are < 1000 (true for known BMW BTLD
    /// versions). Used for display and serialization, **not** for ordering —
    /// `Ord` uses direct tuple comparison instead.
    pub fn as_int(&self) -> Option<u32> {
        if self.major >= 1000 || self.minor >= 1000 || self.patch >= 1000 {
            return None;
        }
        Some(self.major as u32 * 1_000_000 + self.minor as u32 * 1_000 + self.patch as u32)
    }
}

impl std::fmt::Display for BootloaderVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:03}.{:03}.{:03}", self.major, self.minor, self.patch)
    }
}

impl Ord for BootloaderVersion {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch))
    }
}

impl PartialOrd for BootloaderVersion {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// MG1 hardware generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Mg1Generation {
    /// Gen 1: NXP MPC5777M (SPC core), PowerPC big-endian.
    Gen1Spc,
    /// Gen 2: Infineon AURIX TC298, TriCore little-endian.
    Gen2Aurix,
}

impl std::fmt::Display for Mg1Generation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Gen1Spc => write!(f, "Gen 1 (SPC/MPC5777M)"),
            Self::Gen2Aurix => write!(f, "Gen 2 (Aurix/TC298)"),
        }
    }
}

/// Security wave classification for MG1/MD1 ECUs.
///
/// Determines what kind of unlock method is required. Higher waves
/// indicate stronger security.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SecurityWave {
    /// Low-security bootloader: unlockable directly via OBD.
    Wave1,
    /// High-security bootloader: requires bench unlock tools.
    Wave2,
    /// Newest boot control: requires specialized service (FEMTO, etc.).
    Wave3,
}

impl std::fmt::Display for SecurityWave {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Wave1 => write!(f, "Wave 1 (OBD unlockable)"),
            Self::Wave2 => write!(f, "Wave 2 (bench unlock)"),
            Self::Wave3 => write!(f, "Wave 3 (specialized service)"),
        }
    }
}

/// Security level of a specific bootloader version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BtldSecurityLevel {
    /// Low security: OBD-unlockable (Wave 1).
    Low,
    /// High security: requires bench unlock (Wave 2+).
    High,
}

/// Parsed bootloader identification from DID 0xF180.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootloaderInfo {
    /// Raw DID 0xF180 response string.
    pub raw: String,
    /// Parsed version triplet (if parseable).
    pub version: Option<BootloaderVersion>,
    /// Hardware generation (if determinable from known BTLD list).
    pub generation: Option<Mg1Generation>,
    /// Intrinsic security level of this bootloader version.
    pub security_level: Option<BtldSecurityLevel>,
    /// Whether this BTLD version is in our known-supported list.
    pub is_known: bool,
    /// True when the BTLD version is not in the known database.
    /// The security wave classification is an estimate based on
    /// version ordering heuristics and may be incorrect.
    pub classification_uncertain: bool,
}

impl BootloaderInfo {
    /// Determine the security wave, optionally using boot control version.
    ///
    /// If a boot control version is provided, it is checked against the
    /// Wave 3 threshold for the detected generation. Otherwise, the wave
    /// is determined from the bootloader intrinsic security level.
    pub fn security_wave(&self, boot_ctrl_version: Option<&BootloaderVersion>) -> SecurityWave {
        if let Some(bcv) = boot_ctrl_version {
            if let Some(gen) = self.generation {
                let threshold = wave3_boot_ctrl_threshold(gen);
                if *bcv >= threshold {
                    return SecurityWave::Wave3;
                }
            }
        }

        match self.security_level {
            Some(BtldSecurityLevel::Low) => SecurityWave::Wave1,
            Some(BtldSecurityLevel::High) => SecurityWave::Wave2,
            None => SecurityWave::Wave2,
        }
    }
}

/// Boot control version threshold for Wave 3 classification.
fn wave3_boot_ctrl_threshold(gen: Mg1Generation) -> BootloaderVersion {
    match gen {
        Mg1Generation::Gen1Spc => BootloaderVersion { major: 3, minor: 0, patch: 81 },
        Mg1Generation::Gen2Aurix => BootloaderVersion { major: 4, minor: 0, patch: 3 },
    }
}

// ---------------------------------------------------------------------------
// Known bootloader database
// ---------------------------------------------------------------------------

struct KnownBtld {
    version: BootloaderVersion,
    generation: Mg1Generation,
    security: BtldSecurityLevel,
}

/// Known hardware IDs and their generation mapping.
///
/// Sources:
/// - MG Flasher documentation (Gen 1 IDs: 3072, 3075, 306F, 3080, 3084, 3087)
/// - MG Flasher documentation (Gen 2 IDs: 48DC, 4295, 3E4B, 6198, 5D53, 48D9, 48DB)
/// - MG Flasher APK v478 bootloader assets (additional Gen 2: 3E72, 48D8, 5C11)
/// - BM3 libgojni.so RE (SGBM: 00001a91 = Gen 1 SPC, 00005ba6 = Gen 2 Aurix)
pub const KNOWN_GEN1_HW_IDS: &[u16] = &[0x3072, 0x3075, 0x306F, 0x3080, 0x3084, 0x3087];
pub const KNOWN_GEN2_HW_IDS: &[u16] = &[
    0x48DC, 0x4295, 0x3E4B, 0x3E72, 0x6198, 0x5D53,
    0x48D8, 0x48D9, 0x48DB, 0x5C11,
];

/// Determine the MG1 generation from a hardware ID.
pub fn generation_from_hw_id(hw_id: u16) -> Option<Mg1Generation> {
    if KNOWN_GEN1_HW_IDS.contains(&hw_id) {
        Some(Mg1Generation::Gen1Spc)
    } else if KNOWN_GEN2_HW_IDS.contains(&hw_id) {
        Some(Mg1Generation::Gen2Aurix)
    } else {
        None
    }
}

/// Known Gen 1 (SPC) bootloader versions.
/// Hardware IDs: 3072, 3075, 306F, 3080, 3084, 3087.
/// Source: MG Flasher documentation (updated Jan 2022).
const KNOWN_GEN1_BTLDS: &[KnownBtld] = &[
    // Low Security (Wave 1)
    KnownBtld { version: BootloaderVersion { major: 0, minor: 1, patch: 30 }, generation: Mg1Generation::Gen1Spc, security: BtldSecurityLevel::Low },
    KnownBtld { version: BootloaderVersion { major: 0, minor: 1, patch: 32 }, generation: Mg1Generation::Gen1Spc, security: BtldSecurityLevel::Low },
    // High Security (Wave 2)
    KnownBtld { version: BootloaderVersion { major: 0, minor: 10, patch: 34 }, generation: Mg1Generation::Gen1Spc, security: BtldSecurityLevel::High },
];

/// Known Gen 2 (Aurix) bootloader versions.
/// Hardware IDs: 48DC, 4295, 3E4B, 3E72, 6198, 5D53, 48D8, 48D9, 48DB, 5C11.
/// Sources:
/// - MG Flasher documentation (updated Jan 2022)
/// - MG Flasher APK v478 embedded bootloader binaries (post-2022 additions)
const KNOWN_GEN2_BTLDS: &[KnownBtld] = &[
    // Low Security (Wave 1)
    KnownBtld { version: BootloaderVersion { major: 0, minor: 2, patch: 11 }, generation: Mg1Generation::Gen2Aurix, security: BtldSecurityLevel::Low },
    KnownBtld { version: BootloaderVersion { major: 0, minor: 3, patch: 3 }, generation: Mg1Generation::Gen2Aurix, security: BtldSecurityLevel::Low },
    KnownBtld { version: BootloaderVersion { major: 0, minor: 3, patch: 6 }, generation: Mg1Generation::Gen2Aurix, security: BtldSecurityLevel::Low },
    KnownBtld { version: BootloaderVersion { major: 0, minor: 10, patch: 2 }, generation: Mg1Generation::Gen2Aurix, security: BtldSecurityLevel::Low },
    KnownBtld { version: BootloaderVersion { major: 1, minor: 7, patch: 1 }, generation: Mg1Generation::Gen2Aurix, security: BtldSecurityLevel::Low },
    KnownBtld { version: BootloaderVersion { major: 1, minor: 9, patch: 3 }, generation: Mg1Generation::Gen2Aurix, security: BtldSecurityLevel::Low },
    KnownBtld { version: BootloaderVersion { major: 1, minor: 11, patch: 1 }, generation: Mg1Generation::Gen2Aurix, security: BtldSecurityLevel::Low },
    KnownBtld { version: BootloaderVersion { major: 1, minor: 20, patch: 1 }, generation: Mg1Generation::Gen2Aurix, security: BtldSecurityLevel::Low },
    // High Security (Wave 2+)
    KnownBtld { version: BootloaderVersion { major: 0, minor: 5, patch: 1 }, generation: Mg1Generation::Gen2Aurix, security: BtldSecurityLevel::High },
    KnownBtld { version: BootloaderVersion { major: 0, minor: 9, patch: 3 }, generation: Mg1Generation::Gen2Aurix, security: BtldSecurityLevel::High },  // from APK v478: HW 48D8, 5C11
    KnownBtld { version: BootloaderVersion { major: 0, minor: 10, patch: 4 }, generation: Mg1Generation::Gen2Aurix, security: BtldSecurityLevel::High },
    KnownBtld { version: BootloaderVersion { major: 1, minor: 7, patch: 3 }, generation: Mg1Generation::Gen2Aurix, security: BtldSecurityLevel::High },
    KnownBtld { version: BootloaderVersion { major: 1, minor: 11, patch: 2 }, generation: Mg1Generation::Gen2Aurix, security: BtldSecurityLevel::High },
    KnownBtld { version: BootloaderVersion { major: 1, minor: 12, patch: 1 }, generation: Mg1Generation::Gen2Aurix, security: BtldSecurityLevel::High },
    KnownBtld { version: BootloaderVersion { major: 1, minor: 14, patch: 1 }, generation: Mg1Generation::Gen2Aurix, security: BtldSecurityLevel::High },
    KnownBtld { version: BootloaderVersion { major: 1, minor: 16, patch: 1 }, generation: Mg1Generation::Gen2Aurix, security: BtldSecurityLevel::High },
    KnownBtld { version: BootloaderVersion { major: 1, minor: 20, patch: 2 }, generation: Mg1Generation::Gen2Aurix, security: BtldSecurityLevel::High },
    KnownBtld { version: BootloaderVersion { major: 1, minor: 25, patch: 3 }, generation: Mg1Generation::Gen2Aurix, security: BtldSecurityLevel::High },
    KnownBtld { version: BootloaderVersion { major: 1, minor: 35, patch: 5 }, generation: Mg1Generation::Gen2Aurix, security: BtldSecurityLevel::High },
    KnownBtld { version: BootloaderVersion { major: 1, minor: 45, patch: 1 }, generation: Mg1Generation::Gen2Aurix, security: BtldSecurityLevel::High },
];

fn lookup_known_btld(version: &BootloaderVersion) -> Option<&'static KnownBtld> {
    KNOWN_GEN1_BTLDS
        .iter()
        .chain(KNOWN_GEN2_BTLDS.iter())
        .find(|b| b.version == *version)
}

// ---------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------

/// Parse a BTLD version string from DID 0xF180.
///
/// Handles formats:
/// - `"BTLD-000.001.030"` (standard BMW format, from BM3: `%s-%03d.%03d.%03d`)
/// - `"000.001.030"` (version triplet only)
pub fn parse_btld_version(raw: &str) -> Option<BootloaderVersion> {
    let version_str = raw
        .strip_prefix("BTLD-")
        .or_else(|| raw.strip_prefix("btld-"))
        .unwrap_or(raw);

    let parts: Vec<&str> = version_str.split('.').collect();
    if parts.len() == 3 {
        let major = parts[0].parse::<u16>().ok()?;
        let minor = parts[1].parse::<u16>().ok()?;
        let patch = parts[2].parse::<u16>().ok()?;
        return Some(BootloaderVersion { major, minor, patch });
    }

    None
}

/// Parse a boot control version string (e.g., `"v04.00.03"` or `"04.00.03"`).
pub fn parse_boot_ctrl_version(raw: &str) -> Option<BootloaderVersion> {
    let s = raw.strip_prefix('v').or_else(|| raw.strip_prefix('V')).unwrap_or(raw);
    parse_btld_version(s)
}

/// Build a [`BootloaderInfo`] from a DID 0xF180 response string.
///
/// This is the primary entry point for bootloader classification. Call this
/// with the `boot_sw_id` field from `EcuIdStrings`.
pub fn identify_bootloader(boot_sw_id: &str) -> BootloaderInfo {
    let version = parse_btld_version(boot_sw_id);

    let (generation, security_level, is_known) = if let Some(ref v) = version {
        if let Some(known) = lookup_known_btld(v) {
            (Some(known.generation), Some(known.security), true)
        } else {
            (None, None, false)
        }
    } else {
        (None, None, false)
    };

    BootloaderInfo {
        raw: boot_sw_id.to_string(),
        version,
        generation,
        security_level,
        is_known,
        classification_uncertain: !is_known,
    }
}

/// Map a security wave to an [`UnlockRequirement`](crate::UnlockRequirement).
pub fn unlock_requirement_for_wave(wave: SecurityWave) -> crate::UnlockRequirement {
    match wave {
        SecurityWave::Wave1 => crate::UnlockRequirement {
            required: true,
            method: crate::UnlockMethod::Obd,
            description: "Wave 1: OBD unlock available (low-security bootloader).".into(),
        },
        SecurityWave::Wave2 => crate::UnlockRequirement {
            required: true,
            method: crate::UnlockMethod::Bench,
            description: "Wave 2: bench unlock required (high-security bootloader).".into(),
        },
        SecurityWave::Wave3 => crate::UnlockRequirement {
            required: true,
            method: crate::UnlockMethod::BenchFull,
            description: "Wave 3: specialized unlock service required (FEMTO / AutoTuner / TAS / 1769).".into(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_btld_standard_format() {
        let v = parse_btld_version("BTLD-000.001.030").unwrap();
        assert_eq!(v, BootloaderVersion { major: 0, minor: 1, patch: 30 });
    }

    #[test]
    fn parse_btld_lowercase() {
        let v = parse_btld_version("btld-001.020.001").unwrap();
        assert_eq!(v, BootloaderVersion { major: 1, minor: 20, patch: 1 });
    }

    #[test]
    fn parse_btld_version_only() {
        let v = parse_btld_version("000.010.034").unwrap();
        assert_eq!(v, BootloaderVersion { major: 0, minor: 10, patch: 34 });
    }

    #[test]
    fn parse_btld_invalid() {
        assert!(parse_btld_version("garbage").is_none());
        assert!(parse_btld_version("").is_none());
        assert!(parse_btld_version("BTLD-").is_none());
    }

    #[test]
    fn parse_boot_ctrl_with_prefix() {
        let v = parse_boot_ctrl_version("v04.00.03").unwrap();
        assert_eq!(v, BootloaderVersion { major: 4, minor: 0, patch: 3 });
    }

    #[test]
    fn parse_boot_ctrl_without_prefix() {
        let v = parse_boot_ctrl_version("03.00.81").unwrap();
        assert_eq!(v, BootloaderVersion { major: 3, minor: 0, patch: 81 });
    }

    #[test]
    fn version_ordering() {
        let a = BootloaderVersion { major: 0, minor: 1, patch: 30 };
        let b = BootloaderVersion { major: 0, minor: 1, patch: 32 };
        let c = BootloaderVersion { major: 0, minor: 10, patch: 34 };
        let d = BootloaderVersion { major: 1, minor: 7, patch: 1 };
        assert!(a < b);
        assert!(b < c);
        assert!(c < d);
    }

    #[test]
    fn version_display() {
        let v = BootloaderVersion { major: 1, minor: 20, patch: 2 };
        assert_eq!(format!("{v}"), "001.020.002");
    }

    #[test]
    fn identify_gen1_low_security() {
        let info = identify_bootloader("BTLD-000.001.030");
        assert!(info.is_known);
        assert_eq!(info.generation, Some(Mg1Generation::Gen1Spc));
        assert_eq!(info.security_level, Some(BtldSecurityLevel::Low));
        assert_eq!(info.security_wave(None), SecurityWave::Wave1);
    }

    #[test]
    fn identify_gen1_high_security() {
        let info = identify_bootloader("BTLD-000.010.034");
        assert!(info.is_known);
        assert_eq!(info.generation, Some(Mg1Generation::Gen1Spc));
        assert_eq!(info.security_level, Some(BtldSecurityLevel::High));
        assert_eq!(info.security_wave(None), SecurityWave::Wave2);
    }

    #[test]
    fn identify_gen2_low_security() {
        let info = identify_bootloader("BTLD-001.007.001");
        assert!(info.is_known);
        assert_eq!(info.generation, Some(Mg1Generation::Gen2Aurix));
        assert_eq!(info.security_level, Some(BtldSecurityLevel::Low));
        assert_eq!(info.security_wave(None), SecurityWave::Wave1);
    }

    #[test]
    fn identify_gen2_high_security() {
        let info = identify_bootloader("BTLD-001.025.003");
        assert!(info.is_known);
        assert_eq!(info.generation, Some(Mg1Generation::Gen2Aurix));
        assert_eq!(info.security_level, Some(BtldSecurityLevel::High));
        assert_eq!(info.security_wave(None), SecurityWave::Wave2);
    }

    #[test]
    fn identify_gen2_high_security_from_apk() {
        let info = identify_bootloader("BTLD-000.009.003");
        assert!(info.is_known);
        assert_eq!(info.generation, Some(Mg1Generation::Gen2Aurix));
        assert_eq!(info.security_level, Some(BtldSecurityLevel::High));
        assert_eq!(info.security_wave(None), SecurityWave::Wave2);
    }

    #[test]
    fn identify_unknown_btld() {
        let info = identify_bootloader("BTLD-099.099.099");
        assert!(!info.is_known);
        assert_eq!(info.generation, None);
        assert_eq!(info.security_level, None);
        assert_eq!(info.security_wave(None), SecurityWave::Wave2);
    }

    #[test]
    fn wave3_gen1_boot_ctrl_threshold() {
        let info = identify_bootloader("BTLD-000.001.030");
        let bcv = BootloaderVersion { major: 3, minor: 0, patch: 81 };
        assert_eq!(info.security_wave(Some(&bcv)), SecurityWave::Wave3);
    }

    #[test]
    fn wave3_gen1_below_threshold() {
        let info = identify_bootloader("BTLD-000.001.030");
        let bcv = BootloaderVersion { major: 3, minor: 0, patch: 80 };
        assert_eq!(info.security_wave(Some(&bcv)), SecurityWave::Wave1);
    }

    #[test]
    fn wave3_gen2_boot_ctrl_threshold() {
        let info = identify_bootloader("BTLD-000.002.011");
        let bcv = BootloaderVersion { major: 4, minor: 0, patch: 3 };
        assert_eq!(info.security_wave(Some(&bcv)), SecurityWave::Wave3);
    }

    #[test]
    fn wave3_gen2_above_threshold() {
        let info = identify_bootloader("BTLD-001.007.001");
        let bcv = BootloaderVersion { major: 5, minor: 0, patch: 0 };
        assert_eq!(info.security_wave(Some(&bcv)), SecurityWave::Wave3);
    }

    #[test]
    fn unlock_requirement_wave1() {
        let req = unlock_requirement_for_wave(SecurityWave::Wave1);
        assert!(req.required);
        assert_eq!(req.method, crate::UnlockMethod::Obd);
    }

    #[test]
    fn unlock_requirement_wave2() {
        let req = unlock_requirement_for_wave(SecurityWave::Wave2);
        assert!(req.required);
        assert_eq!(req.method, crate::UnlockMethod::Bench);
    }

    #[test]
    fn unlock_requirement_wave3() {
        let req = unlock_requirement_for_wave(SecurityWave::Wave3);
        assert!(req.required);
        assert_eq!(req.method, crate::UnlockMethod::BenchFull);
    }

    #[test]
    fn all_known_gen1_btlds_are_gen1() {
        for btld in KNOWN_GEN1_BTLDS {
            assert_eq!(btld.generation, Mg1Generation::Gen1Spc);
        }
    }

    #[test]
    fn all_known_gen2_btlds_are_gen2() {
        for btld in KNOWN_GEN2_BTLDS {
            assert_eq!(btld.generation, Mg1Generation::Gen2Aurix);
        }
    }

    #[test]
    fn known_btld_count() {
        let total = KNOWN_GEN1_BTLDS.len() + KNOWN_GEN2_BTLDS.len();
        assert_eq!(total, 23, "expected 23 known BTLDs (3 Gen1 + 20 Gen2)");
    }

    #[test]
    fn serde_roundtrip_version() {
        let v = BootloaderVersion { major: 1, minor: 20, patch: 2 };
        let json = serde_json::to_string(&v).unwrap();
        let decoded: BootloaderVersion = serde_json::from_str(&json).unwrap();
        assert_eq!(v, decoded);
    }

    #[test]
    fn serde_roundtrip_wave() {
        for wave in [SecurityWave::Wave1, SecurityWave::Wave2, SecurityWave::Wave3] {
            let json = serde_json::to_string(&wave).unwrap();
            let decoded: SecurityWave = serde_json::from_str(&json).unwrap();
            assert_eq!(wave, decoded);
        }
    }

    #[test]
    fn serde_roundtrip_info() {
        let info = identify_bootloader("BTLD-000.001.030");
        let json = serde_json::to_string(&info).unwrap();
        let decoded: BootloaderInfo = serde_json::from_str(&json).unwrap();
        assert_eq!(info, decoded);
    }
}
