use std::net::IpAddr;
use std::time::Duration;

use apex_adapter::enet::EnetAdapter;
use apex_common::{EcuId, EngineFamily, Platform};
use apex_transport::Transport;
use apex_uds::session::DiagnosticSession;
use apex_uds::UdsClient;

fn require_env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| {
        panic!(
            "{name} not set. Example:\n  APEX_HIL_ENET_ADDR=169.254.1.1 \\\n  APEX_HIL_ENET_DST=0x10 \\\n  cargo test -p apex-adapter -- --ignored"
        )
    })
}

fn parse_u8_hex(s: &str) -> u8 {
    let s = s.trim();
    let s = s.strip_prefix("0x").unwrap_or(s);
    u8::from_str_radix(s, 16).unwrap_or_else(|_| panic!("invalid hex u8: {s}"))
}

fn parse_u16_dec(s: &str) -> u16 {
    s.trim()
        .parse::<u16>()
        .unwrap_or_else(|_| panic!("invalid u16: {s}"))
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

async fn connect_uds() -> UdsClient<EnetAdapter> {
    let addr: IpAddr = require_env("APEX_HIL_ENET_ADDR").parse().expect("parse ip");
    let port = std::env::var("APEX_HIL_ENET_PORT")
        .map(|s| parse_u16_dec(&s))
        .unwrap_or(apex_adapter::enet::ENET_DEFAULT_PORT);
    let src = std::env::var("APEX_HIL_ENET_SRC")
        .map(|s| parse_u8_hex(&s))
        .unwrap_or(apex_adapter::enet::DEFAULT_TESTER_ADDR);
    let dst = parse_u8_hex(&require_env("APEX_HIL_ENET_DST"));

    let mut adapter = EnetAdapter::new(addr)
        .with_port(port)
        .with_logical_addrs(src, dst);
    adapter.connect().await.expect("connect adapter");
    UdsClient::new(adapter)
}

#[tokio::test]
#[ignore]
async fn hil_enet_tester_present_roundtrip() {
    let uds = connect_uds().await;
    uds.tester_present().await.expect("tester present");
    uds.tester_present_silent()
        .await
        .expect("tester present silent");
}

#[tokio::test]
#[ignore]
async fn hil_enet_read_vin() {
    let uds = connect_uds().await;
    let vin = uds
        .read_data_by_identifier(apex_common::ecu_type::dids::VIN)
        .await
        .expect("read VIN DID");
    assert_eq!(vin.len(), 17, "VIN length unexpected: {}", vin.len());
}

#[tokio::test]
#[ignore]
async fn hil_enet_enter_extended_session_and_keepalive() {
    let mut uds = connect_uds().await;
    uds.set_timeout(Duration::from_secs(10));

    uds.enter_session(DiagnosticSession::Extended)
        .await
        .expect("enter extended session");
    uds.tester_present().await.expect("tester present");
}

#[tokio::test]
#[ignore]
async fn hil_enet_backup_calibration_area_read_only() {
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
    let backup = apex_backup::create_backup(&uds, &ecu_id, None)
        .await
        .expect("create backup");

    assert!(backup.size > 0);
    assert_eq!(backup.size as usize, backup.data.len());
    assert_eq!(backup.checksum, apex_tune_format::crc32(&backup.data));
}
