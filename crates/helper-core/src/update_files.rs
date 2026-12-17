//! The updater's file work (`update.rs`): fetching into the update folder,
//! checking what arrived, and putting a file in a running program's place.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use crate::manifest::MAX_FILE_BYTES;
use crate::net::{Client, NetError};
use crate::sys::Sha256;
use crate::update::UpdateError;

fn net(e: NetError) -> UpdateError {
    match e {
        // A link outside the update hosts, or an answer over the size limit.
        NetError::NotAllowed => UpdateError::BadFile,
        _ => UpdateError::Offline,
    }
}

/// A small file, whole, in memory.
pub(crate) fn fetch_small(
    client: &Client,
    url: &str,
    limit: usize,
) -> Result<Vec<u8>, UpdateError> {
    match client.get_bytes(url, &[], limit) {
        Ok((200, _, body)) => Ok(body),
        Ok(_) => Err(UpdateError::NotThere),
        Err(e) => Err(net(e)),
    }
}

/// Where a verified download named `name` is kept. Never the tool's own
/// name: nothing in the update folder can be mistaken for a tool.
pub(crate) fn fetched_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("new-{name}"))
}

/// Downloads `url` into `dir`, and hands the file over only when its size
/// (if known) and its SHA-256 are right. Nothing wrong is left behind.
pub(crate) fn fetch_file(
    client: &Client,
    dir: &Path,
    url: &str,
    name: &str,
    size: Option<u64>,
    sha256: &str,
) -> Result<PathBuf, UpdateError> {
    std::fs::create_dir_all(dir).map_err(|_| UpdateError::Disk)?;
    let part = dir.join(format!("{name}.part"));
    let got = download(client, url, &part, size.unwrap_or(MAX_FILE_BYTES));
    let right = match &got {
        Ok((total, sum)) => {
            size.is_none_or(|s| s == *total) && sum.eq_ignore_ascii_case(sha256.trim())
        }
        Err(_) => false,
    };
    if !right {
        let _ = std::fs::remove_file(&part);
        return Err(got.err().unwrap_or(UpdateError::BadFile));
    }
    let done = fetched_path(dir, name);
    let _ = std::fs::remove_file(&done);
    std::fs::rename(&part, &done).map_err(|_| UpdateError::Disk)?;
    Ok(done)
}

fn download(client: &Client, url: &str, to: &Path, cap: u64) -> Result<(u64, String), UpdateError> {
    let mut response = client.get(url, None, &[]).map_err(net)?;
    if response.status != 200 {
        return Err(UpdateError::NotThere);
    }
    let mut file = std::fs::File::create(to).map_err(|_| UpdateError::Disk)?;
    let mut hash = Sha256::new().map_err(|_| UpdateError::Disk)?;
    let mut chunk = vec![0u8; 256 * 1024];
    let mut total = 0u64;
    loop {
        let n = response
            .read(&mut chunk)
            .map_err(|_| UpdateError::Offline)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > cap {
            return Err(UpdateError::BadFile);
        }
        file.write_all(&chunk[..n]).map_err(|_| UpdateError::Disk)?;
        hash.update(&chunk[..n]).map_err(|_| UpdateError::Disk)?;
    }
    file.flush().map_err(|_| UpdateError::Disk)?;
    Ok((total, hash.finish().map_err(|_| UpdateError::Disk)?))
}

/// Writes a file so that it is either the old one or the new one, whole.
pub(crate) fn write_whole(path: &Path, bytes: &[u8]) -> Result<(), UpdateError> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).map_err(|_| UpdateError::Disk)?;
    let _ = std::fs::remove_file(path);
    std::fs::rename(&tmp, path).map_err(|_| UpdateError::Disk)
}

/// `new` takes `dest`'s place; what was there is moved to `old` (a running
/// program can be renamed, not deleted). If the second step fails, the
/// first is undone.
pub(crate) fn swap(new: &Path, dest: &Path, old: &Path) -> Result<(), UpdateError> {
    let _ = std::fs::remove_file(old);
    let had = dest.exists();
    if had {
        std::fs::rename(dest, old).map_err(|_| UpdateError::Disk)?;
    }
    // Across two disks a rename fails: copy, then delete.
    let moved = std::fs::rename(new, dest).or_else(|_| {
        std::fs::copy(new, dest).map(|_| {
            let _ = std::fs::remove_file(new);
        })
    });
    if moved.is_err() {
        let _ = std::fs::remove_file(dest);
        if had {
            let _ = std::fs::rename(old, dest);
        }
        return Err(UpdateError::Disk);
    }
    Ok(())
}

/// Removes what an earlier run left: replaced programs (`*.old`, the old
/// helper), cut downloads (`*.part`), and verified downloads nobody is
/// waiting for (all of `new-*` but `keep`).
pub(crate) fn sweep(install_dir: &Path, update_dir: &Path, old_helper: &str, keep: Option<&Path>) {
    let _ = std::fs::remove_file(install_dir.join(old_helper));
    for dir in [install_dir.join("tools"), update_dir.to_path_buf()] {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let path = entry.path();
            let stale = name.ends_with(".old")
                || name.ends_with(".part")
                || (name.starts_with("new-") && keep != Some(path.as_path()));
            if stale {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}
