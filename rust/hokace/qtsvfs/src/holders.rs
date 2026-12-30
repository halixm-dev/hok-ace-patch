//! Which programs hold a file open, asked of Windows' Restart Manager as an installer does.
//!
//! It is only asked, never told to close anything. It needs no administrator rights, and it sees
//! programs that have no window, such as a launcher's helper or a sync client.

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;

use hokace_core::pc_edition::job::{Error, file_lines, typed_file_error};
use hokace_core::pc_edition::windows_host::process_names;
use serde_json::json;
use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
use windows_sys::Win32::System::RestartManager::{
    CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmEndSession, RmGetList, RmRegisterResources,
    RmStartSession,
};

/// Ends the Restart Manager session however the query leaves.
struct Session(u32);

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful `RmStartSession` and is ended once.
        unsafe { RmEndSession(self.0) };
    }
}

/// The ID and display name of every process holding one of `paths`; empty when Windows will not say.
fn holding_processes(paths: &[Vec<u16>]) -> Vec<(u32, String)> {
    let mut handle = 0;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    // SAFETY: `key` holds the documented `CCH_RM_SESSION_KEY + 1` characters.
    if unsafe { RmStartSession(&mut handle, 0, key.as_mut_ptr()) } != ERROR_SUCCESS {
        return Vec::new();
    }
    let session = Session(handle);
    let files: Vec<_> = paths.iter().map(|path| path.as_ptr()).collect();
    // SAFETY: `files` points at `files.len()` null-terminated strings that outlive the call.
    let registered = unsafe {
        RmRegisterResources(
            session.0,
            files.len() as u32,
            files.as_ptr(),
            0,
            ptr::null(),
            0,
            ptr::null(),
        )
    };
    if registered != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut found: Vec<RM_PROCESS_INFO> = Vec::new();
    // Programs come and go between the count and the read, so a short list is asked for again.
    for _ in 0..4 {
        let (mut needed, mut count, mut reasons) = (0, found.len() as u32, 0);
        // SAFETY: `found` has room for `count` entries, and the counters outlive the call.
        let answer = unsafe {
            RmGetList(
                session.0,
                &mut needed,
                &mut count,
                found.as_mut_ptr(),
                &mut reasons,
            )
        };
        match answer {
            ERROR_SUCCESS => {
                found.truncate(count as usize);
                return found
                    .iter()
                    .map(|info| {
                        let name = &info.strAppName;
                        let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
                        (
                            info.Process.dwProcessId,
                            String::from_utf16_lossy(&name[..end]),
                        )
                    })
                    .collect();
            }
            ERROR_MORE_DATA => {
                // SAFETY: `RM_PROCESS_INFO` is plain data, for which all zeroes is a valid value.
                found.resize_with(needed as usize + 4, || unsafe { std::mem::zeroed() });
            }
            _ => break,
        }
    }
    Vec::new()
}

/// The programs holding one of `paths`, as `Name (file.exe)`.
pub fn file_holders(paths: &[impl AsRef<Path>]) -> Vec<String> {
    let paths: Vec<Vec<u16>> = paths
        .iter()
        .map(AsRef::as_ref)
        .filter(|path| path.is_file())
        .map(|path| path.as_os_str().encode_wide().chain([0]).collect())
        .collect();
    if paths.is_empty() {
        return Vec::new();
    }
    let running = process_names().unwrap_or_default();
    let mut holders: Vec<String> = holding_processes(&paths)
        .into_iter()
        .map(|(id, name)| {
            let exe = running.iter().find(|(other, _)| *other == id);
            match exe.map(|(_, exe)| exe.as_str()) {
                Some(exe) if name.is_empty() || name.eq_ignore_ascii_case(exe) => exe.to_owned(),
                Some(exe) => format!("{name} ({exe})"),
                None => name,
            }
        })
        .filter(|name| !name.is_empty())
        .collect();
    holders.sort_unstable();
    holders.dedup();
    holders
}

/// Say which programs hold the file a PC job was refused, when Windows knows. Call it while they
/// still do: right after the job.
pub fn name_holders(error: Error) -> Error {
    let error = typed_file_error(error);
    let Error::User { keys, values } = &error else {
        return error;
    };
    if !matches!(keys.first(), Some(&("pc_file_in_use" | "pc_file_refused"))) {
        return error;
    }
    // A refused move names two files. Each is asked about by itself, to show the one that is held.
    let (mut holders, mut held) = (Vec::new(), Vec::new());
    for path in values["paths"].as_array().into_iter().flatten() {
        let Some(path) = path.as_str().map(PathBuf::from) else {
            continue;
        };
        let programs = file_holders(&[&path]);
        if !programs.is_empty() {
            holders.extend(programs);
            held.push(path);
        }
    }
    if holders.is_empty() {
        return error;
    }
    holders.sort_unstable();
    holders.dedup();
    Error::User {
        keys: vec!["pc_file_in_use_by"],
        values: json!({"programs": holders.join(", "), "file": file_lines(&held)}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hokace_core::pyos;
    use std::fs;

    #[test]
    fn names_the_program_that_holds_a_refused_file() {
        let folder = std::env::temp_dir().join(format!("hokace-holders-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("game 王者.db");
        fs::write(&file, b"x").unwrap();
        assert!(file_holders(&[&file]).is_empty());

        // `std` shares delete access, so hold the file the way a game does.
        use std::os::windows::fs::OpenOptionsExt;
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&file)
            .unwrap();
        let me = std::env::current_exe().unwrap();
        let me = me.file_name().unwrap().to_string_lossy().into_owned();
        // Held as the file that moves, then as the file it would replace.
        let temporary = folder.join("game.tmp");
        fs::write(&temporary, b"y").unwrap();
        for (source, target) in [(&file, &folder.join("moved.db")), (&temporary, &file)] {
            let refused = pyos::replace(source, target).unwrap_err();
            match name_holders(refused.into()) {
                Error::User { keys, values } => {
                    assert_eq!(keys, ["pc_file_in_use_by"]);
                    assert!(values["programs"].as_str().unwrap().contains(&me), "{values}");
                    assert_eq!(values["file"], json!(file));
                }
                Error::Core(error) => panic!("{error}"),
            }
        }

        let refused = pyos::replace(&file, &folder.join("moved.db")).unwrap_err();
        drop(held);
        match name_holders(refused.into()) {
            Error::User { keys, .. } => assert_eq!(keys, ["pc_file_in_use"]),
            Error::Core(error) => panic!("{error}"),
        }
        fs::remove_dir_all(&folder).unwrap();
    }
}
