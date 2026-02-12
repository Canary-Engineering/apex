//! Stock file generation — generate updated stock BIN files.
//!
//! After reading a stock backup from the ECU, this module can generate
//! a clean stock BIN file suitable for user editing or redistribution.
//!
//! From RE:
//! - `StockOps_GenUpdatedBin` → "Generate updated stock file."
//! - `StockOps_GenUpdatedBinHelp` → "For user map editing — generates an
//!   up-to-date stock BIN for your software version."

use apex_common::{CanaryError, EcuId, EcuType};

/// Generate a clean stock BIN file from a backup.
///
/// Takes the raw backup data and writes it as a plain calibration BIN
/// file, suitable for editing in tuning tools or flashing back to stock.
///
/// The output is simply the calibration data bytes — no header, no
/// compression. This matches the standard tune file format.
pub fn generate_stock_bin(
    backup_data: &[u8],
    ecu_id: &EcuId,
) -> Result<StockBinResult, CanaryError> {
    let ecu_type = EcuType::from_engine_family(ecu_id.engine_family);
    let map = ecu_type.memory_map();
    let cal = map
        .calibration_sector()
        .ok_or_else(|| CanaryError::Internal("no calibration sector".into()))?;

    if backup_data.len() != cal.size as usize {
        return Err(CanaryError::InvalidTuneFile {
            reason: format!(
                "Backup data size {} does not match calibration size {}",
                backup_data.len(),
                cal.size
            ),
        });
    }

    let crc = apex_tune_format::crc32(backup_data);
    let vin = apex_tune_format::extract_vin(backup_data, backup_data.len().saturating_sub(17));

    Ok(StockBinResult {
        data: backup_data.to_vec(),
        crc32: crc,
        vin,
        engine_family: ecu_id.engine_family,
        sw_version: ecu_id.sw_version.clone(),
    })
}

/// Generate an APEX container file from backup data.
///
/// Wraps the stock calibration in the APEX container format with
/// magic, version, engine tag, CRC, and payload.
pub fn generate_stock_apex(backup_data: &[u8], ecu_id: &EcuId) -> Result<Vec<u8>, CanaryError> {
    let ecu_type = EcuType::from_engine_family(ecu_id.engine_family);
    let map = ecu_type.memory_map();
    let cal = map
        .calibration_sector()
        .ok_or_else(|| CanaryError::Internal("no calibration sector".into()))?;

    if backup_data.len() != cal.size as usize {
        return Err(CanaryError::InvalidTuneFile {
            reason: format!(
                "Backup data size {} does not match calibration size {}",
                backup_data.len(),
                cal.size
            ),
        });
    }

    Ok(apex_tune_format::build_apex_tune(
        backup_data,
        ecu_id.engine_family,
    ))
}

/// Result of generating a stock BIN file.
#[derive(Debug, Clone)]
pub struct StockBinResult {
    /// Raw calibration bytes (the stock BIN file content).
    pub data: Vec<u8>,
    /// CRC-32 of the stock data.
    pub crc32: u32,
    /// VIN extracted from the calibration (if found).
    pub vin: Option<String>,
    /// Engine family this stock file is for.
    pub engine_family: apex_common::EngineFamily,
    /// Software version string.
    pub sw_version: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use apex_common::EngineFamily;
    use apex_test_utils::test_ecu_id;

    #[test]
    fn generate_stock_bin_correct_size() {
        let ecu_id = test_ecu_id(EngineFamily::B58);
        let ecu_type = EcuType::from_engine_family(EngineFamily::B58);
        let cal_size = ecu_type.memory_map().calibration_sector().unwrap().size as usize;
        let data = vec![0xAA; cal_size];

        let result = generate_stock_bin(&data, &ecu_id).unwrap();
        assert_eq!(result.data.len(), cal_size);
        assert_eq!(result.crc32, apex_tune_format::crc32(&data));
        assert_eq!(result.engine_family, EngineFamily::B58);
    }

    #[test]
    fn generate_stock_bin_wrong_size() {
        let ecu_id = test_ecu_id(EngineFamily::B58);
        let result = generate_stock_bin(&[0u8; 100], &ecu_id);
        assert!(result.is_err());
    }

    #[test]
    fn generate_stock_apex_roundtrip() {
        let ecu_id = test_ecu_id(EngineFamily::N55);
        let ecu_type = EcuType::from_engine_family(EngineFamily::N55);
        let cal_size = ecu_type.memory_map().calibration_sector().unwrap().size as usize;
        let data = vec![0xBB; cal_size];

        let apex = generate_stock_apex(&data, &ecu_id).unwrap();
        let parsed = apex_tune_format::parse_tune(&apex).unwrap();
        assert_eq!(parsed.metadata.engine_family, EngineFamily::N55);
        assert_eq!(parsed.calibration_data, data);
    }
}
