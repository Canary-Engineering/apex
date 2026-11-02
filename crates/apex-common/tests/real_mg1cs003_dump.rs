//! Integration test: MG1CS003 (MPC5777M) layout and SGBM CRC-32 rule against
//! real full-flash dumps, if available.
//!
//! - `APEX_MHD_BACKUP_DIR`: MHD backup of a 2019 440i (ROM `00003076501D02`),
//!   holding `WBA4J7C57KBM75700_00003076501D02{,_mapswitch}.bin`.
//! - `APEX_B58GEN1_DIR`: `BMW-XDFs/B58gen1` reference bins.
//!
//! Each test skips when its files are missing.

use std::path::{Path, PathBuf};

use apex_common::checksum::{
    fix_sgbm_block_crc, sgbm_block_crc, verify_sgbm_block_crcs, SgbmBlockCrc,
};
use apex_common::{
    parse_sgbm_headers, rom_db::lookup_by_strings, EcuSubVariant, EngineFamily, SgbmBlockType,
    MG1CS003_MPC5777M_CAL_START, MG1CS003_MPC5777M_FLASH_EXTENT, MG1CS003_MPC5777M_MEMORY_MAP,
};

const DEFAULT_MHD_BACKUP_DIR: &str = "./MHD Backup";
const DEFAULT_B58GEN1_DIR: &str = "/root/Documents/CanaryREVENG/BMW-XDFs/B58gen1";
const STOCK: &str = "WBA4J7C57KBM75700_00003076501D02.bin";
const MAPSWITCH: &str = "WBA4J7C57KBM75700_00003076501D02_mapswitch.bin";

/// MHD+ extension region written by MapSwitchBase on B58 Gen1.
const MHD_REGION: std::ops::Range<usize> = 0x71_0000..0x71_A000;
/// DST CRC slot: trailer 0x77F7E0 + 0x518.
const DST_CRC_SLOT: usize = 0x77_FCF8;

