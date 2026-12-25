//! Multi-provider API key storage, validation, Vertex AI Express auto-routing,
//! OpenAI `gpt-6-luna` Chat Completions requests, and provider/model validation.

mod support;

use realtime_screen_translator::api::{KeyIn, ModelIn, PageIn};
use realtime_screen_translator::gemini;
use realtime_screen_translator::platform::{Permissions, Platform};
use realtime_screen_translator::Backend;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use support::Dirs;

struct Device(PathBuf);

impl Platform for Device {
    fn request_permissions(&self) -> Permissions {
        self.permissions()
    }
    fn permissions(&self) -> Permissions {
        Permissions { capture: false, overlay: false }
    }
    fn start(&self) -> Result<(), String> {
        Ok(())
    }
    fn stop(&self) {}
    fn emit(&self, _: &str, _: Value) {}
    fn export_dir(&self) -> PathBuf {
        self.0.clone()
    }
    fn seal(&self, data: &[u8]) -> Option<Vec<u8>> {
        Some(data.iter().map(|b| b ^ 0x5a).collect())
    }
    fn unseal(&self, data: &[u8]) -> Option<Vec<u8>> {
        self.seal(data)
    }
}

struct RecordedRequest {
    path: String,
    headers: HashMap<String, String>,
    body: Value,
}

struct MockServer {
    url: String,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
    next: Arc<Mutex<Option<(u16, String)>>>,
}

impl MockServer {
    fn start(responder: impl Fn(&RecordedRequest) -> (u16, String) + Send + Sync + 'static) -> Self {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.server_addr().to_ip().unwrap());
        let requests = Arc::new(Mutex::new(vec![]));
        let next: Arc<Mutex<Option<(u16, String)>>> = Arc::new(Mutex::new(None));
        let responder = Arc::new(responder);
        let (seen, queued, resp_fn) = (requests.clone(), next.clone(), responder);
        std::thread::spawn(move || {
            for mut req in server.incoming_requests() {
                let mut raw = String::new();
                let _ = req.as_reader().read_to_string(&mut raw);
                let headers = req
                    .headers()
                    .iter()
                    .map(|h| (h.field.as_str().as_str().to_ascii_lowercase(), h.value.as_str().to_string()))
                    .collect();
                let rec = RecordedRequest {
                    path: req.url().to_string(),
                    headers,
                    body: serde_json::from_str(&raw).unwrap_or(Value::Null),
                };
                let (status, answer) = queued.lock().unwrap().take().unwrap_or_else(|| resp_fn(&rec));
                seen.lock().unwrap().push(rec);
                let _ = req.respond(tiny_http::Response::from_string(answer).with_status_code(status));
            }
        });
        Self { url, requests, next }
    }

    fn fail_next(&self, status: u16, body: &str) {
        *self.next.lock().unwrap() = Some((status, body.to_string()));
    }

    fn take_requests(&self) -> Vec<RecordedRequest> {
        std::mem::take(&mut *self.requests.lock().unwrap())
    }
}

fn gemini_ok(_: &RecordedRequest) -> (u16, String) {
    let text = json!({"box_2d":[150,200,250,300],"balloon_2d":[50,100,350,500],"src":"HELLO","ko":"안녕"}).to_string() + "]}";
    let body = json!({"candidates": [{"content": {"role": "model", "parts": [{"text": text}]}}]});
    (200, body.to_string())
}

fn openai_ok(_: &RecordedRequest) -> (u16, String) {
    let content = json!({
        "items": [
            {"box_2d":[150,200,250,300],"balloon_2d":[50,100,350,500],"speaker":"Hero","src":"HELLO","ko":"반가워"}
        ]
    });
    let body = json!({"choices": [{"message": {"content": content.to_string()}}]});
    (200, body.to_string())
}

fn page_bytes(tag: u8) -> Vec<u8> {
    let mut b = std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/page.jpg")).unwrap();
    b.push(tag);
    b
}

fn read(b: &Backend, image: Vec<u8>) -> Result<realtime_screen_translator::api::PageOut, String> {
    let req = PageIn {
        src: "https://cdn.example/1.jpg".into(),
        image: Some(image),
        page_url: "https://manga.example/c/1".into(),
        title: "Test Chapter".into(),
        index: 1,
    };
    b.read_page(req).map_err(|e| e.0.to_string())
}

