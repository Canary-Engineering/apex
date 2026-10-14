//! Transmission controller (EGS / VGS) identification.
//!
//! xHP tunes the ZF transmission control unit — the EGS (Elektronische
//! Getriebe Steuerung), whose 8HP implementation is the **VGS** mechatronic
//! module — plus Aisin and BMW DKG (dual-clutch). The first step of any TCU
//! operation is identifying the connected module so the correct base file and
//! memory map can be selected.
//!
//! RE source: `dev/xHP/XHP_FLASHTOOL_RE.md` (xHP reads `VgsgHwNumber` /
//! `EgsModuleInfo`, selects a per-module `TCU_BASE_FILE`).

use apex_common::CanaryError;
use apex_transport::Transport;
use apex_uds::UdsClient;
use serde::{Deserialize, Serialize};

/// Transmission family the TCU controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransmissionFamily {
    /// ZF 6HP (6-speed torque-converter auto).
    Zf6Hp,
    /// ZF 8HP (8-speed torque-converter auto; EGS = VGS mechatronic module).
    Zf8Hp,
    /// BMW DKG (dual-clutch / DCT).
    Dkg,
    /// Aisin (e.g. GA8, `AisinGsaw01`).
    Aisin,
}

impl std::fmt::Display for TransmissionFamily {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Zf6Hp => write!(f, "ZF 6HP"),
            Self::Zf8Hp => write!(f, "ZF 8HP"),
            Self::Dkg => write!(f, "DKG"),
            Self::Aisin => write!(f, "Aisin"),
        }
    }
}

/// Identification read from the transmission controller.
///
/// Mirrors xHP's `EgsModuleInfo` + `VgsgHwNumber`. Used to pick the matching
/// `TCU_BASE_FILE` and memory map.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VgsModuleInfo {
    /// Detected transmission family (may be `None` until a mapping table exists).
    pub family: Option<TransmissionFamily>,
    /// VGS/EGS hardware number (xHP `VgsgHwNumber`).
    pub hw_number: String,
    /// Software / supplier version string.
    pub sw_version: String,
    /// Raw identification DID bytes, for diagnostics.
    pub raw_ident: Vec<u8>,
}

// ── Identification DIDs (UDS ReadDataByIdentifier 0x22) ──────────────────
//
// These are the standard ISO-14229 / BMW identification DIDs. Which one carries
// the VGS hardware number must be confirmed against a real EGS module; they are
// recorded here as the candidates to try (see the RE doc). The read path itself
// is correct and reusable.

/// VIN (ISO 14229 standard DID).
pub const DID_VIN: u16 = 0xF190;
/// ECU hardware (part) number — candidate for the VGS hardware number.
pub const DID_HW_NUMBER: u16 = 0xF191;
/// ECU software number / version.
pub const DID_SW_NUMBER: u16 = 0xF194;

/// Identify the connected transmission controller.
///
/// Reads the standard identification DIDs over UDS. The caller must already be
/// in an appropriate diagnostic session. Family classification from the hardware
/// number is **not yet implemented** — it needs a VGS-hw-number → family table
/// built from known modules (same approach as the engine ROM DB), so `family`
/// comes back `None` for now while `hw_number` / `sw_version` are populated.
pub async fn identify_vgs<T: Transport>(
    uds: &UdsClient<T>,
) -> Result<VgsModuleInfo, CanaryError> {
    let hw = uds.read_data_by_identifier(DID_HW_NUMBER).await?;
    let sw = uds.read_data_by_identifier(DID_SW_NUMBER).await?;

    let hw_number = decode_ascii(&hw[..]);
    let sw_version = decode_ascii(&sw[..]);

    let mut raw_ident = Vec::with_capacity(hw.len() + sw.len());
    raw_ident.extend_from_slice(&hw[..]);
    raw_ident.extend_from_slice(&sw[..]);

    Ok(VgsModuleInfo {
        family: classify_family(&hw_number),
        hw_number,
        sw_version,
        raw_ident,
    })
}

/// Classify the transmission family from a VGS hardware number.
///
/// **Not yet implemented** — returns `None`. A real mapping requires a table of
/// known VGS/EGS hardware numbers per family, which does not ship in any tool
/// (xHP sources it from its backend). Build it from owned module dumps.
fn classify_family(_hw_number: &str) -> Option<TransmissionFamily> {
    None
}

/// Best-effort ASCII decode of an identification DID payload (trailing NUL/0xFF
/// trimmed). Non-ASCII payloads render as a hex string.
fn decode_ascii(bytes: &[u8]) -> String {
    let trimmed: Vec<u8> = bytes
        .iter()
        .copied()
        .take_while(|&b| b != 0x00 && b != 0xFF)
        .collect();
    if !trimmed.is_empty() && trimmed.iter().all(|&b| b.is_ascii_graphic() || b == b' ') {
        String::from_utf8_lossy(&trimmed).trim().to_string()
    } else {
        bytes.iter().map(|b| format!("{b:02X}")).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use apex_test_utils::MockTransport;

    #[tokio::test]
    async fn identify_vgs_reads_hw_and_sw() {
        let mock = MockTransport::new();
        // RDBI 0xF191 → "7823456" ; RDBI 0xF194 → "0005"
        mock.push_ok(&[0x62, 0xF1, 0x91, b'7', b'8', b'2', b'3', b'4', b'5', b'6']);
        mock.push_ok(&[0x62, 0xF1, 0x94, b'0', b'0', b'0', b'5']);

        let uds = UdsClient::new(mock);
        let info = identify_vgs(&uds).await.unwrap();
        assert_eq!(info.hw_number, "7823456");
        assert_eq!(info.sw_version, "0005");
        // Family classification is intentionally not implemented yet.
        assert_eq!(info.family, None);
    }

    #[test]
    fn decode_ascii_handles_binary() {
        assert_eq!(decode_ascii(&[0x41, 0x42, 0x00, 0x00]), "AB");
        assert_eq!(decode_ascii(&[0x01, 0x02]), "0102");
    }
}
