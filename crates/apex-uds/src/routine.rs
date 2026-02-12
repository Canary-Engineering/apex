//! UDS RoutineControl (0x31) — start/stop ECU routines.
//!
//! Used for runtime actions such as map switching (set active map slot).
//! Routine IDs are ROM-specific and must be obtained from RE.

/// UDS service ID: RoutineControl.
pub const ROUTINE_CONTROL: u8 = 0x31;

/// Sub-function: Start routine.
pub const START_ROUTINE: u8 = 0x01;
/// Sub-function: Stop routine.
pub const STOP_ROUTINE: u8 = 0x02;

/// Routine ID for set active map (placeholder; replace with RE value).
pub const ROUTINE_ID_SET_ACTIVE_MAP: u16 = 0xFF00;
