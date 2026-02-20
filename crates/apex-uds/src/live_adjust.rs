//! Live Adjustments executor — bridges menu state transitions to UDS commands.
//!
//! The MHD+ menu system produces [`MenuState`] transitions via pure functions
//! in [`apex_common::menu`]. This module translates those transitions into
//! actual UDS commands: map switching, exhaust flap control, CEL/tach
//! actuator overrides, and ECU RAM reads.
//!
//! # Address map
//!
//! All RAM addresses and IO Control DIDs are ECU/ROM-specific. The
//! [`LiveAdjustAddressMap`] must be populated with real values from reverse
//! engineering before any commands will succeed. Placeholder values
//! (`0xFFFFFFFF` for addresses, `0x0000` for DIDs) are detected and
//! skipped with a warning.

use apex_common::{
    selection_to_exhaust_flap, CanaryError, EngineFamily, ExhaustFlapMode, MenuPage, MenuState,
};
use apex_transport::Transport;
use serde::{Deserialize, Serialize};

use crate::io_control;

/// Sentinel value for placeholder IO Control DIDs.
const PLACEHOLDER_DID: u16 = 0x0000;

/// Returns `true` if the DID is the placeholder sentinel.
fn is_placeholder_did(did: u16) -> bool {
    did == PLACEHOLDER_DID
}

/// RAM address map for live adjustment features.
///
/// Addresses are ECU/ROM-specific and must be populated from RE data.
/// Using `0xFFFFFFFF` as a placeholder will cause `write_memory` to refuse
/// the operation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveAdjustAddressMap {
    /// RAM address for the active map slot index (0-based byte).
    pub active_map_slot: u32,
    /// RAM address for exhaust flap override mode byte.
    pub exhaust_flap_mode: u32,
    /// RAM address for current ethanol content byte.
    pub ethanol_content: u32,
    /// IO Control DID for CEL/MIL lamp.
    pub cel_control: u16,
    /// IO Control DID for RPM gauge override.
    pub tach_control: u16,
}

impl Default for LiveAdjustAddressMap {
    fn default() -> Self {
        Self {
            active_map_slot: 0xFFFF_FFFF,
            exhaust_flap_mode: 0xFFFF_FFFF,
            ethanol_content: 0xFFFF_FFFF,
            cel_control: 0x0000,
            tach_control: 0x0000,
        }
    }
}

/// Result of executing a menu state change.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveAdjustResult {
    /// Descriptions of UDS commands that were sent.
    pub actions_taken: Vec<String>,
    /// Non-fatal issues encountered during execution.
    pub warnings: Vec<String>,
}

/// Current live adjustment values read from ECU RAM.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveState {
    /// Active map slot (1-based).
    pub current_map_slot: u8,
    /// Current exhaust flap override mode.
    pub exhaust_flap_mode: ExhaustFlapMode,
    /// Ethanol content percentage (0–100).
    pub ethanol_content_percent: u8,
}

/// Execute the UDS commands implied by a menu state transition.
///
/// Compares `old_state` and `new_state` to determine what changed,
/// then sends the appropriate UDS commands via the provided [`UdsClient`](crate::UdsClient).
///
/// # Menu transition logic
///
/// | Transition | Actions |
/// |---|---|
/// | Idle → Active | Start CEL blink, set tach needle |
/// | Active: page changed | Update CEL pattern, reset tach |
/// | Active: selection changed | Update tach needle |
/// | Active → Idle (confirm) | Apply selection, clear CEL + tach |
pub async fn execute_menu_transition<T: Transport>(
    uds: &crate::UdsClient<T>,
    old_state: &MenuState,
    new_state: &MenuState,
    addresses: &LiveAdjustAddressMap,
    engine_family: EngineFamily,
) -> Result<LiveAdjustResult, CanaryError> {
    let mut result = LiveAdjustResult {
        actions_taken: vec![],
        warnings: vec![],
    };

    match (old_state.active, new_state.active) {
        (false, true) => {
            set_cel_on(uds, addresses, &mut result).await;
            set_tach_rpm(uds, addresses, new_state.page, new_state.selection, &mut result).await;
        }
        (true, true) => {
            if old_state.page != new_state.page {
                set_cel_on(uds, addresses, &mut result).await;
                set_tach_rpm(
                    uds,
                    addresses,
                    new_state.page,
                    new_state.selection,
                    &mut result,
                )
                .await;
            } else if old_state.selection != new_state.selection {
                set_tach_rpm(
                    uds,
                    addresses,
                    new_state.page,
                    new_state.selection,
                    &mut result,
                )
                .await;
            }
        }
        (true, false) => {
            apply_selection(uds, old_state, addresses, engine_family, &mut result).await?;
            clear_overrides(uds, addresses, &mut result).await;
        }
        (false, false) => {}
    }

    Ok(result)
}

