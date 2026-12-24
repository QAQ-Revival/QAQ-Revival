//! What went wrong with a request.

use std::{io, sync::LazyLock};

use anyhow::Error;
use regex::Regex;
use reqwest::StatusCode;

use crate::support::error::{coded, error_code};

pub const TIMED_OUT: &str = "timedOut";
pub const STALLED: &str = "stalled";
/// The transfer has another size or digest than it must have.
pub const MISMATCH: &str = "mismatch";
/// The server answered with an error status; see [`status_of`].
const STATUS: &str = "httpStatus";

pub(super) fn timed_out() -> Error {
    coded(TIMED_OUT, crate::t!("backend.market.install.requestTimedOut"))
}

pub(super) fn stalled() -> Error {
    coded(STALLED, crate::t!("desktop.net.stalled"))
}

pub(super) fn mismatch() -> Error {
    coded(MISMATCH, crate::t!("desktop.net.mismatch"))
}

pub(super) fn interrupted(error: io::Error) -> Error {
    Error::new(error).context(crate::t!("desktop.net.interrupted"))
}

#[derive(Debug)]
struct Status(StatusCode);

impl std::fmt::Display for Status {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(STATUS)
    }
}

impl std::error::Error for Status {}

/// The error of an answer that is not 2xx.
pub fn status(status: StatusCode) -> Error {
    Error::new(Status(status)).context(crate::t!("backend.market.install.serverResponseError", status = status.as_u16()))
}

/// The status an error stands for, if the server answered.
pub fn status_of(error: &Error) -> Option<u16> {
    error.chain().find_map(|cause| cause.downcast_ref::<Status>()).map(|status| status.0.as_u16())
}

/// An error while reading a body hides the client's own inside an I/O error, which leaves it out
/// of the chain.
fn is_from_client(cause: &(dyn std::error::Error + 'static)) -> bool {
    let hidden = cause.downcast_ref::<io::Error>().and_then(io::Error::get_ref);
    cause.is::<reqwest::Error>() || hidden.is_some_and(|inner| inner.is::<reqwest::Error>())
}

/// The transfer failed because of the network, not because of what the server or the disk said.
pub fn is_network_failure(error: &Error) -> bool {
    static NETWORK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)NETWORK_FETCH_FAILED|fetch failed|network|socket|terminated|connection (?:reset|refused|closed)|dns error").unwrap()
    });
    if status_of(error).is_some() {
        return false;
    }
    matches!(error_code(error), Some(TIMED_OUT | STALLED | "NETWORK_FETCH_FAILED"))
        || error.chain().any(is_from_client)
        || NETWORK.is_match(&format!("{error:#}"))
}
