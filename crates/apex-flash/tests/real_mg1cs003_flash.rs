//! Integration test: map flash of a real MG1CS003 (MPC5777M) calibration
//! through the mock transport, if the MHD backup dumps are available.
//!
//! Uses the DST block of `WBA4J7C57KBM75700_00003076501D02_mapswitch.bin`
//! (directory from `APEX_MHD_BACKUP_DIR`), whose SGBM CRC MHD leaves stale,
//! and checks that what reaches the ECU carries a valid CRC.

use std::path::PathBuf;

use apex_common::checksum::{fix_sgbm_block_crc, sgbm_block_crc};
use apex_common::{EcuId, EngineFamily, Platform, UnlockType, MG1CS003_MPC5777M_CAL_START};
use apex_flash::{flash_ecu, FlashConfig};
use apex_test_utils::MockTransport;
use apex_tune_format::WriteType;
use apex_uds::UdsClient;

const DEFAULT_MHD_BACKUP_DIR: &str = "./MHD Backup";
const MAPSWITCH: &str = "WBA4J7C57KBM75700_00003076501D02_mapswitch.bin";
const TRANSFER_SIZE: usize = 0x400;

fn read_dump(name: &str) -> Option<Vec<u8>> {
    let dir = std::env::var_os("APEX_MHD_BACKUP_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| DEFAULT_MHD_BACKUP_DIR.into());
    let path = dir.join(name);
    if !path.exists() {
        eprintln!("Skipping: {} not found", path.display());
        return None;
    }
    Some(std::fs::read(path).unwrap())
}

fn ecu_id_440i() -> EcuId {
    EcuId {
        engine_family: EngineFamily::B58,
        platform: Platform::FSeries,
        hw_part_number: "8631711".into(),
        sw_version: "00003076501D02".into(),
        raw_ident: vec![],
    }
}

fn config(tune_data: Vec<u8>, stock: Option<Vec<u8>>) -> FlashConfig {
    FlashConfig {
        ecu_id: ecu_id_440i(),
        tune_data,
        backup_verified: true,
        options: vec![],
        write_type: WriteType::Map,
        reset_after_flash: false,
        verify_after_flash: false,
        max_retries: 1,
        force_sw_version: None,
        allow_unknown_rom: false,
        preflash_conditions: None,
        unlock_type: Some(UnlockType::Bench),
        recovery_base_dir: None,
        recovery_ecu_id: None,
        stock_backup_firmware: stock,
        xdf: None,
    }
}

/// Script a successful MG1 map flash of `compressed_len` bytes.
fn script_mg1_flash(mock: &MockTransport, compressed_len: usize) {
    mock.push_nrc(0x22, 0x31); // pre-flash coding read: no coding data
    mock.push_ok(&[0x50, 0x02]); // programming session
    mock.push_ok(&[0x67, 0x11, 0, 0, 0, 0, 0, 0, 0, 0]); // zero seed = unlocked
    mock.push_ok(&[0x71, 0x01, 0xFF, 0x00]); // erase
    let max_block_len = TRANSFER_SIZE + 2;
    mock.push_ok(&[0x74, 0x20, (max_block_len >> 8) as u8, max_block_len as u8]);
    for i in 0..compressed_len.div_ceil(TRANSFER_SIZE) {
        mock.push_ok(&[0x76, ((i + 1) % 256) as u8]);
    }
    mock.push_ok(&[0x77]);
    mock.push_ok(&[0x50, 0x01]);
    mock.push_ok(&[0x54]);
}

#[tokio::test]
async fn map_flash_sends_dst_with_valid_sgbm_crc() {
    let Some(ms) = read_dump(MAPSWITCH) else { return };
    let cal_start = MG1CS003_MPC5777M_CAL_START as usize;
    let dst = ms[cal_start..].to_vec();
    assert!(!sgbm_block_crc(&dst, cal_start, cal_start).unwrap().is_valid());

    let mut expected = dst.clone();
    fix_sgbm_block_crc(&mut expected, cal_start, cal_start).unwrap();
    let compressed = apex_compress::compress(&expected).unwrap();

    let mock = MockTransport::new();
    script_mg1_flash(&mock, compressed.len());
    let mut uds = UdsClient::new(mock.clone());
    let result = flash_ecu(&mut uds, &config(dst, Some(ms.clone())), None).await.unwrap();
    assert!(result.success);
    assert_eq!(mock.remaining_responses(), 0);

    let requests = mock.requests();
    let download = requests.iter().find(|r| r.first() == Some(&0x34)).expect("RequestDownload");
    let addr = u32::from_be_bytes(download[3..7].try_into().unwrap());
    assert_eq!(addr, apex_common::PFLASH_BASE + MG1CS003_MPC5777M_CAL_START);

    let sent: Vec<u8> = requests
        .iter()
        .filter(|r| r.first() == Some(&0x36))
        .flat_map(|r| r[2..].to_vec())
        .collect();
    let sent = apex_compress::decompress(&sent, expected.len()).unwrap();
    assert_eq!(sent, expected);
    assert!(sgbm_block_crc(&sent, cal_start, cal_start).unwrap().is_valid());
}

#[tokio::test]
async fn map_flash_without_sgbm_header_is_rejected() {
    // Right size for the DST block but no SGBM header: must not be flashed.
    let mock = MockTransport::new();
    let mut uds = UdsClient::new(mock.clone());
    let err = flash_ecu(&mut uds, &config(vec![0xC3; 0x10_0000], None), None)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("no SGBM block header"), "unexpected error: {err}");
    assert!(
        mock.requests().iter().all(|r| !matches!(r.first(), Some(0x31 | 0x34 | 0x36))),
        "nothing may be erased or written"
    );
}
