//! Integration tests: end-to-end backup and restore flow with mock transport.

use apex_backup::{create_backup, restore_stock, verify_backup_exists};
use apex_common::{EngineFamily, UnlockType};
use apex_test_utils::{
    script_successful_backup, script_successful_flash, test_ecu_id, MockTransport,
    TestProgressCallback,
};
use apex_uds::UdsClient;

#[tokio::test]
async fn e2e_backup_then_restore_b58() {
    // Step 1: Create backup
    let mock_backup = MockTransport::new();
    script_successful_backup(&mock_backup, EngineFamily::B58);

    let cb = TestProgressCallback::new();
    let uds = UdsClient::new(mock_backup);
    let ecu_id = test_ecu_id(EngineFamily::B58);

    let backup = create_backup(&uds, &ecu_id, Some(&cb)).await.unwrap();
    assert!(!backup.data.is_empty());
    assert!(backup.size > 0);
    assert!(cb.event_count() > 0);

    // Step 2: Verify backup exists (simulated check)
    assert!(verify_backup_exists(&ecu_id, |_| true));

    // Step 3: Restore from backup
    let mock_restore = MockTransport::new();
    script_successful_flash(&mock_restore, EngineFamily::B58);

    let cb2 = TestProgressCallback::new();
    let mut uds_restore = UdsClient::new(mock_restore);
    restore_stock(
        &mut uds_restore,
        &backup,
        Some(UnlockType::Bench),
        Some(&cb2),
    )
    .await
    .unwrap();
    assert!(cb2.event_count() > 0);
}

#[tokio::test]
async fn e2e_backup_all_families() {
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
        script_successful_backup(&mock, *family);

        let uds = UdsClient::new(mock);
        let ecu_id = test_ecu_id(*family);
        let backup = create_backup(&uds, &ecu_id, None)
            .await
            .unwrap_or_else(|e| panic!("backup failed for {family}: {e}"));
        assert!(!backup.data.is_empty(), "backup empty for {family}");
    }
}

#[tokio::test]
async fn backup_checksum_uses_crc32() {
    let mock = MockTransport::new();
    script_successful_backup(&mock, EngineFamily::B58);

    let uds = UdsClient::new(mock);
    let ecu_id = test_ecu_id(EngineFamily::B58);
    let backup = create_backup(&uds, &ecu_id, None).await.unwrap();

    // Verify the checksum is CRC32, not byte-sum
    let expected_crc = apex_tune_format::crc32(&backup.data);
    assert_eq!(
        backup.checksum, expected_crc,
        "backup checksum should be CRC32"
    );
}
