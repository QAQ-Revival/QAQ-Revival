//! Requests to other computers. They block; a [`CancelToken`](crate::task::CancelToken) ends
//! them early.
//!
//! ```ignore
//! let release: Release = net::get(url).header("Accept", "application/vnd.github+json").json()?;
//! net::download_to_file(url, &file, DownloadOptions::default().sha256(hash), |done, total| {}, &cancel)?;
//! ```

mod client;
mod download;
pub mod errors;
pub mod qaqm;
pub mod session;
#[cfg(test)]
pub mod testing;

pub use client::{Fetch, client, client_without_redirects, fetch, get, post_json, user_agent};
pub use download::{DownloadOptions, Downloaded, copy_body, download_to_file, save_body};
pub use reqwest::{Method, StatusCode, Url, blocking::Response};
