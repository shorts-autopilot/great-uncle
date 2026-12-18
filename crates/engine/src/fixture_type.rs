//! Fixture types, DMX modes and the physical-to-DMX mapping.
//!
//! A fixture type is a reduced GDTF device description: attributes, modes, the
//! channels of each mode and the channel functions that map a physical value to
//! a DMX range. A channel may carry a fine DMX slot for 16-bit precision, and
//! its functions double as named sets (`Gobo 2`, `Rotate CW`) that commands can
//! address. Programming is stored as a normalised physical level per attribute
//! and converted to DMX at render time, so a show stays meaningful if a fixture
//! type gains a more accurate curve later.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Attribute name used by `At`/`Full`/`Off` intensity commands.
pub const DIMMER: &str = "Dimmer";
/// Built-in gobo pattern IDs accepted by profiles and the 3D Viewer.
pub const GOBO_PATTERNS: &[&str] = &["breakup", "dots", "star", "ring", "slit"];

pub fn is_gobo_pattern(id: &str) -> bool {
    GOBO_PATTERNS
        .iter()
        .any(|known| known.eq_ignore_ascii_case(id.trim()))
}

/// Additive colour emitters (`ColorAdd_R`, `ColorAdd_G`, `ColorAdd_B`,
/// `ColorAdd_W`, ...) default to full so an unprogrammed fixture is white.
/// Subtractive CMY channels stay at zero because zero subtraction is white.
pub fn is_additive_colour(attribute: &str) -> bool {
    let lower = attribute.trim().to_ascii_lowercase();
    lower == "coloradd" || lower.starts_with("coloradd_")
}

/// Physical optics used by the 3D Viewer. Defaults keep older profiles usable.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Optics {
    /// Focus distance in metres at 0% Focus.
    pub focus_near_m: f64,
    /// Focus distance in metres at 100% Focus.
    pub focus_far_m: f64,
    /// Lens aperture radius in metres; controls how fast defocus softens edges.
    pub aperture_m: f64,
    /// Normalised focus used when a mode has a Focus channel with no scale.
    pub default_focus: f64,
}

impl Default for Optics {
    fn default() -> Self {
        Self {
            focus_near_m: 2.0,
            focus_far_m: 30.0,
            aperture_m: 0.08,
            default_focus: 0.5,
        }
    }
}

impl Optics {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Distances are mapped logarithmically, so mid Focus is a useful stage
    /// distance instead of the arithmetic middle of 2 m and 30 m.
    pub fn focus_distance(&self, focus: f64) -> f64 {
        let focus = focus.clamp(0.0, 1.0);
        self.focus_near_m * (self.focus_far_m / self.focus_near_m).powf(focus)
    }

