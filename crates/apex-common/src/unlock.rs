//! ECU unlock type detection and status.
//!
//! Before flashing, the ECU's unlock state must be verified. Different ECU
//! families require different unlock methods (OBD-based RSA bypass vs.
//! physical bench unlock).
//!
//! # MG1 Unlock Tiers (B58/B48 Gen 1)
//!
//! Not all MG1 ECUs require the same unlock method. The requirement depends
//! on the ECU's firmware/production date:
//!
//! | Tier | Production / i-step | Unlock needed | Method |
//! |------|---------------------|---------------|--------|
//! | Early | Pre-03/2019 software | **None** | Direct OBD flash — bootloader doesn't enforce RSA |
//! | Mid | 03/2019 – 06/2020 | OBD unlock | MHD Unlocker dongle or similar OBD RSA bypass |
//! | Late | Post-06/2020 | Full bench | FEMTO, AutoTuner mail-in, or similar bench service |
//!
//! Use [`unlock_requirement_for_firmware`] when the ECU sub-variant and
//! software version / production date are known. The simpler
//! [`unlock_requirement`] returns the **worst-case** (bench) for MG1/MD1.
//!
//! # Unlock types discovered from RE
//!
//! - Basic (OBD unlock, no advanced features)
//! - Bench (physical bench unlock via FEMTO / AutoTuner)
//! - Plus (OBD unlock with advanced feature suite)
//! - Corrupted (partial/broken unlock — recovery needed)
//! - ThirdPartyCorrupted (another flasher's corrupt unlock detected)

use serde::{Deserialize, Serialize};

/// Detected unlock state of an ECU.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnlockType {
    /// No unlock present — ECU is fully stock/locked.
    None,
    /// Basic OBD unlock (RSA bypass applied, no advanced features).
    Basic,
    /// Physical bench unlock (FEMTO, AutoTuner mail-in, etc.).
    Bench,
    /// Advanced unlock with live-adjustment feature suite.
    Plus {
        /// Version string of the advanced unlock patch.
        version: String,
    },
    /// Corrupted unlock — partial write or interrupted unlock.
    /// Recovery is needed before flashing.
    Corrupted,
    /// Third-party flasher corruption detected.
    /// The ECU was previously flashed by another tool that left
    /// incompatible modifications.
    ThirdPartyCorrupted {
        /// Description of the detected corruption.
        description: String,
    },
    /// No unlock required for this ECU type (e.g., older MSD80/MSD81
    /// where OBD flash works without any unlock).
    NotRequired,
}

impl UnlockType {
    /// Whether the ECU is in a state suitable for flashing.
    ///
    /// **Note:** This only checks the unlock *type* in isolation. For ECUs
    /// that require a bench unlock (MG1/MD1), callers should also verify
    /// the unlock type is compatible with the ECU's requirements using
    /// [`can_flash_ecu`](Self::can_flash_ecu).
    pub fn can_flash(&self) -> bool {
        matches!(
            self,
            Self::Basic | Self::Bench | Self::Plus { .. } | Self::NotRequired
        )
    }

    /// Whether the ECU is in a state suitable for flashing, considering
    /// the ECU type's unlock requirements (**conservative**).
    ///
    /// Uses [`unlock_requirement`] which returns worst-case for MG1.
    /// Prefer [`can_flash_with_requirement`] when you have firmware-specific
    /// unlock info.
    pub fn can_flash_ecu(&self, ecu_type: crate::EcuType) -> bool {
        let req = super::unlock_requirement(ecu_type);
        self.can_flash_with_requirement(&req)
    }

    /// Whether the ECU is in a state suitable for flashing, given a
    /// specific [`UnlockRequirement`].
    ///
    /// Use this with the result of [`unlock_requirement_for_firmware`] for
    /// precise MG1CS003 handling (early ECUs need no unlock at all).
    pub fn can_flash_with_requirement(&self, req: &super::UnlockRequirement) -> bool {
        if !self.can_flash() {
            return false;
        }
        if !req.required {
            return true;
        }
        match req.method {
            super::UnlockMethod::Bench | super::UnlockMethod::BenchFull => {
                matches!(self, Self::Bench | Self::Plus { .. } | Self::NotRequired)
            }
            super::UnlockMethod::Obd => {
                matches!(
                    self,
                    Self::Basic | Self::Bench | Self::Plus { .. } | Self::NotRequired
                )
            }
            super::UnlockMethod::None => true,
        }
    }

