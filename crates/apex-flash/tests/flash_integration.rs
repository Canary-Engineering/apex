//! Integration tests: end-to-end flash flow with mock transport.

use apex_common::{EngineFamily, UnlockType};
use apex_flash::{flash_ecu, FlashConfig};
use apex_test_utils::{
    expected_flash_trace, expected_write_size, script_successful_flash,
    script_successful_flash_for_write, test_calibration_data, test_ecu_id, uds_trace_steps,
    MockTransport, TestProgressCallback,
};
use apex_uds::UdsClient;

#[tokio::test]
async fn flash_rejects_when_preflash_conditions_not_met_and_makes_no_requests() {
    let mock = MockTransport::new();
    let mut uds = UdsClient::new(mock.clone());

    let cal = test_calibration_data(EngineFamily::B58, 0x42);
    let mut conditions = apex_common::default_conditions();
    for c in &mut conditions {
        c.met = true;
    }
    conditions[0].met = false; // make one fail deterministically

    let config = FlashConfig {
        ecu_id: test_ecu_id(EngineFamily::B58),
        tune_data: cal,
        backup_verified: true,
        options: vec![],
        write_type: apex_tune_format::WriteType::Map,
        reset_after_flash: false,
        verify_after_flash: false,
        max_retries: 1,
        force_sw_version: None,
        allow_unknown_rom: false,
        preflash_conditions: Some(conditions),
        unlock_type: Some(UnlockType::Bench),
        recovery_base_dir: None,
        recovery_ecu_id: None,
        stock_backup_firmware: None,
        xdf: None,
    };

    let err = flash_ecu(&mut uds, &config, None).await.unwrap_err();
    assert!(
        err.to_string().contains("Flash condition(s) not met"),
        "unexpected error: {err}"
    );
    assert_eq!(mock.request_count(), 0);
}

#[tokio::test]
async fn e2e_flash_b58_with_progress() {
    let mock = MockTransport::new();
    script_successful_flash(&mock, EngineFamily::B58);

    let cb = TestProgressCallback::new();
    let mut uds = UdsClient::new(mock.clone());
    let cal = test_calibration_data(EngineFamily::B58, 0x42);

    let config = FlashConfig {
        ecu_id: test_ecu_id(EngineFamily::B58),
        tune_data: cal.clone(),
        backup_verified: true,
        options: vec![],
        write_type: apex_tune_format::WriteType::Map,
        reset_after_flash: false,
        verify_after_flash: false,
        max_retries: 1,
        force_sw_version: None,
        allow_unknown_rom: false,
        preflash_conditions: None,
        unlock_type: Some(UnlockType::Bench),
        recovery_base_dir: None,
        recovery_ecu_id: None,
        stock_backup_firmware: None,
        xdf: None,
    };

    let result = flash_ecu(&mut uds, &config, Some(&cb)).await.unwrap();
    assert!(result.success);
    assert_eq!(result.checksum, apex_tune_format::crc32(&cal));

    // Verify progress events span from Connecting through Complete
    let events = cb.events();
    assert!(
        events.len() >= 3,
        "expected >=3 progress events, got {}",
        events.len()
    );
    assert_eq!(
        events.first().unwrap().phase,
        apex_common::ProgressPhase::Connecting
    );
    assert_eq!(
        events.last().unwrap().phase,
        apex_common::ProgressPhase::Complete
    );

    // Verify all scripted responses consumed
    assert_eq!(mock.remaining_responses(), 0);
    // Verify requests were actually made
    assert!(mock.request_count() > 3, "expected >3 requests");
}

#[tokio::test]
async fn e2e_flash_validates_tune_then_writes() {
    // Simulate a tune file round-trip: raw parse → flash
    let cal = test_calibration_data(EngineFamily::B58, 0xAB);
    let tune = apex_tune_format::parse_tune_raw(&cal, EngineFamily::B58).unwrap();

    let mock = MockTransport::new();
    script_successful_flash(&mock, EngineFamily::B58);

    let mut uds = UdsClient::new(mock);
    let config = FlashConfig {
        ecu_id: test_ecu_id(EngineFamily::B58),
        tune_data: tune.calibration_data.clone(),
        backup_verified: true,
        options: vec![],
        write_type: apex_tune_format::WriteType::Map,
        reset_after_flash: false,
        verify_after_flash: false,
        max_retries: 1,
        force_sw_version: None,
        allow_unknown_rom: false,
        preflash_conditions: None,
        unlock_type: Some(UnlockType::Bench),
        recovery_base_dir: None,
        recovery_ecu_id: None,
        stock_backup_firmware: None,
        xdf: None,
    };

    let result = flash_ecu(&mut uds, &config, None).await.unwrap();
    assert!(result.success);
    assert_eq!(result.checksum, tune.crc32);
}

#[tokio::test]
async fn e2e_flash_apex_container_tune() {
    // Build APEX container → parse → validate → flash
    let raw = test_calibration_data(EngineFamily::N55, 0xCC);
    let container = apex_tune_format::build_apex_tune(&raw, EngineFamily::N55);
    let tune = apex_tune_format::parse_tune(&container).unwrap();

    assert_eq!(tune.metadata.engine_family, EngineFamily::N55);
    assert_eq!(tune.format, apex_tune_format::TuneFormat::Apex);

    let mock = MockTransport::new();
    script_successful_flash(&mock, EngineFamily::N55);

    let mut uds = UdsClient::new(mock);
    let config = FlashConfig {
        ecu_id: test_ecu_id(EngineFamily::N55),
        tune_data: tune.calibration_data,
        backup_verified: true,
        options: vec![],
        write_type: apex_tune_format::WriteType::Map,
        reset_after_flash: false,
        verify_after_flash: false,
        max_retries: 1,
        force_sw_version: None,
        allow_unknown_rom: false,
        preflash_conditions: None,
        unlock_type: None,
        recovery_base_dir: None,
        recovery_ecu_id: None,
        stock_backup_firmware: None,
        xdf: None,
    };
    let result = flash_ecu(&mut uds, &config, None).await.unwrap();
    assert!(result.success);
}

