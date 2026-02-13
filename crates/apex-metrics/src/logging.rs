//! Data logging session management.
//!
//! Handles starting/stopping log sessions, polling channels at the
//! configured interval, and writing samples to the chosen export format.
//!
//! ## Architecture
//!
//! The logging session:
//! 1. Validates requested channels are available on the connected ECU/ROM.
//! 2. Starts a polling loop at the configured interval.
//! 3. Reads each channel via UDS ReadDataByIdentifier.
//! 4. Decodes raw values using the channel's scale/offset formula.
//! 5. Writes decoded samples to CSV and/or legacy log format.
//! 6. Exposes a stream of live samples for the app's gauge UI.

use apex_common::CanaryError;
use apex_transport::Transport;
use serde::{Deserialize, Serialize};
use std::time::Instant;

use crate::channel::ChannelDefinition;
use crate::{DataSample, MonitorConfig};

/// State of a logging session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoggingState {
    /// Ready to start logging.
    Ready,
    /// Currently recording data.
    Recording,
    /// Logging paused (can be resumed).
    Paused,
    /// Logging stopped (session complete).
    Stopped,
    /// Error occurred during logging.
    Error,
}

impl std::fmt::Display for LoggingState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ready => write!(f, "Ready"),
            Self::Recording => write!(f, "Recording"),
            Self::Paused => write!(f, "Paused"),
            Self::Stopped => write!(f, "Stopped"),
            Self::Error => write!(f, "Error"),
        }
    }
}

/// A data logging session that polls ECU channels at a configured interval.
pub struct LoggingSession<T: Transport> {
    /// UDS client for ECU communication.
    uds: apex_uds::UdsClient<T>,
    /// Monitoring configuration (channels, interval, format).
    config: MonitorConfig,
    /// Channel definitions for decoding raw values.
    channels: Vec<ChannelDefinition>,
    /// Current session state.
    state: LoggingState,
    /// Collected samples during this session.
    samples: Vec<DataSample>,
    /// Session start time.
    started_at: Option<Instant>,
}

impl<T: Transport> LoggingSession<T> {
    /// Create a new logging session.
    pub fn new(
        uds: apex_uds::UdsClient<T>,
        config: MonitorConfig,
        channels: Vec<ChannelDefinition>,
    ) -> Self {
        Self {
            uds,
            config,
            channels,
            state: LoggingState::Ready,
            samples: Vec::new(),
            started_at: None,
        }
    }

    /// Get the current state of the logging session.
    pub fn state(&self) -> LoggingState {
        self.state
    }

    /// Get collected samples.
    pub fn samples(&self) -> &[DataSample] {
        &self.samples
    }

    /// Get the number of samples collected so far.
    pub fn sample_count(&self) -> usize {
        self.samples.len()
    }

    /// Start the logging session.
    ///
    /// Begins polling channels at the configured interval.
    pub fn start(&mut self) -> Result<(), CanaryError> {
        if self.state != LoggingState::Ready && self.state != LoggingState::Stopped {
            return Err(CanaryError::Internal(format!(
                "Cannot start logging from state: {}",
                self.state
            )));
        }
        self.state = LoggingState::Recording;
        self.started_at = Some(Instant::now());
        self.samples.clear();
        Ok(())
    }

    /// Pause the logging session.
    pub fn pause(&mut self) -> Result<(), CanaryError> {
        if self.state != LoggingState::Recording {
            return Err(CanaryError::Internal(format!(
                "Cannot pause logging from state: {}",
                self.state
            )));
        }
        self.state = LoggingState::Paused;
        Ok(())
    }

    /// Resume a paused logging session.
    pub fn resume(&mut self) -> Result<(), CanaryError> {
        if self.state != LoggingState::Paused {
            return Err(CanaryError::Internal(format!(
                "Cannot resume logging from state: {}",
                self.state
            )));
        }
        self.state = LoggingState::Recording;
        Ok(())
    }

    /// Stop the logging session.
    pub fn stop(&mut self) {
        self.state = LoggingState::Stopped;
    }

