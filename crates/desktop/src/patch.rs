//! Patch forms, kept apart from drawing so they can be tested headless.
//!
//! Every helper here returns command text. The window runs that text through
//! `Model`, exactly like a key press, so the patch window never writes to the
//! engine itself.

use std::path::Path;

/// Pan or Tilt, as the invert columns label them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Pan,
    Tilt,
}

impl Axis {
    pub fn label(self) -> &'static str {
        match self {
            Axis::Pan => "Pan",
            Axis::Tilt => "Tilt",
        }
    }
}

/// The four invert columns: axis, whether it is the encoder direction, the
/// column header and its tooltip.
pub const INVERTS: [(Axis, bool, &str, &str); 4] = [
    (
        Axis::Pan,
        false,
        "Pan DMX\nInvert",
        "Invert the Pan DMX byte",
    ),
    (
        Axis::Tilt,
        false,
        "Tilt DMX\nInvert",
        "Invert the Tilt DMX byte",
    ),
    (
        Axis::Pan,
        true,
        "Pan Enc\nInvert",
        "Reverse the Pan encoder",
    ),
    (
        Axis::Tilt,
        true,
        "Tilt Enc\nInvert",
        "Reverse the Tilt encoder",
    ),
];

/// Quote one argument for the command language. Only a quote needs escaping;
/// the lexer keeps backslashes so Windows paths survive.
pub fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\\\""))
}

/// The line that patches one fixture, including its name.
pub fn patch_command(
    fixture: u16,
    universe: u16,
    address: u16,
    type_key: &str,
    mode: &str,
    name: &str,
) -> String {
    let mut command = format!(
        "Patch Fixture {fixture} At {universe}.{address:03} Type {} Mode {}",
        quote(type_key),
        quote(mode)
    );
    if !name.trim().is_empty() {
        command.push_str(" Name ");
        command.push_str(&quote(name.trim()));
    }
    command
}

/// One checkbox's line.
pub fn invert_command(fixture: u16, axis: Axis, encoder: bool, on: bool) -> String {
    format!(
        "Fixture {fixture} Invert {} {} {}",
        axis.label(),
        if encoder { "Encoder" } else { "Dmx" },
        if on { "On" } else { "Off" }
    )
}

/// The import line for a fixture type file, or `None` for another extension.
pub fn import_command(path: &str) -> Option<String> {
    let extension = Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())?
        .to_ascii_lowercase();
    let command = match extension.as_str() {
        "gdtf" => "Import Gdtf",
        "olft" => "Import Type",
        _ => return None,
    };
    Some(format!("{command} {}", quote(path)))
}

/// `1.001`, the patch address as the console prints it.
pub fn format_address(universe: u16, address: u16) -> String {
    format!("{universe}.{address:03}")
}

/// `1.001`, `1.1` or a bare `1` (universe 1), within the 512-slot universe.
pub fn parse_address(text: &str) -> Option<(u16, u16)> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let (universe, address) = match text.split_once('.') {
        Some((universe, address)) => (universe.parse().ok()?, address.parse().ok()?),
        None => (1, text.parse().ok()?),
    };
    if universe == 0 || address == 0 || address > 512 {
        return None;
    }
    Some((universe, address))
}

/// The next unused fixture number.
pub fn first_free_fixture(numbers: &[u16]) -> u16 {
    numbers.iter().copied().max().unwrap_or(0).saturating_add(1)
}

/// The lowest address with room for `footprint` slots, given the used
/// `(address, footprint)` spans.
pub fn first_free_address(used: &[(u16, u16)]) -> u16 {
    let mut spans: Vec<(u16, u16)> = used
        .iter()
        .filter(|(address, footprint)| *address > 0 && *footprint > 0)
        .map(|(address, footprint)| {
            (
                *address,
                address.saturating_add(footprint.saturating_sub(1)),
            )
        })
        .collect();
    spans.sort_unstable();
    let mut cursor = 1u16;
    for (start, end) in spans {
        if start > cursor {
            break;
        }
        cursor = cursor.max(end.saturating_add(1));
    }
    cursor.min(512)
}

/// Does `footprint` slots at `address` touch any used span?
pub fn overlaps(used: &[(u16, u16)], address: u16, footprint: u16) -> bool {
    if address == 0 || footprint == 0 {
        return false;
    }
    let end = address.saturating_add(footprint - 1);
    used.iter().any(|(start, length)| {
        let other_end = start.saturating_add(length.saturating_sub(1));
        *start <= end && address <= other_end
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_patch_line_quotes_every_name() {
        assert_eq!(
            patch_command(341, 1, 495, "pixelPATT", "Mode 1 - Wash", "pixelPATT 1"),
            "Patch Fixture 341 At 1.495 Type \"pixelPATT\" Mode \"Mode 1 - Wash\" Name \"pixelPATT 1\""
        );
        assert_eq!(
            patch_command(1, 2, 1, "A\"B", "4ch", ""),
            "Patch Fixture 1 At 2.001 Type \"A\\\"B\" Mode \"4ch\""
        );
    }

    #[test]
    fn an_address_accepts_universe_one_or_a_full_pair() {
        assert_eq!(parse_address("1.001"), Some((1, 1)));
        assert_eq!(parse_address(" 2.495 "), Some((2, 495)));
        assert_eq!(parse_address("17"), Some((1, 17)));
        assert_eq!(parse_address("1"), Some((1, 1)));
        assert_eq!(parse_address("0.1"), None);
        assert_eq!(parse_address("1.0"), None);
        assert_eq!(parse_address("1.513"), None);
        assert_eq!(parse_address("nope"), None);
        assert_eq!(format_address(1, 495), "1.495");
    }

    #[test]
    fn free_numbers_and_addresses_skip_what_is_used() {
        assert_eq!(first_free_fixture(&[]), 1);
        assert_eq!(first_free_fixture(&[1, 2, 5]), 6);

        assert_eq!(first_free_address(&[]), 1);
        assert_eq!(first_free_address(&[(1, 4)]), 5);
        assert_eq!(first_free_address(&[(1, 4), (5, 4)]), 9);
        assert_eq!(first_free_address(&[(10, 2), (1, 2)]), 3);
        assert_eq!(first_free_address(&[(1, 2), (3, 2)]), 5);
    }

    #[test]
    fn overlaps_are_inclusive_and_ignore_empty_spans() {
        assert!(overlaps(&[(10, 4)], 13, 2));
        assert!(overlaps(&[(10, 4)], 1, 10));
        assert!(!overlaps(&[(10, 4)], 14, 2));
        assert!(!overlaps(&[(10, 4)], 1, 9));
        assert!(!overlaps(&[], 1, 4));
    }

    #[test]
    fn a_checkbox_writes_the_matching_line() {
        assert_eq!(
            invert_command(7, Axis::Tilt, false, true),
            "Fixture 7 Invert Tilt Dmx On"
        );
        assert_eq!(
            invert_command(7, Axis::Pan, true, false),
            "Fixture 7 Invert Pan Encoder Off"
        );
    }

    #[test]
    fn an_import_picks_the_loader_from_the_extension() {
        assert_eq!(
            import_command("C:\\rigs\\wash.gdtf"),
            Some("Import Gdtf \"C:\\rigs\\wash.gdtf\"".into())
        );
        assert_eq!(
            import_command("rig.OLFT"),
            Some("Import Type \"rig.OLFT\"".into())
        );
        assert_eq!(import_command("rig.csv"), None);
        assert_eq!(import_command("rig"), None);
    }
}
