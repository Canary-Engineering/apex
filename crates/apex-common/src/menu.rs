//! MHD+ steering wheel menu system — types and pure state machine.
//!
//! The MHD+ menu system is a paged menu entered via the BC or SET/LIM button
//! on the steering wheel (hold for 2 seconds). The CEL blinks in a pattern
//! indicating the current page, and the RPM needle shows the selection value.
//!
//! # Pages
//!
//! | Page | CEL pattern | RPM meaning                    | Function           |
//! |------|-------------|--------------------------------|--------------------|
//! | 1    | 1 blink     | 1000 = Map 1, 2000 = Map 2, … | Map switching      |
//! | 2    | 2 blinks    | 0 = OEM, 1000 = open, 2000 = closed | Exhaust flap  |
//! | 3    | 3 blinks    | 1000 = 10% E, 7500 = 75% E    | Ethanol quick-view |
//!
//! # Interaction flow
//!
//! 1. **Enter**: Hold BC or SET/LIM for 2 s → CEL starts blinking, tach jumps.
//! 2. **Navigate**: Cruise UP/DOWN rocker cycles the selection within a page.
//! 3. **Change page**: Quick-press BC or SET/LIM → CEL pattern changes.
//! 4. **Confirm & exit**: Hold BC or SET/LIM for 2 s → selection applied, CEL stops.
//!
//! # Architecture note
//!
//! In MHD+, this FSM runs as custom code inside the DME firmware. In apex,
//! we model the state machine as a pure function so the closed app can
//! orchestrate it app-side over UDS (Live Adjustments) while also providing
//! the calibration flags that enable DME-side steering wheel control.
//!
//! The actual UDS mechanism for app-side control is most likely
//! WriteMemoryByAddress (0x3D) to ROM-specific RAM addresses. The RAM
//! addresses are placeholder constants in this module — real values require
//! per-ROM reverse engineering.

use serde::{Deserialize, Serialize};

/// Pages in the MHD+ steering wheel menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MenuPage {
    /// Page 1: select the active map slot (up to 4 slots).
    MapSwitch,
    /// Page 2: exhaust flap override (OEM / force-open / force-closed).
    ExhaustFlap,
    /// Page 3: read-only ethanol content quick-view from CAN ECA sensor.
    EthanolView,
}

/// Exhaust flap override mode (Page 2 selections).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExhaustFlapMode {
    /// OEM exhaust flap control, no forced override. RPM needle: 0.
    Oem,
    /// Exhaust flap always forced open. RPM needle: 1000.
    ForceOpen,
    /// Exhaust flap forced closed (up to a load safety threshold). RPM needle: 2000.
    ForceClosed,
}

/// CEL blink pattern for a menu page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CelBlinkPattern {
    /// Number of consecutive blinks per cycle (1 = page 1, 2 = page 2, 3 = page 3).
    pub blink_count: u8,
    /// Interval between blinks within a cycle, in milliseconds.
    pub blink_interval_ms: u16,
    /// Pause between cycles, in milliseconds.
    pub cycle_pause_ms: u16,
}

/// Current state of the menu system.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuState {
    /// Whether the menu is currently active (CEL blinking, tach overridden).
    pub active: bool,
    /// Current page being displayed.
    pub page: MenuPage,
    /// Current selection index within the page.
    /// - Page 1 (MapSwitch): 1–4 (map slot number, 1-based).
    /// - Page 2 (ExhaustFlap): 0–2 (OEM / open / closed).
    /// - Page 3 (EthanolView): ethanol percentage (read-only, set by ECU).
    pub selection: u8,
    /// Number of available map slots (used to bound Page 1 selection).
    pub map_slot_count: u8,
}

/// Events that drive the menu state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MenuEvent {
    /// Hold BC/SET-LIM for 2 s to enter menu mode.
    Enter,
    /// Hold BC/SET-LIM for 2 s while in menu to confirm and exit.
    Confirm,
    /// Quick-press BC/SET-LIM to advance to the next page.
    NextPage,
    /// Cruise rocker UP — increment selection within current page.
    SelectUp,
    /// Cruise rocker DOWN — decrement selection within current page.
    SelectDown,
}

/// Page ordering for cycling with `NextPage`.
const PAGE_ORDER: [MenuPage; 3] = [
    MenuPage::MapSwitch,
    MenuPage::ExhaustFlap,
    MenuPage::EthanolView,
];

/// Number of selectable values on the exhaust flap page.
const EXHAUST_FLAP_OPTIONS: u8 = 3;

impl MenuState {
    /// Create the default idle state.
    pub fn idle(map_slot_count: u8) -> Self {
        Self {
            active: false,
            page: MenuPage::MapSwitch,
            selection: 1,
            map_slot_count: map_slot_count.max(1),
        }
    }
}

