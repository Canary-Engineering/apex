#![cfg(feature = "dangerous-unlock-ops")]

use apex_common::{CanaryError, EcuType, EngineFamily, UnlockType};
use apex_flash::dangerous::{run_dangerous_op, DangerousConfig, DangerousOp, DANGEROUS_ACK_PHRASE};
use apex_test_utils::{test_ecu_id, MockTransport};
use apex_uds::UdsClient;

#[tokio::test]
async fn dangerous_op_rejects_bad_ack_phrase_without_sending_requests() {
    let mock = MockTransport::new();
    let mut uds = UdsClient::new(mock.clone());
    let ecu_id = test_ecu_id(EngineFamily::B58);

    let config = DangerousConfig {
        ecu_id: ecu_id.clone(),
        op: DangerousOp::InstallBootloader,
        bootloader_data: vec![0xAA],
        unlock_type: UnlockType::Bench,
        reset_after: false,
        verify_after: false,
        ack_phrase: "NOPE".into(),
    };

    let err = run_dangerous_op(&mut uds, &config, None).await.unwrap_err();
    match err {
        CanaryError::FlashWriteRejected { .. } => {}
        other => panic!("expected FlashWriteRejected, got: {other}"),
    }
    assert_eq!(mock.request_count(), 0);
}

#[tokio::test]
async fn dangerous_op_rejects_empty_bootloader_data_without_sending_requests() {
    let mock = MockTransport::new();
    let mut uds = UdsClient::new(mock.clone());
    let ecu_id = test_ecu_id(EngineFamily::B58);

    let config = DangerousConfig {
        ecu_id,
        op: DangerousOp::InstallBootloader,
        bootloader_data: vec![],
        unlock_type: UnlockType::Bench,
        reset_after: false,
        verify_after: false,
        ack_phrase: DANGEROUS_ACK_PHRASE.into(),
    };

    let err = run_dangerous_op(&mut uds, &config, None).await.unwrap_err();
    match err {
        CanaryError::InvalidTuneFile { .. } => {}
        other => panic!("expected InvalidTuneFile, got: {other}"),
    }
    assert_eq!(mock.request_count(), 0);
}

#[tokio::test]
async fn dangerous_op_rejects_recovery_unlock_state_without_sending_requests() {
    let mock = MockTransport::new();
    let mut uds = UdsClient::new(mock.clone());
    let ecu_id = test_ecu_id(EngineFamily::B58);

    let config = DangerousConfig {
        ecu_id,
        op: DangerousOp::InstallBootloader,
        bootloader_data: vec![0xAA],
        unlock_type: UnlockType::Corrupted,
        reset_after: false,
        verify_after: false,
        ack_phrase: DANGEROUS_ACK_PHRASE.into(),
    };

    let err = run_dangerous_op(&mut uds, &config, None).await.unwrap_err();
    match err {
        CanaryError::FlashInterrupted { .. } => {}
        other => panic!("expected FlashInterrupted, got: {other}"),
    }
    assert_eq!(mock.request_count(), 0);
}

#[tokio::test]
async fn dangerous_op_happy_path_sends_expected_sequence() {
    let ecu_id = test_ecu_id(EngineFamily::B58);
    let ecu_type = EcuType::from_engine_family(ecu_id.engine_family);
    let map = ecu_type.memory_map();
    let bl = map
        .bootloader_sector()
        .expect("bootloader sector must exist");
    let transfer_size = map.transfer_size as usize;
    let total_blocks = (bl.size as usize).div_ceil(transfer_size);

    let mock = MockTransport::new();

    // Enter programming session.
    mock.push_ok(&[0x50, 0x02]);
    // SecurityAccess seed + key ok.
    mock.push_ok(&[0x67, 0x01, 0x12, 0x34, 0x56, 0x78]);
    mock.push_ok(&[0x67, 0x02]);

    // Bootloader erase + download + write + exit.
    mock.push_ok(&[0x71, 0x01, 0xFF, 0x02]);
    // maxNumberOfBlockLength includes SID + block counter overhead (+2),
    // matching the convention in script_successful_flash.
    let max_block_len = transfer_size + 2;
    mock.push_ok(&[0x74, 0x20, (max_block_len >> 8) as u8, max_block_len as u8]);
    for i in 0..total_blocks {
        let block_counter = ((i + 1) % 256) as u8;
        mock.push_ok(&[0x76, block_counter]);
    }
    mock.push_ok(&[0x77]);

    // Read-back verification: RequestUpload + TransferData reads + TransferExit
    mock.push_ok(&[0x75, 0x20, (max_block_len >> 8) as u8, max_block_len as u8]);
    for i in 0..total_blocks {
        let block_counter = ((i + 1) % 256) as u8;
        let mut resp = vec![0x76, block_counter];
        resp.extend(vec![0x11; transfer_size]);
        mock.push_response(Ok(bytes::Bytes::from(resp)));
    }
    mock.push_ok(&[0x77]);

    let mut uds = UdsClient::new(mock.clone());
    let config = DangerousConfig {
        ecu_id: ecu_id.clone(),
        op: DangerousOp::InstallBootloader,
        bootloader_data: vec![0x11; bl.size as usize],
        unlock_type: UnlockType::Bench,
        reset_after: false,
        verify_after: false,
        ack_phrase: DANGEROUS_ACK_PHRASE.into(),
    };

    let res = run_dangerous_op(&mut uds, &config, None).await.unwrap();
    assert_eq!(res.op, DangerousOp::InstallBootloader);
    assert_eq!(res.observed_crc32, None);

    let reqs = mock.requests();
    // start session + security + erase routine + download + blocks + exit
    assert_eq!(reqs[0].as_ref(), &[0x10, 0x02]);
    assert_eq!(reqs[1].as_ref(), &[0x27, 0x01]);
    assert_eq!(reqs[2][0], 0x27);
    assert_eq!(reqs[2][1], 0x02);
    assert_eq!(reqs[3][0], 0x31);
    assert_eq!(reqs[4][0], 0x34);
    assert_eq!(reqs[reqs.len() - 1][0], 0x37);
}
