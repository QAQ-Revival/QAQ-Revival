//! Errors carry a message for the user. A code or a cancellation travels with them when
//! a caller has to tell cases apart.

pub use anyhow::{Context, Error, Result, anyhow, bail, ensure};
use std::fmt;

#[derive(Debug)]
struct Coded {
    code: &'static str,
    message: String,
}

impl fmt::Display for Coded {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for Coded {}

const CANCELED: &str = "canceled";

/// An error with a code, the counterpart of `Object.assign(Error(message), { code })`.
pub fn coded(code: &'static str, message: impl Into<String>) -> Error {
    Coded { code, message: message.into() }.into()
}

/// The error of an operation the user stopped.
pub fn canceled() -> Error {
    coded(CANCELED, crate::t!("desktop.canceled"))
}

pub fn error_code(error: &Error) -> Option<&'static str> {
    error.downcast_ref::<Coded>().map(|coded| coded.code)
}

pub fn is_canceled(error: &Error) -> bool {
    error_code(error) == Some(CANCELED)
}
