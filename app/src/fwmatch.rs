//! Remembering adapters across DFU mode. Matching firmware files to adapters is in the
//! `canable25` crate (`canable25::fwmatch`, re-exported here).
//!
//! A CANable 2.5 firmware reports its type (Candlelight / Slcan), its board's display name
//! ("WeAct Studio v2", from settings.h ADAPTER_NAME) and its processor ("STM32G431"). Firmware
//! files are named after the build name instead ("Candlelight2.5 - WeActStudioV2 - STM32G431.dfu"),
//! so names are compared without spaces, punctuation and case, plus a few aliases.
//!
//! In DFU mode the adapter is the STM32 ROM bootloader, which cannot tell its board. Both the
//! firmware and the bootloader derive their USB serial number from the processor's unique ID:
//! the firmware as hex(UID0+UID2) + hex(UID1) (+ interface count), the bootloader as the first
//! 12 of those hex digits. So the first 12 characters identify the adapter in both modes, and
//! what was detected before switching to DFU mode is remembered under them (also on disk).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub use canable25::fwmatch::*;

/// Adapters seen before, by [`adapter_key`]; saved as lines "KEY|kind|board|mcu".
pub struct Known {
    path: PathBuf,
    map: BTreeMap<String, Detected>,
}

impl Known {
    pub fn load(path: &Path) -> Self {
        let mut map = BTreeMap::new();
        for line in std::fs::read_to_string(path).unwrap_or_default().lines() {
            let p: Vec<&str> = line.split('|').collect();
            if let [key, kind, board, mcu] = p[..] {
                map.insert(key.to_string(), Detected { kind: kind.into(), board: board.into(), mcu: mcu.into() });
            }
        }
        Known { path: path.to_path_buf(), map }
    }

    pub fn get(&self, key: &str) -> Option<&Detected> {
        self.map.get(key)
    }

    /// Remembers an adapter and saves the list (errors are ignored: it is only a convenience).
    pub fn remember(&mut self, key: &str, d: &Detected) {
        if self.map.get(key) == Some(d) {
            return;
        }
        self.map.insert(key.to_string(), d.clone());
        let text: String = self.map.iter().map(|(k, d)| format!("{k}|{}|{}|{}\n", d.kind, d.board, d.mcu)).collect();
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&self.path, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_on_disk() {
        let path = std::env::temp_dir().join(format!("can-bench-known-{}.txt", std::process::id()));
        let d = Detected { kind: "Candlelight".into(), board: "WeAct Studio v2".into(), mcu: "STM32G431".into() };
        Known::load(&path).remember("207A36B35143", &d);
        assert_eq!(Known::load(&path).get("207A36B35143"), Some(&d));
        let _ = std::fs::remove_file(&path);
    }
}
