//! Core XDF XML parser implementation.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// Errors that can occur during XDF parsing.
#[derive(Debug, thiserror::Error)]
pub enum XdfError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("XML parse error: {0}")]
    Xml(#[from] roxmltree::Error),
    #[error("missing required element: {0}")]
    MissingElement(String),
    #[error("invalid hex value: {0}")]
    InvalidHex(String),
}

/// Type flags decoded from `mmedtypeflags`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct XdfTypeFlags {
    pub signed: bool,
    pub lsb_first: bool,
    pub float: bool,
    pub raw: u32,
}

impl XdfTypeFlags {
    fn from_raw(raw: u32) -> Self {
        Self {
            signed: raw & 0x01 != 0,
            lsb_first: raw & 0x02 != 0,
            float: raw & 0x04 != 0,
            raw,
        }
    }
}

/// A category definition from the XDF header.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XdfCategory {
    pub index: u32,
    pub name: String,
}

/// The XDF file header containing region and category definitions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XdfHeader {
    pub region_start: u32,
    pub region_size: u32,
    pub categories: Vec<XdfCategory>,
    /// Default element size in bits from DEFAULTS element.
    pub default_size_bits: u8,
    pub default_signed: bool,
    pub default_lsb_first: bool,
}

/// An axis definition (X, Y, or Z) within a table.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XdfAxis {
    pub id: String,
    pub address: Option<u32>,
    pub element_size_bits: u8,
    pub count: u16,
    pub type_flags: XdfTypeFlags,
    pub math_equation: Option<String>,
    pub units: Option<String>,
    /// For tables with rows and columns (Z axis).
    pub row_count: u16,
    pub col_count: u16,
}

/// A single table (map/constant) definition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XdfTable {
    pub title: String,
    pub description: Option<String>,
    pub category: String,
    pub category_index: u32,
    /// The Z-axis address (primary data location in the binary).
    pub address: u32,
    pub element_size_bits: u8,
    pub row_count: u16,
    pub col_count: u16,
    pub type_flags: XdfTypeFlags,
    pub math_equation: Option<String>,
    pub units: Option<String>,
    /// Total size of this table's data in bytes.
    pub data_size_bytes: u32,
    /// All axes (x, y, z).
    pub axes: Vec<XdfAxis>,
}

impl XdfTable {
    /// Whether this is a single scalar value (1x1).
    pub fn is_scalar(&self) -> bool {
        self.row_count <= 1 && self.col_count <= 1
    }

    /// Whether this table is in the MHD+ extension region (fixed addresses).
    pub fn is_mhd_extension(&self) -> bool {
        self.address >= 0x710000
    }

    /// Total number of elements in this table.
    pub fn element_count(&self) -> u32 {
        let r = if self.row_count == 0 { 1 } else { self.row_count as u32 };
        let c = if self.col_count == 0 { 1 } else { self.col_count as u32 };
        r * c
    }
}

/// A fully parsed XDF file representing one ROM's table definitions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XdfRom {
    pub header: XdfHeader,
    pub tables: Vec<XdfTable>,
}

impl XdfRom {
    /// Number of tables in this ROM definition.
    pub fn table_count(&self) -> usize {
        self.tables.len()
    }

    /// Find a table by exact title.
    pub fn table_by_title(&self, title: &str) -> Option<&XdfTable> {
        self.tables.iter().find(|t| t.title == title)
    }

    /// Find all tables whose title contains the given substring (case-insensitive).
    pub fn tables_matching(&self, pattern: &str) -> Vec<&XdfTable> {
        let pat = pattern.to_lowercase();
        self.tables
            .iter()
            .filter(|t| t.title.to_lowercase().contains(&pat))
            .collect()
    }
}

/// Parse an XDF file from a file path.
pub fn parse_xdf_file(path: impl AsRef<Path>) -> Result<XdfRom, XdfError> {
    let xml = std::fs::read_to_string(path)?;
    parse_xdf(&xml)
}

