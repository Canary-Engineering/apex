//! Integration test: MapSwitchBase generator against real B58 Gen1 dumps, if
//! available.
//!
//! - `APEX_MHD_BACKUP_DIR`: MHD backup of a 2019 440i (ROM `00003076501D02`,
//!   USA/AWD calibration), stock + `_mapswitch.bin` (MHD v5.30).
//! - `APEX_B58GEN1_DIR`: `BMW-XDFs/B58gen1` — the ROM's XDF and an older
//!   EU/RWD stock + MapSwitchBase pair.
//!
//! Each test skips when its files are missing.

use std::ops::Range;
use std::path::PathBuf;

use apex_common::MG1CS003_MPC5777M_CAL_START;
use apex_flash::mapswitch_base::{B58_GEN1_REGION_END, B58_GEN1_REGION_START};
use apex_flash::mapswitch_gen::{xdf_spans, MapSwitchRecipe, UnitSource};
use apex_xdf::XdfRom;

const ROM: &str = "00003076501D02";
const REGION: Range<u32> = B58_GEN1_REGION_START..B58_GEN1_REGION_END;
const SOURCE: Range<u32> = MG1CS003_MPC5777M_CAL_START..B58_GEN1_REGION_START;
const IMAGE_LEN: usize = 0x78_0000;

