//! # apex-metrics
//!
//! ECU monitoring, data logging, DTC management, and adaptations reset.
//!
//! This crate provides:
//!
//! - **Live monitoring** — read 50+ data channels from the ECU in real time.
//! - **Data logging** — record channel values to CSV and legacy log formats.
//! - **DTC management** — read and clear Diagnostic Trouble Codes.
//! - **Adaptations reset** — reset ECU learned values.
//!
//! All data is read via UDS ReadDataByIdentifier (0x22) requests through
//! the `apex-uds` layer.

pub mod channel;
pub mod channel_import;
pub mod dtc_service;
pub mod export;
pub mod logging;

/// A live data sample from a single monitoring channel.
#[derive(Debug, Clone)]
pub struct DataSample {
    /// Channel identifier.
    pub channel_id: String,
    /// Raw value from the ECU.
    pub raw_value: Vec<u8>,
    /// Decoded human-readable value (e.g., "14.7" for AFR).
    pub decoded_value: f64,
    /// Unit string (e.g., "°C", "psi", "RPM").
    pub unit: String,
    /// Timestamp in milliseconds since logging start.
    pub timestamp_ms: u64,
}

/// Configuration for a monitoring/logging session.
#[derive(Debug, Clone)]
pub struct MonitorConfig {
    /// Channel IDs to monitor (up to 30 for logging).
    pub channels: Vec<String>,
    /// Polling interval in milliseconds.
    pub poll_interval_ms: u32,
    /// Whether to log data to file (vs. live display only).
    pub log_to_file: bool,
    /// Export format for logged data.
    pub export_format: export::ExportFormat,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_sample_creation() {
        let sample = DataSample {
            channel_id: "boost_psi".into(),
            raw_value: vec![0x00, 0x1E],
            decoded_value: 14.7,
            unit: "psi".into(),
            timestamp_ms: 1234,
        };
        assert_eq!(sample.channel_id, "boost_psi");
        assert!((sample.decoded_value - 14.7).abs() < f64::EPSILON);
        assert_eq!(sample.unit, "psi");
    }

    #[test]
    fn monitor_config_default_values() {
        let config = MonitorConfig {
            channels: vec!["boost_psi".into(), "coolant_c".into()],
            poll_interval_ms: 100,
            log_to_file: true,
            export_format: export::ExportFormat::Csv,
        };
        assert_eq!(config.channels.len(), 2);
        assert_eq!(config.poll_interval_ms, 100);
        assert!(config.log_to_file);
    }
}