/// Pure state machine transition — returns a new state given an event.
///
/// This function has no side effects. The caller is responsible for
/// sending UDS commands (CEL blink, tach position, map switch, flap override)
/// based on the resulting state.
pub fn menu_transition(state: &MenuState, event: MenuEvent) -> MenuState {
    let mut next = state.clone();

    match event {
        MenuEvent::Enter => {
            if !state.active {
                next.active = true;
                next.page = MenuPage::MapSwitch;
                next.selection = 1;
            }
        }
        MenuEvent::Confirm => {
            if state.active {
                next.active = false;
            }
        }
        MenuEvent::NextPage => {
            if state.active {
                let current_idx = PAGE_ORDER
                    .iter()
                    .position(|p| *p == state.page)
                    .unwrap_or(0);
                let next_idx = (current_idx + 1) % PAGE_ORDER.len();
                next.page = PAGE_ORDER[next_idx];
                next.selection = default_selection_for_page(next.page);
            }
        }
        MenuEvent::SelectUp => {
            if state.active {
                next.selection = clamp_selection_up(state.page, state.selection, state.map_slot_count);
            }
        }
        MenuEvent::SelectDown => {
            if state.active {
                next.selection = clamp_selection_down(state.page, state.selection);
            }
        }
    }

    next
}

/// Returns the CEL blink pattern for a menu page.
pub fn cel_pattern_for_page(page: MenuPage) -> CelBlinkPattern {
    let blink_count = match page {
        MenuPage::MapSwitch => 1,
        MenuPage::ExhaustFlap => 2,
        MenuPage::EthanolView => 3,
    };
    CelBlinkPattern {
        blink_count,
        blink_interval_ms: 300,
        cycle_pause_ms: 1000,
    }
}

/// Converts a page + selection into the RPM needle value displayed to the driver.
pub fn rpm_for_selection(page: MenuPage, selection: u8) -> u16 {
    match page {
        MenuPage::MapSwitch => u16::from(selection).saturating_mul(1000),
        MenuPage::ExhaustFlap => u16::from(selection).saturating_mul(1000),
        MenuPage::EthanolView => u16::from(selection).saturating_mul(100),
    }
}

/// Converts an [`ExhaustFlapMode`] to the selection index used on Page 2.
pub fn exhaust_flap_to_selection(mode: ExhaustFlapMode) -> u8 {
    match mode {
        ExhaustFlapMode::Oem => 0,
        ExhaustFlapMode::ForceOpen => 1,
        ExhaustFlapMode::ForceClosed => 2,
    }
}

/// Converts a Page 2 selection index back to an [`ExhaustFlapMode`].
pub fn selection_to_exhaust_flap(selection: u8) -> ExhaustFlapMode {
    match selection {
        0 => ExhaustFlapMode::Oem,
        1 => ExhaustFlapMode::ForceOpen,
        _ => ExhaustFlapMode::ForceClosed,
    }
}

fn default_selection_for_page(page: MenuPage) -> u8 {
    match page {
        MenuPage::MapSwitch => 1,
        MenuPage::ExhaustFlap => 0,
        MenuPage::EthanolView => 0,
    }
}

fn clamp_selection_up(page: MenuPage, current: u8, map_slot_count: u8) -> u8 {
    match page {
        MenuPage::MapSwitch => {
            if current < map_slot_count { current + 1 } else { current }
        }
        MenuPage::ExhaustFlap => {
            if current < EXHAUST_FLAP_OPTIONS - 1 { current + 1 } else { current }
        }
        MenuPage::EthanolView => current,
    }
}

