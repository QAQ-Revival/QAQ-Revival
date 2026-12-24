//! Why something did not work, in words for the user.

use qaqr_core::{api::sites::verify_url, error::Error, net::errors::is_network_failure};
use qaqr_ui::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub message: SharedString,
    /// The words of the transport, for a tooltip.
    pub detail: Option<SharedString>,
    /// Where the user has to sign in or pass a verification first.
    pub verify: Option<SharedString>,
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        let raw = error.to_string();
        let verify = verify_url(&error).map(|url| SharedString::from(url.to_owned()));
        if is_network_failure(&error) {
            let detail = Some(format!("{error:#}").into());
            return Self { message: t!("downloads.errors.network").into(), detail, verify };
        }
        let message = if raw.trim().is_empty() { t!("common.errors.unknown") } else { raw };
        Self { message: message.into(), detail: None, verify }
    }
}
