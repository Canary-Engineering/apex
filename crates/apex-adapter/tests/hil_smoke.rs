#![cfg(feature = "serial")]

use std::time::Duration;

use apex_adapter::ftdi::FtdiAdapter;
use apex_backup::create_backup;
use apex_common::{EcuId, EngineFamily, Platform};
use apex_transport::Transport;
use apex_uds::session::DiagnosticSession;
use apex_uds::UdsClient;

fn require_env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| {
        panic!(
            "{name} not set. Example:\n  {name}=/dev/ttyUSB0 cargo test -p apex-adapter --features serial -- --ignored"
        )
    })
}

fn parse_engine_family(s: &str) -> EngineFamily {
    match s.trim().to_ascii_uppercase().as_str() {
        "B58" => EngineFamily::B58,
        "N54" => EngineFamily::N54,
        "N55" => EngineFamily::N55,
        "S55" => EngineFamily::S55,
        "S58" => EngineFamily::S58,
        "S63" => EngineFamily::S63,
        "N13" => EngineFamily::N13,
        "B48GEN2" | "B48_GEN2" | "B48" => EngineFamily::B48Gen2,
        other => panic!("Unknown engine family: {other}"),
    }
}

fn is_plausible_vin(vin: &[u8]) -> bool {
    if vin.len() != 17 {
        return false;
    }
    for &b in vin {
        let c = b as char;
        let is_digit = c.is_ascii_digit();
        let is_letter = c.is_ascii_uppercase();
        if !(is_digit || is_letter) {
            return false;
        }
        // VINs exclude I, O, Q.
        if matches!(c, 'I' | 'O' | 'Q') {
            return false;
        }
    }
    true
}

async fn connect_uds() -> UdsClient<FtdiAdapter> {
    let port = require_env("APEX_HIL_PORT");
    let mut adapter = FtdiAdapter::new().with_port(&port);
    adapter.connect().await.expect("connect adapter");
    UdsClient::new(adapter)
}

#[tokio::test]
#[ignore]
async fn hil_tester_present_roundtrip() {
    let uds = connect_uds().await;

    uds.tester_present().await.expect("tester present");
    uds.tester_present_silent()
        .await
        .expect("tester present silent");
}

#[tokio::test]
#[ignore]
async fn hil_read_vin() {
    let uds = connect_uds().await;

    // VIN DID (0xF190) is a common BMW diagnostic DID.
    let vin = uds
        .read_data_by_identifier(apex_common::ecu_type::dids::VIN)
        .await
        .expect("read VIN DID");

    if let Ok(expected) = std::env::var("APEX_HIL_EXPECT_VIN") {
        assert_eq!(vin.as_ref(), expected.as_bytes());
        return;
    }

    assert!(
        is_plausible_vin(vin.as_ref()),
        "VIN does not look valid: {:?}",
        String::from_utf8_lossy(&vin)
    );
}

#[tokio::test]
#[ignore]
async fn hil_read_sw_version() {
    let uds = connect_uds().await;

    let sw = uds
        .read_data_by_identifier(apex_common::ecu_type::dids::SW_VERSION)
        .await
        .expect("read SW version DID");
    assert!(!sw.is_empty(), "SW version empty");
}

#[tokio::test]
#[ignore]
async fn hil_enter_extended_session_and_keepalive() {
    let mut uds = connect_uds().await;
    uds.set_timeout(Duration::from_secs(10));

    uds.enter_session(DiagnosticSession::Extended)
        .await
        .expect("enter extended session");
    uds.tester_present().await.expect("tester present");
}

#[tokio::test]
#[ignore]
async fn hil_backup_calibration_area_read_only() {
    let family = parse_engine_family(&require_env("APEX_HIL_ENGINE_FAMILY"));

    let uds = connect_uds().await;
    let ecu_id = EcuId {
        engine_family: family,
        platform: Platform::GSeries,
        hw_part_number: "HIL".into(),
        sw_version: "HIL".into(),
        raw_ident: vec![],
    };

    // Read-only: RequestUpload + TransferData (read) + TransferExit.
    let backup = create_backup(&uds, &ecu_id, None)
        .await
        .expect("create backup");

    assert!(backup.size > 0);
    assert_eq!(backup.size as usize, backup.data.len());
    assert_eq!(backup.checksum, apex_tune_format::crc32(&backup.data));
}