fn clamp_selection_down(page: MenuPage, current: u8) -> u8 {
    match page {
        MenuPage::MapSwitch => {
            if current > 1 { current - 1 } else { current }
        }
        MenuPage::ExhaustFlap => {
            current.saturating_sub(1)
        }
        MenuPage::EthanolView => current,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_state_is_inactive() {
        let state = MenuState::idle(4);
        assert!(!state.active);
        assert_eq!(state.page, MenuPage::MapSwitch);
        assert_eq!(state.selection, 1);
    }

    #[test]
    fn enter_activates_menu() {
        let state = MenuState::idle(4);
        let next = menu_transition(&state, MenuEvent::Enter);
        assert!(next.active);
        assert_eq!(next.page, MenuPage::MapSwitch);
    }

    #[test]
    fn enter_while_active_is_noop() {
        let mut state = MenuState::idle(4);
        state.active = true;
        let next = menu_transition(&state, MenuEvent::Enter);
        assert!(next.active);
    }

    #[test]
    fn confirm_deactivates_menu() {
        let mut state = MenuState::idle(4);
        state.active = true;
        let next = menu_transition(&state, MenuEvent::Confirm);
        assert!(!next.active);
    }

    #[test]
    fn next_page_cycles_through_all_pages() {
        let mut state = MenuState::idle(4);
        state.active = true;
        assert_eq!(state.page, MenuPage::MapSwitch);

        state = menu_transition(&state, MenuEvent::NextPage);
        assert_eq!(state.page, MenuPage::ExhaustFlap);

        state = menu_transition(&state, MenuEvent::NextPage);
        assert_eq!(state.page, MenuPage::EthanolView);

        state = menu_transition(&state, MenuEvent::NextPage);
        assert_eq!(state.page, MenuPage::MapSwitch);
    }

    #[test]
    fn select_up_clamps_at_max_map_slot() {
        let mut state = MenuState::idle(4);
        state.active = true;
        state.selection = 4;
        let next = menu_transition(&state, MenuEvent::SelectUp);
        assert_eq!(next.selection, 4);
    }

    #[test]
    fn select_down_clamps_at_min_map_slot() {
        let mut state = MenuState::idle(4);
        state.active = true;
        state.selection = 1;
        let next = menu_transition(&state, MenuEvent::SelectDown);
        assert_eq!(next.selection, 1);
    }

    #[test]
    fn exhaust_flap_page_bounds() {
        let mut state = MenuState::idle(4);
        state.active = true;
        state.page = MenuPage::ExhaustFlap;
        state.selection = 0;

        state = menu_transition(&state, MenuEvent::SelectUp);
        assert_eq!(state.selection, 1);
        state = menu_transition(&state, MenuEvent::SelectUp);
        assert_eq!(state.selection, 2);
        state = menu_transition(&state, MenuEvent::SelectUp);
        assert_eq!(state.selection, 2);

        state = menu_transition(&state, MenuEvent::SelectDown);
        assert_eq!(state.selection, 1);
    }

    #[test]
    fn ethanol_view_is_readonly() {
        let mut state = MenuState::idle(4);
        state.active = true;
        state.page = MenuPage::EthanolView;
        state.selection = 50;

        let next = menu_transition(&state, MenuEvent::SelectUp);
        assert_eq!(next.selection, 50);

        let next = menu_transition(&state, MenuEvent::SelectDown);
        assert_eq!(next.selection, 50);
    }

    #[test]
    fn cel_pattern_matches_page_number() {
        assert_eq!(cel_pattern_for_page(MenuPage::MapSwitch).blink_count, 1);
        assert_eq!(cel_pattern_for_page(MenuPage::ExhaustFlap).blink_count, 2);
        assert_eq!(cel_pattern_for_page(MenuPage::EthanolView).blink_count, 3);
    }

    #[test]
    fn rpm_for_map_selection() {
        assert_eq!(rpm_for_selection(MenuPage::MapSwitch, 1), 1000);
        assert_eq!(rpm_for_selection(MenuPage::MapSwitch, 4), 4000);
    }

    #[test]
    fn rpm_for_exhaust_flap_selection() {
        assert_eq!(rpm_for_selection(MenuPage::ExhaustFlap, 0), 0);
        assert_eq!(rpm_for_selection(MenuPage::ExhaustFlap, 1), 1000);
        assert_eq!(rpm_for_selection(MenuPage::ExhaustFlap, 2), 2000);
    }

    #[test]
    fn exhaust_flap_mode_roundtrip() {
        for mode in [ExhaustFlapMode::Oem, ExhaustFlapMode::ForceOpen, ExhaustFlapMode::ForceClosed] {
            let sel = exhaust_flap_to_selection(mode);
            let back = selection_to_exhaust_flap(sel);
            assert_eq!(back, mode);
        }
    }

    #[test]
    fn inactive_menu_ignores_navigation() {
        let state = MenuState::idle(4);
        assert!(!state.active);

        let next = menu_transition(&state, MenuEvent::NextPage);
        assert_eq!(next.page, state.page);

        let next = menu_transition(&state, MenuEvent::SelectUp);
        assert_eq!(next.selection, state.selection);
    }

    #[test]
    fn confirm_while_inactive_is_noop() {
        let state = MenuState::idle(4);
        assert!(!state.active);
        let next = menu_transition(&state, MenuEvent::Confirm);
        assert!(!next.active);
        assert_eq!(next.page, state.page);
        assert_eq!(next.selection, state.selection);
    }

    #[test]
    fn select_down_while_inactive_is_noop() {
        let state = MenuState::idle(4);
        let next = menu_transition(&state, MenuEvent::SelectDown);
        assert_eq!(next.selection, state.selection);
    }

    #[test]
    fn single_map_slot_cannot_change_selection() {
        let mut state = MenuState::idle(1);
        state.active = true;
        assert_eq!(state.selection, 1);

        let next = menu_transition(&state, MenuEvent::SelectUp);
        assert_eq!(next.selection, 1);

        let next = menu_transition(&state, MenuEvent::SelectDown);
        assert_eq!(next.selection, 1);
    }

    #[test]
    fn map_slot_selection_bounds_with_two_slots() {
        let mut state = MenuState::idle(2);
        state.active = true;
        assert_eq!(state.selection, 1);

        let next = menu_transition(&state, MenuEvent::SelectUp);
        assert_eq!(next.selection, 2);

        let next = menu_transition(&next, MenuEvent::SelectUp);
        assert_eq!(next.selection, 2); // clamped at max

        let next = menu_transition(&next, MenuEvent::SelectDown);
        assert_eq!(next.selection, 1);
    }

    #[test]
    fn menu_state_serde_roundtrip() {
        let state = MenuState {
            active: true,
            page: MenuPage::ExhaustFlap,
            selection: 2,
            map_slot_count: 4,
        };
        let json = serde_json::to_string(&state).expect("serialize");
        let decoded: MenuState = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, state);
    }
}
