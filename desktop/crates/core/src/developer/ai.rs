//! Name and tag suggestions from a chat model.
//!
//! The service is described by a `.env` file next to the development checkout. It names one or
//! two providers; each is tried in the OpenAI form first and in the Anthropic form second.

use crate::prelude::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatRole {
    System,
    #[default]
    User,
    Assistant,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatPart {
    Text(String),
    /// A `data:` or `https:` address.
    Image(String),
}

#[derive(Clone, Debug, Default)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub parts: Vec<ChatPart>,
}

impl ChatMessage {
    pub fn user(text: impl Into<String>, image: Option<String>) -> Self {
        let mut parts = vec![ChatPart::Text(text.into())];
        parts.extend(image.map(ChatPart::Image));
        Self { role: ChatRole::User, parts }
    }
}

#[derive(Clone, Debug)]
pub struct SuggestRequest {
    pub messages: Vec<ChatMessage>,
    pub max_tokens: u32,
    /// Asks for an answer that is one JSON object.
    pub json_object: bool,
    pub temperature: Option<f64>,
}

impl Default for SuggestRequest {
    fn default() -> Self {
        Self { messages: Vec::new(), max_tokens: 1000, json_object: false, temperature: None }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub content: String,
    pub request_id: String,
    pub provider: String,
    pub attempt: String,
    pub elapsed_ms: u64,
}

/// One suggested name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NameSuggestion {
    pub character: String,
    pub mod_name: String,
    pub full_name: String,
}

/// The names of one style.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NameGroup {
    pub style: String,
    pub label: String,
    pub items: Vec<NameSuggestion>,
}

/// What a model suggested for a Mod, as `ai-suggest-cache.json` keeps it by folder path.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModSuggestions {
    pub groups: Vec<NameGroup>,
    pub tags: Vec<String>,
    pub all_tags: Vec<String>,
    pub new_tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_at: Option<String>,
}

/// Asks the configured providers in turn and returns the first usable answer.
pub fn suggest(_request: &SuggestRequest) -> Result<Suggestion> {
    todo!()
}

pub fn save_suggestions(_mod_path: &Path, _suggestions: ModSuggestions) -> Result<()> {
    todo!()
}

pub fn suggestions(_mod_path: &Path) -> Option<ModSuggestions> {
    todo!()
}
