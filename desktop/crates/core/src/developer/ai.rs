//! Name and tag suggestions from a chat model.
//!
//! The service is described by a `.env` file next to the development checkout. It names one or
//! two providers; each is tried in the OpenAI form first and in the Anthropic form second.

use std::{
    collections::BTreeMap,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use reqwest::blocking::RequestBuilder;

use crate::{net::client, prelude::*, support::json_store};

const SUGGEST_TIMEOUT: Duration = Duration::from_secs(120);
const PROVIDER_TIMEOUT: Duration = Duration::from_secs(60);
const SHORTEST_REQUEST: Duration = Duration::from_secs(1);
/// Answers of a service that speaks another dialect; the next form of the request may work.
const DIALECT_STATUSES: [u16; 5] = [400, 404, 405, 415, 422];
const IMAGE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];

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

#[derive(Clone, Debug, PartialEq, Eq)]
struct Provider {
    label: &'static str,
    base_url: String,
    api_key: String,
    model: String,
}

/// `https://host` stands for `https://host/v1`.
fn normalize_base_url(value: &str) -> String {
    let raw = value.trim().trim_end_matches('/');
    match url::Url::parse(raw) {
        Ok(mut address) if matches!(address.path(), "" | "/") => {
            address.set_path("/v1");
            address.to_string().trim_end_matches('/').to_owned()
        }
        Ok(address) => address.to_string().trim_end_matches('/').to_owned(),
        Err(_) => raw.to_owned(),
    }
}

fn parse_env(text: &str) -> BTreeMap<String, String> {
    let lines = text.trim_start_matches('\u{feff}').lines().map(str::trim);
    lines
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| line.split_once('='))
        .filter(|(key, _)| !key.is_empty())
        .map(|(key, value)| {
            let value = value.trim();
            let value = value.strip_prefix(['\'', '"']).unwrap_or(value);
            (key.trim().to_owned(), value.strip_suffix(['\'', '"']).unwrap_or(value).to_owned())
        })
        .collect()
}

