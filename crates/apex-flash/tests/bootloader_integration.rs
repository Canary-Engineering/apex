use apex_common::{EcuType, EngineFamily};
use apex_flash::bootloader;
use apex_test_utils::{test_ecu_id, MockTransport};
use apex_uds::UdsClient;
use bytes::Bytes;

#[tokio::test]
async fn read_bootloader_happy_path() {
    let ecu_id = test_ecu_id(EngineFamily::B58);
    let ecu_type = EcuType::from_engine_family(ecu_id.engine_family);
    let map = ecu_type.memory_map();
    let bl = map
        .bootloader_sector()
        .expect("bootloader sector must exist");
    let transfer_size = map.transfer_size as usize;
    let total_blocks = (bl.size as usize).div_ceil(transfer_size);

    let mock = MockTransport::new();

    // RequestUpload positive response.
    let max_block_len = transfer_size + 2; // SID + block counter
    mock.push_ok(&[0x75, 0x20, (max_block_len >> 8) as u8, max_block_len as u8]);

    // TransferData read blocks: [0x76, ctr, data...]
    for i in 0..total_blocks {
        // ISO 14229: block counter starts at 1, wraps 0xFF → 0x00.
        let block_counter = ((i + 1) % 256) as u8;
        let mut resp = vec![0x76, block_counter];
        resp.extend(vec![0xAB; transfer_size]);
        mock.push_response(Ok(Bytes::from(resp)));
    }

    // RequestTransferExit.
    mock.push_ok(&[0x77]);

    let uds = UdsClient::new(mock.clone());
    let data = bootloader::read_bootloader(&uds, &ecu_id, None)
        .await
        .unwrap();

    assert_eq!(data.len() as u32, bl.size);
    assert_eq!(data[0], 0xAB);
    assert_eq!(data[data.len() - 1], 0xAB);

    let reqs = mock.requests();
    assert_eq!(reqs.len(), 1 + total_blocks + 1);

    // RequestUpload should target the bootloader sector with DFI=0x00 and ALFI=0x44.
    // UDS addresses use PFLASH_BASE + offset.
    let uds_addr = bl.uds_address();
    assert_eq!(
        reqs[0].as_ref(),
        &[
            0x35,
            0x00,
            0x44,
            (uds_addr >> 24) as u8,
            (uds_addr >> 16) as u8,
            (uds_addr >> 8) as u8,
            uds_addr as u8,
            (bl.size >> 24) as u8,
            (bl.size >> 16) as u8,
            (bl.size >> 8) as u8,
            bl.size as u8,
        ]
    );
    assert_eq!(reqs[1][0], 0x36); // TransferData
    assert_eq!(reqs[reqs.len() - 1][0], 0x37); // TransferExit
}

#[tokio::test]
async fn validate_bootloader_returns_crc32_of_read_data() {
    let ecu_id = test_ecu_id(EngineFamily::B58);
    let ecu_type = EcuType::from_engine_family(ecu_id.engine_family);
    let map = ecu_type.memory_map();
    let bl = map
        .bootloader_sector()
        .expect("bootloader sector must exist");
    let transfer_size = map.transfer_size as usize;
    let total_blocks = (bl.size as usize).div_ceil(transfer_size);

    let mock = MockTransport::new();
    let max_block_len = transfer_size + 2; // SID + block counter
    mock.push_ok(&[0x75, 0x20, (max_block_len >> 8) as u8, max_block_len as u8]);
    for i in 0..total_blocks {
        // ISO 14229: block counter starts at 1, wraps 0xFF → 0x00.
        let block_counter = ((i + 1) % 256) as u8;
        let mut resp = vec![0x76, block_counter];
        resp.extend(vec![0xCD; transfer_size]);
        mock.push_response(Ok(Bytes::from(resp)));
    }
    mock.push_ok(&[0x77]);

    let uds = UdsClient::new(mock);
    let crc = bootloader::validate_bootloader(&uds, &ecu_id, None)
        .await
        .unwrap();

    let expected = apex_tune_format::crc32(&vec![0xCD; bl.size as usize]);
    assert_eq!(crc, expected);
}

#[cfg(feature = "dangerous-bootloader-write")]
mod write_tests {
    use super::*;

    #[tokio::test]
    async fn write_bootloader_rejects_wrong_size() {
        let ecu_id = test_ecu_id(EngineFamily::B58);
        let mock = MockTransport::new();
        let uds = UdsClient::new(mock);
        let err = bootloader::write_bootloader(&uds, &ecu_id, &[0xAA; 8], None)
            .await
            .unwrap_err();
        assert!(
            err.to_string().contains("Bootloader data size"),
            "unexpected error: {err}"
        );
    }

    #[tokio::test]
    async fn write_bootloader_happy_path_writes_full_blocks() {
        let ecu_id = test_ecu_id(EngineFamily::B58);
        let ecu_type = EcuType::from_engine_family(ecu_id.engine_family);
        let map = ecu_type.memory_map();
        let bl = map
            .bootloader_sector()
            .expect("bootloader sector must exist");
        let transfer_size = map.transfer_size as usize;
        let total_blocks = (bl.size as usize).div_ceil(transfer_size);

        let boot = vec![0x11u8; bl.size as usize];

        let mock = MockTransport::new();
        // Erase routine ok.
        mock.push_ok(&[0x71, 0x01, 0xFF, 0x02]);
        // RequestDownload ok.
        let max_block_len = transfer_size + 2; // SID + block counter
        mock.push_ok(&[0x74, 0x20, (max_block_len >> 8) as u8, max_block_len as u8]);
        // TransferData blocks ok — echo correct block counter.
        for i in 0..total_blocks {
            let block_counter = ((i + 1) % 256) as u8;
            mock.push_ok(&[0x76, block_counter]);
        }
        // TransferExit ok.
        mock.push_ok(&[0x77]);

        // Read-back verification: RequestUpload + TransferData reads + TransferExit
        mock.push_ok(&[0x75, 0x20, (max_block_len >> 8) as u8, max_block_len as u8]);
        for i in 0..total_blocks {
            let block_counter = ((i + 1) % 256) as u8;
            let mut resp = vec![0x76, block_counter];
            resp.extend(vec![0x11; transfer_size]);
            mock.push_response(Ok(Bytes::from(resp)));
        }
        mock.push_ok(&[0x77]);

        let uds = UdsClient::new(mock.clone());
        bootloader::write_bootloader(&uds, &ecu_id, &boot, None)
            .await
            .unwrap();

        let reqs = mock.requests();
        // RoutineControl + RequestDownload + write blocks + TransferExit +
        // RequestUpload + read blocks + TransferExit (verification).
        let verify_reqs = 1 + total_blocks + 1;
        assert_eq!(reqs.len(), 1 + 1 + total_blocks + 1 + verify_reqs);
        assert_eq!(reqs[0][0], 0x31); // routine control
        assert_eq!(reqs[1][0], 0x34); // request download

        // TransferData request payload size must always be transfer_size (padded with 0xFF).
        let first_transfer = &reqs[2];
        assert_eq!(first_transfer[0], 0x36);
        assert_eq!(first_transfer.len(), 2 + transfer_size);
    }
}