/// Switch map slot from the app (phone-triggered, no menu involved).
pub async fn app_switch_map<T: Transport>(
    uds: &crate::UdsClient<T>,
    slot: u8,
    engine_family: EngineFamily,
) -> Result<(), CanaryError> {
    uds.switch_map(slot, engine_family).await
}

/// Read the current live adjustment state from the ECU.
///
/// Reads active map slot, exhaust flap mode, and ethanol content from
/// ECU RAM using the provided address map. All three addresses must be
/// non-placeholder or the corresponding read will fail.
pub async fn read_live_state<T: Transport>(
    uds: &crate::UdsClient<T>,
    addresses: &LiveAdjustAddressMap,
) -> Result<LiveState, CanaryError> {
    let slot_data = uds.read_memory(addresses.active_map_slot, 1).await?;
    let slot_byte = slot_data.first().copied().unwrap_or(0);
    let current_map_slot = if slot_byte < 8 {
        slot_byte + 1
    } else {
        tracing::warn!("ECU returned out-of-range map slot byte: 0x{slot_byte:02X}, defaulting to 1");
        1
    };

    let flap_data = uds.read_memory(addresses.exhaust_flap_mode, 1).await?;
    let exhaust_flap_mode = selection_to_exhaust_flap(flap_data.first().copied().unwrap_or(0));

    let eth_data = uds.read_memory(addresses.ethanol_content, 1).await?;
    let ethanol_content_percent = eth_data.first().copied().unwrap_or(0);

    Ok(LiveState {
        current_map_slot,
        exhaust_flap_mode,
        ethanol_content_percent,
    })
}

// ── Internal helpers ──────────────────────────────────────────────────────

async fn set_cel_on<T: Transport>(
    uds: &crate::UdsClient<T>,
    addresses: &LiveAdjustAddressMap,
    result: &mut LiveAdjustResult,
) {
    if is_placeholder_did(addresses.cel_control) {
        result
            .warnings
            .push("CEL control DID is placeholder (0x0000), skipping".into());
        return;
    }
    match uds
        .io_control(
            addresses.cel_control,
            io_control::SHORT_TERM_ADJUSTMENT,
            &[0x01],
        )
        .await
    {
        Ok(_) => result.actions_taken.push("CEL blink activated".into()),
        Err(e) => result
            .warnings
            .push(format!("CEL IO control failed: {e}")),
    }
}

async fn set_tach_rpm<T: Transport>(
    uds: &crate::UdsClient<T>,
    addresses: &LiveAdjustAddressMap,
    page: MenuPage,
    selection: u8,
    result: &mut LiveAdjustResult,
) {
    if is_placeholder_did(addresses.tach_control) {
        result
            .warnings
            .push("tach control DID is placeholder (0x0000), skipping".into());
        return;
    }
    let rpm = apex_common::rpm_for_selection(page, selection);
    let rpm_bytes = rpm.to_be_bytes();
    match uds
        .io_control(
            addresses.tach_control,
            io_control::SHORT_TERM_ADJUSTMENT,
            &rpm_bytes,
        )
        .await
    {
        Ok(_) => result
            .actions_taken
            .push(format!("tach set to {rpm} RPM")),
        Err(e) => result
            .warnings
            .push(format!("tach IO control failed: {e}")),
    }
}

