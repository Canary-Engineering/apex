//! MapSwitchBase generator — build the MHD+ extension region from a car's own
//! stock calibration.
//!
//! A MapSwitchBase template is mostly copies of the ROM's own stock tables
//! (map slots 2–4 and the FlexFuel variants start as byte-for-byte copies of
//! the Map 1 tables) plus fixed defaults (feature switches, safety limits,
//! custom tables). On a real 440i (ROM `00003076501D02`) 21.9 KB of the 40 KB
//! region is copied from the stock DST, 6.8 KB more is copied from data that
//! appears more than once in it, and the rest is literal.
//!
//! [`MapSwitchRecipe::learn`] records that structure from **one** stock +
//! template pair for a ROM, using XDF table/axis boundaries as units.
//! [`MapSwitchRecipe::generate`] then rebuilds the region for **any** stock
//! image of the same ROM, copying from that image's own tables. A car whose
//! stock calibration differs from the template's (another market variant, or
//! an already-tuned Map 1) gets slots seeded from its own data instead of
//! the template author's.
//!
//! The generated image keeps the stock DST CRC; `flash_ecu` recomputes it
//! (see `checksum_fix::fix_sgbm_calibration_crc`), matching what MHD's own
//! `*_mapswitch.bin` files look like.

use std::collections::HashMap;
use std::ops::Range;

use apex_common::CanaryError;
use serde::{Deserialize, Serialize};

use crate::mapswitch_base::STOCK_FILL_BYTE;

/// Units shorter than this are always stored literally: a short byte run
/// matches too many unrelated places in the stock calibration.
const MIN_COPY_LEN: usize = 4;

/// Cap on recorded copy candidates per unit.
const MAX_SOURCES: usize = 16;

/// How one unit of the extension region is produced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UnitSource {
    /// Copy `len` bytes from the stock image. Every offset in `sources` held
    /// the unit's data in the stock image the recipe was learned from.
    Copy { sources: Vec<u32> },
    /// Write these bytes as-is (defaults, switches, `0xC3` fill).
    Literal { bytes: Vec<u8> },
}

/// One contiguous unit of the extension region.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipeUnit {
    /// Flash offset of the unit.
    pub start: u32,
    /// Unit length in bytes.
    pub len: u32,
    pub source: UnitSource,
}

/// Learned recipe for one ROM's MHD+ extension region.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapSwitchRecipe {
    /// ROM identifier the recipe was learned for (e.g. `"00003076501D02"`).
    pub rom_id: String,
    /// Extension region (flash offsets, end exclusive).
    pub region_start: u32,
    pub region_end: u32,
    /// Stock range copy sources were searched in (end exclusive).
    pub source_start: u32,
    pub source_end: u32,
    /// Units covering the region in order, without gaps.
    pub units: Vec<RecipeUnit>,
}

/// Result of [`MapSwitchRecipe::generate`].
#[derive(Debug, Clone)]
pub struct GeneratedMapSwitchBase {
    /// The stock image with the extension region filled in.
    pub image: Vec<u8>,
    /// Bytes copied from the stock image.
    pub copied_bytes: usize,
    /// Bytes written from recipe literals.
    pub literal_bytes: usize,
    /// Start offsets of copy units whose candidate sources hold different
    /// data in this stock image; the source nearest the previous copy was used.
    pub ambiguous_units: Vec<u32>,
}

/// Collect XDF unit boundaries inside `region`: every table body and axis
/// with an address in the region, as `(start, end)` flash offsets.
pub fn xdf_spans(rom: &apex_xdf::XdfRom, region: Range<u32>) -> Vec<(u32, u32)> {
    let mut spans = Vec::new();
    for table in &rom.tables {
        for axis in &table.axes {
            let Some(addr) = axis.address else { continue };
            if !region.contains(&addr) {
                continue;
            }
            let cells = u32::from(axis.row_count.max(1)) * u32::from(axis.col_count.max(1));
            let bytes = (cells * u32::from(axis.element_size_bits) / 8).max(1);
            spans.push((addr, addr.saturating_add(bytes).min(region.end)));
        }
    }
    spans
}

