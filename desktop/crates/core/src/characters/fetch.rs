//! Downloads of public catalogues and pictures, limited in time and size.

use std::{
    io,
    time::{Duration, Instant},
};

use crate::{
    net::{self, Response},
    prelude::*,
    task::CancelToken,
};

/// Why a download failed. Each caller words the first two for its own source.
#[derive(Debug)]
pub(super) enum FetchError {
    Status(u16),
    TooLarge,
    Other(Error),
}

impl From<Error> for FetchError {
    fn from(error: Error) -> Self {
        Self::Other(error)
    }
}

pub(super) fn get(url: &str, timeout: Duration, max_bytes: u64) -> Result<Vec<u8>, FetchError> {
    let deadline = Instant::now() + timeout;
    read(net::get(url).timeout(timeout).send()?, deadline, max_bytes)
}

/// The whole body of an answer, unless it is an error or does not arrive in time.
pub(super) fn read(response: Response, deadline: Instant, max_bytes: u64) -> Result<Vec<u8>, FetchError> {
    if !response.status().is_success() {
        return Err(FetchError::Status(response.status().as_u16()));
    }
    let mut too_large = response.content_length().is_some_and(|length| length > max_bytes);
    if too_large {
        return Err(FetchError::TooLarge);
    }
    let mut bytes = Vec::new();
    let left = deadline.saturating_duration_since(Instant::now());
    let copied = net::copy_body(response, left, &CancelToken::new(), |piece| {
        too_large = (bytes.len() + piece.len()) as u64 > max_bytes;
        ensure!(!too_large, "too large");
        ensure!(Instant::now() < deadline, io::Error::from(io::ErrorKind::TimedOut));
        bytes.extend_from_slice(piece);
        Ok(())
    });
    match copied {
        _ if too_large => Err(FetchError::TooLarge),
        Err(error) => Err(error.into()),
        Ok(_) => Ok(bytes),
    }
}
