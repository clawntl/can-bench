//! Photos of the adapters each firmware file is made for, shown on the Firmware Update page so the
//! right file is easy to recognise. Backgrounds removed; built into the program (about 1.4 MB).

use crate::fwmatch::board_key;

pub struct Photo {
    /// unique id, also the texture name
    pub id: &'static str,
    /// the adapter shown, as sold
    pub caption: &'static str,
    pub png: &'static [u8],
}

macro_rules! photo {
    ($id:literal, $caption:literal) => {
        Photo { id: $id, caption: $caption, png: include_bytes!(concat!("../assets/adapters/", $id, ".png")) }
    };
}

const WEACT_V2: &[Photo] = &[photo!("weactstudiov2", "WeAct Studio USB2CANFD v2")];
const WEACT_V1: &[Photo] = &[photo!("weactstudiov1", "WeAct Studio USB2CANFD v1")];
const MULTIBOARD: &[Photo] = &[
    photo!("mks-makerbase", "MKS Makerbase CANable"),
    photo!("board-mks-makerbase", "MKS Makerbase (board)"),
    photo!("dsd-tech-31a", "DSD Tech SH-C31A / C31B"),
    photo!("dsd-tech-31g", "DSD Tech SH-C31G"),
    photo!("walfront", "Walfront"),
];
const JHOINRCH: &[Photo] = &[photo!("jhoinrch-rh02-plus", "Jhoinrch RH02 Plus"), photo!("jhoinrch-rh02-elite", "Jhoinrch RH02 Elite")];
const OPENLIGHT: &[Photo] = &[photo!("openlightlabs", "Openlight Labs CANable 2.0")];
const OLEKSII_SOLO: &[Photo] = &[photo!("oleksii-solo", "Oleksii CAN-Module Solo")];
const OLEKSII_DUAL: &[Photo] = &[photo!("oleksii-dual", "Oleksii CAN-Module Dual")];
const OLEKSII_BRIDGE: &[Photo] = &[photo!("oleksii-canbridge", "Oleksii CAN Bridge")];
const U2C: &[Photo] = &[photo!("bigtreetech-u2c", "BigTreeTech U2C v2")];
const MAKERBASE_V25: &[Photo] = &[Photo { id: "unknown-makerbasev25", caption: "MKS Makerbase V2.5 (no photo yet)", png: UNKNOWN_PNG }];
const DSD_C32A: &[Photo] = &[Photo { id: "unknown-dsdtechc32a", caption: "DSD Tech SH-C32A (no photo yet)", png: UNKNOWN_PNG }];
const UNKNOWN_PNG: &[u8] = include_bytes!("../assets/adapters/unknown.png");
/// Shown for boards without a photo and for unknown boards.
pub const UNKNOWN: Photo = Photo { id: "unknown", caption: "Unknown adapter", png: UNKNOWN_PNG };

/// Photos of the adapters a board's firmware is made for, by the board name in a firmware file
/// (`WeActStudioV2`) or as the firmware reports it (`WeAct Studio v2`). Empty for unknown boards.
pub fn for_board(board: &str) -> &'static [Photo] {
    match board_key(board).as_str() {
        "weactstudiov2" => WEACT_V2,
        "weactstudiov1" => WEACT_V1,
        "multiboard" => MULTIBOARD,
        "jhoinrch" => JHOINRCH,
        "openlightlabs" => OPENLIGHT,
        "oleksiisolo" => OLEKSII_SOLO,
        "oleksiidual" => OLEKSII_DUAL,
        "oleksiicanbridge" => OLEKSII_BRIDGE,
        "bigtreetechu2c" => U2C,
        "makerbasev25" => MAKERBASE_V25,
        "dsdtechc32a" => DSD_C32A,
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_board_has_a_picture_and_they_decode() {
        for b in [
            "WeActStudioV2", "WeActStudioV1", "Multiboard", "Jhoinrch", "OpenlightLabs", "OleksiiSolo", "OleksiiDual",
            "Oleksii CAN Bridge", "BigTreeTechU2C", "MakerbaseV25", "DsdTechC32A", "WeAct Studio v2", "MKS Makerbase V2.5",
        ] {
            let p = for_board(b);
            assert!(!p.is_empty(), "{b}");
            for ph in p {
                let img = image::load_from_memory(ph.png).unwrap();
                assert!(img.width() > 100 && img.height() > 50, "{}", ph.id);
            }
        }
        assert!(for_board("something else").is_empty());
        image::load_from_memory(UNKNOWN.png).unwrap();
    }
}