fn providers(settings: &BTreeMap<String, String>) -> Vec<Provider> {
    let setting = |names: [&str; 2]| {
        names.iter().filter_map(|name| settings.get(*name)).find(|value| !value.is_empty()).cloned()
    };
    let model = setting(["model", "AI_MODEL"]).unwrap_or_else(|| "gpt-4o".into());
    let provider = |label, base_url: Option<String>, api_key: Option<String>, model| {
        let base_url = normalize_base_url(&base_url?);
        (!base_url.is_empty()).then_some(Provider { label, base_url, api_key: api_key?, model })
    };
    let second_model = setting(["model_2", "AI_MODEL_2"]).unwrap_or_else(|| model.clone());
    [
        provider("primary", setting(["baseURL", "AI_API_BASE"]), setting(["apiKEY", "AI_API_KEY"]), model),
        provider(
            "secondary",
            setting(["baseURL_2", "AI_API_BASE_2"]),
            setting(["apiKEY_2", "AI_API_KEY_2"]),
            second_model,
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn configured_providers() -> Vec<Provider> {
    let folders = match paths::repository() {
        Some(repository) => [Some(repository.into()), Some(repository.join("app")), repository.parent().map(Path::to_owned)],
        None => {
            let resources = paths::resources_dir();
            [Some(resources.into()), Some(resources.join("app")), Some(paths::install_dir().into())]
        }
    };
    for file in folders.into_iter().flatten().map(|folder| folder.join(".env")) {
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        let providers = providers(&parse_env(&text));
        if !providers.is_empty() {
            info!("AI: {} providers from {}", providers.len(), file.display());
            return providers;
        }
    }
    Vec::new()
}

struct Image {
    url: String,
    /// The type and the base64 text of a `data:` address.
    data: Option<(String, String)>,
}

fn usable_image(url: &str) -> Option<Image> {
    let url = url.trim();
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Some(Image { url: url.to_owned(), data: None });
    }
    let (media_type, data) = url.strip_prefix("data:")?.split_once(";base64,")?;
    let media_type = match media_type.to_ascii_lowercase() {
        alias if alias == "image/jpg" => "image/jpeg".to_owned(),
        other => other,
    };
    if data.is_empty() || !IMAGE_TYPES.contains(&media_type.as_str()) {
        return None;
    }
    Some(Image { url: format!("data:{media_type};base64,{data}"), data: Some((media_type, data.to_owned())) })
}

/// The content of a message, a plain text unless an image goes along. Nothing when it is empty.
fn content(message: &ChatMessage, images: bool, image: impl Fn(Image) -> Option<Value>) -> Option<Value> {
    let mut parts = Vec::new();
    let mut texts = Vec::new();
    let mut has_image = false;
    for part in &message.parts {
        match part {
            ChatPart::Text(text) if text.is_empty() => {}
            ChatPart::Text(text) => {
                texts.push(text.as_str());
                parts.push(json!({ "type": "text", "text": text }));
            }
            ChatPart::Image(url) if images => {
                if let Some(part) = usable_image(url).and_then(&image) {
                    has_image = true;
                    parts.push(part);
                }
            }
            ChatPart::Image(_) => {}
        }
    }
    if has_image {
        return Some(parts.into());
    }
    let text = texts.join("\n");
    (!text.trim().is_empty()).then(|| text.into())
}

fn openai_body(request: &SuggestRequest, model: &str, form: Form) -> Option<Value> {
    let messages: Vec<_> = request
        .messages
        .iter()
        .filter_map(|message| {
            let content =
                content(message, form.images, |image| Some(json!({ "type": "image_url", "image_url": { "url": image.url } })))?;
            Some(json!({ "role": message.role, "content": content }))
        })
        .collect();
    if messages.is_empty() {
        return None;
    }
    let mut body = json!({ "model": model, "messages": messages, "stream": true });
    if form.json_object {
        body["response_format"] = json!({ "type": "json_object" });
    }
    if let Some(temperature) = request.temperature {
        body["temperature"] = json!(temperature);
    }
    if request.max_tokens > 0 {
        let name =
            if model.to_lowercase().starts_with("gpt-5") { "max_completion_tokens" } else { "max_tokens" };
        body[name] = json!(request.max_tokens);
    }
    Some(body)
}

fn anthropic_body(request: &SuggestRequest, model: &str, images: bool) -> Value {
    let mut system = Vec::new();
    let mut messages = Vec::new();
    for message in &request.messages {
        if message.role == ChatRole::System {
            system.extend(message.parts.iter().filter_map(|part| match part {
                ChatPart::Text(text) => Some(text.as_str()),
                ChatPart::Image(_) => None,
            }));
            continue;
        }
        let content = content(message, images, |image| {
            let (media_type, data) = image.data?;
            Some(json!({ "type": "image", "source": { "type": "base64", "media_type": media_type, "data": data } }))
        });
        if let Some(content) = content {
            messages.push(json!({ "role": message.role, "content": content }));
        }
    }
    let max_tokens = if request.max_tokens > 0 { request.max_tokens } else { 1000 };
    let mut body = json!({ "model": model, "messages": messages, "max_tokens": max_tokens });
    if !system.is_empty() {
        body["system"] = system.join("\n").into();
    }
    body
}

fn text_of(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| part["text"].as_str().filter(|text| !text.is_empty()).or_else(|| part["content"].as_str()))
            .collect(),
        _ => String::new(),
    }
}

fn first_text(values: &[&Value]) -> String {
    values.iter().map(|value| text_of(value)).find(|text| !text.is_empty()).unwrap_or_default()
}

/// The answer in a stream of `data:` lines, or in one JSON document from a service that ignored `stream`.
fn openai_answer(raw: &str) -> String {
    let mut answer = String::new();
    for line in raw.lines().map(str::trim) {
        let Some(chunk) = line.strip_prefix("data: ").filter(|chunk| *chunk != "[DONE]") else { continue };
        let Ok(chunk) = serde_json::from_str::<Value>(chunk) else { continue };
        let choice = &chunk["choices"][0];
        answer += &first_text(&[&choice["delta"]["content"], &choice["message"]["content"], &choice["text"]]);
    }
    if answer.is_empty()
        && let Ok(document) = serde_json::from_str::<Value>(raw)
    {
        let choice = &document["choices"][0];
        answer = first_text(&[&choice["message"]["content"], &choice["text"]]);
    }
    answer.trim().to_owned()
}

fn anthropic_answer(raw: &str) -> Option<String> {
    let document: Value = serde_json::from_str(raw).ok()?;
    Some(text_of(&document["content"]).trim().to_owned())
}

/// The start of an error answer, without the page some gateways send.
fn excerpt(raw: &str, length: usize) -> String {
    let text = raw.trim();
    let lower = text.to_ascii_lowercase();
    if lower.contains("<!doctype html") || lower.contains("<html") {
        return "HTML error page".into();
    }
    text.chars().take(length).collect()
}

/// Why one request gave nothing.
struct Failure {
    message: String,
    /// Another form of the request may work.
    try_other_form: bool,
}

impl Failure {
    fn new(message: String) -> Self {
        Self { message, try_other_form: false }
    }
    fn of_form(message: String) -> Self {
        Self { message, try_other_form: true }
    }
}

