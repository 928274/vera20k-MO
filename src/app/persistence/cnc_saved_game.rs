// Copyright (c) 2026 Halvor Nikolai Rusten and VERA20K contributors.
// SPDX-License-Identifier: GPL-3.0-only
// Additional GPLv3 Section 7 terms apply where applicable; see LEGAL.md.

//! The MO CnCNet client's saved-game browser and VERA's own snapshots.
//!
//! `clientdx.exe` 2.6.10.3 `SavedGameManager.ListSaves` scans
//! `GamePath + "Saved Games" + sep + "*.SAV"`; `SavedGame.ParseInfo` opens each
//! file as an OLE2 compound file and reads its `Scenario Description` stream
//! (`SavedGameManager.GetArchiveName`) for the name the browser shows. On
//! launch `GameLoadingWindow.BtnLaunch_LeftClick` writes `spawn.ini` with
//! `SaveGameName=<SavedGame.FileName>`, `LoadSaveGame=Yes`, `Firestorm=No` and
//! `Scenario=spawnmap.ini`.
//!
//! VERA's snapshots are a different wire format, so a successful save is
//! published to the client as a stub compound file (`util::cnc_save_stub`)
//! named after the snapshot's stem. The stub carries no game state: the
//! `SaveGameName` maps straight back to the VERA snapshot in `saves/`.

use std::io;
use std::path::{Path, PathBuf};

use crate::util::cnc_save_stub;
use crate::util::file_system;

/// Relative to the game directory, which the client uses as its cwd.
pub const CLIENT_DIRECTORY: &str = "Saved Games";
/// `ListSaves` asks `Directory.GetFiles` for `*.SAV`.
const CLIENT_EXTENSION: &str = "SAV";
/// `SaveRepository::write_player_slot` uses `.bin`; the autosave and initial
/// campaign slots use `.sav`.
const SNAPSHOT_EXTENSIONS: [&str; 2] = ["bin", "sav"];

/// A snapshot's stem with the client's uppercase extension. Kept as a string
/// operation rather than `Path::with_extension`: `filename_part` may leave a
/// dot in the description, so only the final extension is replaced.
pub fn stub_file_name(snapshot_path: &Path) -> Option<String> {
    let name = snapshot_path.file_name()?.to_str()?;
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    (!stem.is_empty()).then(|| format!("{stem}.{CLIENT_EXTENSION}"))
}

/// Publish one successful VERA save to the client's browser. An explicit
/// overwrite of the same slot replaces its stub; a failed publish never
/// invalidates the snapshot that was already written.
pub fn publish(snapshot_path: &Path, description: &str) -> io::Result<PathBuf> {
    publish_in(Path::new(CLIENT_DIRECTORY), snapshot_path, description)
}

/// [`Self::publish`] against an explicit client directory (tests, and a game
/// directory that is not the cwd).
pub fn publish_in(
    client_directory: &Path,
    snapshot_path: &Path,
    description: &str,
) -> io::Result<PathBuf> {
    let file_name = stub_file_name(snapshot_path).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "a saved game has no file name to publish",
        )
    })?;
    file_system::create_dir_all(client_directory)?;
    let path = client_directory.join(file_name);
    file_system::write(&path, cnc_save_stub::encode(description))?;
    Ok(path)
}

/// Resolve `[Settings] SaveGameName` to a VERA snapshot in the repository.
/// The client writes a bare `.SAV` file name; anything that could leave the
/// save directory is refused before it reaches the filesystem.
pub fn resolve(repository_directory: &Path, save_game_name: &str) -> Option<PathBuf> {
    let name = save_game_name.trim();
    if !crate::map::source::is_logical_name(name) || name.contains(['/', '\\']) {
        return None;
    }
    let stem = name
        .strip_suffix(&format!(".{CLIENT_EXTENSION}"))
        .or_else(|| name.strip_suffix(".sav"))?;
    if stem.is_empty() {
        return None;
    }
    SNAPSHOT_EXTENSIONS
        .iter()
        .map(|extension| repository_directory.join(format!("{stem}.{extension}")))
        .find(|path| file_system::is_file(path))
}

