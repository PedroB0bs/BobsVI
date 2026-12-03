//! What was kept under the project's older name, Leonida, before it was named BobsVI (2026-12-03): the folder under
//! %LOCALAPPDATA% (shader caches, saves, logs, captures), the one under %APPDATA% (launcher.json) and the F1 menu's
//! file in `d3d12\`, whose settings were named `LEONIDA_*`. [`move_all`] moves each once to BobsVI's place, where
//! that is not there yet; a folder is renamed where it is, so the caches stay without being copied.

use std::path::Path;

use crate::launcher;

/// The project's older name, assembled so that a rename script does not rewrite it.
const OLDER: &str = concat!("Leon", "ida");

/// Moves what [`move_older`] moves, for this user and the checkout `repo`. Returns what it did, a line each.
pub fn move_all(repo: &Path) -> Vec<String> {
    let roaming = launcher::config_dir();
    let roaming = roaming.parent().unwrap_or(&roaming).to_path_buf();
    move_older(&launcher::local_data_dir(), &roaming, &repo.join("d3d12"))
}

/// `<local>\Leonida` to `<local>\BobsVI`, `<roaming>\Leonida` to `<roaming>\BobsVI` and the F1 menu's file
/// `<d3d12>\leonida-settings.txt` to `bobsvi-settings.txt` with its settings' new names ([`with_new_names`]), each
/// only where the new one is not there. What cannot be moved now (a file in use) stays and is tried at the next start.
pub fn move_older(local: &Path, roaming: &Path, d3d12: &Path) -> Vec<String> {
    let mut said = Vec::new();
    for base in [local, roaming] {
        let (old, new) = (base.join(OLDER), base.join("BobsVI"));
        if old.is_dir() && !new.exists() {
            match std::fs::rename(&old, &new) {
                Ok(()) => said.push(format!("moved {} to {}", old.display(), new.display())),
                Err(e) => said.push(format!("could not move {} to {} yet: {e}", old.display(), new.display())),
            }
        }
    }
    let old_menu = d3d12.join(format!("{}-settings.txt", OLDER.to_ascii_lowercase()));
    let new_menu = d3d12.join("bobsvi-settings.txt");
    if old_menu.is_file() && !new_menu.exists() {
        let moved = std::fs::read_to_string(&old_menu)
            .and_then(|text| std::fs::write(&new_menu, with_new_names(&text)))
            .and_then(|()| std::fs::remove_file(&old_menu));
        match moved {
            Ok(()) => said.push(format!("moved {} to {}", old_menu.display(), new_menu.display())),
            Err(e) => said.push(format!("could not move {} to {} yet: {e}", old_menu.display(), new_menu.display())),
        }
    }
    said
}

/// The F1 menu's file `text` with every `LEONIDA_` name written as the `BOBSVI_` one the runtime reads now.
pub fn with_new_names(text: &str) -> String {
    text.replace(&format!("{}_", OLDER.to_ascii_uppercase()), "BOBSVI_")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_file_takes_the_new_names() {
        let old = format!("{0}_FULLSCREEN=1\r\n{0}_AB=10,{0}_RELAY\r\nPATH=x\r\n", OLDER.to_ascii_uppercase());
        assert_eq!(with_new_names(&old), "BOBSVI_FULLSCREEN=1\r\nBOBSVI_AB=10,BOBSVI_RELAY\r\nPATH=x\r\n");
    }

    #[test]
    fn older_folders_and_the_menu_file_move_once() {
        let tmp = tempfile::tempdir().unwrap();
        let (local, roaming, d3d12) = (tmp.path().join("local"), tmp.path().join("roaming"), tmp.path().join("d3d12"));
        std::fs::create_dir_all(local.join(OLDER).join("d3d12")).unwrap();
        std::fs::write(local.join(OLDER).join("d3d12").join("cache.bin"), "c").unwrap();
        std::fs::create_dir_all(roaming.join(OLDER)).unwrap();
        std::fs::write(roaming.join(OLDER).join("launcher.json"), "{}").unwrap();
        std::fs::create_dir_all(&d3d12).unwrap();
        let old_menu = d3d12.join(format!("{}-settings.txt", OLDER.to_ascii_lowercase()));
        std::fs::write(&old_menu, format!("{}_FULLSCREEN=1\n", OLDER.to_ascii_uppercase())).unwrap();

        assert_eq!(move_older(&local, &roaming, &d3d12).len(), 3);
        assert_eq!(std::fs::read_to_string(local.join("BobsVI").join("d3d12").join("cache.bin")).unwrap(), "c");
        assert_eq!(std::fs::read_to_string(roaming.join("BobsVI").join("launcher.json")).unwrap(), "{}");
        assert_eq!(std::fs::read_to_string(d3d12.join("bobsvi-settings.txt")).unwrap(), "BOBSVI_FULLSCREEN=1\n");
        assert!(!local.join(OLDER).exists() && !roaming.join(OLDER).exists() && !old_menu.exists());
        // Nothing older is left, so a second start moves nothing.
        assert!(move_older(&local, &roaming, &d3d12).is_empty());
    }

    #[test]
    fn what_bobsvi_has_already_is_left_as_it_is() {
        let tmp = tempfile::tempdir().unwrap();
        let local = tmp.path().join("local");
        std::fs::create_dir_all(local.join(OLDER)).unwrap();
        std::fs::create_dir_all(local.join("BobsVI")).unwrap();
        std::fs::write(local.join("BobsVI").join("new.txt"), "n").unwrap();
        assert!(move_older(&local, &tmp.path().join("roaming"), &tmp.path().join("d3d12")).is_empty());
        assert!(local.join(OLDER).is_dir());
        assert_eq!(std::fs::read_to_string(local.join("BobsVI").join("new.txt")).unwrap(), "n");
    }
}
