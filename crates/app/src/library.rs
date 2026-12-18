//! The user's own fixture types.
//!
//! An import is copied into `~/.openlight/fixture-types` (or the folder named
//! by `$OPENLIGHT_LIBRARY`), so it survives show changes and restarts. A
//! desktop start loads every file in that folder into the show, which is what
//! fills the Patch library browser. A small set of generic profiles ships with
//! the app and is written there when missing, so a fresh install starts with a
//! usable library.

use std::fs;
use std::path::{Path, PathBuf};

/// Where the library keeps its files, if the platform has a home folder.
pub fn directory() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("OPENLIGHT_LIBRARY").filter(|path| !path.is_empty()) {
        return Some(PathBuf::from(path));
    }
    home().map(|home| home.join(".openlight").join("fixture-types"))
}

fn home() -> Option<PathBuf> {
    // A Git Bash HOME is a POSIX path, so Windows prefers the native profile.
    let names: &[&str] = if cfg!(windows) {
        &["USERPROFILE", "HOME"]
    } else {
        &["HOME", "USERPROFILE"]
    };
    names.iter().find_map(|name| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    })
}

fn extension(path: &Path) -> Option<String> {
    Some(path.extension()?.to_str()?.to_ascii_lowercase())
}

/// Is this a fixture-type file this library knows how to import?
fn is_fixture_type(path: &Path) -> bool {
    matches!(extension(path).as_deref(), Some("gdtf" | "olft"))
}

/// The import line for a fixture-type file, or `None` for another extension.
pub fn import_command(path: &Path) -> Option<String> {
    let command = match extension(path)?.as_str() {
        "gdtf" => "Import Gdtf",
        "olft" => "Import Type",
        _ => return None,
    };
    Some(format!(
        "{command} {}",
        crate::quote(&path.to_string_lossy())
    ))
}

/// Copy a chosen file into the library, returning where it now lives.
pub fn install(source: &Path) -> Result<PathBuf, String> {
    let directory = directory().ok_or_else(|| {
        "the fixture library needs a home folder; set OPENLIGHT_LIBRARY".to_string()
    })?;
    install_in(&directory, source)
}

/// [`install`] with an explicit folder, so the copy can be tested.
fn install_in(directory: &Path, source: &Path) -> Result<PathBuf, String> {
    if !is_fixture_type(source) {
        return Err(format!(
            "{} is not a .gdtf or .olft fixture type",
            source.display()
        ));
    }
    let name = source
        .file_name()
        .ok_or_else(|| format!("{} has no file name", source.display()))?;
    let destination = directory.join(name);
    if source == destination {
        return Ok(destination);
    }
    fs::create_dir_all(directory)
        .map_err(|error| format!("could not create {}: {error}", directory.display()))?;
    fs::copy(source, &destination).map_err(|error| {
        format!(
            "could not copy {} into {}: {error}",
            source.display(),
            directory.display()
        )
    })?;
    Ok(destination)
}

/// Profiles that ship with the app: generic fixtures that cover the common
/// cases, so the library is never empty on a fresh installation.
const BUILT_IN: &[(&str, &str)] = &[
    (
        "generic-dimmer.olft",
        include_str!("../fixtures/generic-dimmer.olft"),
    ),
    (
        "generic-rgb-par.olft",
        include_str!("../fixtures/generic-rgb-par.olft"),
    ),
    (
        "generic-rgbw-par.olft",
        include_str!("../fixtures/generic-rgbw-par.olft"),
    ),
    (
        "generic-moving-wash.olft",
        include_str!("../fixtures/generic-moving-wash.olft"),
    ),
    (
        "generic-moving-spot.olft",
        include_str!("../fixtures/generic-moving-spot.olft"),
    ),
];

/// Old seeded copies of built-ins. An exact match is the old built-in, not an
/// operator edit, so it can be upgraded in place without losing edits.
const LEGACY_BUILT_INS: &[(&str, &str)] = &[
    (
        "generic-moving-spot.olft",
        include_str!("../fixtures/legacy/generic-moving-spot-10ch.olft"),
    ),
    (
        "generic-moving-spot.olft",
        include_str!("../fixtures/legacy/generic-moving-spot-12ch.olft"),
    ),
    (
        "generic-rgb-par.olft",
        include_str!("../fixtures/legacy/generic-rgb-par-v1.olft"),
    ),
    (
        "generic-rgbw-par.olft",
        include_str!("../fixtures/legacy/generic-rgbw-par-v1.olft"),
    ),
    (
        "generic-moving-wash.olft",
        include_str!("../fixtures/legacy/generic-moving-wash-v1.olft"),
    ),
];

