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

/// Write any built-in profile that is missing from `directory` and return the
/// files written. A file already there is left alone, so an edit or an import
/// under the same name wins.
pub fn seed(directory: &Path) -> Result<Vec<PathBuf>, String> {
    let mut written = Vec::new();
    for (name, contents) in BUILT_IN {
        let path = directory.join(name);
        if path.exists() {
            continue;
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
    fn every_built_in_profile_is_a_valid_fixture_type() {
        let dir = temp_dir("seed-valid");
        seed(&dir).unwrap();

        for path in files_in(&dir) {
            engine::FixtureTypeFile::from_file(&path)
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        }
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
