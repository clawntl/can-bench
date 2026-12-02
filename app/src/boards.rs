//! What each CANable 2.5 board can do, so the window only offers what the adapter supports.
//!
//! Mirrors `Firmware/settings.h` in the firmware repository (clawntl/CANable-2.5-firmware-Slcan-and-Candlelight):
//! `MAX_CAN_BAUDRATE`, `ALLOW_DISABLE_BOOT0`, `CHANNEL_COUNT`, the termination switch, and whether the
//! transceiver does CAN FD. Keep the two in step when a board is added or changed.
//!
//! The board is known without opening the adapter: the firmware's USB product string is
//! "Candlelight 2.5 - <ADAPTER_NAME>" or "Slcan 2.5 - <ADAPTER_NAME>". Adapters with another firmware
//! (classic CANable firmwares, vendor firmwares) are unknown, and then everything is offered.

use crate::fwmatch::board_key;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoardCaps {
    /// 120 Ω termination can be switched by software (no current board).
    pub termination: bool,
    /// The transceiver does CAN FD.
    pub can_fd: bool,
    /// Highest bitrate the transceiver allows (data phase), bit/s.
    pub max_bitrate: u32,
    /// The board falls into DFU mode by itself unless BOOT0 is disabled, and the firmware allows it.
    pub boot0_fix: bool,
    pub channels: u8,
}

const fn caps(can_fd: bool, max_mbit: u32, boot0_fix: bool, channels: u8) -> BoardCaps {
    BoardCaps { termination: false, can_fd, max_bitrate: max_mbit * 1_000_000, boot0_fix, channels }
}

/// Capabilities of a board, by its name in a firmware file (`WeActStudioV2`) or as the firmware
/// reports it (`WeAct Studio v2`).
pub fn caps_of(board: &str) -> Option<BoardCaps> {
    Some(match board_key(board).as_str() {
        "multiboard" => caps(true, 10, true, 1),
        "jhoinrch" => caps(true, 10, true, 1),
        "openlightlabs" => caps(true, 5, true, 1),
        "makerbasev25" => caps(true, 10, false, 1),
        "oleksiisolo" => caps(true, 5, true, 1),
        "oleksiidual" => caps(true, 5, true, 2),
        "oleksiicanbridge" => caps(true, 5, true, 3),
        "weactstudiov1" => caps(true, 5, false, 1),
        "weactstudiov2" => caps(true, 5, false, 1),
        "bigtreetechu2c" => caps(false, 1, false, 1),
        "dsdtechc32a" => caps(true, 5, false, 1),
        _ => return None,
    })
}

/// ("Candlelight" | "Slcan", board name) from a CANable 2.5 USB product string.
pub fn from_product(product: &str) -> Option<(&'static str, String)> {
    let p = product.trim();
    for (prefix, kind) in [("Candlelight 2.5 - ", "Candlelight"), ("Slcan 2.5 - ", "Slcan")] {
        if let Some(board) = p.strip_prefix(prefix) {
            let board = board.trim();
            if !board.is_empty() {
                return Some((kind, board.to_string()));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_firmware_board_is_known() {
        // board names of the release files and the names the firmware reports (ADAPTER_NAME)
        for b in [
            "Multiboard", "Jhoinrch", "OpenlightLabs", "Openlight Labs", "MakerbaseV25", "MKS Makerbase V2.5",
            "OleksiiSolo", "Oleksii Solo", "OleksiiDual", "Oleksii Dual", "WeActStudioV1", "WeAct Studio v1",
            "WeActStudioV2", "WeAct Studio v2", "BigTreeTechU2C", "Bigtreetech U2C v2", "DsdTechC32A", "DSD Tech C32A",
        ] {
            assert!(caps_of(b).is_some(), "{b}");
        }
        assert!(caps_of("canable gs_usb").is_none());
    }

    #[test]
    fn limits() {
        let u2c = caps_of("Bigtreetech U2C v2").unwrap();
        assert!(!u2c.can_fd && u2c.max_bitrate == 1_000_000);
        assert_eq!(caps_of("WeAct Studio v2").unwrap().max_bitrate, 5_000_000);
        assert!(!caps_of("WeAct Studio v2").unwrap().boot0_fix);
        assert!(caps_of("Multiboard").unwrap().boot0_fix);
        assert_eq!(caps_of("Oleksii Dual").unwrap().channels, 2);
        assert!(caps_of("Multiboard").map(|c| !c.termination).unwrap());
    }

    #[test]
    fn product_strings() {
        assert_eq!(from_product("Candlelight 2.5 - WeAct Studio v2"), Some(("Candlelight", "WeAct Studio v2".to_string())));
        assert_eq!(from_product("Slcan 2.5 - Multiboard"), Some(("Slcan", "Multiboard".to_string())));
        assert_eq!(from_product("CANable2 b158aa7 github.com/normaldotcom/canable2.git"), None);
    }
}