async fn apply_selection<T: Transport>(
    uds: &crate::UdsClient<T>,
    state: &MenuState,
    _addresses: &LiveAdjustAddressMap,
    engine_family: EngineFamily,
    result: &mut LiveAdjustResult,
) -> Result<(), CanaryError> {
    match state.page {
        MenuPage::MapSwitch => {
            uds.switch_map(state.selection, engine_family).await?;
            result
                .actions_taken
                .push(format!("switched to map slot {}", state.selection));
        }
        MenuPage::ExhaustFlap => {
            let mode = selection_to_exhaust_flap(state.selection);
            uds.write_exhaust_flap_mode(mode).await?;
            result
                .actions_taken
                .push(format!("exhaust flap set to {mode:?}"));
        }
        MenuPage::EthanolView => {
            result
                .actions_taken
                .push("ethanol view confirmed (read-only, no action)".into());
        }
    }
    Ok(())
}

async fn clear_overrides<T: Transport>(
    uds: &crate::UdsClient<T>,
    addresses: &LiveAdjustAddressMap,
    result: &mut LiveAdjustResult,
) {
    if !is_placeholder_did(addresses.cel_control) {
        match uds.io_return_control(addresses.cel_control).await {
            Ok(()) => result.actions_taken.push("CEL override cleared".into()),
            Err(e) => result
                .warnings
                .push(format!("CEL return-control failed: {e}")),
        }
    }
    if !is_placeholder_did(addresses.tach_control) {
        match uds.io_return_control(addresses.tach_control).await {
            Ok(()) => result.actions_taken.push("tach override cleared".into()),
            Err(e) => result
                .warnings
                .push(format!("tach return-control failed: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_map_defaults_to_placeholders() {
        let map = LiveAdjustAddressMap::default();
        assert_eq!(map.active_map_slot, 0xFFFF_FFFF);
        assert_eq!(map.exhaust_flap_mode, 0xFFFF_FFFF);
        assert_eq!(map.ethanol_content, 0xFFFF_FFFF);
        assert_eq!(map.cel_control, 0x0000);
        assert_eq!(map.tach_control, 0x0000);
    }

    #[test]
    fn live_state_serde_roundtrip() {
        let state = LiveState {
            current_map_slot: 2,
            exhaust_flap_mode: ExhaustFlapMode::ForceOpen,
            ethanol_content_percent: 42,
        };
        let json = serde_json::to_string(&state).expect("serialize");
        let decoded: LiveState = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded.current_map_slot, state.current_map_slot);
        assert_eq!(decoded.exhaust_flap_mode, state.exhaust_flap_mode);
        assert_eq!(
            decoded.ethanol_content_percent,
            state.ethanol_content_percent
        );
    }

    #[test]
    fn live_adjust_result_construction() {
        let result = LiveAdjustResult {
            actions_taken: vec!["switched to map slot 2".into()],
            warnings: vec!["CEL control DID is placeholder".into()],
        };
        assert_eq!(result.actions_taken.len(), 1);
        assert_eq!(result.warnings.len(), 1);
    }

    #[test]
    fn live_adjust_result_serde_roundtrip() {
        let result = LiveAdjustResult {
            actions_taken: vec!["map switched".into(), "CEL cleared".into()],
            warnings: vec![],
        };
        let json = serde_json::to_string(&result).expect("serialize");
        let decoded: LiveAdjustResult = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded.actions_taken, result.actions_taken);
        assert_eq!(decoded.warnings, result.warnings);
    }

    #[test]
    fn address_map_serde_roundtrip() {
        let map = LiveAdjustAddressMap {
            active_map_slot: 0x4000_1234,
            exhaust_flap_mode: 0x4000_5678,
            ethanol_content: 0x4000_9ABC,
            cel_control: 0xF100,
            tach_control: 0xF200,
        };
        let json = serde_json::to_string(&map).expect("serialize");
        let decoded: LiveAdjustAddressMap = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded.active_map_slot, map.active_map_slot);
        assert_eq!(decoded.exhaust_flap_mode, map.exhaust_flap_mode);
        assert_eq!(decoded.ethanol_content, map.ethanol_content);
        assert_eq!(decoded.cel_control, map.cel_control);
        assert_eq!(decoded.tach_control, map.tach_control);
    }

    #[test]
    fn placeholder_did_detection() {
        assert!(is_placeholder_did(0x0000));
        assert!(!is_placeholder_did(0xF100));
        assert!(!is_placeholder_did(0x0001));
    }
}