    /// Check every optical limit a renderer or profile file may rely on.
    pub fn validate(&self) -> Result<(), String> {
        if !self.focus_near_m.is_finite()
            || self.focus_near_m <= 0.0
            || !self.focus_far_m.is_finite()
            || self.focus_far_m < self.focus_near_m
        {
            return Err(
                "optics focus distances must be finite and positive, with far >= near".into(),
            );
        }
        if !self.aperture_m.is_finite() || self.aperture_m <= 0.0 {
            return Err("optics.aperture_m must be finite and positive".into());
        }
        if !self.default_focus.is_finite() || !(0.0..=1.0).contains(&self.default_focus) {
            return Err("optics.default_focus must be 0..=1".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FixtureType {
    pub manufacturer: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub attributes: Vec<AttributeDef>,
    #[serde(default)]
    pub modes: Vec<Mode>,
    /// Profile-level home overrides. A patched fixture still stores its own
    /// overrides; this is the fallback before the channel default.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub home: BTreeMap<String, f64>,
    /// Lens optics for the 3D Viewer; defaults preserve old profiles.
    #[serde(default, skip_serializing_if = "Optics::is_default")]
    pub optics: Optics,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttributeDef {
    pub name: String,
    #[serde(default)]
    pub pretty: String,
    #[serde(default)]
    pub feature: String,
    #[serde(default)]
    pub unit: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mode {
    pub name: String,
    #[serde(default)]
    pub channels: Vec<Channel>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Channel {
    /// 1-based DMX offset inside the fixture: the coarse byte.
    pub offset: u16,
    /// The low byte of a 16-bit attribute, 1-based. Missing means 8-bit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fine_offset: Option<u16>,
    pub attribute: String,
    #[serde(default)]
    pub default_raw: u8,
    #[serde(default)]
    pub functions: Vec<ChannelFunction>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChannelFunction {
    pub name: String,
    pub dmx_from: u8,
    pub dmx_to: u8,
    pub physical_from: f64,
    pub physical_to: f64,
    /// Gobo pattern ID when this function is a gobo set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gobo: Option<String>,
}

/// Split a library key into its manufacturer and model parts. The first word
/// is the manufacturer; the rest is the model. A one-word key has no
/// manufacturer, so its key round-trips exactly.
pub fn split_key(key: &str) -> (String, String) {
    let key = key.trim();
    match key.split_once(char::is_whitespace) {
        Some((manufacturer, name)) => {
            let name = name.trim();
            if name.is_empty() {
                (String::new(), manufacturer.to_string())
            } else {
                (manufacturer.to_string(), name.to_string())
            }
        }
        None => (String::new(), key.to_string()),
    }
}

impl FixtureType {
    /// Unique library key: manufacturer and model, e.g. `OpenLight Demo Wash`.
    pub fn key(&self) -> String {
        format!("{} {}", self.manufacturer.trim(), self.name.trim())
            .trim()
            .to_string()
    }

    pub fn mode(&self, name: &str) -> Option<&Mode> {
        self.modes
            .iter()
            .find(|mode| mode.name.eq_ignore_ascii_case(name.trim()))
    }

    pub fn default_mode(&self) -> Option<&Mode> {
        self.modes.first()
    }

    pub fn attribute(&self, name: &str) -> Option<&AttributeDef> {
        self.attributes
            .iter()
            .find(|attribute| attribute.name.eq_ignore_ascii_case(name))
    }

    /// Display name for an attribute, falling back to the technical name.
    pub fn pretty_attribute(&self, name: &str) -> String {
        match self.attribute(name) {
            Some(attribute) if !attribute.pretty.is_empty() => attribute.pretty.clone(),
            _ => name.to_string(),
        }
    }

    /// Deterministic FNV-1a fingerprint of the canonical JSON form. Used only
    /// to recognise the exact legacy built-ins embedded in older shows.
    fn legacy_fingerprint(&self) -> u64 {
        let Ok(text) = serde_json::to_string(self) else {
            return 0;
        };
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for byte in text.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }

    /// Upgrade an untouched built-in Generic profile embedded in an older show.
    /// Edited profiles keep their data because the full legacy fingerprint no
    /// longer matches.
    pub fn upgrade_legacy_builtin(&mut self) -> bool {
        let key = self.key().to_ascii_lowercase();
        let expected = match key.as_str() {
            "generic rgb par" => 0x9ec3_574a_da02_3656,
            "generic rgbw par" => 0x258c_ae88_18f7_24b3,
            "generic moving wash" => 0x3470_e857_5b63_139a,
            "generic moving spot" => 0xed29_d61a_8e0b_47f4,
            _ => return false,
        };
        if self.legacy_fingerprint() != expected {
            return false;
        }
        match key.as_str() {
            "generic rgb par" => {
                self.default_additive_colours();
                true
            }
            "generic rgbw par" => {
                self.default_additive_colours();
                true
            }
            "generic moving wash" => {
                self.default_additive_colours();
                self.home.entry("Focus".to_string()).or_insert(0.5);
                self.optics = Optics {
                    focus_near_m: 1.5,
                    focus_far_m: 30.0,
                    aperture_m: 0.10,
                    default_focus: 0.5,
                };
                true
            }
            "generic moving spot" => {
                self.default_additive_colours();
                self.home.entry("Focus".to_string()).or_insert(0.5);
                self.optics = Optics {
                    focus_near_m: 2.0,
                    focus_far_m: 35.0,
                    aperture_m: 0.06,
                    default_focus: 0.5,
                };
                for mode in &mut self.modes {
                    for channel in &mut mode.channels {
                        if !channel.attribute.eq_ignore_ascii_case("Gobo") {
                            continue;
                        }
                        for function in &mut channel.functions {
                            if function.gobo.is_some() {
                                continue;
                            }
                            function.gobo = gobo_from_name(&function.name);
                        }
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// Full home and full DMX default for every additive colour emitter.
    fn default_additive_colours(&mut self) {
        for attribute in &self.attributes {
            if is_additive_colour(&attribute.name) {
                self.home.insert(attribute.name.clone(), 1.0);
            }
        }
        for mode in &mut self.modes {
            for channel in &mut mode.channels {
                if is_additive_colour(&channel.attribute) {
                    channel.default_raw = 255;
                }
            }
        }
    }
}

/// Deterministic fallback for old generic Gobo set names.
pub fn gobo_from_name(name: &str) -> Option<String> {
    let lower = name.trim().to_ascii_lowercase();
    if lower.is_empty() || lower == "open" || lower == "no gobo" {
        return None;
    }
    for pattern in GOBO_PATTERNS {
        if lower.contains(pattern) {
            return Some((*pattern).to_string());
        }
    }
    if let Some(number) = lower
        .strip_prefix("gobo")
        .and_then(|rest| rest.trim().parse::<usize>().ok())
    {
        if number >= 1 {
            return Some(GOBO_PATTERNS[(number - 1) % GOBO_PATTERNS.len()].to_string());
        }
    }
    None
}

impl Mode {
    /// Number of DMX channels the fixture occupies in this mode. A 16-bit
    /// channel's fine slot counts even when it sits past every coarse slot.
    pub fn footprint(&self) -> u16 {
        self.channels
            .iter()
            .map(|channel| channel.offset.max(channel.fine_offset.unwrap_or(0)))
            .max()
            .unwrap_or(0)
    }

    pub fn channel_for(&self, attribute: &str) -> Option<&Channel> {
        self.channels
            .iter()
            .find(|channel| channel.attribute.eq_ignore_ascii_case(attribute))
    }
}

impl Default for ChannelFunction {
    fn default() -> Self {
        Self {
            name: String::new(),
            dmx_from: 0,
            dmx_to: 255,
            physical_from: 0.0,
            physical_to: 1.0,
            gobo: None,
        }
    }
}

/// Which channel set a command names: a 1-based index in DMX order, or an
/// exact, case-insensitive name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetSelector<'a> {
    Index(usize),
    Name(&'a str),
}

impl Channel {
    /// The attribute's physical range across every function.
    pub fn physical_range(&self) -> Option<(f64, f64)> {
        let mut min = f64::INFINITY;
        let mut max = f64::NEG_INFINITY;
        for function in &self.functions {
            min = min.min(function.physical_from.min(function.physical_to));
            max = max.max(function.physical_from.max(function.physical_to));
        }
        (min.is_finite() && max.is_finite()).then_some((min, max))
    }

    /// Convert a raw DMX byte back into a normalised level (0..=1).
    ///
    /// The 8-bit form of [`Channel::level_from_raw16`]: the coarse byte is
    /// expanded by 257, so an 8-bit channel keeps the fractions it always had.
    pub fn level_from_raw(&self, raw: u8) -> f64 {
        self.level_from_raw16(u16::from(raw) * 257)
    }

    /// Convert a 16-bit DMX value back into a normalised level.
    ///
    /// The inverse of [`Channel::raw16_from_level`]: the function whose DMX
    /// band contains `raw` is chosen, its physical value is interpolated, and
    /// that is normalised across the attribute's whole physical range. A value
    /// in a gap between bands snaps to the nearest band end.
    pub fn level_from_raw16(&self, raw: u16) -> f64 {
        if self.functions.is_empty() {
            return f64::from(raw) / 65535.0;
        }
        let Some((physical_min, physical_max)) = self.physical_range() else {
            return 0.0;
        };
        let Some(physical) = self.physical_at_raw16(raw) else {
            return 0.0;
        };
        if physical_max > physical_min {
            ((physical - physical_min) / (physical_max - physical_min)).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// The physical value a 16-bit DMX value maps to, following the function
    /// whose band contains it and that function's direction. A value in a gap
    /// snaps to the nearest band end. `None` when the channel has no functions,
    /// so it has no physical scale.
    pub fn physical_at_raw16(&self, raw: u16) -> Option<f64> {
        let (physical_min, _) = self.physical_range()?;
        // The band is named by the coarse byte, so every low byte under that
        // byte stays inside the same set.
        let coarse = (raw >> 8) as u8;

        Some(
            match self.functions.iter().find(|function| {
                let low = function.dmx_from.min(function.dmx_to);
                let high = function.dmx_from.max(function.dmx_to);
                coarse >= low && coarse <= high
            }) {
                Some(function) => {
                    let low = f64::from(function.dmx_from.min(function.dmx_to)) * 257.0;
                    let high = f64::from(function.dmx_from.max(function.dmx_to)) * 257.0;
                    let span = high - low;
                    let fraction = if span == 0.0 {
                        0.0
                    } else {
                        (f64::from(raw) - low) / span
                    };
                    function.physical_from
                        + (function.physical_to - function.physical_from) * fraction.clamp(0.0, 1.0)
                }
                None => {
                    let mut best = (f64::INFINITY, physical_min);
                    for function in &self.functions {
                        for (end, physical) in [
                            (function.dmx_from, function.physical_from),
                            (function.dmx_to, function.physical_to),
                        ] {
                            let distance = (f64::from(raw) - f64::from(end) * 257.0).abs();
                            if distance < best.0 {
                                best = (distance, physical);
                            }
                        }
                    }
                    best.1
                }
            },
        )
    }

    /// The physical value a rendered level maps to, following the function the
    /// level selects and that function's direction. The value is not rounded
    /// through a DMX byte, so the middle of a -270..270 pan reads 0°, and a
    /// descending 45°..10° zoom reads 45° at its low end. `None` when the
    /// channel has no functions.
    pub fn physical_at_level(&self, level: f64) -> Option<f64> {
        let (function, fraction) = self.function_at_level(level)?;
        Some(function.physical_from + (function.physical_to - function.physical_from) * fraction)
    }

    /// The function a level selects and how far through it, from 0 at
    /// `physical_from` to 1 at `physical_to`. A value exactly on a band
    /// boundary belongs to the band that starts there; a gap snaps to the
    /// nearest physical end. `None` when the channel has no functions.
    fn function_at_level(&self, level: f64) -> Option<(&ChannelFunction, f64)> {
        let (physical_min, physical_max) = self.physical_range()?;
        let level = if level.is_finite() {
            level.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let target = if physical_max > physical_min {
            physical_min + level * (physical_max - physical_min)
        } else {
            physical_min
        };

        // A value exactly on the boundary between two bands belongs to the band
        // that starts there, so a 0..50 / 50..100 split maps 50% into the upper
        // one instead of pinning it to the top of the lower one.
        for function in &self.functions {
            let low = function.physical_from.min(function.physical_to);
            let high = function.physical_from.max(function.physical_to);
            if high > low && (low - target).abs() < 1e-9 {
                return Some((function, 0.0));
            }
        }
        for function in &self.functions {
            let low = function.physical_from.min(function.physical_to);
            let high = function.physical_from.max(function.physical_to);
            if target >= low && target <= high {
                let fraction = if high > low {
                    (target - low) / (high - low)
                } else {
                    0.0
                };
                return Some((function, fraction.clamp(0.0, 1.0)));
            }
        }

        // The value falls into a gap between functions: snap to the nearest end.
        let mut best: (f64, Option<(&ChannelFunction, f64)>) = (f64::INFINITY, None);
        for function in &self.functions {
            for (end, fraction) in [(function.physical_from, 0.0), (function.physical_to, 1.0)] {
                let distance = (end - target).abs();
                if distance < best.0 {
                    best = (distance, Some((function, fraction)));
                }
            }
        }
        best.1
    }

    /// Convert a normalised level into this channel's 16-bit DMX value.
    ///
    /// The level selects a physical value across the whole attribute range and
    /// the containing function interpolates it to DMX. An 8-bit profile keeps
    /// its byte rounding and expands the byte by 257; a channel with a fine
    /// offset uses the whole 0..=65535 grid, so 50% splits `0x7F 0xFF`.
    pub fn raw16_from_level(&self, level: f64) -> u16 {
        let level = if level.is_finite() {
            level.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let sixteen_bit = self.fine_offset.is_some();

        if self.functions.is_empty() {
            return if sixteen_bit {
                (level * 65535.0).floor() as u16
            } else {
                (level * 255.0).round() as u16 * 257
            };
        }
        let Some((function, fraction)) = self.function_at_level(level) else {
            return 0;
        };
        if sixteen_bit {
            interpolate16(function.dmx_from, function.dmx_to, fraction)
        } else {
            u16::from(interpolate(function.dmx_from, function.dmx_to, fraction)) * 257
        }
    }

    /// The raw coarse byte for this channel.
    pub fn raw_from_level(&self, level: f64) -> u8 {
        (self.raw16_from_level(level) >> 8) as u8
    }

    /// Whether the channel is a list of named sets rather than one continuous
    /// band: two or more functions, all with a name.
    pub fn is_discrete(&self) -> bool {
        self.functions.len() >= 2 && !self.functions.iter().any(|f| f.name.trim().is_empty())
    }

    /// The named set a rendered level falls in, for a channel that is a list
    /// of discrete sets rather than one continuous band.
    ///
    /// A dimmer or a pan has a single function, so there is no set to name; a
    /// continuous band split across functions is treated the same way. Only a
    /// channel of two or more named functions reads as a set.
    pub fn discrete_set_at(&self, level: f64) -> Option<&ChannelFunction> {
        if !self.is_discrete() {
            return None;
        }
        // Match the coarse byte the renderer actually sends, so the sheet and
        // the stage agree even when the value sits at a band boundary.
        let coarse = (self.raw16_from_level(level) >> 8) as u8;
        self.functions.iter().find(|function| {
            coarse >= function.dmx_from.min(function.dmx_to)
                && coarse <= function.dmx_from.max(function.dmx_to)
        })
    }

    /// Every set in DMX order, with its 1-based index.
    pub fn sets(&self) -> impl Iterator<Item = (usize, &ChannelFunction)> {
        self.functions
            .iter()
            .enumerate()
            .map(|(index, function)| (index + 1, function))
    }

    /// The set a selector names, if it exists.
    pub fn set_for(&self, selector: SetSelector<'_>) -> Option<(usize, &ChannelFunction)> {
        match selector {
            SetSelector::Index(index) => self.sets().find(|(number, _)| *number == index),
            SetSelector::Name(name) => self
                .sets()
                .find(|(_, function)| function.name.eq_ignore_ascii_case(name.trim())),
        }
    }

    /// The normalised midpoint of a set's physical range.
    ///
    /// Storing the midpoint makes a set an ordinary level, so it fades, stores
    /// and prints like any other value; the listing shows the DMX byte it
    /// actually lands on.
    pub fn level_for_set(&self, selector: SetSelector<'_>) -> Option<f64> {
        let (_, function) = self.set_for(selector)?;
        let (min, max) = self.physical_range()?;
        let midpoint = (function.physical_from + function.physical_to) / 2.0;
        Some(if max > min {
            ((midpoint - min) / (max - min)).clamp(0.0, 1.0)
        } else {
            0.0
        })
    }
}

fn interpolate(from: u8, to: u8, fraction: f64) -> u8 {
    let raw = f64::from(from) + fraction.clamp(0.0, 1.0) * (f64::from(to) - f64::from(from));
    raw.round().clamp(0.0, 255.0) as u8
}

/// 16-bit interpolation across a band's coarse endpoints, mapped through 257.
fn interpolate16(from: u8, to: u8, fraction: f64) -> u16 {
    let low = f64::from(from) * 257.0;
    let high = f64::from(to) * 257.0;
    let raw = low + fraction.clamp(0.0, 1.0) * (high - low);
    raw.floor().clamp(0.0, 65535.0) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dimmer_channel(functions: Vec<ChannelFunction>) -> Channel {
        Channel {
            offset: 1,
            fine_offset: None,
            attribute: DIMMER.into(),
            default_raw: 0,
            functions,
        }
    }

    fn function(from: f64, to: f64, dmx_from: u8, dmx_to: u8) -> ChannelFunction {
        ChannelFunction {
            name: "fn".into(),
            dmx_from,
            dmx_to,
            physical_from: from,
            physical_to: to,
            gobo: None,
        }
    }

    fn named_function(name: &str, from: f64, to: f64, dmx_from: u8, dmx_to: u8) -> ChannelFunction {
        ChannelFunction {
            name: name.into(),
            ..function(from, to, dmx_from, dmx_to)
        }
    }

    fn pan_channel() -> Channel {
        Channel {
            fine_offset: Some(2),
            attribute: "Pan".into(),
            ..dimmer_channel(Vec::new())
        }
    }

    #[test]
    fn linear_dimmer_maps_percent_to_dmx() {
        let channel = dimmer_channel(vec![function(0.0, 100.0, 0, 255)]);
        assert_eq!(channel.raw_from_level(0.0), 0);
        assert_eq!(channel.raw_from_level(0.5), 128);
        assert_eq!(channel.raw_from_level(1.0), 255);
        assert_eq!(channel.raw_from_level(2.0), 255, "clamped");
        assert_eq!(channel.raw_from_level(-1.0), 0, "clamped");
    }

    #[test]
    fn channel_without_functions_is_linear() {
        let channel = dimmer_channel(vec![]);
        assert_eq!(channel.raw_from_level(0.5), 128);
        assert_eq!(channel.raw_from_level(f64::NAN), 0);
    }

    #[test]
    fn level_from_raw_inverts_a_linear_channel() {
        let channel = dimmer_channel(vec![function(0.0, 100.0, 0, 255)]);
        assert_eq!(channel.level_from_raw(0), 0.0);
        assert!((channel.level_from_raw(128) - 128.0 / 255.0).abs() < 1e-9);
        assert_eq!(channel.level_from_raw(255), 1.0);

        for raw in [0u8, 1, 77, 128, 200, 255] {
            let level = channel.level_from_raw(raw);
            assert_eq!(channel.raw_from_level(level), raw, "raw {raw} round-trips");
        }
    }

    #[test]
    fn level_from_raw_picks_the_band_that_contains_the_byte() {
        let channel = dimmer_channel(vec![
            function(0.0, 50.0, 10, 20),
            function(50.0, 100.0, 100, 200),
        ]);
        assert!((channel.level_from_raw(15) - 0.25).abs() < 1e-9);
        assert!((channel.level_from_raw(150) - 0.75).abs() < 1e-9);
        // 20 is shared with band 2's first byte; one byte cannot name both
        // ends, and the lower band wins by construction.
        for raw in [10u8, 15, 100, 150, 200] {
            let level = channel.level_from_raw(raw);
            assert_eq!(channel.raw_from_level(level), raw, "raw {raw}");
        }
    }

    #[test]
    fn level_from_raw_snaps_from_a_gap_to_the_nearest_end() {
        let channel = dimmer_channel(vec![
            function(0.0, 50.0, 10, 20),
            function(50.0, 100.0, 100, 200),
        ]);
        assert_eq!(channel.level_from_raw(0), 0.0, "below every band");
        assert!((channel.level_from_raw(90) - 0.5).abs() < 1e-9, "near 50%");
        assert_eq!(channel.level_from_raw(255), 1.0, "above every band");
    }

    #[test]
    fn functions_cover_their_own_dmx_band() {
        // 0..50% -> 10..20, 50..100% -> 100..200
        let channel = dimmer_channel(vec![
            function(0.0, 50.0, 10, 20),
            function(50.0, 100.0, 100, 200),
        ]);
        assert_eq!(channel.raw_from_level(0.0), 10);
        assert_eq!(channel.raw_from_level(0.25), 15);
        assert_eq!(channel.raw_from_level(0.5), 100);
        assert_eq!(channel.raw_from_level(0.75), 150);
        assert_eq!(channel.raw_from_level(1.0), 200);
    }

    #[test]
    fn inverted_physical_range_still_maps() {
        // Physical 100..0 descending over DMX 0..255.
        let channel = dimmer_channel(vec![function(100.0, 0.0, 0, 255)]);
        assert_eq!(channel.raw_from_level(0.0), 0);
        assert_eq!(channel.raw_from_level(1.0), 255);
    }

    #[test]
    fn sixteen_bit_levels_split_into_two_bytes() {
        let channel = pan_channel();
        assert_eq!(channel.raw16_from_level(0.0), 0);
        assert_eq!(channel.raw16_from_level(0.5), 32767);
        assert_eq!(channel.raw16_from_level(1.0), 65535);
        assert_eq!(
            (
                (channel.raw16_from_level(0.5) >> 8) as u8,
                channel.raw16_from_level(0.5) as u8
            ),
            (127, 255),
            "0x7F 0xFF is the midpoint"
        );
        for level in [0.0, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0] {
            assert_eq!(
                channel.raw_from_level(level),
                (channel.raw16_from_level(level) >> 8) as u8,
                "the coarse byte is the high byte at {level}"
            );
        }
    }

    #[test]
    fn sixteen_bit_bands_pick_the_same_band_as_eight_bit() {
        let functions = vec![function(0.0, 50.0, 0, 15), function(50.0, 100.0, 16, 255)];
        let eight = dimmer_channel(functions.clone());
        let sixteen = Channel {
            fine_offset: Some(2),
            functions,
            ..eight.clone()
        };
        for level in [0.0, 0.25, 0.5, 0.6, 1.0] {
            let wide = (sixteen.raw16_from_level(level) >> 8) as u8;
            let narrow = eight.raw_from_level(level);
            let band = eight
                .functions
                .iter()
                .find(|function| narrow >= function.dmx_from && narrow <= function.dmx_to)
                .expect("the 8-bit value is inside a band");
            assert!(
                wide >= band.dmx_from && wide <= band.dmx_to,
                "{level} lands in the same band as 8-bit ({wide} vs {narrow})"
            );
        }
    }

    #[test]
    fn sixteen_bit_raw_round_trips_through_the_level() {
        let channel = Channel {
            fine_offset: Some(2),
            functions: vec![function(0.0, 100.0, 0, 255)],
            ..dimmer_channel(Vec::new())
        };
        for raw in [0u16, 1, 32767, 32768, 65535] {
            let level = channel.level_from_raw16(raw);
            assert_eq!(channel.raw16_from_level(level), raw, "raw {raw}");
        }
        assert_eq!(
            channel.level_from_raw(128),
            128.0 / 255.0,
            "8-bit stays exact"
        );
    }

    #[test]
    fn sets_are_addressable_by_index_and_exact_name() {
        let channel = dimmer_channel(vec![
            named_function("Gobo 1", 0.0, 10.0, 0, 15),
            named_function("Gobo 2", 10.0, 20.0, 16, 47),
            named_function("Rotate CW", 20.0, 30.0, 48, 95),
        ]);
        assert_eq!(channel.sets().count(), 3);
        assert_eq!(
            channel.level_for_set(SetSelector::Index(2)),
            Some(0.5),
            "the second set's physical midpoint"
        );
        assert_eq!(
            channel.level_for_set(SetSelector::Name("rotate cw")),
            channel.level_for_set(SetSelector::Index(3)),
            "names are case-insensitive"
        );
        assert_eq!(
            channel.level_for_set(SetSelector::Name("Gobo")),
            None,
            "no prefix matching"
        );
        assert_eq!(channel.level_for_set(SetSelector::Index(4)), None);
        for (index, function) in channel.sets() {
            let level = channel.level_for_set(SetSelector::Index(index)).unwrap();
            let raw = channel.raw_from_level(level);
            assert!(
                raw >= function.dmx_from && raw <= function.dmx_to,
                "set {index} lands in its band, got {raw}"
            );
        }
    }

    #[test]
    fn gobo_names_map_to_patterns_and_focus_is_monotonic() {
        assert_eq!(gobo_from_name("Breakup").as_deref(), Some("breakup"));
        assert_eq!(gobo_from_name("Gobo 4 - Star").as_deref(), Some("star"));
        assert_eq!(gobo_from_name("Open"), None);
        let optics = Optics::default();
        let near = optics.focus_distance(0.0);
        let middle = optics.focus_distance(0.5);
        let far = optics.focus_distance(1.0);
        assert!(near < middle && middle < far);
        assert!((near - optics.focus_near_m).abs() < 1e-9);
        assert!((far - optics.focus_far_m).abs() < 1e-9);
    }

    #[test]
    fn footprint_is_highest_offset() {
        let mode = Mode {
            name: "4ch".into(),
            channels: vec![
                Channel {
                    offset: 1,
                    fine_offset: None,
                    attribute: "Dimmer".into(),
                    default_raw: 0,
                    functions: vec![],
                },
                Channel {
                    offset: 4,
                    fine_offset: None,
                    attribute: "ColorAdd_B".into(),
                    default_raw: 0,
                    functions: vec![],
                },
            ],
        };
        assert_eq!(mode.footprint(), 4);
        let wide = Mode {
            name: "wide".into(),
            channels: vec![pan_channel()],
        };
        assert_eq!(wide.footprint(), 2, "the fine slot is inside the footprint");
        assert_eq!(
            Mode {
                name: "empty".into(),
                channels: vec![]
            }
            .footprint(),
            0
        );
    }
}