fn dir(env: &str, default: &str) -> PathBuf {
    std::env::var_os(env).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn read(env: &str, default: &str, name: &str) -> Option<Vec<u8>> {
    let path = dir(env, default).join(name);
    if !path.exists() {
        eprintln!("Skipping: {} not found", path.display());
        return None;
    }
    let mut data = std::fs::read(path).unwrap();
    // Some reference bins carry 0x100 bytes of zero padding.
    if data.len() == IMAGE_LEN + 0x100 && data[IMAGE_LEN..].iter().all(|&b| b == 0) {
        data.truncate(IMAGE_LEN);
    }
    Some(data)
}

fn car(name: &str) -> Option<Vec<u8>> {
    read("APEX_MHD_BACKUP_DIR", "./MHD Backup", name)
}

fn reference(name: &str) -> Option<Vec<u8>> {
    read("APEX_B58GEN1_DIR", "/root/Documents/CanaryREVENG/BMW-XDFs/B58gen1", name)
}

fn xdf() -> Option<XdfRom> {
    let path = dir("APEX_B58GEN1_DIR", "/root/Documents/CanaryREVENG/BMW-XDFs/B58gen1")
        .join(format!("{ROM}.xdf"));
    if !path.exists() {
        eprintln!("Skipping: {} not found", path.display());
        return None;
    }
    Some(apex_xdf::parse_xdf_file(path).unwrap())
}

struct Fixture {
    car_stock: Vec<u8>,
    car_ms: Vec<u8>,
    xdf: XdfRom,
    spans: Vec<(u32, u32)>,
}

fn fixture() -> Option<Fixture> {
    let xdf = xdf()?;
    let spans = xdf_spans(&xdf, REGION);
    Some(Fixture {
        car_stock: car(&format!("WBA4J7C57KBM75700_{ROM}.bin"))?,
        car_ms: car(&format!("WBA4J7C57KBM75700_{ROM}_mapswitch.bin"))?,
        xdf,
        spans,
    })
}

/// Flash ranges of every XDF table body/axis whose title matches `pred`.
fn table_ranges(xdf: &XdfRom, pred: impl Fn(&str) -> bool) -> Vec<Range<usize>> {
    let spans_of = |t: &apex_xdf::XdfTable| xdf_spans(&XdfRom { header: xdf.header.clone(), tables: vec![t.clone()] }, REGION);
    xdf.tables
        .iter()
        .filter(|t| pred(&t.title))
        .flat_map(spans_of)
        .map(|(s, e)| s as usize..e as usize)
        .collect()
}

#[test]
fn learned_from_car_reproduces_mhd_mapswitch_exactly() {
    let Some(f) = fixture() else { return };
    let recipe =
        MapSwitchRecipe::learn(ROM, &f.car_stock, &f.car_ms, REGION, SOURCE, &f.spans).unwrap();
    let g = recipe.generate(&f.car_stock).unwrap();
    assert!(g.image == f.car_ms, "generated image differs from MHD's _mapswitch.bin");
    assert!(g.ambiguous_units.is_empty());

    // Most of the region is the car's own stock data, not template literals.
    assert!(recipe.copied_bytes() > 28_000, "copied {}", recipe.copied_bytes());
    assert_eq!(g.copied_bytes + g.literal_bytes, (REGION.end - REGION.start) as usize);
}

#[test]
fn learned_from_eu_reference_generates_car_mapswitch() {
    let Some(f) = fixture() else { return };
    let (Some(ref_stock), Some(ref_ms)) =
        (reference(&format!("{ROM}_original.bin")), reference(&format!("{ROM}_MapSwitchBase.bin")))
    else {
        return;
    };
    assert_ne!(ref_stock, f.car_stock, "reference must be a different calibration variant");

    // Learn from the EU/RWD pair, generate for the USA/AWD car.
    let recipe = MapSwitchRecipe::learn(ROM, &ref_stock, &ref_ms, REGION, SOURCE, &f.spans).unwrap();
    let g = recipe.generate(&f.car_stock).unwrap();

    // Everything outside the region is the car's own stock.
    let (rs, re) = (REGION.start as usize, REGION.end as usize);
    assert!(g.image[..rs] == f.car_ms[..rs] && g.image[re..] == f.car_ms[re..]);

    // Inside, the only differences are the burble slot tables: the older
    // template leaves them zero, MHD v5.30 seeds them from stock.
    let burble = table_ranges(&f.xdf, |t| t.contains("Burble"));
    let diff: Vec<usize> = (rs..re).filter(|&i| g.image[i] != f.car_ms[i]).collect();
    assert!(!diff.is_empty());
    for &i in &diff {
        assert!(burble.iter().any(|r| r.contains(&i)), "unexpected difference at 0x{i:X}");
        assert_eq!(ref_ms[i], 0, "reference template burble byte at 0x{i:X} not zero");
    }
    eprintln!("{} bytes differ, all in burble slot tables", diff.len());
}

#[test]
fn slots_follow_a_tuned_stock_map() {
    let Some(f) = fixture() else { return };
    let recipe =
        MapSwitchRecipe::learn(ROM, &f.car_stock, &f.car_ms, REGION, SOURCE, &f.spans).unwrap();

    // Where the recipe sources the Map 2 main fuel table from.
    let slot2 = table_ranges(&f.xdf, |t| t == "Fuel (Main) (Map 2)");
    let slot2 = slot2.iter().max_by_key(|r| r.len()).unwrap().clone();
    let unit = recipe.units.iter().find(|u| u.start as usize == slot2.start).unwrap();
    let UnitSource::Copy { sources } = &unit.source else {
        panic!("Fuel (Main) (Map 2) is not a stock copy")
    };
    let src = sources[0] as usize..sources[0] as usize + slot2.len();

    // "Tune" Map 1 by changing that stock table.
    let mut tuned = f.car_stock.clone();
    for b in &mut tuned[src.clone()] {
        *b = b.wrapping_add(1);
    }
    let g = recipe.generate(&tuned).unwrap();

    for slot in ["Fuel (Main) (Map 2)", "Fuel (Main) (Map 3)", "Fuel (Main) (Map 4)"] {
        let r = table_ranges(&f.xdf, |t| t == slot).into_iter().max_by_key(|r| r.len()).unwrap();
        assert_eq!(g.image[r.clone()], tuned[src.clone()], "{slot} did not follow the tuned map");
        assert_ne!(g.image[r.clone()], f.car_ms[r], "{slot} still has MHD's copy");
    }
}

#[test]
fn recipe_json_roundtrip_generates_same_image() {
    let Some(f) = fixture() else { return };
    let recipe =
        MapSwitchRecipe::learn(ROM, &f.car_stock, &f.car_ms, REGION, SOURCE, &f.spans).unwrap();
    let json = serde_json::to_string(&recipe).unwrap();
    let back: MapSwitchRecipe = serde_json::from_str(&json).unwrap();
    assert!(back.generate(&f.car_stock).unwrap().image == f.car_ms);
}
