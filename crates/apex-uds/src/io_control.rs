//! UDS InputOutputControlByIdentifier (0x2F) — actuator overrides.
//!
//! This service allows temporary control of ECU actuators (CEL/MIL lamp,
//! tachometer needle, exhaust flap solenoid) from the diagnostic tester.
//! Used for menu system feedback (blink CEL, sweep tach needle).
//!
//! # Note
//!
//! Whether MHD+ uses IOControl (0x2F) or WriteMemoryByAddress (0x3D) for
//! CEL/tach control is not confirmed. The MHD+ menu system runs custom code
//! inside the DME, so these actuators may be driven by internal firmware
//! rather than external UDS commands. The IOControl interface is provided
//! here for completeness — app-side menu orchestration would use these
//! if the ECU supports the relevant DIDs.
//!
//! # Placeholder DIDs
//!
//! All actuator DIDs in this module are placeholders (`0x0000`). Real
//! values are ROM-specific and require reverse engineering.

/// UDS service ID: InputOutputControlByIdentifier.
pub const IO_CONTROL_BY_ID: u8 = 0x2F;

/// Sub-function: return control to ECU (undo all overrides).
pub const RETURN_CONTROL_TO_ECU: u8 = 0x00;

/// Sub-function: reset to default.
pub const RESET_TO_DEFAULT: u8 = 0x01;

/// Sub-function: freeze current state.
pub const FREEZE_CURRENT_STATE: u8 = 0x02;

/// Sub-function: short-term adjustment (set a specific value).
pub const SHORT_TERM_ADJUSTMENT: u8 = 0x03;

// ── Placeholder actuator DIDs (ROM-specific, need RE) ──────────────────

/// DID for MIL / CEL control (blink on/off).
///
/// **Placeholder** — real DID is ROM-specific.
pub const DID_MIL_CONTROL: u16 = 0x0000;

/// DID for tachometer needle override.
///
/// **Placeholder** — real DID is ROM-specific.
pub const DID_TACH_OVERRIDE: u16 = 0x0000;

/// DID for exhaust flap actuator override.
///
/// **Placeholder** — real DID is ROM-specific.
pub const DID_EXHAUST_FLAP: u16 = 0x0000;

/// Build an IOControl request for short-term adjustment.
///
/// Format: `[0x2F, DID_hi, DID_lo, 0x03, control_bytes...]`
pub fn build_io_control_request(did: u16, control_option: u8, data: &[u8]) -> Vec<u8> {
    let mut req = Vec::with_capacity(4 + data.len());
    req.push(IO_CONTROL_BY_ID);
    req.push((did >> 8) as u8);
    req.push(did as u8);
    req.push(control_option);
    req.extend_from_slice(data);
    req
}

/// Build an IOControl request to return control to the ECU.
///
/// Format: `[0x2F, DID_hi, DID_lo, 0x00]`
pub fn build_return_control_request(did: u16) -> Vec<u8> {
    build_io_control_request(did, RETURN_CONTROL_TO_ECU, &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn io_control_request_format() {
        let req = build_io_control_request(0xF100, SHORT_TERM_ADJUSTMENT, &[0x01]);
        assert_eq!(req, vec![0x2F, 0xF1, 0x00, 0x03, 0x01]);
    }

    #[test]
    fn return_control_request_format() {
        let req = build_return_control_request(0xF100);
        assert_eq!(req, vec![0x2F, 0xF1, 0x00, 0x00]);
    }
}
