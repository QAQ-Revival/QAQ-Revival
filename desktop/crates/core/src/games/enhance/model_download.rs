//! The DLSS 5 model from GitHub, on the user's request. NVIDIA has no public download of it: the release
//! is a third party's copy of NVIDIA's own signed file. The archive digest comes from the release, and the
//! library then passes the same NVIDIA signature check as a file the user picks.

use std::{
    fs,
    io::{BufReader, Read},
};

use super::dlss_files::MODEL;
use crate::{
    install::external::Release,
    net::{self, DownloadOptions, errors},
    prelude::*,
    support::hash,
    task::CancelToken,
};

pub const VERSION: &str = "310.9.16";
pub const PAGE: &str = "https://github.com/RankFTW/rhi-repo/releases/tag/dlssnr-310.9.16-nvidia";
const URL: &str =
    "https://github.com/RankFTW/rhi-repo/releases/download/dlssnr-310.9.16-nvidia/nvngx_dlssnr_310.9.16-nvidia.zip";
pub(crate) const ARCHIVE_SHA256: &str = "5277355f0578d36f2a25413d8c7ff4c6f9966cea5bad714305f23b20173e09f6";
const LIBRARY: Library =
    Library { sha256: "2bc19bc09a7b89dd44f73e2ac0108fcc586e2154bdd0830f242f4f040e28789f", bytes: 266_424_944 };
const MAX_ARCHIVE: u64 = 400 << 20;

struct Library {
    sha256: &'static str,
    bytes: u64,
}

pub(crate) fn pinned() -> Release {
    Release { version: VERSION.into(), url: URL.into(), sha256: ARCHIVE_SHA256.into() }
}

fn mismatch() -> Error {
    Error::msg(t!("backend.enhance.download.mismatch"))
}

/// Fetches and unpacks the model into `folder`, which the caller removes when done with it. However
/// long the 180 MB take is fine; only a transfer that stands still is given up.
pub(super) fn download(
    release: &Release,
    folder: &Path,
    cancel: &CancelToken,
    progress: impl FnMut(u64, Option<u64>),
) -> Result<(PathBuf, String)> {
    let archive = folder.join("model.zip");
    let options = DownloadOptions::default().sha256(&release.sha256).limit(MAX_ARCHIVE);
    net::download_to_file(&release.url, &archive, options, progress, cancel).map_err(explain)?;
    cancel.check()?;
    unpack(&archive, (release.version == VERSION).then_some(&LIBRARY), folder, cancel)
}

fn explain(error: Error) -> Error {
    if let Some(status) = errors::status_of(&error) {
        return Error::msg(t!("backend.enhance.download.unavailable", status = status));
    }
    match error_code(&error) {
        Some(errors::MISMATCH) => mismatch(),
        Some(errors::STALLED | errors::TIMED_OUT) => Error::msg(t!("backend.enhance.download.stalled")),
        _ => error,
    }
}

fn unpack(archive: &Path, library: Option<&Library>, folder: &Path, cancel: &CancelToken) -> Result<(PathBuf, String)> {
    let mut archive = zip::ZipArchive::new(BufReader::new(fs::File::open(archive)?)).map_err(|_| mismatch())?;
    let mut indices = (0..archive.len()).filter(|index| {
        archive
            .name_for_index(*index)
            .is_some_and(|name| name.rsplit(['/', '\\']).next().is_some_and(|name| name.eq_ignore_ascii_case(MODEL)))
    });
    let index = indices.next().ok_or_else(mismatch)?;
    ensure!(indices.next().is_none(), mismatch());
    let entry = archive.by_index(index).map_err(|_| mismatch())?;
    let size = entry.size();
    if !(1..=512 << 20).contains(&size) || library.is_some_and(|pinned| size != pinned.bytes) {
        return Err(mismatch());
    }
    let file = folder.join(MODEL);
    let mut target = fs::File::create_new(&file)?;
    let result = (|| {
        use sha2::{Digest, Sha256};
        use std::io::Write;
        let mut hash = Sha256::new();
        let mut buffer = vec![0; 1 << 20];
        let mut source = entry.take(size + 1);
        let mut copied = 0;
        loop {
            cancel.check()?;
            let count = source.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            target.write_all(&buffer[..count])?;
            hash.update(&buffer[..count]);
            copied += count as u64;
        }
        let digest = hash::hex(hash.finalize());
        ensure!(copied == size && library.is_none_or(|pinned| digest == pinned.sha256), mismatch());
        Ok((file.clone(), digest))
    })();
    drop(target);
    if result.is_err() {
        let _ = fs::remove_file(&file);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn only_the_pinned_library_leaves_the_archive() {
        let folder = tempfile::tempdir().unwrap();
        let archive = folder.path().join("model.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        zip.start_file("x64/NVNGX_dlssnr.dll", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(b"DLSSNR weights").unwrap();
        zip.finish().unwrap();
        let sha256: &'static str = hash::sha256("DLSSNR weights").leak();
        let (file, _) =
            unpack(&archive, Some(&Library { sha256, bytes: 14 }), folder.path(), &CancelToken::new()).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"DLSSNR weights");
        fs::remove_file(&file).unwrap();
        for wrong in [Library { sha256: ARCHIVE_SHA256, bytes: 14 }, Library { sha256, bytes: 1 }] {
            assert!(unpack(&archive, Some(&wrong), folder.path(), &CancelToken::new()).is_err());
            assert!(!file.exists());
        }
    }
}