    /// Whether the ECU needs recovery before it can be flashed.
    pub fn needs_recovery(&self) -> bool {
        matches!(self, Self::Corrupted | Self::ThirdPartyCorrupted { .. })
    }

    /// Whether this unlock state indicates a bench unlock is still needed
    /// (**conservative** — uses worst-case for MG1).
    ///
    /// Prefer [`needs_unlock_for_requirement`] with firmware-specific info.
    pub fn needs_bench_unlock(&self, ecu_type: crate::EcuType) -> bool {
        let req = super::unlock_requirement(ecu_type);
        self.needs_unlock_for_requirement(&req)
    }

    /// Whether additional unlock action is needed for the given requirement.
    ///
    /// Returns `true` if the current unlock state is insufficient for the
    /// requirement. For `UnlockMethod::None`, always returns `false`.
    pub fn needs_unlock_for_requirement(&self, req: &super::UnlockRequirement) -> bool {
        if !req.required {
            return false;
        }
        match req.method {
            super::UnlockMethod::None => false,
            super::UnlockMethod::Obd => {
                !matches!(self, Self::Basic | Self::Bench | Self::Plus { .. })
            }
            super::UnlockMethod::Bench | super::UnlockMethod::BenchFull => {
                !matches!(self, Self::Bench | Self::Plus { .. })
            }
        }
    }
}

impl std::fmt::Display for UnlockType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::None => write!(f, "No unlock detected"),
            Self::Basic => write!(f, "Basic OBD unlock detected"),
            Self::Bench => write!(f, "Bench unlock detected"),
            Self::Plus { version } => write!(f, "Advanced unlock v{version} detected"),
            Self::Corrupted => write!(f, "Corrupted unlock detected — recovery needed"),
            Self::ThirdPartyCorrupted { description } => {
                write!(f, "Third-party corruption detected: {description}")
            }
            Self::NotRequired => write!(f, "No unlock required"),
        }
    }
}

/// Requirements for unlocking a specific ECU.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnlockRequirement {
    /// Whether this ECU requires any unlock at all.
    pub required: bool,
    /// The type of unlock needed (if any).
    pub method: UnlockMethod,
    /// Human-readable description of the requirement.
    pub description: String,
}

/// Method required to unlock the ECU for flashing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnlockMethod {
    /// No unlock needed (OBD flash works directly).
    None,
    /// OBD-based unlock (RSA bypass via diagnostic command).
    Obd,
    /// Physical bench unlock (requires FEMTO or mail-in service).
    Bench,
    /// Full bench unlock with advanced feature support.
    BenchFull,
}

/// MG1 ECU unlock tier based on production date / firmware version.
///
/// Early MG1CS003 ECUs (B58/B48 Gen 1) shipped with bootloaders that don't
/// enforce RSA signature verification on calibration writes — these can be
/// flashed directly over OBD with no unlock. Later firmware revisions added
/// RSA protection (OBD-unlockable), and the newest have HSM protections
/// requiring full bench unlock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mg1UnlockTier {
    /// Pre-03/2019 firmware — no RSA enforcement in bootloader.
    /// Direct OBD flash works without any unlock procedure.
    Early,
    /// 03/2019 to 06/2020 — RSA present but bypassable via OBD unlock
    /// (MHD Unlocker dongle, etc.). No physical ECU removal needed.
    Mid,
    /// Post-06/2020 — HSM-protected bootloader. Full physical bench
    /// unlock required (FEMTO, AutoTuner mail-in, etc.).
    Late,
}

