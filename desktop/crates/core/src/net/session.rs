//! Who the user is to the QAQM server.

use serde::{Deserialize, Serialize};

/// The signed-in account. Its token goes only to the server that gave it, over HTTPS.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AuthSession {
    pub token: String,
    pub server_url: String,
    pub user_name: String,
}

impl AuthSession {
    /// Tells accounts apart without being shown: `anonymous` or the server and the token.
    pub fn identity(session: Option<&Self>) -> String {
        todo!("{session:?}")
    }
}

/// The saved account, whatever server is in use.
pub fn auth_session() -> Option<AuthSession> {
    todo!()
}

/// The saved account if it may be used with `server_url`.
pub fn auth_session_for(_server_url: &str) -> Option<AuthSession> {
    todo!()
}

/// This installation's name for itself, `clientId` of the configuration.
pub fn client_id() -> String {
    todo!()
}