fn dir(env: &str, default: &str) -> PathBuf {
    std::env::var_os(env).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn read_dump(name: &str) -> Option<Vec<u8>> {
    let path = dir("APEX_MHD_BACKUP_DIR", DEFAULT_MHD_BACKUP_DIR).join(name);
    if !path.exists() {
        eprintln!("Skipping: {} not found", path.display());
        return None;
    }
    Some(std::fs::read(path).unwrap())
}

/// Read a reference bin, dropping the 0x100 bytes of zero padding some of
/// the `*_original.bin` files carry past the 7.5 MB image.
fn read_reference(path: &Path) -> Vec<u8> {
    let mut fw = std::fs::read(path).unwrap();
    if fw.len() == MG1CS003_MPC5777M_FLASH_EXTENT as usize + 0x100 {
        assert!(
            fw[MG1CS003_MPC5777M_FLASH_EXTENT as usize..].iter().all(|&b| b == 0),
            "{}: unexpected non-zero trailing bytes",
            path.display()
        );
        fw.truncate(MG1CS003_MPC5777M_FLASH_EXTENT as usize);
    }
    fw
}

fn block_starts(blocks: &[SgbmBlockCrc]) -> Vec<usize> {
    blocks.iter().map(|b| b.block_start).collect()
}

/// BTL / PST / DST at the offsets the MPC5777M map assumes.
fn assert_mpc5777m_layout(fw: &[u8], what: &str) {
    assert_eq!(fw.len(), MG1CS003_MPC5777M_FLASH_EXTENT as usize, "{what}: image size");
    assert_eq!(EcuSubVariant::from_firmware(fw), Some(EcuSubVariant::Mg1cs003), "{what}");

    let sgbm = parse_sgbm_headers(fw);
    let kinds: Vec<_> = sgbm.blocks.iter().map(|b| b.block_type).collect();
    assert_eq!(kinds, [SgbmBlockType::Btl, SgbmBlockType::Pst, SgbmBlockType::Dst], "{what}");

    let blocks = verify_sgbm_block_crcs(fw);
    assert_eq!(block_starts(&blocks), [0, 0x4_0000, MG1CS003_MPC5777M_CAL_START as usize], "{what}");
    assert_eq!(blocks[2].next_block, None, "{what}: DST must be the last block");
}

#[test]
fn stock_dump_matches_mpc5777m_map() {
    let Some(fw) = read_dump(STOCK) else { return };
    assert_mpc5777m_layout(&fw, STOCK);

    let cal = MG1CS003_MPC5777M_MEMORY_MAP.calibration_sector().unwrap();
    assert_eq!(cal.start, MG1CS003_MPC5777M_CAL_START);
    assert_eq!((cal.start + cal.size) as usize, fw.len());
    assert_eq!(EcuSubVariant::Mg1cs003.memory_map(), MG1CS003_MPC5777M_MEMORY_MAP);

    let rom = lookup_by_strings(EngineFamily::B58, "anything", "00003076501D02").unwrap();
    assert_eq!(rom.memory_map, MG1CS003_MPC5777M_MEMORY_MAP);
}

#[test]
fn stock_dump_block_crcs_are_valid() {
    let Some(fw) = read_dump(STOCK) else { return };
    let blocks = verify_sgbm_block_crcs(&fw);
    assert_eq!(blocks.len(), 3);
    for b in &blocks {
        assert!(b.is_valid(), "block at 0x{:X}: stored 0x{:08X} computed 0x{:08X}", b.block_start, b.stored, b.computed);
    }
    assert_eq!(blocks[2].crc_slot, DST_CRC_SLOT);
}

#[test]
fn mapswitch_dump_has_stale_dst_crc_and_fix_restores_it() {
    let (Some(stock), Some(mut ms)) = (read_dump(STOCK), read_dump(MAPSWITCH)) else { return };
    assert_mpc5777m_layout(&ms, MAPSWITCH);

    // MHD's *_mapswitch.bin is stock + the MHD+ region, with the DST CRC left stale.
    let diff: Vec<usize> = (0..stock.len()).filter(|&i| stock[i] != ms[i]).collect();
    assert!(diff.iter().all(|i| MHD_REGION.contains(i)), "diff outside the MHD+ region");
    let blocks = verify_sgbm_block_crcs(&ms);
    assert!(blocks[0].is_valid() && blocks[1].is_valid());
    assert!(!blocks[2].is_valid(), "expected a stale DST CRC in {MAPSWITCH}");

    let before = ms.clone();
    let fixed = fix_sgbm_block_crc(&mut ms, 0, MG1CS003_MPC5777M_CAL_START as usize).unwrap();
    assert!(fixed.is_valid());
    assert!(verify_sgbm_block_crcs(&ms).iter().all(SgbmBlockCrc::is_valid));

    // Only the four CRC bytes changed.
    let changed: Vec<usize> = (0..ms.len()).filter(|&i| ms[i] != before[i]).collect();
    assert!(changed.iter().all(|i| (DST_CRC_SLOT..DST_CRC_SLOT + 4).contains(i)), "{changed:X?}");
    assert!(!changed.is_empty());
}

#[test]
fn dst_only_buffer_fix_matches_full_image_fix() {
    let Some(ms) = read_dump(MAPSWITCH) else { return };
    let cal_start = MG1CS003_MPC5777M_CAL_START as usize;

    let mut dst = ms[cal_start..].to_vec();
    let block = fix_sgbm_block_crc(&mut dst, cal_start, cal_start).unwrap();
    assert!(block.is_valid());

    let mut full = ms.clone();
    fix_sgbm_block_crc(&mut full, 0, cal_start).unwrap();
    assert_eq!(dst, full[cal_start..]);
    assert!(sgbm_block_crc(&dst, cal_start, cal_start).unwrap().is_valid());
}

#[test]
fn reference_bins_follow_layout_and_crc_rule() {
    let dir = dir("APEX_B58GEN1_DIR", DEFAULT_B58GEN1_DIR);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        eprintln!("Skipping: {} not found", dir.display());
        return;
    };
    let mut checked = 0;
    for entry in entries {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !name.ends_with(".bin") {
            continue;
        }
        let fw = read_reference(&path);
        assert_mpc5777m_layout(&fw, &name);

        let blocks = verify_sgbm_block_crcs(&fw);
        assert!(blocks[0].is_valid() && blocks[1].is_valid(), "{name}: BTL/PST CRC");
        if name.ends_with("_original.bin") {
            assert!(blocks[2].is_valid(), "{name}: DST CRC");
        }

        // Every ROM with a reference bin must resolve to the MPC5777M map.
        let rom_id = name.split('_').next().unwrap();
        let rom = lookup_by_strings(EngineFamily::B58, "anything", rom_id)
            .unwrap_or_else(|| panic!("{rom_id} missing from ROM DB"));
        assert_eq!(rom.memory_map, MG1CS003_MPC5777M_MEMORY_MAP, "{rom_id}");
        checked += 1;
    }
    eprintln!("checked {checked} reference bins in {}", dir.display());
}
