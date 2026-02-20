//! Antilag activation reference per platform.
//!
//! Documents the cruise-control-based antilag (launch assist) activation
//! procedure for each engine family, derived from MHD documentation.

use crate::EngineFamily;

/// Activation steps for antilag (launch assist) on a given platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AntilagActivation {
    /// Engine family this procedure applies to.
    pub engine_family: EngineFamily,
    /// Steps for rolling-start antilag activation.
    pub rolling_start_steps: Vec<&'static str>,
    /// Steps for DCT launch-control antilag activation.
    pub dct_launch_steps: Vec<&'static str>,
    /// How to deactivate antilag.
    pub deactivation_step: &'static str,
}

/// Returns the antilag activation procedure for a given engine family.
///
/// Currently only F/G-series B58 is documented. Returns `None` for
/// engine families without a known antilag procedure.
pub fn antilag_activation(family: EngineFamily) -> Option<AntilagActivation> {
    match family {
        EngineFamily::B58 => Some(AntilagActivation {
            engine_family: family,
            rolling_start_steps: vec![
                "Ensure vehicle at operating temp",
                "Select appropriate gear",
                "Hold cruise RES or DOWN rocker",
                "Gradually fully depress accelerator",
                "Wait 1-2 sec for boost, release button",
            ],
            dct_launch_steps: vec![
                "Engage LC normally",
                "Hold cruise RES or DOWN rocker while RPMs rise",
                "Wait 1-2 sec, release button and brake together",
            ],
            deactivation_step: "Release the cruise control button",
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn b58_antilag_available() {
        let al = antilag_activation(EngineFamily::B58).expect("B58 should have antilag");
        assert_eq!(al.engine_family, EngineFamily::B58);
        assert!(!al.rolling_start_steps.is_empty());
        assert!(!al.dct_launch_steps.is_empty());
        assert!(!al.deactivation_step.is_empty());
    }

    #[test]
    fn b58_rolling_steps_count() {
        let al = antilag_activation(EngineFamily::B58).unwrap();
        assert_eq!(al.rolling_start_steps.len(), 5);
    }

    #[test]
    fn b58_dct_steps_count() {
        let al = antilag_activation(EngineFamily::B58).unwrap();
        assert_eq!(al.dct_launch_steps.len(), 3);
    }

    #[test]
    fn n54_antilag_not_available() {
        assert!(antilag_activation(EngineFamily::N54).is_none());
    }

    #[test]
    fn n55_antilag_not_available() {
        assert!(antilag_activation(EngineFamily::N55).is_none());
    }

    #[test]
    fn deactivation_step_is_release() {
        let al = antilag_activation(EngineFamily::B58).unwrap();
        assert!(al.deactivation_step.contains("cruise control"));
    }
}