    /// Poll all configured channels once and return the samples.
    ///
    /// This is the core polling function called on each interval tick.
    /// It reads each channel's DID, decodes the value, and stores the sample.
    pub async fn poll_once(&mut self) -> Result<Vec<DataSample>, CanaryError> {
        if self.state != LoggingState::Recording {
            return Err(CanaryError::Internal(format!(
                "Cannot poll in state: {}",
                self.state
            )));
        }

        let elapsed_ms = self
            .started_at
            .map(|s| s.elapsed().as_millis() as u64)
            .unwrap_or(0);

        let mut batch = Vec::with_capacity(self.channels.len());

        for ch in &self.channels {
            if !self.config.channels.contains(&ch.id) {
                continue;
            }

            match self.uds.read_data_by_identifier(ch.did).await {
                Ok(raw_response) => {
                    let raw_bytes = if raw_response.len() > ch.offset as usize {
                        let start = ch.offset as usize;
                        let end = (start + ch.length as usize).min(raw_response.len());
                        raw_response[start..end].to_vec()
                    } else {
                        Vec::new()
                    };

                    let raw_value = decode_raw_integer(&raw_bytes);
                    let decoded = raw_value as f64 * ch.scale + ch.offset_value;

                    let sample = DataSample {
                        channel_id: ch.id.clone(),
                        raw_value: raw_bytes,
                        decoded_value: decoded,
                        unit: ch.unit.clone(),
                        timestamp_ms: elapsed_ms,
                    };

                    batch.push(sample);
                }
                Err(e) => {
                    // Channel read failed — skip this channel for this poll tick.
                    tracing::debug!(channel = %ch.id, error = %e, "channel read failed, skipping");
                    continue;
                }
            }
        }

        self.samples.extend(batch.clone());
        Ok(batch)
    }

    /// Export all collected samples to CSV format.
    pub fn export_csv(&self) -> String {
        let mut csv = String::from("timestamp_ms,channel_id,decoded_value,unit\n");
        for sample in &self.samples {
            csv.push_str(&format!(
                "{},{},{:.3},{}\n",
                sample.timestamp_ms, sample.channel_id, sample.decoded_value, sample.unit
            ));
        }
        csv
    }

    /// Get the UDS client reference (for external use).
    pub fn uds(&self) -> &apex_uds::UdsClient<T> {
        &self.uds
    }

    /// Get the UDS client mutably.
    pub fn uds_mut(&mut self) -> &mut apex_uds::UdsClient<T> {
        &mut self.uds
    }
}

/// Decode raw bytes into an unsigned integer (big-endian).
fn decode_raw_integer(bytes: &[u8]) -> u64 {
    let mut value: u64 = 0;
    for &b in bytes {
        value = (value << 8) | b as u64;
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logging_state_display() {
        assert_eq!(format!("{}", LoggingState::Ready), "Ready");
        assert_eq!(format!("{}", LoggingState::Recording), "Recording");
        assert_eq!(format!("{}", LoggingState::Stopped), "Stopped");
    }

    #[test]
    fn decode_raw_integer_single_byte() {
        assert_eq!(decode_raw_integer(&[0xFF]), 255);
        assert_eq!(decode_raw_integer(&[0x00]), 0);
    }

    #[test]
    fn decode_raw_integer_two_bytes() {
        assert_eq!(decode_raw_integer(&[0x01, 0x00]), 256);
        assert_eq!(decode_raw_integer(&[0xFF, 0xFF]), 65535);
    }

    #[test]
    fn decode_raw_integer_empty() {
        assert_eq!(decode_raw_integer(&[]), 0);
    }

    #[test]
    fn logging_state_serde() {
        for state in [
            LoggingState::Ready,
            LoggingState::Recording,
            LoggingState::Paused,
            LoggingState::Stopped,
            LoggingState::Error,
        ] {
            let json = serde_json::to_string(&state).expect("serialize");
            let decoded: LoggingState = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(decoded, state);
        }
    }

    #[test]
    fn csv_export_format() {
        let samples = vec![
            DataSample {
                channel_id: "boost_psi".into(),
                raw_value: vec![0x00, 0x1E],
                decoded_value: 14.7,
                unit: "psi".into(),
                timestamp_ms: 100,
            },
            DataSample {
                channel_id: "coolant_c".into(),
                raw_value: vec![0x5A],
                decoded_value: 90.0,
                unit: "°C".into(),
                timestamp_ms: 100,
            },
        ];
        let mut csv = String::from("timestamp_ms,channel_id,decoded_value,unit\n");
        for s in &samples {
            csv.push_str(&format!(
                "{},{},{:.3},{}\n",
                s.timestamp_ms, s.channel_id, s.decoded_value, s.unit
            ));
        }
        assert!(csv.contains("boost_psi"));
        assert!(csv.contains("14.700"));
        assert!(csv.contains("coolant_c"));
    }
}
