//! Which firmware file fits an adapter, and remembering adapters across DFU mode.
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

/// What an adapter's firmware reported: ("Candlelight" | "Slcan", board display name, processor).
#[derive(Clone, Debug, PartialEq)]
pub struct Detected {
    pub kind: String,
    pub board: String,
    pub mcu: String,
}

impl Detected {
    pub fn describe(&self) -> String {
        format!("{} firmware, board {}, {}", self.kind, self.board, self.mcu)
    }
}

/// Lower-case letters and digits only.
fn squash(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect()
}

/// A board name as used in firmware file names, from either a file name or a firmware's
/// ADAPTER_NAME (where it differs from the build name, see Firmware/settings.h).
pub fn board_key(name: &str) -> String {
    let k = squash(name);
    match k.as_str() {
        "mksmakerbasev25" => "makerbasev25".into(),
        "bigtreetechu2cv2" => "bigtreetechu2c".into(),
        "oleksiicanbridge" => "oleksiicanbridge".into(),
        _ => k,
    }
}

/// "STM32G431xx" and "STM32G431" are the same processor.
fn mcu_key(name: &str) -> String {
    let k = squash(name);
    k.strip_suffix("xx").map(str::to_string).unwrap_or(k)
}

/// The firmware file is for this adapter's board and processor (any firmware type).
pub fn fits_board(d: &Detected, file_board: &str, file_mcu: &str) -> bool {
    !d.board.is_empty() && !file_board.is_empty() && board_key(&d.board) == board_key(file_board) && mcu_key(&d.mcu) == mcu_key(file_mcu)
}

/// The firmware file is the same type the adapter runs now, for its board and processor.
pub fn matches(d: &Detected, file_kind: &str, file_board: &str, file_mcu: &str) -> bool {
    fits_board(d, file_board, file_mcu) && squash(file_kind).starts_with(&squash(&d.kind))
}

/// The part of a USB serial number that is the same in firmware and DFU mode (see module docs).
pub fn adapter_key(serial: &str) -> Option<String> {
    let s = serial.trim();
    (s.len() >= 12 && s[..12].chars().all(|c| c.is_ascii_hexdigit())).then(|| s[..12].to_ascii_uppercase())
}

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

    fn det(kind: &str, board: &str, mcu: &str) -> Detected {
        Detected { kind: kind.into(), board: board.into(), mcu: mcu.into() }
    }

    #[test]
    fn display_names_match_file_names() {
        // ADAPTER_NAME from Firmware/settings.h -> TARGET_BOARD in the file name
        for (name, file) in [
            ("WeAct Studio v2", "WeActStudioV2"),
            ("WeAct Studio v1", "WeActStudioV1"),
            ("Openlight Labs", "OpenlightLabs"),
            ("MKS Makerbase V2.5", "MakerbaseV25"),
            ("Oleksii Solo", "OleksiiSolo"),
            ("Oleksii Dual", "OleksiiDual"),
            ("Bigtreetech U2C v2", "BigTreeTechU2C"),
            ("DSD Tech C32A", "DsdTechC32A"),
            ("Multiboard", "Multiboard"),
            ("Jhoinrch", "Jhoinrch"),
        ] {
            assert_eq!(board_key(name), board_key(file), "{name}");
        }
    }

    #[test]
    fn matching() {
        let d = det("Candlelight", "WeAct Studio v2", "STM32G431");
        assert!(matches(&d, "Candlelight2.5", "WeActStudioV2", "STM32G431"));
        assert!(!matches(&d, "Slcan2.5", "WeActStudioV2", "STM32G431"));
        assert!(fits_board(&d, "WeActStudioV2", "STM32G431"));
        assert!(!fits_board(&d, "WeActStudioV1", "STM32G0B1"));
        // Multiboard exists for two processors
        let m = det("Slcan", "Multiboard", "STM32G473xx");
        assert!(matches(&m, "Slcan2.5", "Multiboard", "STM32G473"));
        assert!(!matches(&m, "Slcan2.5", "Multiboard", "STM32G431"));
        // nothing known about the board: never a match
        assert!(!fits_board(&det("Candlelight", "", ""), "", ""));
    }

    #[test]
    fn serial_numbers() {
        // firmware (Candlelight adds the interface count) and bootloader give the same key
        assert_eq!(adapter_key("207A36B3514350042").as_deref(), Some("207A36B35143"));
        assert_eq!(adapter_key("207A36B351435004").as_deref(), Some("207A36B35143"));
        assert_eq!(adapter_key("207a36b35143").as_deref(), Some("207A36B35143"));
        assert_eq!(adapter_key("12345"), None);
        assert_eq!(adapter_key("canable gs_usb"), None);
    }

    #[test]
    fn remembers_on_disk() {
        let path = std::env::temp_dir().join(format!("can-bench-known-{}.txt", std::process::id()));
        let d = det("Candlelight", "WeAct Studio v2", "STM32G431");
        Known::load(&path).remember("207A36B35143", &d);
        assert_eq!(Known::load(&path).get("207A36B35143"), Some(&d));
        let _ = std::fs::remove_file(&path);
    }
}