struct Answer {
    status: reqwest::StatusCode,
    html: bool,
    raw: String,
}

fn send(request: RequestBuilder, body: &Value, deadline: Instant) -> Result<Answer, Failure> {
    let timeout = deadline.saturating_duration_since(Instant::now());
    if timeout < SHORTEST_REQUEST {
        return Err(Failure::new(t!("backend.developer.ai.aIRequestDeadlineExceeded")));
    }
    let answer = request.timeout(timeout).json(body).send().and_then(|response| {
        let status = response.status();
        let kind = response.headers().get(reqwest::header::CONTENT_TYPE);
        let html = kind.and_then(|kind| kind.to_str().ok()).is_some_and(|kind| kind.to_lowercase().contains("text/html"));
        Ok(Answer { status, html, raw: response.text()? })
    });
    answer.map_err(|error| {
        Failure::new(if error.is_timeout() {
            t!("backend.developer.ai.aIRequestTimedOutAfterS", ceil = timeout.as_secs_f64().ceil())
        } else {
            warn!("AI: {:#}", anyhow::Error::from(error.without_url()));
            t!("backend.developer.ai.connectionFailed")
        })
    })
}

/// One way of putting the question in the OpenAI dialect.
#[derive(Clone, Copy)]
struct Form {
    label: &'static str,
    images: bool,
    json_object: bool,
}

fn ask_openai(provider: &Provider, request: &SuggestRequest, form: Form, deadline: Instant) -> Result<String, Failure> {
    let Some(body) = openai_body(request, &provider.model, form) else {
        return Err(Failure::new(t!("backend.developer.ai.openAICompatibleRequestHasNoUsableMessages")));
    };
    let post = client().post(format!("{}/chat/completions", provider.base_url)).bearer_auth(&provider.api_key);
    let answer = send(post, &body, deadline)?;
    if answer.status.is_success() && answer.html {
        return Err(Failure::new(t!("backend.developer.ai.openAICompatibleReturnedHTMLInsteadOfAnAPIResponse")));
    }
    if !answer.status.is_success() {
        let status = answer.status.as_u16();
        let message =
            t!("backend.developer.ai.openAICompatible", status = status, devAiUpstreamBody = excerpt(&answer.raw, 200));
        return Err(Failure { message, try_other_form: DIALECT_STATUSES.contains(&status) });
    }
    match openai_answer(&answer.raw) {
        text if text.is_empty() => {
            Err(Failure::of_form(t!("backend.developer.ai.openAICompatibleReturnedEmptyContent")))
        }
        text => Ok(text),
    }
}

fn ask_anthropic(provider: &Provider, request: &SuggestRequest, images: bool, deadline: Instant) -> Result<String, Failure> {
    let post = client()
        .post(format!("{}/messages", provider.base_url))
        .header("x-api-key", &provider.api_key)
        .header("anthropic-version", "2023-06-01")
        .header("user-agent", "Mozilla/5.0");
    let answer = send(post, &anthropic_body(request, &provider.model, images), deadline)?;
    if !answer.status.is_success() {
        let status = answer.status.as_u16();
        let body = excerpt(&answer.raw, 200);
        return Err(Failure::new(t!("backend.developer.ai.anthropicMessages", status = status, devAiUpstreamBody = body)));
    }
    match anthropic_answer(&answer.raw) {
        None => Err(Failure::new(t!(
            "backend.developer.ai.anthropicMessagesReturnedInvalidJSON",
            devAiUpstreamBody = excerpt(&answer.raw, 120)
        ))),
        Some(text) if text.is_empty() => {
            Err(Failure::new(t!("backend.developer.ai.anthropicMessagesReturnedEmptyContent")))
        }
        Some(text) => Ok(text),
    }
}