#[cfg(all(test, tests_app))]
mod tests {
    use super::{CLIENT_DIRECTORY, publish_in, resolve, stub_file_name};
    use crate::util::file_system;
    use std::path::{Path, PathBuf};

    /// A directory unique to this test, cleaned up on drop.
    fn scratch(label: &str) -> (PathBuf, temp_clean::Cleanup) {
        let path = std::env::temp_dir().join(format!(
            "vera20k-cnc-save-{}-{label}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("scratch directory");
        (path.clone(), temp_clean::Cleanup(path))
    }
    mod temp_clean {
        pub struct Cleanup(pub std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    fn description_of(path: &Path) -> String {
        let bytes = file_system::read(path).expect("client stub");
        // What SavedGameManager.GetArchiveName reads: the regular FAT chain of
        // the "Scenario Description" stream, decoded as UTF-16LE and trimmed.
        let fat = 512; // FAT sector 0 at SECTOR_SIZE * (0 + 1)
        let dir = 512 * (1 + 1); // directory sector 1
        let stream = dir + 128; // root entry, then the description stream
        let first = u32::from_le_bytes(bytes[stream + 116..stream + 120].try_into().unwrap());
        let mut data = Vec::new();
        let mut sector = first;
        while sector != 0xFFFF_FFFE {
            let offset = 512 * (sector as usize + 1);
            data.extend_from_slice(&bytes[offset..offset + 512]);
            sector = u32::from_le_bytes(bytes[fat + sector as usize * 4..][..4].try_into().unwrap());
        }
        let units: Vec<u16> = data
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .take_while(|unit| *unit != 0)
            .collect();
        String::from_utf16_lossy(&units)
    }

    #[test]
    fn a_player_save_is_published_under_the_same_stem() {
        let (root, _cleanup) = scratch("publish");
        let client = root.join(CLIENT_DIRECTORY);
        let snapshot = root.join("saves").join("save_My.Game_tick42_1000.bin");
        let stub = publish_in(&client, &snapshot, "遭遇战 A").expect("publish");
        assert_eq!(stub, client.join("save_My.Game_tick42_1000.SAV"));
        assert_eq!(description_of(&stub), "遭遇战 A");
    }

    #[test]
    fn an_explicit_overwrite_replaces_the_stub_description() {
        let (root, _cleanup) = scratch("overwrite");
        let client = root.join(CLIENT_DIRECTORY);
        let snapshot = root.join("saves").join("save_Slot_tick1_2.bin");
        let stub = publish_in(&client, &snapshot, "旧描述").expect("publish");
        assert_eq!(publish_in(&client, &snapshot, "新描述").unwrap(), stub);
        assert_eq!(description_of(&stub), "新描述");
    }

    #[test]
    fn the_client_name_resolves_back_to_the_vera_snapshot() {
        let (root, _cleanup) = scratch("resolve");
        let saves = root.join("saves");
        std::fs::create_dir_all(&saves).expect("saves");
        let bin = saves.join("save_Slot_tick1_2.bin");
        file_system::write(&bin, b"VERA snapshot").expect("snapshot");
        assert_eq!(
            resolve(&saves, "save_Slot_tick1_2.SAV").as_deref(),
            Some(bin.as_path())
        );
        // The autosave and initial campaign slots use .sav.
        let sav = saves.join("autosave.sav");
        file_system::write(&sav, b"VERA snapshot").expect("snapshot");
        assert_eq!(resolve(&saves, "autosave.SAV").as_deref(), Some(sav.as_path()));
    }

    #[test]
    fn a_name_that_could_leave_the_save_directory_is_refused() {
        let (root, _cleanup) = scratch("refuse");
        let saves = root.join("saves");
        for name in [
            "..",
            "../other.SAV",
            "saves/other.SAV",
            "saves\\other.SAV",
            "C:other.SAV",
            "no-extension",
            ".SAV",
            "CON.SAV",
        ] {
            assert_eq!(resolve(&saves, name), None, "{name}");
        }
    }

    #[test]
    fn a_snapshot_without_a_file_name_has_no_stub_name() {
        assert_eq!(stub_file_name(Path::new("")), None);
        assert_eq!(
            stub_file_name(Path::new("saves/save_A_tick1_2.bin")).as_deref(),
            Some("save_A_tick1_2.SAV")
        );
    }
}
