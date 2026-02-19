//! Integration test: parse a real B58 Gen1 XDF file if available.

use std::path::Path;

const B58_XDF: &str = "/root/Documents/CanaryREVENG/BMW-XDFs/B58gen1/00003076501103.xdf";

#[test]
fn parse_real_b58gen1_xdf() {
    if !Path::new(B58_XDF).exists() {
        eprintln!("Skipping: {B58_XDF} not found");
        return;
    }

    let rom = apex_xdf::parse_xdf_file(B58_XDF).unwrap();

    assert!(rom.table_count() > 1000, "expected 1000+ tables, got {}", rom.table_count());
    assert!(rom.header.categories.len() > 50, "expected 50+ categories");
    assert_eq!(rom.header.region_size, 0x800000);

    let vmax = rom.tables_matching("vmax");
    assert!(vmax.len() >= 5, "expected 5+ VMAX tables, got {}", vmax.len());

    let coding = rom.table_by_title("VMAX coding active");
    assert!(coding.is_some(), "VMAX coding active table not found");
    let coding = coding.unwrap();
    assert_eq!(coding.element_size_bits, 8);
    assert!(coding.is_scalar());

    let map_switch = rom.table_by_title("Enable Map Switch");
    assert!(map_switch.is_some(), "Enable Map Switch table not found");
    assert_eq!(map_switch.unwrap().address, 0x7104CE);

    let flexfuel = rom.table_by_title("Enable FlexFuel");
    assert!(flexfuel.is_some(), "Enable FlexFuel table not found");

    let cold_start = rom.table_by_title("Disable Cold Start");
    assert!(cold_start.is_some(), "Disable Cold Start table not found");

    let burble = rom.tables_matching("burble");
    assert!(burble.len() >= 20, "expected 20+ burble tables, got {}", burble.len());

    let mhd_toggles: Vec<_> = rom.tables.iter()
        .filter(|t| t.is_scalar() && t.is_mhd_extension())
        .collect();
    assert!(mhd_toggles.len() >= 10, "expected 10+ MHD+ toggles, got {}", mhd_toggles.len());

    eprintln!("Parsed {} tables, {} categories", rom.table_count(), rom.header.categories.len());
    eprintln!("VMAX tables: {}", vmax.len());
    eprintln!("Burble tables: {}", burble.len());
    eprintln!("MHD+ toggles: {}", mhd_toggles.len());
}
