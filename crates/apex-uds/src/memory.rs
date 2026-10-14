//! UDS memory access services — ReadMemoryByAddress (0x23) and WriteMemoryByAddress (0x3D).
//!
//! These services allow direct read/write access to ECU RAM addresses. They
//! are used by tuning apps (MHD, BM3) for runtime operations like:
//!
//! - Switching the active map slot (write map index to a known RAM address)
//! - Controlling the exhaust flap mode
//! - Reading the current ethanol content
//! - CEL / tach needle control for the menu system
//!
//! # Safety
//!
//! Writing to arbitrary ECU RAM is inherently dangerous. Callers must ensure
//! the target address is valid for the connected ROM and that the ECU is in
//! an appropriate diagnostic session with security access granted.
//!
//! # Address format
//!
//! The MG1 ECU uses 4-byte addresses and 1–4 byte data lengths.
//! The `addressAndLengthFormatIdentifier` byte encodes:
//! - High nibble: number of bytes for `memorySize`
//! - Low nibble: number of bytes for `memoryAddress`
//!
//! For MG1: `0x14` = 1-byte size + 4-byte address (most common).
//!
//! # Placeholder RAM addresses
//!
//! All RAM addresses in this module are placeholders (`0xFFFFFFFF`). Real
//! values are ROM-specific and require reverse engineering or traffic capture.

/// UDS service ID: ReadMemoryByAddress.
pub const READ_MEMORY_BY_ADDRESS: u8 = 0x23;

/// UDS service ID: WriteMemoryByAddress.
pub const WRITE_MEMORY_BY_ADDRESS: u8 = 0x3D;

/// Address-and-length format: 1-byte size field + 4-byte address field.
///
/// High nibble = `memorySize` byte count (1), low nibble = `memoryAddress` byte count (4).
pub const ADDR_LEN_FORMAT_1B_4B: u8 = 0x14;

/// Address-and-length format: 2-byte size field + 4-byte address field.
pub const ADDR_LEN_FORMAT_2B_4B: u8 = 0x24;

// ── Placeholder RAM addresses (ROM-specific, need RE) ──────────────────
//
// These addresses are unknown. They must be discovered via live traffic
// capture during MHD+ Live Adjustments, or by disassembling DME firmware.
// When real values are found, update them per EngineFamily/ROM variant.

/// RAM address for the active map slot index (0-based).
///
/// **Placeholder** — real address is ROM-specific.
/// Writing a single byte (0x00–0x03) selects map slots 1–4.
pub const RAM_ACTIVE_MAP_SLOT: u32 = 0xFFFF_FFFF;

/// RAM address for exhaust flap override mode.
///
/// **Placeholder** — real address is ROM-specific.
/// Values: 0x00 = OEM, 0x01 = force open, 0x02 = force closed.
///
/// Bench-unconfirmed **candidate** (N55 / MEVD17.2 `DME861_R1C9J8B3B`):
/// `AKR_stSollPosExtEgFlap` @ `0x4002518C` (external exhaust-gas flap setpoint
/// position; see `docs/MHD_PLUS.md` §5). MG1/B58 differs. Keep this as the
/// placeholder until live capture confirms the write.
pub const RAM_EXHAUST_FLAP_MODE: u32 = 0xFFFF_FFFF;

/// RAM address for current ethanol content (read-only from CAN ECA).
///
/// **Placeholder** — real address is ROM-specific.
/// Value: 0–100 representing percentage.
pub const RAM_ETHANOL_CONTENT: u32 = 0xFFFF_FFFF;

/// RAM address for MIL / CEL control (blink mode).
///
/// **Placeholder** — real address is ROM-specific.
/// This may not exist as a direct RAM write; CEL control might be via
/// IOControl (0x2F) or through the menu system's custom DME code.
pub const RAM_CEL_CONTROL: u32 = 0xFFFF_FFFF;

