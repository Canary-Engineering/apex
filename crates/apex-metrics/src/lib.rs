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
//! - **Unit conversions** — pressure, temperature, speed display preferences.
//!
//! Channels are read via UDS ReadDataByIdentifier (0x22) or
//! ReadMemoryByAddress (0x23) through the `apex-uds` layer.

pub mod channel;
pub mod channel_import;
pub mod code_history;
pub mod dtc_service;
pub mod export;
pub mod logging;
pub mod units;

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
    /// Pedal position threshold (%) for auto-start logging. `None` = manual start only.
    pub auto_start_pedal_threshold: Option<u8>,
    /// Channel ID to monitor for auto-start trigger (e.g., `"accel_pedal_pct"`).
    pub auto_start_channel_id: Option<String>,
    /// Shift light RPM — flash UI when RPM exceeds this.
    pub shift_light_rpm: Option<u16>,
    /// Peak hold time in milliseconds (how long peak indicator stays).
    pub peak_hold_ms: Option<u32>,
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
            auto_start_pedal_threshold: None,
            auto_start_channel_id: None,
            shift_light_rpm: None,
            peak_hold_ms: None,
        };
        assert_eq!(config.channels.len(), 2);
        assert_eq!(config.poll_interval_ms, 100);
        assert!(config.log_to_file);
        assert!(config.auto_start_pedal_threshold.is_none());
        assert!(config.shift_light_rpm.is_none());
    }

    #[test]
    fn monitor_config_with_auto_start() {
        let config = MonitorConfig {
            channels: vec!["rpm".into()],
            poll_interval_ms: 50,
            log_to_file: true,
            export_format: export::ExportFormat::Csv,
            auto_start_pedal_threshold: Some(10),
            auto_start_channel_id: Some("accel_pedal_pct".into()),
            shift_light_rpm: Some(7000),
            peak_hold_ms: Some(3000),
        };
        assert_eq!(config.auto_start_pedal_threshold, Some(10));
        assert_eq!(config.auto_start_channel_id.as_deref(), Some("accel_pedal_pct"));
        assert_eq!(config.shift_light_rpm, Some(7000));
        assert_eq!(config.peak_hold_ms, Some(3000));
    }
}