impl std::fmt::Display for Mg1UnlockTier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Early => write!(f, "Early (no unlock needed)"),
            Self::Mid => write!(f, "Mid (OBD unlock)"),
            Self::Late => write!(f, "Late (bench unlock)"),
        }
    }
}

/// BMW i-step date cutoff: March 2019 (YYMM = 1903).
/// ECUs with i-step dates before this don't enforce RSA.
const ISTEP_CUTOFF_MID: u32 = 1903;

/// BMW production date cutoff: June 2020 (YYMM = 2006).
/// ECUs produced after this have HSM protections requiring bench unlock.
const ISTEP_CUTOFF_LATE: u32 = 2006;

/// Determine the MG1 unlock tier from an i-step date string.
///
/// BMW i-step strings often contain a date component in `YY-MM` or `YYMM`
/// format (e.g., `"I001-19-03-530"` → March 2019). This function extracts
/// the year-month and maps it to the appropriate unlock tier.
///
/// Returns `None` if the date cannot be parsed, in which case callers
/// should fall back to the conservative worst-case (Late / bench).
pub fn mg1_tier_from_istep(istep: &str) -> Option<Mg1UnlockTier> {
    parse_istep_yymm(istep).map(yymm_to_tier)
}

/// Determine the MG1 unlock tier from a production date.
///
/// `year` is the full 4-digit year (e.g. 2018), `month` is 1–12.
pub fn mg1_tier_from_production_date(year: u16, month: u8) -> Mg1UnlockTier {
    if year < 2000 || year > 2099 || month == 0 || month > 12 {
        return Mg1UnlockTier::Late;
    }
    let yy = (year % 100) as u32;
    let yymm = yy * 100 + month as u32;
    yymm_to_tier(yymm)
}

fn yymm_to_tier(yymm: u32) -> Mg1UnlockTier {
    if yymm < ISTEP_CUTOFF_MID {
        Mg1UnlockTier::Early
    } else if yymm <= ISTEP_CUTOFF_LATE {
        Mg1UnlockTier::Mid
    } else {
        Mg1UnlockTier::Late
    }
}

/// Extract YYMM from an i-step string.
///
/// Handles common BMW i-step formats:
/// - `"I001-19-03-530"` → 1903
/// - `"I001-21-07-500"` → 2107
/// - `"19-03"` → 1903
/// - `"1903"` (bare YYMM) → 1903
fn parse_istep_yymm(istep: &str) -> Option<u32> {
    let parts: Vec<&str> = istep.split('-').collect();

    // "I001-19-03-530" → parts = ["I001", "19", "03", "530"]
    if parts.len() >= 3 {
        if let (Ok(yy), Ok(mm)) = (parts[1].parse::<u32>(), parts[2].parse::<u32>()) {
            if (0..=99).contains(&yy) && (1..=12).contains(&mm) {
                return Some(yy * 100 + mm);
            }
        }
    }

    // "19-03" → parts = ["19", "03"]
    if parts.len() == 2 {
        if let (Ok(yy), Ok(mm)) = (parts[0].parse::<u32>(), parts[1].parse::<u32>()) {
            if (0..=99).contains(&yy) && (1..=12).contains(&mm) {
                return Some(yy * 100 + mm);
            }
        }
    }

    // "1903" bare YYMM
    if parts.len() == 1 && istep.len() == 4 {
        if let Ok(yymm) = istep.parse::<u32>() {
            let mm = yymm % 100;
            if (1..=12).contains(&mm) {
                return Some(yymm);
            }
        }
    }

    None
}