/// Split `region` at every span boundary, giving non-overlapping units that
/// cover the whole region (bytes outside any span become their own units).
fn cut_units(region: &Range<u32>, spans: &[(u32, u32)]) -> Vec<(u32, u32)> {
    let mut cuts: Vec<u32> = spans
        .iter()
        .flat_map(|&(s, e)| [s, e])
        .filter(|c| region.contains(c))
        .chain([region.start, region.end])
        .collect();
    cuts.sort_unstable();
    cuts.dedup();
    cuts.windows(2).map(|w| (w[0], w[1])).collect()
}

/// Index of every `MIN_COPY_LEN`-byte prefix position in `data`.
fn prefix_index(data: &[u8]) -> HashMap<[u8; MIN_COPY_LEN], Vec<u32>> {
    let mut index: HashMap<[u8; MIN_COPY_LEN], Vec<u32>> = HashMap::new();
    for (i, w) in data.windows(MIN_COPY_LEN).enumerate() {
        index.entry(w.try_into().unwrap()).or_default().push(i as u32);
    }
    index
}

fn check_range(what: &str, range: &Range<u32>, len: usize) -> Result<(), CanaryError> {
    if range.start >= range.end || range.end as usize > len {
        return Err(CanaryError::Internal(format!(
            "{what} 0x{:X}..0x{:X} is empty or exceeds image size 0x{len:X}",
            range.start, range.end
        )));
    }
    Ok(())
}

impl MapSwitchRecipe {
    /// Learn a recipe from a stock image and the MapSwitchBase template made
    /// from it (same length, differing only inside `region`).
    ///
    /// `source` is the stock range to look for copied tables in — for B58
    /// Gen1, the DST below the region (`0x680000..0x710000`). `spans` are
    /// unit boundaries, normally from [`xdf_spans`].
    pub fn learn(
        rom_id: &str,
        stock: &[u8],
        template: &[u8],
        region: Range<u32>,
        source: Range<u32>,
        spans: &[(u32, u32)],
    ) -> Result<Self, CanaryError> {
        if stock.len() != template.len() {
            return Err(CanaryError::Internal(format!(
                "stock (0x{:X}) and template (0x{:X}) sizes differ",
                stock.len(),
                template.len()
            )));
        }
        check_range("region", &region, stock.len())?;
        check_range("source range", &source, stock.len())?;
        let (rs, re) = (region.start as usize, region.end as usize);
        if stock[..rs] != template[..rs] || stock[re..] != template[re..] {
            return Err(CanaryError::Internal(
                "template differs from stock outside the extension region".into(),
            ));
        }

        let src = &stock[source.start as usize..source.end as usize];
        let index = prefix_index(src);
        let units = cut_units(&region, spans)
            .into_iter()
            .map(|(start, end)| {
                let data = &template[start as usize..end as usize];
                let sources = Self::find_sources(src, &index, data)
                    .into_iter()
                    .map(|off| source.start + off)
                    .collect::<Vec<_>>();
                let source = if sources.is_empty() {
                    UnitSource::Literal { bytes: data.to_vec() }
                } else {
                    UnitSource::Copy { sources }
                };
                RecipeUnit { start, len: end - start, source }
            })
            .collect();

        Ok(Self {
            rom_id: rom_id.to_string(),
            region_start: region.start,
            region_end: region.end,
            source_start: source.start,
            source_end: source.end,
            units,
        })
    }

    /// Offsets (relative to `src`) where `data` occurs, if it is worth
    /// copying: long enough and not a single repeated byte.
    fn find_sources(
        src: &[u8],
        index: &HashMap<[u8; MIN_COPY_LEN], Vec<u32>>,
        data: &[u8],
    ) -> Vec<u32> {
        if data.len() < MIN_COPY_LEN || data.iter().all(|&b| b == data[0]) {
            return Vec::new();
        }
        let prefix: [u8; MIN_COPY_LEN] = data[..MIN_COPY_LEN].try_into().unwrap();
        index
            .get(&prefix)
            .into_iter()
            .flatten()
            .copied()
            .filter(|&off| src.get(off as usize..off as usize + data.len()) == Some(data))
            .take(MAX_SOURCES)
            .collect()
    }