#[tokio::test]
async fn e2e_flash_all_engine_families() {
    let families = [
        EngineFamily::B58,
        EngineFamily::N54,
        EngineFamily::N55,
        EngineFamily::S55,
        EngineFamily::S58,
        EngineFamily::S63,
        EngineFamily::N13,
        EngineFamily::B48Gen2,
    ];

    for family in &families {
        let mock = MockTransport::new();
        script_successful_flash(&mock, *family);

        let mut uds = UdsClient::new(mock);
        let cal = test_calibration_data(*family, 0xEE);
        let unlock_type = match apex_common::EcuType::from_engine_family(*family) {
            apex_common::EcuType::Mg1 | apex_common::EcuType::Md1 => Some(UnlockType::Bench),
            _ => None,
        };
        let config = FlashConfig {
            ecu_id: test_ecu_id(*family),
            tune_data: cal,
            backup_verified: true,
            options: vec![],
            write_type: apex_tune_format::WriteType::Map,
            reset_after_flash: false,
            verify_after_flash: false,
            max_retries: 1,
            force_sw_version: None,
            allow_unknown_rom: false,
            preflash_conditions: None,
            unlock_type,
            recovery_base_dir: None,
            recovery_ecu_id: None,
            stock_backup_firmware: None,
            xdf: None,
        };
        let result = flash_ecu(&mut uds, &config, None)
            .await
            .unwrap_or_else(|e| panic!("flash failed for {family}: {e}"));
        assert!(result.success, "flash not successful for {family}");
    }
}

#[tokio::test]
async fn e2e_trace_parity_map_flow() {
    let mock = MockTransport::new();
    script_successful_flash_for_write(&mock, EngineFamily::B58, apex_tune_format::WriteType::Map);

    let mut uds = UdsClient::new(mock.clone());
    let cal = test_calibration_data(EngineFamily::B58, 0x5A);
    let config = FlashConfig {
        ecu_id: test_ecu_id(EngineFamily::B58),
        tune_data: cal,
        backup_verified: true,
        options: vec![],
        write_type: apex_tune_format::WriteType::Map,
        reset_after_flash: false,
        verify_after_flash: false,
        max_retries: 1,
        force_sw_version: None,
        allow_unknown_rom: false,
        preflash_conditions: None,
        unlock_type: Some(UnlockType::Bench),
        recovery_base_dir: None,
        recovery_ecu_id: None,
        stock_backup_firmware: None,
        xdf: None,
    };
    flash_ecu(&mut uds, &config, None).await.unwrap();

    let actual = uds_trace_steps(&mock.requests());
    let expected = expected_flash_trace(EngineFamily::B58, apex_tune_format::WriteType::Map, false);
    assert_eq!(actual, expected, "map flow UDS sequence mismatch");
}

#[tokio::test]
async fn e2e_trace_parity_full_flow() {
    let mock = MockTransport::new();
    script_successful_flash_for_write(&mock, EngineFamily::B58, apex_tune_format::WriteType::Full);

    let full_size = expected_write_size(EngineFamily::B58, apex_tune_format::WriteType::Full);
    let tune_data = vec![0xA5; full_size];

    let mut uds = UdsClient::new(mock.clone());
    let config = FlashConfig {
        ecu_id: test_ecu_id(EngineFamily::B58),
        tune_data,
        backup_verified: true,
        options: vec![],
        write_type: apex_tune_format::WriteType::Full,
        reset_after_flash: false,
        verify_after_flash: false,
        max_retries: 1,
        force_sw_version: None,
        allow_unknown_rom: false,
        preflash_conditions: None,
        unlock_type: Some(UnlockType::Bench),
        recovery_base_dir: None,
        recovery_ecu_id: None,
        stock_backup_firmware: None,
        xdf: None,
    };
    flash_ecu(&mut uds, &config, None).await.unwrap();

    let actual = uds_trace_steps(&mock.requests());
    let expected =
        expected_flash_trace(EngineFamily::B58, apex_tune_format::WriteType::Full, false);
    assert_eq!(actual, expected, "full flow UDS sequence mismatch");
}

#[tokio::test]
async fn e2e_trace_parity_stock_keep_unlock_with_reset() {
    let mock = MockTransport::new();
    script_successful_flash_for_write(
        &mock,
        EngineFamily::B58,
        apex_tune_format::WriteType::StockKeepUnlock,
    );

    let mut uds = UdsClient::new(mock.clone());
    let cal = test_calibration_data(EngineFamily::B58, 0x39);
    let config = FlashConfig {
        ecu_id: test_ecu_id(EngineFamily::B58),
        tune_data: cal,
        backup_verified: true,
        options: vec![],
        write_type: apex_tune_format::WriteType::StockKeepUnlock,
        reset_after_flash: true,
        verify_after_flash: false,
        max_retries: 1,
        force_sw_version: None,
        allow_unknown_rom: false,
        preflash_conditions: None,
        unlock_type: Some(UnlockType::Bench),
        recovery_base_dir: None,
        recovery_ecu_id: None,
        stock_backup_firmware: None,
        xdf: None,
    };
    flash_ecu(&mut uds, &config, None).await.unwrap();

    let actual = uds_trace_steps(&mock.requests());
    let expected = expected_flash_trace(
        EngineFamily::B58,
        apex_tune_format::WriteType::StockKeepUnlock,
        true,
    );
    assert_eq!(actual, expected, "stock keep-unlock UDS sequence mismatch");
}