/// Determine the unlock requirement for an ECU type (**conservative default**).
///
/// Returns the **worst-case** requirement for the ECU type. For MG1, this
/// returns `Bench` — use [`unlock_requirement_for_firmware`] when the
/// sub-variant and software/production date are known.
pub fn unlock_requirement(ecu_type: crate::EcuType) -> UnlockRequirement {
    use crate::EcuType;
    match ecu_type {
        EcuType::Msd80 | EcuType::Msd81 => UnlockRequirement {
            required: false,
            method: UnlockMethod::None,
            description: "No unlock required — direct OBD flash supported.".into(),
        },
        EcuType::Mevd172 => UnlockRequirement {
            required: true,
            method: UnlockMethod::Obd,
            description: "OBD unlock required — RSA bypass via diagnostic session.".into(),
        },
        EcuType::Mg1 => UnlockRequirement {
            required: true,
            method: UnlockMethod::Bench,
            description: "Bench unlock required (worst-case; use unlock_requirement_for_firmware for precise result).".into(),
        },
        EcuType::Md1 => UnlockRequirement {
            required: true,
            method: UnlockMethod::Bench,
            description: "Bench unlock required — FEMTO Full Bench or AutoTuner mail-in.".into(),
        },
    }
}

/// Determine the unlock requirement using ECU sub-variant and firmware info.
///
/// This is the **precise** version of [`unlock_requirement`]. When the
/// ECU sub-variant is known (from SGBM headers) and the software version
/// or production date is available, this returns the correct tier-specific
/// requirement for MG1CS003 ECUs instead of always returning bench.
///
/// # Parameters
///
/// - `sub_variant`: ECU sub-variant (from SGBM header detection).
/// - `sw_version`: Optional i-step / software version string (e.g. `"I001-19-03-530"`).
/// - `production_date`: Optional `(year, month)` tuple (e.g. `(2018, 6)`).
///
/// If both are `None` for an MG1 ECU, falls back to conservative bench requirement.
pub fn unlock_requirement_for_firmware(
    sub_variant: crate::EcuSubVariant,
    sw_version: Option<&str>,
    production_date: Option<(u16, u8)>,
) -> UnlockRequirement {
    use crate::EcuSubVariant;

    let ecu_type = sub_variant.ecu_type();

    match sub_variant {
        EcuSubVariant::Mg1cs003 => {
            let tier = resolve_mg1_tier(sw_version, production_date);
            unlock_requirement_for_mg1_tier(tier)
        }

        // Gen 2 MG1 variants always require bench unlock.
        EcuSubVariant::Mg1cs024 | EcuSubVariant::Mg1cs201 => UnlockRequirement {
            required: true,
            method: UnlockMethod::Bench,
            description: "Bench unlock required — Gen 2+ MG1 always needs bench unlock.".into(),
        },

        // Non-MG1 variants delegate to the type-level function.
        _ => unlock_requirement(ecu_type),
    }
}

/// Resolve the MG1 unlock tier from available firmware metadata.
///
/// Tries i-step first, then production date, then falls back to Late (safest).
fn resolve_mg1_tier(
    sw_version: Option<&str>,
    production_date: Option<(u16, u8)>,
) -> Mg1UnlockTier {
    if let Some(sw) = sw_version {
        if let Some(tier) = mg1_tier_from_istep(sw) {
            return tier;
        }
    }
    if let Some((year, month)) = production_date {
        return mg1_tier_from_production_date(year, month);
    }
    Mg1UnlockTier::Late
}

