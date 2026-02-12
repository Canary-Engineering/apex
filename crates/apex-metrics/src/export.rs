//! Log data export formats.
//!
//! Supports CSV (universal) and a legacy log format compatible with
//! common log analysis tools.

use serde::{Deserialize, Serialize};

/// Supported log export formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExportFormat {
    /// Standard CSV — universally readable, one row per sample.
    Csv,
    /// Legacy log format — compatible with common mobile flasher log tools.
    /// File extension: `.canarylog`. Format details will be determined during RE.
    LegacyLog,
}

impl std::fmt::Display for ExportFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Csv => write!(f, "CSV"),
            Self::LegacyLog => write!(f, "Legacy log"),
        }
    }
}

impl ExportFormat {
    /// File extension for this format.
    pub fn extension(&self) -> &str {
        match self {
            Self::Csv => "csv",
            Self::LegacyLog => "canarylog",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_format_display() {
        assert_eq!(format!("{}", ExportFormat::Csv), "CSV");
        assert_eq!(format!("{}", ExportFormat::LegacyLog), "Legacy log");
    }

    #[test]
    fn export_format_extension() {
        assert_eq!(ExportFormat::Csv.extension(), "csv");
        assert_eq!(ExportFormat::LegacyLog.extension(), "canarylog");
    }

    #[test]
    fn export_format_serde_roundtrip() {
        for fmt in [ExportFormat::Csv, ExportFormat::LegacyLog] {
            let json = serde_json::to_string(&fmt).expect("serialize");
            let decoded: ExportFormat = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(decoded, fmt);
        }
    }
}