/// Tries the forms a provider may understand. A failure that no other form can cure ends it.
fn ask(
    provider: &Provider,
    request: &SuggestRequest,
    deadline: Instant,
    failures: &mut Vec<String>,
) -> Option<(&'static str, String)> {
    let has_image = request.messages.iter().any(|message| message.parts.iter().any(|part| matches!(part, ChatPart::Image(_))));
    let time_left = || deadline.saturating_duration_since(Instant::now()) >= SHORTEST_REQUEST;
    let mut fail = |dialect: &str, form: &str, failure: &Failure| {
        warn!("AI: {} {dialect} {form}: {}", provider.label, failure.message);
        failures.push(format!("{} {dialect} {form}: {}", provider.label, failure.message));
    };
    let mut forms = vec![Form { label: "primary", images: true, json_object: request.json_object }];
    if request.json_object {
        forms.push(Form { label: "without response_format", images: true, json_object: false });
    }
    if has_image {
        forms.push(Form { label: "text only", images: false, json_object: false });
    }
    for form in forms {
        match ask_openai(provider, request, form, deadline) {
            Ok(content) => return Some((form.label, content)),
            Err(failure) => {
                fail("OpenAI-compatible", form.label, &failure);
                if !failure.try_other_form || !time_left() {
                    return None;
                }
            }
        }
    }
    for (label, attempt, images) in [("primary", "anthropic-primary", true), ("text only", "anthropic-text-only", false)] {
        if !images && !(has_image && time_left()) {
            break;
        }
        match ask_anthropic(provider, request, images, deadline) {
            Ok(content) => return Some((attempt, content)),
            Err(failure) => fail("Anthropic Messages", label, &failure),
        }
    }
    None
}

fn ask_providers(providers: &[Provider], request: &SuggestRequest) -> Result<Suggestion> {
    static SEQUENCE: AtomicU32 = AtomicU32::new(0);
    ensure!(!request.messages.is_empty(), t!("backend.developer.ai.messagesEmpty"));
    let started = Instant::now();
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1;
    let request_id = format!("{}-{sequence}", chrono::Utc::now().timestamp_millis());
    let mut failures = Vec::new();
    for provider in providers {
        let deadline = (started + SUGGEST_TIMEOUT).min(Instant::now() + PROVIDER_TIMEOUT);
        if let Some((attempt, content)) = ask(provider, request, deadline, &mut failures) {
            let elapsed_ms = started.elapsed().as_millis() as u64;
            info!("AI {request_id}: {} answered as {attempt} after {elapsed_ms} ms", provider.label);
            return Ok(Suggestion {
                content,
                request_id,
                provider: provider.label.into(),
                attempt: format!("{}/{attempt}", provider.label),
                elapsed_ms,
            });
        }
    }
    let detail: String = failures.join("; ").chars().take(500).collect();
    bail!(t!("backend.developer.ai.requestFailed", detail = detail))
}

/// Asks the configured providers in turn and returns the first usable answer.
pub fn suggest(request: &SuggestRequest) -> Result<Suggestion> {
    let providers = configured_providers();
    ensure!(!providers.is_empty(), t!("backend.developer.ai.configurationMissing"));
    ask_providers(&providers, request)
}

/// `ai-suggest-cache.json`, read once.
static CACHE: Mutex<Option<Map<String, Value>>> = Mutex::new(None);

fn with_cache<R>(work: impl FnOnce(&mut Map<String, Value>) -> R) -> R {
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    work(cache.get_or_insert_with(|| json_store::read(&cache_file()).unwrap_or_default()))
}

fn cache_file() -> PathBuf {
    paths::profile_dir().join("ai-suggest-cache.json")
}

pub fn save_suggestions(mod_path: &Path, mut suggestions: ModSuggestions) -> Result<()> {
    suggestions.saved_at = Some(super::now());
    let suggestions = serde_json::to_value(suggestions)?;
    with_cache(|cache| {
        cache.insert(mod_path.to_string_lossy().into_owned(), suggestions);
        json_store::write_pretty(&cache_file(), cache)
    })
}

