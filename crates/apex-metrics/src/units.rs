//! Unit conversion system for display preferences.
//!
//! Supports metric/imperial conversions for pressure, temperature, and speed —
//! matching MHD's PSI/BAR, °C/°F, km/h/mph toggle behaviour.

use serde::{Deserialize, Serialize};

/// Unit system for display preferences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnitSystem {
    /// Metric units (BAR, °C, km/h).
    Metric,
    /// Imperial units (PSI, °F, mph).
    Imperial,
}

/// Pressure display unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PressureUnit {
    /// Pounds per square inch.
    Psi,
    /// Bar (metric).
    Bar,
    /// Kilopascals.
    Kpa,
}

/// Temperature display unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TemperatureUnit {
    /// Degrees Celsius.
    Celsius,
    /// Degrees Fahrenheit.
    Fahrenheit,
}

/// Speed display unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpeedUnit {
    /// Kilometres per hour.
    Kmh,
    /// Miles per hour.
    Mph,
}

const PSI_PER_BAR: f64 = 14.503_773_773_375;
const KPA_PER_BAR: f64 = 100.0;
const KMH_PER_MPH: f64 = 1.609_344;

/// Convert a pressure value between units.
pub fn convert_pressure(value: f64, from: PressureUnit, to: PressureUnit) -> f64 {
    if from == to {
        return value;
    }
    let bar = match from {
        PressureUnit::Bar => value,
        PressureUnit::Psi => value / PSI_PER_BAR,
        PressureUnit::Kpa => value / KPA_PER_BAR,
    };
    match to {
        PressureUnit::Bar => bar,
        PressureUnit::Psi => bar * PSI_PER_BAR,
        PressureUnit::Kpa => bar * KPA_PER_BAR,
    }
}

/// Convert a temperature value between units.
pub fn convert_temperature(value: f64, from: TemperatureUnit, to: TemperatureUnit) -> f64 {
    if from == to {
        return value;
    }
    match (from, to) {
        (TemperatureUnit::Celsius, TemperatureUnit::Fahrenheit) => value * 9.0 / 5.0 + 32.0,
        (TemperatureUnit::Fahrenheit, TemperatureUnit::Celsius) => (value - 32.0) * 5.0 / 9.0,
        _ => value,
    }
}

/// Convert a speed value between units.
pub fn convert_speed(value: f64, from: SpeedUnit, to: SpeedUnit) -> f64 {
    if from == to {
        return value;
    }
    match (from, to) {
        (SpeedUnit::Kmh, SpeedUnit::Mph) => value / KMH_PER_MPH,
        (SpeedUnit::Mph, SpeedUnit::Kmh) => value * KMH_PER_MPH,
        _ => value,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPSILON: f64 = 1e-6;

    #[test]
    fn pressure_identity() {
        assert!((convert_pressure(14.7, PressureUnit::Psi, PressureUnit::Psi) - 14.7).abs() < EPSILON);
        assert!((convert_pressure(1.0, PressureUnit::Bar, PressureUnit::Bar) - 1.0).abs() < EPSILON);
        assert!((convert_pressure(100.0, PressureUnit::Kpa, PressureUnit::Kpa) - 100.0).abs() < EPSILON);
    }

    #[test]
    fn pressure_psi_to_bar() {
        let bar = convert_pressure(14.503_773_773_375, PressureUnit::Psi, PressureUnit::Bar);
        assert!((bar - 1.0).abs() < EPSILON);
    }

    #[test]
    fn pressure_bar_to_psi() {
        let psi = convert_pressure(1.0, PressureUnit::Bar, PressureUnit::Psi);
        assert!((psi - 14.503_773_773_375).abs() < EPSILON);
    }

    #[test]
    fn pressure_bar_to_kpa() {
        let kpa = convert_pressure(1.0, PressureUnit::Bar, PressureUnit::Kpa);
        assert!((kpa - 100.0).abs() < EPSILON);
    }

    #[test]
    fn pressure_kpa_to_psi() {
        let psi = convert_pressure(100.0, PressureUnit::Kpa, PressureUnit::Psi);
        assert!((psi - 14.503_773_773_375).abs() < EPSILON);
    }

    #[test]
    fn temperature_identity() {
        assert!((convert_temperature(100.0, TemperatureUnit::Celsius, TemperatureUnit::Celsius) - 100.0).abs() < EPSILON);
    }

    #[test]
    fn temperature_c_to_f() {
        let f = convert_temperature(0.0, TemperatureUnit::Celsius, TemperatureUnit::Fahrenheit);
        assert!((f - 32.0).abs() < EPSILON);

        let f = convert_temperature(100.0, TemperatureUnit::Celsius, TemperatureUnit::Fahrenheit);
        assert!((f - 212.0).abs() < EPSILON);
    }

    #[test]
    fn temperature_f_to_c() {
        let c = convert_temperature(32.0, TemperatureUnit::Fahrenheit, TemperatureUnit::Celsius);
        assert!(c.abs() < EPSILON);

        let c = convert_temperature(212.0, TemperatureUnit::Fahrenheit, TemperatureUnit::Celsius);
        assert!((c - 100.0).abs() < EPSILON);
    }

    #[test]
    fn speed_identity() {
        assert!((convert_speed(100.0, SpeedUnit::Kmh, SpeedUnit::Kmh) - 100.0).abs() < EPSILON);
    }

    #[test]
    fn speed_kmh_to_mph() {
        let mph = convert_speed(100.0, SpeedUnit::Kmh, SpeedUnit::Mph);
        assert!((mph - 62.137_119).abs() < 0.001);
    }

    #[test]
    fn speed_mph_to_kmh() {
        let kmh = convert_speed(60.0, SpeedUnit::Mph, SpeedUnit::Kmh);
        assert!((kmh - 96.560_64).abs() < 0.001);
    }

    #[test]
    fn unit_system_serde_roundtrip() {
        for sys in [UnitSystem::Metric, UnitSystem::Imperial] {
            let json = serde_json::to_string(&sys).expect("serialize");
            let decoded: UnitSystem = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(decoded, sys);
        }
    }

    #[test]
    fn pressure_unit_serde_roundtrip() {
        for u in [PressureUnit::Psi, PressureUnit::Bar, PressureUnit::Kpa] {
            let json = serde_json::to_string(&u).expect("serialize");
            let decoded: PressureUnit = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(decoded, u);
        }
    }

    #[test]
    fn temperature_unit_serde_roundtrip() {
        for u in [TemperatureUnit::Celsius, TemperatureUnit::Fahrenheit] {
            let json = serde_json::to_string(&u).expect("serialize");
            let decoded: TemperatureUnit = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(decoded, u);
        }
    }

    #[test]
    fn speed_unit_serde_roundtrip() {
        for u in [SpeedUnit::Kmh, SpeedUnit::Mph] {
            let json = serde_json::to_string(&u).expect("serialize");
            let decoded: SpeedUnit = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(decoded, u);
        }
    }
}