    /// Bytes this recipe copies from the stock image.
    pub fn copied_bytes(&self) -> usize {
        self.units
            .iter()
            .filter(|u| matches!(u.source, UnitSource::Copy { .. }))
            .map(|u| u.len as usize)
            .sum()
    }

    /// Bytes this recipe writes literally.
    pub fn literal_bytes(&self) -> usize {
        (self.region_end - self.region_start) as usize - self.copied_bytes()
    }

    /// Build the MapSwitchBase image for `stock` (a stock image of the same
    /// ROM, extension region still all `0xC3`).
    pub fn generate(&self, stock: &[u8]) -> Result<GeneratedMapSwitchBase, CanaryError> {
        let region = self.region_start..self.region_end;
        check_range("region", &region, stock.len())?;
        check_range("source range", &(self.source_start..self.source_end), stock.len())?;
        let (rs, re) = (region.start as usize, region.end as usize);
        if stock[rs..re].iter().any(|&b| b != STOCK_FILL_BYTE) {
            return Err(CanaryError::Internal(format!(
                "extension region 0x{rs:X}..0x{re:X} is not stock (0x{STOCK_FILL_BYTE:02X} fill); \
                 generate from a stock image"
            )));
        }

        let mut image = stock.to_vec();
        let mut out = GeneratedMapSwitchBase {
            image: Vec::new(),
            copied_bytes: 0,
            literal_bytes: 0,
            ambiguous_units: Vec::new(),
        };
        let mut prev_end: Option<u32> = None;
        let mut pos = self.region_start;

        for unit in &self.units {
            if unit.start != pos {
                return Err(CanaryError::Internal(format!(
                    "recipe unit at 0x{:X} does not follow 0x{pos:X}",
                    unit.start
                )));
            }
            let (start, len) = (unit.start as usize, unit.len as usize);
            if start + len > re {
                return Err(CanaryError::Internal(format!(
                    "recipe unit at 0x{start:X} runs past the region end"
                )));
            }
            match &unit.source {
                UnitSource::Literal { bytes } => {
                    if bytes.len() != len {
                        return Err(CanaryError::Internal(format!(
                            "recipe literal at 0x{start:X} has {} bytes, expected {len}",
                            bytes.len()
                        )));
                    }
                    image[start..start + len].copy_from_slice(bytes);
                    out.literal_bytes += len;
                }
                UnitSource::Copy { sources } => {
                    let read = |s: u32| {
                        let s = s as usize;
                        (s >= self.source_start as usize && s + len <= self.source_end as usize)
                            .then(|| &stock[s..s + len])
                    };
                    if sources.is_empty() || sources.iter().any(|&s| read(s).is_none()) {
                        return Err(CanaryError::Internal(format!(
                            "recipe copy at 0x{start:X} has a source outside the source range"
                        )));
                    }
                    let first = read(sources[0]).unwrap();
                    let src = if sources.iter().all(|&s| read(s).unwrap() == first) {
                        sources[0]
                    } else {
                        out.ambiguous_units.push(unit.start);
                        let near = prev_end.unwrap_or(sources[0]);
                        *sources.iter().min_by_key(|&&s| s.abs_diff(near)).unwrap()
                    };
                    image[start..start + len].copy_from_slice(read(src).unwrap());
                    out.copied_bytes += len;
                    prev_end = Some(src + unit.len);
                }
            }
            pos += unit.len;
        }
        if pos != self.region_end {
            return Err(CanaryError::Internal(format!(
                "recipe covers 0x{:X}..0x{pos:X}, region ends at 0x{:X}",
                self.region_start, self.region_end
            )));
        }

        out.image = image;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REGION: Range<u32> = 0x100..0x140;
    const SOURCE: Range<u32> = 0x000..0x100;

    /// Stock: source tables at 0x10 and 0x40, region all 0xC3.
    fn stock() -> Vec<u8> {
        let mut s = vec![0u8; 0x180];
        s[0x10..0x18].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        s[0x40..0x44].copy_from_slice(&[9, 9, 8, 8]);
        s[0x100..0x140].fill(STOCK_FILL_BYTE);
        s
    }

    /// Template: copy of 0x10 at 0x100, copy of 0x40 at 0x110, a switch byte,
    /// rest left as fill.
    fn template(stock: &[u8]) -> Vec<u8> {
        let mut t = stock.to_vec();
        t[0x100..0x108].copy_from_slice(&stock[0x10..0x18]);
        t[0x110..0x114].copy_from_slice(&stock[0x40..0x44]);
        t[0x120] = 0x00;
        t
    }

    fn spans() -> Vec<(u32, u32)> {
        vec![(0x100, 0x108), (0x110, 0x114), (0x120, 0x121)]
    }

    #[test]
    fn learns_copies_and_literals() {
        let s = stock();
        let r = MapSwitchRecipe::learn("t", &s, &template(&s), REGION, SOURCE, &spans()).unwrap();
        assert_eq!(r.units.first().unwrap().start, REGION.start);
        let copy_at = |a: u32| {
            r.units.iter().find(|u| u.start == a).map(|u| u.source.clone()).unwrap()
        };
        assert_eq!(copy_at(0x100), UnitSource::Copy { sources: vec![0x10] });
        assert_eq!(copy_at(0x110), UnitSource::Copy { sources: vec![0x40] });
        assert_eq!(copy_at(0x120), UnitSource::Literal { bytes: vec![0x00] });
        assert_eq!(r.copied_bytes(), 12);
        assert_eq!(r.literal_bytes(), 0x40 - 12);
    }

    #[test]
    fn generate_reproduces_template_and_follows_new_stock() {
        let s = stock();
        let t = template(&s);
        let r = MapSwitchRecipe::learn("t", &s, &t, REGION, SOURCE, &spans()).unwrap();
        assert_eq!(r.generate(&s).unwrap().image, t);

        // A different (e.g. tuned) Map 1 table is what the slot copy gets.
        let mut tuned = s.clone();
        tuned[0x10..0x18].copy_from_slice(&[8, 7, 6, 5, 4, 3, 2, 1]);
        let g = r.generate(&tuned).unwrap();
        assert_eq!(g.image[0x100..0x108], [8, 7, 6, 5, 4, 3, 2, 1]);
        assert_eq!(g.image[0x120], 0x00);
        assert!(g.ambiguous_units.is_empty());
    }

    #[test]
    fn ambiguous_copy_prefers_source_near_previous_copy() {
        let mut s = stock();
        s[0x48..0x4C].copy_from_slice(&[9, 9, 8, 8]); // second match for unit 0x110
        let t = template(&s);
        let r = MapSwitchRecipe::learn("t", &s, &t, REGION, SOURCE, &spans()).unwrap();

        let mut target = s.clone();
        target[0x48] = 0x77; // candidates now disagree
        let g = r.generate(&target).unwrap();
        assert_eq!(g.ambiguous_units, vec![0x110]);
        // Previous copy ended at 0x18; 0x40 is nearer than 0x48.
        assert_eq!(g.image[0x110..0x114], target[0x40..0x44]);
    }

    #[test]
    fn rejects_bad_inputs() {
        let s = stock();
        let mut t = template(&s);
        t[0x05] = 0xEE; // change outside the region
        assert!(MapSwitchRecipe::learn("t", &s, &t, REGION, SOURCE, &spans()).is_err());

        let t = template(&s);
        let r = MapSwitchRecipe::learn("t", &s, &t, REGION, SOURCE, &spans()).unwrap();
        assert!(r.generate(&t).is_err(), "region already populated");
        assert!(r.generate(&s[..0x120]).is_err(), "image too short");
    }

    #[test]
    fn recipe_roundtrips_through_json() {
        let s = stock();
        let r = MapSwitchRecipe::learn("t", &s, &template(&s), REGION, SOURCE, &spans()).unwrap();
        let back: MapSwitchRecipe = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert_eq!(back, r);
    }
}