pub fn suggestions(mod_path: &Path) -> Option<ModSuggestions> {
    let found = with_cache(|cache| cache.get(&*mod_path.to_string_lossy()).cloned())?;
    serde_json::from_value(found).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread,
    };

    const PIXEL: &str = "data:image/JPG;base64,AAAA";

    #[test]
    fn the_env_file_describes_one_or_two_providers() {
        let text = "\u{feff}# keys\nAI_API_BASE = \"https://one.example/\"\r\nAI_API_KEY='k1'\nAI_MODEL=m1\nbaseURL_2=https://two.example/api\napiKEY_2=k=2\nbroken\n";
        let found = providers(&parse_env(text));
        let summary: Vec<_> =
            found.iter().map(|item| (item.label, item.base_url.as_str(), item.api_key.as_str(), item.model.as_str())).collect();
        assert_eq!(
            summary,
            [("primary", "https://one.example/v1", "k1", "m1"), ("secondary", "https://two.example/api", "k=2", "m1")]
        );
        assert!(providers(&parse_env("AI_API_BASE=https://one.example")).is_empty(), "a key is required");
    }

    #[test]
    fn both_dialects_carry_usable_images_and_plain_texts() {
        let request = SuggestRequest {
            messages: vec![
                ChatMessage { role: ChatRole::System, parts: vec![ChatPart::Text("rules".into())] },
                ChatMessage::user("look", Some(PIXEL.into())),
                ChatMessage::user("bitmap", Some("data:image/bmp;base64,AAAA".into())),
                ChatMessage::user(" ", None),
            ],
            json_object: true,
            ..Default::default()
        };
        let form = Form { label: "", images: true, json_object: true };
        let body = openai_body(&request, "GPT-5-mini", form).unwrap();
        assert_eq!(
            body["messages"],
            json!([
                { "role": "system", "content": "rules" },
                { "role": "user", "content": [
                    { "type": "text", "text": "look" },
                    { "type": "image_url", "image_url": { "url": "data:image/jpeg;base64,AAAA" } }
                ] },
                { "role": "user", "content": "bitmap" }
            ])
        );
        assert_eq!((&body["max_completion_tokens"], &body["max_tokens"]), (&json!(1000), &Value::Null));
        let body = anthropic_body(&request, "m", true);
        assert_eq!(body["system"], "rules");
        assert_eq!(body["messages"][0]["content"][1]["source"]["media_type"], "image/jpeg");
        assert_eq!(anthropic_body(&request, "m", false)["messages"][0]["content"], "look");
    }

    #[test]
    fn answers_are_read_from_streams_documents_and_content_parts() {
        let stream = "data: {\"choices\":[{\"delta\":{\"content\":\"[1\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":[{\"text\":\",2]\"}]}}]}\ndata: [DONE]\n";
        assert_eq!(openai_answer(stream), "[1,2]");
        assert_eq!(openai_answer(r#"{"choices":[{"message":{"content":" x "}}]}"#), "x");
        assert_eq!(anthropic_answer(r#"{"content":[{"type":"text","text":"a"},{"text":"b"}]}"#).unwrap(), "ab");
        assert_eq!(excerpt(" <!DOCTYPE html><p>", 200), "HTML error page");
    }

    /// Answers each request with the next status and body, and returns the request bodies.
    fn server(answers: Vec<(u16, &'static str)>) -> (String, thread::JoinHandle<Vec<(String, Value)>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let worker = thread::spawn(move || {
            let mut requests = Vec::new();
            for (status, body) in answers {
                let mut stream = BufReader::new(listener.accept().unwrap().0);
                let (mut first, mut length) = (String::new(), 0);
                stream.read_line(&mut first).unwrap();
                loop {
                    let mut line = String::new();
                    stream.read_line(&mut line).unwrap();
                    if line.trim().is_empty() {
                        break;
                    }
                    if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                }
                let mut bytes = vec![0; length];
                stream.read_exact(&mut bytes).unwrap();
                requests.push((first.split(' ').nth(1).unwrap().to_owned(), serde_json::from_slice(&bytes).unwrap()));
                let size = body.len();
                write!(stream.get_mut(), "HTTP/1.1 {status} X\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n{body}")
                    .unwrap();
            }
            requests
        });
        (address, worker)
    }

    #[test]
    fn a_provider_is_asked_in_simpler_forms_before_the_next_one() {
        let request = SuggestRequest {
            messages: vec![ChatMessage::user("name it", Some(PIXEL.into()))],
            json_object: true,
            ..Default::default()
        };
        let provider = |label, base_url: &str| Provider {
            label,
            base_url: normalize_base_url(base_url),
            api_key: "k".into(),
            model: "m".into(),
        };
        let (first, first_worker) = server(vec![(400, "no format"), (422, "no images"), (500, "down")]);
        let (second, second_worker) = server(vec![(200, r#"{"choices":[{"message":{"content":"ok"}}]}"#)]);
        let answer = ask_providers(&[provider("primary", &first), provider("secondary", &second)], &request).unwrap();
        assert_eq!((answer.content.as_str(), answer.attempt.as_str()), ("ok", "secondary/primary"));
        let asked = first_worker.join().unwrap();
        assert_eq!(asked.iter().map(|item| item.0.as_str()).collect::<Vec<_>>(), ["/v1/chat/completions"; 3]);
        assert_eq!(asked[1].1["response_format"], Value::Null);
        assert_eq!(asked[2].1["messages"][0]["content"], "name it");
        second_worker.join().unwrap();

        let (address, worker) = server(vec![(404, ""), (200, r#"{"content":"hello"}"#)]);
        let plain = SuggestRequest { messages: vec![ChatMessage::user("name it", None)], ..Default::default() };
        let answer = ask_providers(&[provider("primary", &address)], &plain).unwrap();
        assert_eq!((answer.content.as_str(), answer.attempt.as_str()), ("hello", "primary/anthropic-primary"));
        assert_eq!(worker.join().unwrap()[1].0, "/v1/messages");
    }
}