/// Parse an XDF file from an XML string.
pub fn parse_xdf(xml: &str) -> Result<XdfRom, XdfError> {
    let doc = roxmltree::Document::parse(xml)?;
    let root = doc.root_element();

    let header = parse_header(&root)?;
    let tables = parse_tables(&root, &header)?;

    Ok(XdfRom { header, tables })
}

fn parse_header(root: &roxmltree::Node) -> Result<XdfHeader, XdfError> {
    let header_node = root
        .children()
        .find(|n| n.has_tag_name("XDFHEADER"))
        .ok_or_else(|| XdfError::MissingElement("XDFHEADER".into()))?;

    let mut region_start = 0u32;
    let mut region_size = 0u32;
    let mut categories = Vec::new();
    let mut default_size_bits = 16u8;
    let mut default_signed = false;
    let mut default_lsb_first = false;

    for child in header_node.children() {
        match child.tag_name().name() {
            "REGION" => {
                region_start = parse_hex_attr(&child, "startaddress").unwrap_or(0);
                region_size = parse_hex_attr(&child, "size").unwrap_or(0);
            }
            "CATEGORY" => {
                let index = parse_hex_attr(&child, "index").unwrap_or(0);
                let name = child.attribute("name").unwrap_or("").to_string();
                categories.push(XdfCategory { index, name });
            }
            "DEFAULTS" => {
                if let Some(v) = child.attribute("datasizeinbits") {
                    default_size_bits = v.parse().unwrap_or(16);
                }
                if let Some(v) = child.attribute("signed") {
                    default_signed = v == "1";
                }
                if let Some(v) = child.attribute("lsbfirst") {
                    default_lsb_first = v == "1";
                }
            }
            _ => {}
        }
    }

    Ok(XdfHeader {
        region_start,
        region_size,
        categories,
        default_size_bits,
        default_signed,
        default_lsb_first,
    })
}

fn parse_tables(
    root: &roxmltree::Node,
    header: &XdfHeader,
) -> Result<Vec<XdfTable>, XdfError> {
    let mut tables = Vec::new();

    for node in root.children() {
        if !node.has_tag_name("XDFTABLE") {
            continue;
        }

        if let Some(table) = parse_one_table(&node, header) {
            tables.push(table);
        }
    }

    Ok(tables)
}

fn parse_one_table(node: &roxmltree::Node, header: &XdfHeader) -> Option<XdfTable> {
    let title = node
        .children()
        .find(|n| n.has_tag_name("title"))?
        .text()
        .unwrap_or("")
        .to_string();

    let description = node
        .children()
        .find(|n| n.has_tag_name("description"))
        .and_then(|n| n.text())
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty());

    let (category, category_index) = parse_category(node, header);

    let mut axes = Vec::new();
    for axis_node in node.children().filter(|n| n.has_tag_name("XDFAXIS")) {
        if let Some(axis) = parse_axis(&axis_node, header.default_size_bits) {
            axes.push(axis);
        }
    }

    let z_axis = axes.iter().find(|a| a.id == "z")?;

    let address = z_axis.address.unwrap_or(0);
    let element_size_bits = z_axis.element_size_bits;
    let row_count = z_axis.row_count.max(1);
    let col_count = z_axis.col_count.max(1);
    let type_flags = z_axis.type_flags.clone();
    let math_equation = z_axis.math_equation.clone();
    let units = z_axis.units.clone();

    let cells = (row_count as u32).checked_mul(col_count as u32)
        .unwrap_or(u32::MAX);
    let element_bytes = ((element_size_bits as u32 + 7) / 8).max(1);
    let data_size_bytes = cells.checked_mul(element_bytes)
        .unwrap_or(u32::MAX);

    Some(XdfTable {
        title,
        description,
        category,
        category_index,
        address,
        element_size_bits,
        row_count,
        col_count,
        type_flags,
        math_equation,
        units,
        data_size_bytes,
        axes,
    })
}