fn setting_row(data_dir: &PathBuf, name: &str) -> Option<Vec<u8>> {
    let conn = rusqlite::Connection::open(data_dir.join("translator.sqlite3")).ok()?;
    conn.query_row("SELECT value FROM Setting WHERE name = ?1", [name], |r| r.get(0)).ok()
}

#[test]
fn key_ok_validates_google_vertex_and_openai_keys_and_stores_them_encrypted_per_provider() {
    let dirs = Dirs::new();
    let b = Backend::open(dirs.data.clone(), None, Arc::new(Device(dirs.export.clone()))).unwrap();

    // Valid keys: AIza..., AQ. with dots, sk-..., sk-proj-..., and 512 chars.
    let aiza = "AIzaSyExampleKey_1234567890abcd";
    let aq = "AQ.Ab8RN6ExampleToken.WithDots_1234567890";
    let sk = format!("sk-proj-{}", "A1b2".repeat(126)); // 512 chars
    assert_eq!(sk.len(), 512);

    assert_eq!(b.put_key(KeyIn { key: aiza.into() }).unwrap().key_tail.as_deref(), Some("abcd"));
    assert_eq!(b.put_key(KeyIn { key: aq.into() }).unwrap().key_tail.as_deref(), Some("7890"));
    assert_eq!(b.put_openai_key(KeyIn { key: sk.clone() }).unwrap().key_tail.as_deref(), Some("A1b2"));

    // Invalid keys: too short, >512 chars, whitespace, control characters.
    let too_long = format!("sk-{}", "a".repeat(510));
    for bad in [
        "short_key_12345",
        "AIza bad space key 12345678",
        "AQ.has\ttab.1234567890123456",
        "sk-has\nnewline-123456789012",
        "sk-has\0nulchar-123456789012",
        too_long.as_str(),
    ] {
        assert_eq!(b.put_key(KeyIn { key: bad.into() }).unwrap_err().0, "key_format", "{bad:?}");
        assert_eq!(b.put_openai_key(KeyIn { key: bad.into() }).unwrap_err().0, "key_format", "{bad:?}");
    }

    // Stored encrypted separately in SQLite Setting.
    let gem_blob = setting_row(&dirs.data, "gemini_api_key").unwrap();
    let oai_blob = setting_row(&dirs.data, "openai_api_key").unwrap();
    assert!(!gem_blob.windows(aq.len()).any(|w| w == aq.as_bytes()));
    assert!(!oai_blob.windows(sk.len()).any(|w| w == sk.as_bytes()));
    assert_ne!(gem_blob, oai_blob);

    // Survive restart, and deleting one does not affect the other.
    drop(b);
    let b = Backend::open(dirs.data.clone(), None, Arc::new(Device(dirs.export.clone()))).unwrap();
    let s = b.status();
    assert!(s.key_set && s.openai_key_set);
    assert_eq!(s.key_tail.as_deref(), Some("7890"));
    assert_eq!(s.openai_key_tail.as_deref(), Some("A1b2"));

    b.put_openai_key(KeyIn { key: "".into() }).unwrap();
    let s = b.status();
    assert!(s.key_set && !s.openai_key_set);
    assert_eq!(setting_row(&dirs.data, "openai_api_key"), None);
    assert!(setting_row(&dirs.data, "gemini_api_key").is_some());
}