fn is_untouched_legacy(name: &str, existing: &str) -> bool {
    let existing = existing.replace("\r\n", "\n");
    LEGACY_BUILT_INS.iter().any(|(legacy_name, contents)| {
        *legacy_name == name && existing == contents.replace("\r\n", "\n")
    })
}

/// Write any built-in profile that is missing from `directory` and return the
/// files written. A file already there is left alone, so an edit or an import
/// under the same name wins. Untouched copies of older built-ins are upgraded.
pub fn seed(directory: &Path) -> Result<Vec<PathBuf>, String> {
    let mut written = Vec::new();
    for (name, contents) in BUILT_IN {
        let path = directory.join(name);
        if path.exists() {
            let untouched_legacy = fs::read_to_string(&path)
                .map(|existing| is_untouched_legacy(name, &existing))
                .unwrap_or(false);
            if !untouched_legacy {
                continue;
            }
        }
        fs::create_dir_all(directory)
            .map_err(|error| format!("could not create {}: {error}", directory.display()))?;
        fs::write(&path, contents)
            .map_err(|error| format!("could not write {}: {error}", path.display()))?;
        written.push(path);
    }
    Ok(written)
}

/// Every fixture-type file in a library folder, in name order.
pub fn files_in(directory: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && is_fixture_type(path))
        .collect();
    files.sort();
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("openlight-library-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn an_import_picks_the_loader_from_the_extension() {
        assert_eq!(
            import_command(Path::new(r"C:\rigs\wash.gdtf")),
            Some(r#"Import Gdtf "C:\rigs\wash.gdtf""#.into())
        );
        assert_eq!(
            import_command(Path::new("rig.OLFT")),
            Some(r#"Import Type "rig.OLFT""#.into())
        );
        assert_eq!(import_command(Path::new("rig.csv")), None);
        assert_eq!(import_command(Path::new("rig")), None);
        assert!(is_fixture_type(Path::new("wash.GDTF")));
        assert!(!is_fixture_type(Path::new("wash.gdtf.bak")));
    }

    #[test]
    fn installing_copies_the_file_and_keeps_its_name() {
        let dir = temp_dir("install");
        let source = dir.join("wash.gdtf");
        fs::write(&source, b"fixture").unwrap();
        let library = dir.join("types");

        let stored = install_in(&library, &source).unwrap();

        assert_eq!(stored, library.join("wash.gdtf"));
        assert_eq!(fs::read(&stored).unwrap(), b"fixture");
        assert_eq!(files_in(&library), vec![stored]);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn another_extension_is_refused() {
        let dir = temp_dir("refuse");
        let source = dir.join("rig.csv");
        fs::write(&source, b"no").unwrap();
        let error = install_in(&dir.join("types"), &source).unwrap_err();
        assert!(error.contains(".gdtf or .olft"), "{error}");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn seeding_adds_the_built_ins_and_keeps_an_edited_file() {
        let dir = temp_dir("seed");
        let edited = dir.join("generic-dimmer.olft");
        fs::write(&edited, b"mine").unwrap();

        let written = seed(&dir).unwrap();

        assert_eq!(written.len(), BUILT_IN.len() - 1);
        assert_eq!(fs::read_to_string(&edited).unwrap(), "mine");
        assert_eq!(files_in(&dir).len(), BUILT_IN.len());
        assert!(
            seed(&dir).unwrap().is_empty(),
            "a second start writes nothing"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn seeding_upgrades_an_untouched_old_spot_and_keeps_an_edit() {
        let dir = temp_dir("seed-legacy-spot");
        let spot = dir.join("generic-moving-spot.olft");
        fs::write(
            &spot,
            include_str!("../fixtures/legacy/generic-moving-spot-10ch.olft"),
        )
        .unwrap();

        let written = seed(&dir).unwrap();
        assert!(written.contains(&spot), "the old built-in is upgraded");
        let upgraded = engine::FixtureTypeFile::from_file(&spot).expect("the upgraded spot parses");
        assert!(upgraded
            .attributes
            .iter()
            .any(|item| item.name == "ColorAdd_R"));
        assert_eq!(upgraded.modes[0].name, "12ch");
        assert_eq!(upgraded.modes[1].name, "10ch");

        assert!(
            !seed(&dir).unwrap().contains(&spot),
            "the upgraded profile is left alone on the next start"
        );
        fs::write(&spot, "mine").unwrap();
        assert!(!seed(&dir).unwrap().contains(&spot));
        assert_eq!(fs::read_to_string(&spot).unwrap(), "mine");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn every_built_in_profile_is_a_valid_fixture_type() {
        let dir = temp_dir("seed-valid");
        seed(&dir).unwrap();

        for path in files_in(&dir) {
            engine::FixtureTypeFile::from_file(&path)
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        }
        let spot = engine::FixtureTypeFile::from_file(&dir.join("generic-moving-spot.olft"))
            .expect("the seeded moving spot parses");
        for attribute in ["ColorAdd_R", "ColorAdd_G", "ColorAdd_B"] {
            assert!(
                spot.attributes.iter().any(|item| item.name == attribute),
                "the moving spot seeds {attribute}"
            );
        }
        assert_eq!(spot.modes[0].name, "12ch");
        assert_eq!(spot.modes[0].footprint(), 12);
        assert_eq!(spot.modes[1].name, "10ch");
        assert_eq!(spot.modes[1].footprint(), 10);
        assert!(
            spot.attributes.iter().any(|item| item.name == "ColorWheel"),
            "the legacy mode keeps its colour wheel"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn seeding_upgrades_old_rgb_and_wash_builtins_but_keeps_edits() {
        let dir = temp_dir("seed-legacy-rgb");
        let rgb = dir.join("generic-rgb-par.olft");
        let rgbw = dir.join("generic-rgbw-par.olft");
        let wash = dir.join("generic-moving-wash.olft");
        fs::write(
            &rgb,
            include_str!("../fixtures/legacy/generic-rgb-par-v1.olft"),
        )
        .unwrap();
        fs::write(
            &rgbw,
            include_str!("../fixtures/legacy/generic-rgbw-par-v1.olft"),
        )
        .unwrap();
        fs::write(
            &wash,
            include_str!("../fixtures/legacy/generic-moving-wash-v1.olft"),
        )
        .unwrap();
        let edited = format!(
            "{}\n",
            include_str!("../fixtures/legacy/generic-rgb-par-v1.olft")
        );
        let edited_dir = temp_dir("seed-edited-legacy");
        let edited_path = edited_dir.join("generic-rgb-par.olft");
        fs::write(&edited_path, &edited).unwrap();

        let written = seed(&dir).unwrap();
        assert!(written.contains(&rgb) && written.contains(&rgbw) && written.contains(&wash));
        for file in [&rgb, &rgbw, &wash] {
            let loaded = engine::FixtureTypeFile::from_file(file).unwrap();
            assert_eq!(loaded.version, 2);
            assert_eq!(loaded.home["ColorAdd_R"], 1.0);
            assert!(loaded.optics.aperture_m > 0.0);
        }
        seed(&edited_dir).unwrap();
        assert_eq!(fs::read_to_string(&edited_path).unwrap(), edited);
        let _ = fs::remove_dir_all(dir);
        let _ = fs::remove_dir_all(edited_dir);
    }

    #[test]
    fn seeded_builtins_have_white_homes_and_named_gobos() {
        let dir = temp_dir("seed-optics");
        seed(&dir).unwrap();
        let spot =
            engine::FixtureTypeFile::from_file(&dir.join("generic-moving-spot.olft")).unwrap();
        for name in ["ColorAdd_R", "ColorAdd_G", "ColorAdd_B"] {
            assert_eq!(spot.home[name], 1.0);
            let channel = spot.modes[0]
                .channels
                .iter()
                .find(|channel| channel.attribute == name)
                .unwrap();
            assert_eq!(channel.default_raw, 255, "{name} defaults to full");
        }
        for file in [
            "generic-rgb-par.olft",
            "generic-rgbw-par.olft",
            "generic-moving-wash.olft",
        ] {
            let loaded = engine::FixtureTypeFile::from_file(&dir.join(file)).unwrap();
            for channel in &loaded.modes[0].channels {
                if engine::fixture_type::is_additive_colour(&channel.attribute) {
                    assert_eq!(channel.default_raw, 255, "{file} {}", channel.attribute);
                    assert_eq!(
                        loaded.home[&channel.attribute], 1.0,
                        "{file} {}",
                        channel.attribute
                    );
                }
            }
        }
        let gobo = spot.modes[0]
            .channels
            .iter()
            .find(|channel| channel.attribute == "Gobo")
            .unwrap();
        let patterns: Vec<&str> = gobo
            .functions
            .iter()
            .filter_map(|function| function.gobo.as_deref())
            .collect();
        assert_eq!(patterns, ["breakup", "dots", "star", "ring", "slit"]);
        assert!(spot.home.contains_key("Focus"));
        assert!(spot.optics.focus_far_m > spot.optics.focus_near_m);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn files_are_sorted_and_other_files_are_ignored() {
        let dir = temp_dir("files");
        fs::write(dir.join("b.olft"), b"").unwrap();
        fs::write(dir.join("a.gdtf"), b"").unwrap();
        fs::write(dir.join("notes.txt"), b"").unwrap();
        fs::create_dir(dir.join("folder.gdtf")).unwrap();

        assert_eq!(files_in(&dir), vec![dir.join("a.gdtf"), dir.join("b.olft")]);
        let _ = fs::remove_dir_all(dir);
    }
}