fn parse_category(node: &roxmltree::Node, header: &XdfHeader) -> (String, u32) {
    for child in node.children() {
        if child.has_tag_name("CATEGORYMEM") {
            if let Some(cat_str) = child.attribute("category") {
                let cat_idx: u32 = cat_str.parse().unwrap_or(0);
                let name = header
                    .categories
                    .iter()
                    .find(|c| c.index == cat_idx)
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| format!("Category {}", cat_idx));
                return (name, cat_idx);
            }
        }
    }
    ("Uncategorized".into(), 0)
}

fn parse_axis(node: &roxmltree::Node, default_size_bits: u8) -> Option<XdfAxis> {
    let id = node.attribute("id")?.to_string();

    let embed = node.children().find(|n| n.has_tag_name("EMBEDDEDDATA"));

    let (address, element_size_bits, type_flags, row_count, col_count) = if let Some(ref e) = embed
    {
        let addr = parse_hex_attr(e, "mmedaddress");
        let size = e
            .attribute("mmedelementsizebits")
            .and_then(|v| v.parse::<u8>().ok())
            .unwrap_or(default_size_bits);
        let flags = parse_hex_attr(e, "mmedtypeflags")
            .map(XdfTypeFlags::from_raw)
            .unwrap_or_default();
        let rows = e
            .attribute("mmedrowcount")
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(1);
        let cols = e
            .attribute("mmedcolcount")
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(1);
        (addr, size, flags, rows, cols)
    } else {
        (None, default_size_bits, XdfTypeFlags::default(), 1, 1)
    };

    let count = node
        .children()
        .find(|n| n.has_tag_name("indexcount"))
        .and_then(|n| n.text())
        .and_then(|t| t.parse::<u16>().ok())
        .unwrap_or(col_count);

    let math_equation = node
        .children()
        .find(|n| n.has_tag_name("MATH"))
        .and_then(|n| n.attribute("equation"))
        .map(|s| s.to_string());

    let units = node
        .children()
        .find(|n| n.has_tag_name("units"))
        .and_then(|n| n.text())
        .map(|s| s.to_string());

    Some(XdfAxis {
        id,
        address,
        element_size_bits,
        count,
        type_flags,
        math_equation,
        units,
        row_count,
        col_count,
    })
}

