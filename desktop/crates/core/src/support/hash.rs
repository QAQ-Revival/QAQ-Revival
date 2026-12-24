//! Digests as lower-case hexadecimal text, the form every file of the manager stores them in.

use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

use sha2::{Digest, Sha256};

pub fn hex(bytes: impl AsRef<[u8]>) -> String {
    use std::fmt::Write;
    bytes.as_ref().iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

pub fn sha256(bytes: impl AsRef<[u8]>) -> String {
    hex(Sha256::digest(bytes.as_ref()))
}

pub fn sha1(bytes: impl AsRef<[u8]>) -> String {
    hex(sha1::Sha1::digest(bytes.as_ref()))
}

pub fn md5(bytes: impl AsRef<[u8]>) -> String {
    hex(md5::Md5::digest(bytes.as_ref()))
}

/// SHA-256 of a file, read in parts.
pub fn sha256_file(file: impl AsRef<Path>) -> io::Result<String> {
    let mut source = File::open(file)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        let length = source.read(&mut buffer)?;
        if length == 0 {
            return Ok(hex(hash.finalize()));
        }
        hash.update(&buffer[..length]);
    }
}