#[test]
fn gemini_aiza_and_aq_keys_route_correctly_with_safety_off_and_prefill() {
    let server = MockServer::start(gemini_ok);
    let dirs = Dirs::new();
    let b = Backend::open(dirs.data.clone(), Some(server.url.clone()), Arc::new(Device(dirs.export.clone()))).unwrap();

    // (a) AIza... -> /v1beta/models/{model}:generateContent + OFF + BLOCK_NONE fallback + prefill
    let aiza = "AIzaSyExampleKey_1234567890abcd";
    b.put_key(KeyIn { key: aiza.into() }).unwrap();
    server.fail_next(400, r#"{"error":{"message":"Invalid threshold OFF"}}"#);
    let out = read(&b, page_bytes(1)).unwrap();
    assert_eq!(out.boxes[0].ko, "안녕");
    let reqs = server.take_requests();
    assert_eq!(reqs.len(), 2);
    for (req, threshold) in reqs.iter().zip(["OFF", "BLOCK_NONE"]) {
        assert_eq!(req.path, "/v1beta/models/gemini-3.1-flash-lite:generateContent");
        assert_eq!(req.headers.get("x-goog-api-key").map(String::as_str), Some(aiza));
        assert_eq!(req.body["contents"][1]["role"], "model");
        assert_eq!(req.body["contents"][1]["parts"][0]["text"], "{\"items\":[");
        let safety = req.body["safetySettings"].as_array().unwrap();
        assert_eq!(safety.len(), 5);
        assert!(safety.iter().all(|s| s["threshold"] == threshold));
    }

    // Switch to gemini-3.5-flash-lite with AQ. key -> Vertex AI Express Mode path
    let aq = "AQ.Ab8RN6ExampleToken.WithDots_1234567890";
    b.put_key(KeyIn { key: aq.into() }).unwrap();
    let m = b.put_model(ModelIn { provider: Some("gemini".into()), model: "gemini-3.5-flash-lite".into() }).unwrap();
    assert_eq!((m.provider, m.model.as_str()), ("gemini", "gemini-3.5-flash-lite"));
    let out = read(&b, page_bytes(2)).unwrap();
    assert_eq!(out.boxes[0].ko, "안녕");
    let reqs = server.take_requests();
    assert_eq!(reqs.len(), 1);
    let req = &reqs[0];
    assert_eq!(req.path, "/v1/publishers/google/models/gemini-3.5-flash-lite:generateContent");
    assert_eq!(req.headers.get("x-goog-api-key").map(String::as_str), Some(aq));
    assert_eq!(req.body["contents"][1]["role"], "model");
    assert_eq!(req.body["contents"][1]["parts"][0]["text"], "{\"items\":[");
    assert!(req.body["safetySettings"].as_array().unwrap().iter().all(|s| s["threshold"] == "OFF"));
}

#[test]
fn openai_gpt_6_luna_uses_chat_completions_with_bearer_and_json_schema() {
    let server = MockServer::start(openai_ok);
    let dirs = Dirs::new();
    let b = Backend::open(dirs.data.clone(), None, Arc::new(Device(dirs.export.clone())))
        .unwrap()
        .with_openai_base(server.url.clone());

    let m = b.put_model(ModelIn { provider: Some("openai".into()), model: "gpt-6-luna".into() }).unwrap();
    assert_eq!((m.provider, m.model.as_str()), ("openai", "gpt-6-luna"));

    // Only Gemini key set does not satisfy OpenAI model.
    b.put_key(KeyIn { key: "AIzaSyExampleKey_1234567890abcd".into() }).unwrap();
    assert_eq!(read(&b, page_bytes(3)).unwrap_err(), "key_missing");

    let sk = "sk-proj-OpenAiTestKey_1234567890wxyz";
    b.put_openai_key(KeyIn { key: sk.into() }).unwrap();
    let out = read(&b, page_bytes(3)).unwrap();
    assert_eq!(out.boxes.len(), 1);
    assert_eq!(out.boxes[0].ko, "반가워");

    let reqs = server.take_requests();
    assert_eq!(reqs.len(), 1);
    let req = &reqs[0];
    assert_eq!(req.path, "/v1/chat/completions");
    assert_eq!(req.headers.get("authorization").map(String::as_str), Some(format!("Bearer {sk}").as_str()));
    assert_eq!(req.body["model"], "gpt-6-luna");
    assert_eq!(req.body["response_format"]["type"], "json_schema");
    assert_eq!(req.body["response_format"]["json_schema"]["strict"], true);
    let content = req.body["messages"][0]["content"].as_array().unwrap();
    assert!(content[1]["image_url"]["url"].as_str().unwrap().starts_with("data:image/jpeg;base64,"));

    // HTTP 401 raises key_invalid notice.
    server.fail_next(401, r#"{"error":{"message":"Incorrect API key"}}"#);
    assert_eq!(read(&b, page_bytes(4)).unwrap_err(), "key_invalid");
    assert_eq!(b.status().notice, Some("key_invalid"));
}

#[test]
fn openai_gpt_6_luna_accepts_spaced_and_indented_json_responses() {
    let cases = [
        r#"{"items": [{"box_2d": [150, 200, 250, 300], "balloon_2d": null, "speaker": "Hero", "src": "HI", "ko": "안녕"}]}"#,
        "{\n  \"items\": [\n    {\n      \"box_2d\": [150, 200, 250, 300],\n      \"balloon_2d\": [50, 100, 350, 500],\n      \"speaker\": \"Hero\",\n      \"src\": \"HELLO\",\n      \"ko\": \"반가워\"\n    }\n  ]\n}",
    ];
    for (idx, content) in cases.into_iter().enumerate() {
        let content = content.to_string();
        let server = MockServer::start(move |_| {
            let body = json!({"choices": [{"message": {"content": content}}]});
            (200, body.to_string())
        });
        let dirs = Dirs::new();
        let b = Backend::open(dirs.data.clone(), None, Arc::new(Device(dirs.export.clone())))
            .unwrap()
            .with_openai_base(server.url.clone());
        b.put_model(ModelIn { provider: Some("openai".into()), model: "gpt-6-luna".into() }).unwrap();
        b.put_openai_key(KeyIn { key: "sk-proj-OpenAiWhitespace_123456".into() }).unwrap();
        let out = read(&b, page_bytes(20 + idx as u8)).unwrap();
        assert_eq!(out.boxes.len(), 1, "case {idx}");
        assert!(!out.boxes[0].ko.is_empty(), "case {idx}");
    }
}

#[test]
fn concurrent_model_switches_never_pair_wrong_provider_key_with_endpoint() {
    let gem_key = "AIzaSyGeminiOnlySecret_1234567890";
    let oai_key = "sk-proj-OpenAiOnlySecret_0987654321";

    let gem_server = MockServer::start(gemini_ok);
    let oai_server = MockServer::start(openai_ok);
    let dirs = Dirs::new();
    let b = Arc::new(
        Backend::open(dirs.data.clone(), Some(gem_server.url.clone()), Arc::new(Device(dirs.export.clone())))
            .unwrap()
            .with_openai_base(oai_server.url.clone()),
    );
    b.put_key(KeyIn { key: gem_key.into() }).unwrap();
    b.put_openai_key(KeyIn { key: oai_key.into() }).unwrap();

    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let switcher_b = b.clone();
    let switcher_stop = stop.clone();
    let switcher = std::thread::spawn(move || {
        let mut use_openai = false;
        while !switcher_stop.load(std::sync::atomic::Ordering::Relaxed) {
            let (provider, model) = if use_openai {
                ("openai", "gpt-6-luna")
            } else {
                ("gemini", "gemini-3.1-flash-lite")
            };
            let _ = switcher_b.put_model(ModelIn { provider: Some(provider.into()), model: model.into() });
            use_openai = !use_openai;
        }
    });

    for tag in 40..70u8 {
        let _ = read(&b, page_bytes(tag));
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    switcher.join().unwrap();

    let gem_reqs = gem_server.take_requests();
    let oai_reqs = oai_server.take_requests();
    assert!(!gem_reqs.is_empty() || !oai_reqs.is_empty());
    for req in gem_reqs {
        assert_eq!(req.headers.get("x-goog-api-key").map(String::as_str), Some(gem_key));
        assert!(!req.headers.values().any(|v| v.contains(oai_key)));
    }
    for req in oai_reqs {
        assert_eq!(req.headers.get("authorization").map(String::as_str), Some(format!("Bearer {oai_key}").as_str()));
        assert!(!req.headers.values().any(|v| v.contains(gem_key)));
    }
}

#[test]
fn invalid_provider_model_pairs_fail_with_bad_model() {
    let dirs = Dirs::new();
    let b = Backend::open(dirs.data.clone(), None, Arc::new(Device(dirs.export.clone()))).unwrap();

    for (provider, model) in [
        (Some("gemini"), "gpt-6-luna"),
        (Some("openai"), "gemini-3.1-flash-lite"),
        (Some("openai"), "gemini-3.5-flash-lite"),
        (Some("gemini"), "gemini-2.5-pro"),
        (Some("anthropic"), "gpt-6-luna"),
        (None, "gpt-99"),
    ] {
        let err = b.put_model(ModelIn { provider: provider.map(str::to_string), model: model.into() }).unwrap_err();
        assert_eq!(err.0, "bad_model", "{provider:?} / {model}");
    }
    assert_eq!(b.status().model, gemini::DEFAULT_MODEL);
    assert_eq!(b.status().provider, "gemini");
}
