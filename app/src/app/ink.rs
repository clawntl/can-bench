//! The colours a device profile may name, and those of plotted lines. Named ones follow the theme;
//! `#rrggbb` is exactly what the profile says.

use eframe::egui::Color32;
use tidy_ui::Theme;

pub fn parse_color(t: &Theme, s: &str) -> Option<Color32> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix('#') {
        let v = u32::from_str_radix(h, 16).ok()?;
        return match h.len() {
            6 => Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)),
            3 => Some(Color32::from_rgb(((v >> 8) & 0xF) as u8 * 17, ((v >> 4) & 0xF) as u8 * 17, (v & 0xF) as u8 * 17)),
            _ => None,
        };
    }
    Some(match s.to_ascii_lowercase().as_str() {
        "green" => t.good,
        "red" => t.error,
        "orange" => t.warning.lerp_to_gamma(t.error, 0.25),
        "yellow" => t.warning.lerp_to_gamma(t.good, 0.25),
        "blue" => t.accent,
        "purple" => t.accent.lerp_to_gamma(t.error, 0.5),
        "gray" | "grey" => t.dim,
        _ => return None,
    })
}

/// The colour of the `i`th line without one of its own.
pub fn auto_color(t: &Theme, i: usize) -> Color32 {
    let names = ["blue", "orange", "green", "purple", "red", "gray"];
    parse_color(t, names[i % names.len()]).unwrap_or(t.text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_codes() {
        let t = &Theme::DARK;
        assert_eq!(parse_color(t, " #0f8 "), Some(Color32::from_rgb(0, 255, 136)));
        assert_eq!(parse_color(t, "#102030"), Some(Color32::from_rgb(16, 32, 48)));
        assert_eq!(parse_color(t, "Green"), Some(t.good));
        assert_eq!(parse_color(t, "#12345"), None);
        assert_eq!(parse_color(t, "mauve"), None);
        // six lines that can be told apart
        for i in 0..6 {
            for j in 0..i {
                assert_ne!(auto_color(t, i), auto_color(t, j));
            }
        }
    }
}
