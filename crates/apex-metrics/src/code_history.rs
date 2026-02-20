//! Persistent DTC code history.
//!
//! Tracks when each DTC was first seen, last seen, and how many times it
//! has appeared across diagnostic sessions. Serializes to/from JSON for
//! persistent storage.

use serde::{Deserialize, Serialize};

/// A single DTC history record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DtcHistoryEntry {
    /// DTC code string (e.g. "2A7C", "30FF").
    pub dtc_code: String,
    /// Human-readable description of the fault.
    pub description: String,
    /// ISO 8601 timestamp when this DTC was first recorded.
    pub first_seen: String,
    /// ISO 8601 timestamp of the most recent occurrence.
    pub last_seen: String,
    /// Total number of times this DTC has been observed.
    pub occurrence_count: u32,
    /// Raw DTC status byte from the last observation.
    pub status: u8,
}

/// Accumulates DTC observations across sessions.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CodeHistory {
    /// All recorded DTC history entries.
    pub entries: Vec<DtcHistoryEntry>,
}

impl CodeHistory {
    /// Record a batch of DTCs observed at a given timestamp.
    ///
    /// Each tuple is `(dtc_code, description, status)`. Existing entries are
    /// updated (last_seen, occurrence_count, status); new codes are inserted.
    pub fn record_dtcs(&mut self, dtcs: &[(String, String, u8)], timestamp: &str) {
        for (code, desc, status) in dtcs {
            if let Some(entry) = self.entries.iter_mut().find(|e| e.dtc_code == *code) {
                entry.last_seen = timestamp.to_string();
                entry.occurrence_count = entry.occurrence_count.saturating_add(1);
                entry.status = *status;
                if entry.description.is_empty() && !desc.is_empty() {
                    entry.description = desc.clone();
                }
            } else {
                self.entries.push(DtcHistoryEntry {
                    dtc_code: code.clone(),
                    description: desc.clone(),
                    first_seen: timestamp.to_string(),
                    last_seen: timestamp.to_string(),
                    occurrence_count: 1,
                    status: *status,
                });
            }
        }
    }

    /// Returns entries sorted by `last_seen` descending (most recent first).
    pub fn recent_first(&self) -> Vec<&DtcHistoryEntry> {
        let mut sorted: Vec<&DtcHistoryEntry> = self.entries.iter().collect();
        sorted.sort_by(|a, b| b.last_seen.cmp(&a.last_seen));
        sorted
    }

    /// Returns entries whose `dtc_code` contains the given substring.
    pub fn search(&self, pattern: &str) -> Vec<&DtcHistoryEntry> {
        self.entries
            .iter()
            .filter(|e| e.dtc_code.contains(pattern))
            .collect()
    }

    /// Serialize the entire history to JSON.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    /// Deserialize history from JSON.
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_new_dtcs() {
        let mut history = CodeHistory::default();
        history.record_dtcs(
            &[
                ("2A7C".into(), "Boost pressure too high".into(), 0x0C),
                ("30FF".into(), "Misfire cylinder 1".into(), 0x08),
            ],
            "2026-02-19T10:00:00Z",
        );
        assert_eq!(history.entries.len(), 2);
        assert_eq!(history.entries[0].dtc_code, "2A7C");
        assert_eq!(history.entries[0].occurrence_count, 1);
        assert_eq!(history.entries[1].dtc_code, "30FF");
    }

    #[test]
    fn record_upserts_existing() {
        let mut history = CodeHistory::default();
        history.record_dtcs(
            &[("2A7C".into(), "Boost pressure too high".into(), 0x0C)],
            "2026-02-19T10:00:00Z",
        );
        history.record_dtcs(
            &[("2A7C".into(), "Boost pressure too high".into(), 0x04)],
            "2026-02-19T12:00:00Z",
        );
        assert_eq!(history.entries.len(), 1);
        assert_eq!(history.entries[0].occurrence_count, 2);
        assert_eq!(history.entries[0].first_seen, "2026-02-19T10:00:00Z");
        assert_eq!(history.entries[0].last_seen, "2026-02-19T12:00:00Z");
        assert_eq!(history.entries[0].status, 0x04);
    }

    #[test]
    fn recent_first_ordering() {
        let mut history = CodeHistory::default();
        history.record_dtcs(
            &[("AAAA".into(), "First".into(), 0x01)],
            "2026-01-01T00:00:00Z",
        );
        history.record_dtcs(
            &[("BBBB".into(), "Second".into(), 0x02)],
            "2026-03-01T00:00:00Z",
        );
        history.record_dtcs(
            &[("CCCC".into(), "Third".into(), 0x03)],
            "2026-02-01T00:00:00Z",
        );

        let sorted = history.recent_first();
        assert_eq!(sorted[0].dtc_code, "BBBB");
        assert_eq!(sorted[1].dtc_code, "CCCC");
        assert_eq!(sorted[2].dtc_code, "AAAA");
    }

    #[test]
    fn search_by_code_substring() {
        let mut history = CodeHistory::default();
        history.record_dtcs(
            &[
                ("2A7C".into(), "Boost".into(), 0x0C),
                ("2A80".into(), "Lambda".into(), 0x08),
                ("30FF".into(), "Misfire".into(), 0x04),
            ],
            "2026-02-19T10:00:00Z",
        );

        let results = history.search("2A");
        assert_eq!(results.len(), 2);

        let results = history.search("30");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].dtc_code, "30FF");

        let results = history.search("ZZ");
        assert!(results.is_empty());
    }

    #[test]
    fn json_roundtrip() {
        let mut history = CodeHistory::default();
        history.record_dtcs(
            &[
                ("2A7C".into(), "Boost pressure".into(), 0x0C),
                ("30FF".into(), "Misfire".into(), 0x08),
            ],
            "2026-02-19T10:00:00Z",
        );

        let json = history.to_json().expect("serialize");
        let decoded = CodeHistory::from_json(&json).expect("deserialize");
        assert_eq!(decoded.entries.len(), 2);
        assert_eq!(decoded.entries[0].dtc_code, "2A7C");
        assert_eq!(decoded.entries[1].occurrence_count, 1);
    }

    #[test]
    fn empty_history_json_roundtrip() {
        let history = CodeHistory::default();
        let json = history.to_json().expect("serialize");
        let decoded = CodeHistory::from_json(&json).expect("deserialize");
        assert!(decoded.entries.is_empty());
    }
}
