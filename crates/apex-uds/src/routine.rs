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

/// Routine ID for set active map.
///
/// **Placeholder** (`0xFF00`) — real routine IDs are ROM-specific and must
/// be discovered via reverse engineering. Note that MHD+ may use
/// [`super::memory::RAM_ACTIVE_MAP_SLOT`] via WriteMemoryByAddress (0x3D)
/// instead of RoutineControl for runtime map switching.
pub const ROUTINE_ID_SET_ACTIVE_MAP: u16 = 0xFF00;