fn unlock_requirement_for_mg1_tier(tier: Mg1UnlockTier) -> UnlockRequirement {
    match tier {
        Mg1UnlockTier::Early => UnlockRequirement {
            required: false,
            method: UnlockMethod::None,
            description: "No unlock required — early MG1CS003 bootloader does not enforce RSA.".into(),
        },
        Mg1UnlockTier::Mid => UnlockRequirement {
            required: true,
            method: UnlockMethod::Obd,
            description: "OBD unlock required — RSA present but bypassable (MHD Unlocker or similar).".into(),
        },
        Mg1UnlockTier::Late => UnlockRequirement {
            required: true,
            method: UnlockMethod::Bench,
            description: "Bench unlock required — HSM-protected bootloader (FEMTO / AutoTuner mail-in).".into(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EcuSubVariant, EcuType};

    #[test]
    fn can_flash_states() {
        assert!(UnlockType::Basic.can_flash());
        assert!(UnlockType::Bench.can_flash());
        assert!(UnlockType::Plus {
            version: "1.0".into()
        }
        .can_flash());
        assert!(UnlockType::NotRequired.can_flash());
        assert!(!UnlockType::None.can_flash());
        assert!(!UnlockType::Corrupted.can_flash());
    }

    #[test]
    fn can_flash_ecu_considers_bench_requirement() {
        // MG1 worst-case requires bench unlock — Basic alone is not sufficient.
        assert!(!UnlockType::Basic.can_flash_ecu(EcuType::Mg1));
        assert!(UnlockType::Bench.can_flash_ecu(EcuType::Mg1));
        assert!(UnlockType::Plus {
            version: "1.0".into()
        }
        .can_flash_ecu(EcuType::Mg1));
        // MSD80 doesn't require bench unlock — Basic is sufficient.
        assert!(UnlockType::Basic.can_flash_ecu(EcuType::Msd80));
        // Corrupted never allows flashing.
        assert!(!UnlockType::Corrupted.can_flash_ecu(EcuType::Msd80));
    }

    #[test]
    fn needs_bench_unlock_considers_ecu_type() {
        // MG1 worst-case requires bench: None and Basic both need bench unlock.
        assert!(UnlockType::None.needs_bench_unlock(EcuType::Mg1));
        assert!(UnlockType::Basic.needs_bench_unlock(EcuType::Mg1));
        assert!(!UnlockType::Bench.needs_bench_unlock(EcuType::Mg1));
        // MSD80 doesn't require bench unlock at all.
        assert!(!UnlockType::None.needs_bench_unlock(EcuType::Msd80));
    }

    #[test]
    fn needs_recovery_states() {
        assert!(UnlockType::Corrupted.needs_recovery());
        assert!(UnlockType::ThirdPartyCorrupted {
            description: "test".into()
        }
        .needs_recovery());
        assert!(!UnlockType::Basic.needs_recovery());
    }

    #[test]
    fn display() {
        assert_eq!(
            format!(
                "{}",
                UnlockType::Plus {
                    version: "2.1".into()
                }
            ),
            "Advanced unlock v2.1 detected"
        );
        assert_eq!(format!("{}", UnlockType::None), "No unlock detected");
    }

    #[test]
    fn msd80_no_unlock_required() {
        let req = unlock_requirement(EcuType::Msd80);
        assert!(!req.required);
        assert_eq!(req.method, UnlockMethod::None);
    }

    #[test]
    fn mg1_bench_required_conservative() {
        let req = unlock_requirement(EcuType::Mg1);
        assert!(req.required);
        assert_eq!(req.method, UnlockMethod::Bench);
    }

    #[test]
    fn mevd172_obd_required() {
        let req = unlock_requirement(EcuType::Mevd172);
        assert!(req.required);
        assert_eq!(req.method, UnlockMethod::Obd);
    }

    #[test]
    fn serde_roundtrip() {
        let types = [
            UnlockType::None,
            UnlockType::Basic,
            UnlockType::Bench,
            UnlockType::Plus {
                version: "3.0".into(),
            },
            UnlockType::Corrupted,
            UnlockType::NotRequired,
        ];
        for t in &types {
            let json = serde_json::to_string(t).expect("serialize");
            let decoded: UnlockType = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(&decoded, t);
        }
    }

    // -----------------------------------------------------------------------
    // MG1 unlock tier tests
    // -----------------------------------------------------------------------

    #[test]
    fn mg1_tier_early_from_production_date() {
        assert_eq!(mg1_tier_from_production_date(2017, 6), Mg1UnlockTier::Early);
        assert_eq!(mg1_tier_from_production_date(2018, 12), Mg1UnlockTier::Early);
        assert_eq!(mg1_tier_from_production_date(2019, 2), Mg1UnlockTier::Early);
    }

    #[test]
    fn mg1_tier_mid_from_production_date() {
        assert_eq!(mg1_tier_from_production_date(2019, 3), Mg1UnlockTier::Mid);
        assert_eq!(mg1_tier_from_production_date(2019, 11), Mg1UnlockTier::Mid);
        assert_eq!(mg1_tier_from_production_date(2020, 6), Mg1UnlockTier::Mid);
    }

    #[test]
    fn mg1_tier_late_from_production_date() {
        assert_eq!(mg1_tier_from_production_date(2020, 7), Mg1UnlockTier::Late);
        assert_eq!(mg1_tier_from_production_date(2021, 1), Mg1UnlockTier::Late);
        assert_eq!(mg1_tier_from_production_date(2023, 6), Mg1UnlockTier::Late);
    }

    #[test]
    fn mg1_tier_invalid_month_defaults_late() {
        assert_eq!(mg1_tier_from_production_date(2018, 0), Mg1UnlockTier::Late);
        assert_eq!(mg1_tier_from_production_date(2018, 13), Mg1UnlockTier::Late);
    }

    #[test]
    fn mg1_tier_from_istep_full_format() {
        assert_eq!(mg1_tier_from_istep("I001-18-06-530"), Some(Mg1UnlockTier::Early));
        assert_eq!(mg1_tier_from_istep("I001-19-03-530"), Some(Mg1UnlockTier::Mid));
        assert_eq!(mg1_tier_from_istep("I001-21-07-500"), Some(Mg1UnlockTier::Late));
    }

    #[test]
    fn mg1_tier_from_istep_short_format() {
        assert_eq!(mg1_tier_from_istep("18-06"), Some(Mg1UnlockTier::Early));
        assert_eq!(mg1_tier_from_istep("20-06"), Some(Mg1UnlockTier::Mid));
        assert_eq!(mg1_tier_from_istep("21-01"), Some(Mg1UnlockTier::Late));
    }

    #[test]
    fn mg1_tier_from_istep_bare_yymm() {
        assert_eq!(mg1_tier_from_istep("1806"), Some(Mg1UnlockTier::Early));
        assert_eq!(mg1_tier_from_istep("2006"), Some(Mg1UnlockTier::Mid));
        assert_eq!(mg1_tier_from_istep("2107"), Some(Mg1UnlockTier::Late));
    }

    #[test]
    fn mg1_tier_from_istep_unparseable() {
        assert_eq!(mg1_tier_from_istep("garbage"), None);
        assert_eq!(mg1_tier_from_istep(""), None);
        assert_eq!(mg1_tier_from_istep("ABCD"), None);
    }

    // -----------------------------------------------------------------------
    // Firmware-aware unlock requirement tests
    // -----------------------------------------------------------------------

    #[test]
    fn mg1cs003_early_no_unlock_needed() {
        let req = unlock_requirement_for_firmware(
            EcuSubVariant::Mg1cs003,
            Some("I001-18-06-530"),
            None,
        );
        assert!(!req.required);
        assert_eq!(req.method, UnlockMethod::None);
    }

    #[test]
    fn mg1cs003_mid_obd_unlock() {
        let req = unlock_requirement_for_firmware(
            EcuSubVariant::Mg1cs003,
            Some("I001-19-06-530"),
            None,
        );
        assert!(req.required);
        assert_eq!(req.method, UnlockMethod::Obd);
    }

    #[test]
    fn mg1cs003_late_bench_unlock() {
        let req = unlock_requirement_for_firmware(
            EcuSubVariant::Mg1cs003,
            Some("I001-21-03-500"),
            None,
        );
        assert!(req.required);
        assert_eq!(req.method, UnlockMethod::Bench);
    }

    #[test]
    fn mg1cs003_production_date_fallback() {
        // No i-step, but production date available.
        let req = unlock_requirement_for_firmware(
            EcuSubVariant::Mg1cs003,
            None,
            Some((2017, 9)),
        );
        assert!(!req.required);
        assert_eq!(req.method, UnlockMethod::None);
    }

    #[test]
    fn mg1cs003_no_info_defaults_bench() {
        let req = unlock_requirement_for_firmware(
            EcuSubVariant::Mg1cs003,
            None,
            None,
        );
        assert!(req.required);
        assert_eq!(req.method, UnlockMethod::Bench);
    }

    #[test]
    fn mg1cs024_always_bench() {
        let req = unlock_requirement_for_firmware(
            EcuSubVariant::Mg1cs024,
            Some("I001-18-01-100"),
            None,
        );
        assert!(req.required);
        assert_eq!(req.method, UnlockMethod::Bench);
    }

    #[test]
    fn mg1cs201_always_bench() {
        let req = unlock_requirement_for_firmware(
            EcuSubVariant::Mg1cs201,
            None,
            Some((2018, 1)),
        );
        assert!(req.required);
        assert_eq!(req.method, UnlockMethod::Bench);
    }

    #[test]
    fn mevd172_via_firmware_fn_delegates() {
        let req = unlock_requirement_for_firmware(
            EcuSubVariant::Mevd172,
            None,
            None,
        );
        assert!(req.required);
        assert_eq!(req.method, UnlockMethod::Obd);
    }

    #[test]
    fn msd80_via_firmware_fn_delegates() {
        let req = unlock_requirement_for_firmware(
            EcuSubVariant::Msd80,
            None,
            None,
        );
        assert!(!req.required);
        assert_eq!(req.method, UnlockMethod::None);
    }

    // -----------------------------------------------------------------------
    // can_flash_with_requirement / needs_unlock_for_requirement
    // -----------------------------------------------------------------------

    #[test]
    fn early_mg1_no_unlock_needed_basic_allowed() {
        let req = unlock_requirement_for_firmware(
            EcuSubVariant::Mg1cs003,
            Some("I001-18-01-100"),
            None,
        );
        // Early MG1: no unlock required, so even None should work.
        assert!(UnlockType::NotRequired.can_flash_with_requirement(&req));
        assert!(UnlockType::Basic.can_flash_with_requirement(&req));
        assert!(UnlockType::Bench.can_flash_with_requirement(&req));
        assert!(!UnlockType::Corrupted.can_flash_with_requirement(&req));

        assert!(!UnlockType::None.needs_unlock_for_requirement(&req));
        assert!(!UnlockType::Basic.needs_unlock_for_requirement(&req));
    }

    #[test]
    fn mid_mg1_obd_unlock_basic_sufficient() {
        let req = unlock_requirement_for_firmware(
            EcuSubVariant::Mg1cs003,
            Some("I001-19-06-530"),
            None,
        );
        assert!(UnlockType::Basic.can_flash_with_requirement(&req));
        assert!(UnlockType::Bench.can_flash_with_requirement(&req));
        assert!(!UnlockType::None.can_flash_with_requirement(&req));

        assert!(UnlockType::None.needs_unlock_for_requirement(&req));
        assert!(!UnlockType::Basic.needs_unlock_for_requirement(&req));
    }

    #[test]
    fn late_mg1_bench_required_basic_insufficient() {
        let req = unlock_requirement_for_firmware(
            EcuSubVariant::Mg1cs003,
            Some("I001-21-03-500"),
            None,
        );
        assert!(!UnlockType::Basic.can_flash_with_requirement(&req));
        assert!(UnlockType::Bench.can_flash_with_requirement(&req));
        assert!(UnlockType::Plus { version: "1.0".into() }.can_flash_with_requirement(&req));

        assert!(UnlockType::Basic.needs_unlock_for_requirement(&req));
        assert!(!UnlockType::Bench.needs_unlock_for_requirement(&req));
    }

    #[test]
    fn mg1_tier_display() {
        assert_eq!(format!("{}", Mg1UnlockTier::Early), "Early (no unlock needed)");
        assert_eq!(format!("{}", Mg1UnlockTier::Mid), "Mid (OBD unlock)");
        assert_eq!(format!("{}", Mg1UnlockTier::Late), "Late (bench unlock)");
    }

    #[test]
    fn mg1_tier_serde_roundtrip() {
        let tiers = [Mg1UnlockTier::Early, Mg1UnlockTier::Mid, Mg1UnlockTier::Late];
        for t in &tiers {
            let json = serde_json::to_string(t).expect("serialize");
            let decoded: Mg1UnlockTier = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(&decoded, t);
        }
    }
}