/// RAM address for tachometer needle override.
///
/// Used by the map-switch feature: switching maps jerks the tach needle to a
/// map-coded RPM as visual confirmation, then restores true engine speed.
///
/// **Placeholder** — real address is ROM-specific.
/// Value: target RPM as a 16-bit value.
///
/// Bench-unconfirmed **candidate** (N55 / MEVD17.2 ROM `DME861_R1C9J8B3B`):
/// `Status_pia_anzeige_rpm_vs` @ `0x50802D54`, 2 bytes — the DME's displayed-RPM
/// variable the KOMBI reads for the tach needle (see `docs/MHD_PLUS.md` §3b/§5).
/// MG1/B58 is a different address
/// space. Keep this as the placeholder until a live capture confirms the write;
/// the `is_placeholder_address` guard must keep blocking `0xFFFFFFFF`.
pub const RAM_TACH_OVERRIDE: u32 = 0xFFFF_FFFF;

/// Sentinel value indicating a placeholder RAM address.
/// All placeholder addresses use this value and MUST NOT be sent to an ECU.
pub const PLACEHOLDER_ADDRESS: u32 = 0xFFFF_FFFF;

/// Returns `true` if the address is the placeholder sentinel.
///
/// Callers should check this before issuing any read/write to prevent
/// accidentally operating on the placeholder address 0xFFFFFFFF.
pub fn is_placeholder_address(addr: u32) -> bool {
    addr == PLACEHOLDER_ADDRESS
}

/// Encode a 4-byte memory address as big-endian bytes.
pub fn encode_address_4b(addr: u32) -> [u8; 4] {
    addr.to_be_bytes()
}

/// Build a ReadMemoryByAddress request frame.
///
/// Format: `[0x23, addressAndLengthFormat, address[4], memorySize[1]]`
pub fn build_read_memory_request(address: u32, size: u8) -> Vec<u8> {
    let mut req = Vec::with_capacity(7);
    req.push(READ_MEMORY_BY_ADDRESS);
    req.push(ADDR_LEN_FORMAT_1B_4B);
    req.extend_from_slice(&encode_address_4b(address));
    req.push(size);
    req
}

/// Build a WriteMemoryByAddress request frame.
///
/// Returns an error if `data` is empty or exceeds 255 bytes.
pub fn build_write_memory_request(address: u32, data: &[u8]) -> Result<Vec<u8>, &'static str> {
    if data.is_empty() || data.len() > 255 {
        return Err("WriteMemoryByAddress data must be 1-255 bytes");
    }
    let mut req = Vec::with_capacity(7 + data.len());
    req.push(WRITE_MEMORY_BY_ADDRESS);
    req.push(ADDR_LEN_FORMAT_1B_4B);
    req.extend_from_slice(&encode_address_4b(address));
    req.push(data.len() as u8);
    req.extend_from_slice(data);
    Ok(req)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_request_format() {
        let req = build_read_memory_request(0x4000_1234, 1);
        assert_eq!(req, vec![0x23, 0x14, 0x40, 0x00, 0x12, 0x34, 0x01]);
    }

    #[test]
    fn write_request_format() {
        let req = build_write_memory_request(0x4000_1234, &[0x02]).unwrap();
        assert_eq!(req, vec![0x3D, 0x14, 0x40, 0x00, 0x12, 0x34, 0x01, 0x02]);
    }

    #[test]
    fn write_request_multi_byte() {
        let req = build_write_memory_request(0x8070_0000, &[0x03, 0xE8]).unwrap();
        assert_eq!(req, vec![0x3D, 0x14, 0x80, 0x70, 0x00, 0x00, 0x02, 0x03, 0xE8]);
    }

    #[test]
    fn address_encoding() {
        assert_eq!(encode_address_4b(0x0000_0000), [0x00, 0x00, 0x00, 0x00]);
        assert_eq!(encode_address_4b(0xFFFF_FFFF), [0xFF, 0xFF, 0xFF, 0xFF]);
        assert_eq!(encode_address_4b(0x4000_1234), [0x40, 0x00, 0x12, 0x34]);
    }
}
