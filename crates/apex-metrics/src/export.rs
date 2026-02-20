//! Log data export formats.
//!
//! Supports CSV (universal), a legacy log format compatible with common
//! log analysis tools, and a native `.canarylog` binary format.

use apex_common::CanaryError;
use serde::{Deserialize, Serialize};

use crate::DataSample;

/// Magic bytes at the start of every `.canarylog` file.
pub const CANARYLOG_MAGIC: &[u8; 4] = b"CNRY";

/// Current `.canarylog` format version.
pub const CANARYLOG_VERSION: u8 = 1;

/// Supported log export formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExportFormat {
    /// Standard CSV — universally readable, one row per sample.
    Csv,
    /// Legacy log format — compatible with common mobile flasher log tools.
    LegacyLog,
    /// Native binary format — compact, self-describing.
    CanaryLog,
}

impl std::fmt::Display for ExportFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Csv => write!(f, "CSV"),
            Self::LegacyLog => write!(f, "Legacy log"),
            Self::CanaryLog => write!(f, "CanaryLog"),
        }
    }
}

impl ExportFormat {
    /// File extension for this format.
    pub fn extension(&self) -> &str {
        match self {
            Self::Csv => "csv",
            Self::LegacyLog => "canarylog",
            Self::CanaryLog => "cnlog",
        }
    }
}

/// Serialize samples to the `.canarylog` binary format.
///
/// Layout: `[magic 4B][version 1B][sample_count LE u32][samples...]`
/// Each sample: `[timestamp_ms LE u64][channel_id_len u8][channel_id][decoded_value LE f64]`
pub fn serialize_canarylog(samples: &[DataSample]) -> Result<Vec<u8>, CanaryError> {
    if samples.len() > u32::MAX as usize {
        return Err(CanaryError::Internal(
            "too many samples for canarylog format".into(),
        ));
    }

    let mut buf = Vec::new();
    buf.extend_from_slice(CANARYLOG_MAGIC);
    buf.push(CANARYLOG_VERSION);
    buf.extend_from_slice(&(samples.len() as u32).to_le_bytes());

    for sample in samples {
        buf.extend_from_slice(&sample.timestamp_ms.to_le_bytes());
        let id_bytes = sample.channel_id.as_bytes();
        if id_bytes.len() > 255 {
            return Err(CanaryError::Internal(format!(
                "channel_id '{}' exceeds 255 bytes",
                sample.channel_id
            )));
        }
        buf.push(id_bytes.len() as u8);
        buf.extend_from_slice(id_bytes);
        buf.extend_from_slice(&sample.decoded_value.to_le_bytes());
    }

    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_format_display() {
        assert_eq!(format!("{}", ExportFormat::Csv), "CSV");
        assert_eq!(format!("{}", ExportFormat::LegacyLog), "Legacy log");
        assert_eq!(format!("{}", ExportFormat::CanaryLog), "CanaryLog");
    }

    #[test]
    fn export_format_extension() {
        assert_eq!(ExportFormat::Csv.extension(), "csv");
        assert_eq!(ExportFormat::LegacyLog.extension(), "canarylog");
        assert_eq!(ExportFormat::CanaryLog.extension(), "cnlog");
    }

    #[test]
    fn export_format_serde_roundtrip() {
        for fmt in [ExportFormat::Csv, ExportFormat::LegacyLog, ExportFormat::CanaryLog] {
            let json = serde_json::to_string(&fmt).expect("serialize");
            let decoded: ExportFormat = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(decoded, fmt);
        }
    }

    #[test]
    fn canarylog_header() {
        let data = serialize_canarylog(&[]).unwrap();
        assert_eq!(&data[0..4], CANARYLOG_MAGIC);
        assert_eq!(data[4], CANARYLOG_VERSION);
        assert_eq!(&data[5..9], &0u32.to_le_bytes());
    }

    #[test]
    fn canarylog_roundtrip_single_sample() {
        let samples = vec![DataSample {
            channel_id: "boost".into(),
            raw_value: vec![0x00, 0x1E],
            decoded_value: 14.7,
            unit: "psi".into(),
            timestamp_ms: 100,
        }];
        let data = serialize_canarylog(&samples).unwrap();

        assert_eq!(&data[0..4], CANARYLOG_MAGIC);
        assert_eq!(data[4], CANARYLOG_VERSION);
        let count = u32::from_le_bytes(data[5..9].try_into().unwrap());
        assert_eq!(count, 1);

        let ts = u64::from_le_bytes(data[9..17].try_into().unwrap());
        assert_eq!(ts, 100);
        let id_len = data[17] as usize;
        assert_eq!(id_len, 5);
        let id = std::str::from_utf8(&data[18..18 + id_len]).unwrap();
        assert_eq!(id, "boost");
        let val = f64::from_le_bytes(data[23..31].try_into().unwrap());
        assert!((val - 14.7).abs() < f64::EPSILON);
    }
}
