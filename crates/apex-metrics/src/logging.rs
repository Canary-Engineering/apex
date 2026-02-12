//! Data logging session management.
//!
//! Handles starting/stopping log sessions, polling channels at the
//! configured interval, and writing samples to the chosen export format.
//!
//! ## Planned implementation
//!
//! The logging session will:
//! 1. Validate requested channels are available on the connected ECU/ROM.
//! 2. Start a polling loop at the configured interval.
//! 3. Read each channel via UDS ReadDataByIdentifier.
//! 4. Decode raw values using the channel's scale/offset formula.
//! 5. Write decoded samples to CSV and/or legacy log format.
//! 6. Expose a stream/channel of live samples for the app's gauge UI.