fn parse_hex_attr(node: &roxmltree::Node, attr: &str) -> Option<u32> {
    let val = node.attribute(attr)?;
    let trimmed = val.trim_start_matches("0x").trim_start_matches("0X");
    u32::from_str_radix(trimmed, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL_XDF: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<XDFFORMAT version="1.80">
  <XDFHEADER>
    <flags>0x1</flags>
    <DEFAULTS datasizeinbits="16" sigdigits="1" outputtype="1" signed="0" lsbfirst="0" float="0" />
    <REGION type="0xFFFFFFFF" startaddress="0x0" size="0x800000" regioncolor="0x0" regionflags="0x0" name="Binary File" desc="" />
    <CATEGORY index="0x0" name="Boost" />
    <CATEGORY index="0x18" name="Toggles" />
    <CATEGORY index="0x26" name="MHD+ Suite" />
  </XDFHEADER>
  <XDFTABLE>
    <title>VMAX coding active</title>
    <CATEGORYMEM index="0" category="24" />
    <XDFAXIS id="x">
      <EMBEDDEDDATA />
      <indexcount>1</indexcount>
    </XDFAXIS>
    <XDFAXIS id="y">
      <EMBEDDEDDATA />
      <indexcount>1</indexcount>
    </XDFAXIS>
    <XDFAXIS id="z">
      <EMBEDDEDDATA mmedaddress="0x6F2711" mmedelementsizebits="8" mmedrowcount="1" mmedcolcount="1" />
      <MATH equation="X">
        <VAR id="X" />
      </MATH>
    </XDFAXIS>
  </XDFTABLE>
  <XDFTABLE>
    <title>Enable Map Switch</title>
    <CATEGORYMEM index="0" category="38" />
    <XDFAXIS id="x">
      <EMBEDDEDDATA />
      <indexcount>1</indexcount>
    </XDFAXIS>
    <XDFAXIS id="y">
      <EMBEDDEDDATA />
      <indexcount>1</indexcount>
    </XDFAXIS>
    <XDFAXIS id="z">
      <EMBEDDEDDATA mmedaddress="0x7104CE" mmedelementsizebits="8" mmedrowcount="1" mmedcolcount="1" />
      <MATH equation="X">
        <VAR id="X" />
      </MATH>
    </XDFAXIS>
  </XDFTABLE>
  <XDFTABLE>
    <title>Boost Target</title>
    <CATEGORYMEM index="0" category="0" />
    <XDFAXIS id="x">
      <EMBEDDEDDATA mmedaddress="0x690100" mmedelementsizebits="16" mmedcolcount="12" />
      <indexcount>12</indexcount>
    </XDFAXIS>
    <XDFAXIS id="y">
      <EMBEDDEDDATA mmedaddress="0x690120" mmedelementsizebits="16" mmedcolcount="8" />
      <indexcount>8</indexcount>
    </XDFAXIS>
    <XDFAXIS id="z">
      <EMBEDDEDDATA mmedaddress="0x690200" mmedelementsizebits="16" mmedrowcount="8" mmedcolcount="12" />
      <units>mbar</units>
      <MATH equation="X*0.01">
        <VAR id="X" />
      </MATH>
    </XDFAXIS>
  </XDFTABLE>
</XDFFORMAT>"#;

    #[test]
    fn parse_minimal_xdf() {
        let rom = parse_xdf(MINIMAL_XDF).unwrap();
        assert_eq!(rom.header.region_size, 0x800000);
        assert_eq!(rom.header.categories.len(), 3);
        assert_eq!(rom.tables.len(), 3);
    }

    #[test]
    fn scalar_toggle_table() {
        let rom = parse_xdf(MINIMAL_XDF).unwrap();
        let vmax = rom.table_by_title("VMAX coding active").unwrap();
        assert_eq!(vmax.address, 0x6F2711);
        assert_eq!(vmax.element_size_bits, 8);
        assert!(vmax.is_scalar());
        assert!(!vmax.is_mhd_extension());
        assert_eq!(vmax.data_size_bytes, 1);
    }

    #[test]
    fn mhd_extension_table() {
        let rom = parse_xdf(MINIMAL_XDF).unwrap();
        let ms = rom.table_by_title("Enable Map Switch").unwrap();
        assert_eq!(ms.address, 0x7104CE);
        assert!(ms.is_scalar());
        assert!(ms.is_mhd_extension());
    }

    #[test]
    fn multi_cell_table() {
        let rom = parse_xdf(MINIMAL_XDF).unwrap();
        let boost = rom.table_by_title("Boost Target").unwrap();
        assert_eq!(boost.address, 0x690200);
        assert_eq!(boost.element_size_bits, 16);
        assert_eq!(boost.row_count, 8);
        assert_eq!(boost.col_count, 12);
        assert!(!boost.is_scalar());
        assert_eq!(boost.data_size_bytes, 8 * 12 * 2);
        assert_eq!(boost.math_equation.as_deref(), Some("X*0.01"));
        assert_eq!(boost.units.as_deref(), Some("mbar"));
    }

    #[test]
    fn find_by_pattern() {
        let rom = parse_xdf(MINIMAL_XDF).unwrap();
        let vmax_tables = rom.tables_matching("vmax");
        assert_eq!(vmax_tables.len(), 1);
        assert_eq!(vmax_tables[0].title, "VMAX coding active");
    }

    #[test]
    fn category_parsing() {
        let rom = parse_xdf(MINIMAL_XDF).unwrap();
        let boost = rom.table_by_title("Boost Target").unwrap();
        assert_eq!(boost.category, "Boost");
    }
}
