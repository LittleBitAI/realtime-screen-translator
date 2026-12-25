//! Selective multimodal Decision referee regressions and deterministic
//! balloon geometry/sizing fixes.

mod support;

use realtime_screen_translator::api::{KeyIn, ModelIn, PageIn};
use realtime_screen_translator::balloon;
use realtime_screen_translator::export::{self, Rgb};
use realtime_screen_translator::layout;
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
        Some(data.to_vec())
    }
    fn unseal(&self, data: &[u8]) -> Option<Vec<u8>> {
        Some(data.to_vec())
    }
}

#[derive(Clone)]
struct Recorded {
    path: String,
    headers: HashMap<String, String>,
    body: Value,
}

struct MockHttp {
    url: String,
    requests: Arc<Mutex<Vec<Recorded>>>,
}

impl MockHttp {
    fn start(responder: impl Fn(&Recorded) -> (u16, String) + Send + Sync + 'static) -> Self {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.server_addr().to_ip().unwrap());
        let requests = Arc::new(Mutex::new(vec![]));
        let seen = requests.clone();
        let responder = Arc::new(responder);
        std::thread::spawn(move || {
            for mut req in server.incoming_requests() {
                let mut raw = String::new();
                let _ = req.as_reader().read_to_string(&mut raw);
                let headers = req
                    .headers()
                    .iter()
                    .map(|h| (h.field.as_str().as_str().to_ascii_lowercase(), h.value.as_str().to_string()))
                    .collect();
                let rec = Recorded {
                    path: req.url().to_string(),
                    headers,
                    body: serde_json::from_str(&raw).unwrap_or(Value::Null),
                };
                let (status, answer) = responder(&rec);
                seen.lock().unwrap().push(rec);
                let _ = req.respond(tiny_http::Response::from_string(answer).with_status_code(status));
            }
        });
        Self { url, requests }
    }

    fn count(&self) -> usize {
        self.requests.lock().unwrap().len()
    }

    fn take(&self) -> Vec<Recorded> {
        std::mem::take(&mut *self.requests.lock().unwrap())
    }
}

fn read_png(b: &Backend, png: &[u8]) -> realtime_screen_translator::api::PageOut {
    b.read_page(PageIn {
        src: "https://cdn.example/page.png".into(),
        image: Some(png.to_vec()),
        page_url: "https://manga.example/c/99".into(),
        title: "Decision Test".into(),
        index: 0,
    })
    .unwrap()
}

/// Draw a synthetic manga page PNG with two white oval balloons on gray art:
/// a normal-sized balloon on the right, and a narrow/cramped vertical balloon
/// on the left (plus optional tag pixel to give each test a unique cache key).
fn cramped_page_png(tag: u8) -> Vec<u8> {
    let (w, h) = (600u32, 600u32);
    let mut img = Rgb { w, h, px: vec![120; (w * h * 3) as usize] };
    img.px[0] = tag;
    let mut put = |x: u32, y: u32, v: u8| img.px[((y * w + x) * 3) as usize..][..3].fill(v);
    for y in 0..h {
        for x in 0..w {
            let e1 = ((x as f64 - 460.0) / 100.0).powi(2) + ((y as f64 - 220.0) / 90.0).powi(2);
            // Two narrow vertical speech balloons (rx = 38, ry = 135) so verbose
            // Korean translations shrink well below the page's usual size.
            let e2 = ((x as f64 - 160.0) / 38.0).powi(2) + ((y as f64 - 300.0) / 135.0).powi(2);
            let e3 = ((x as f64 - 280.0) / 38.0).powi(2) + ((y as f64 - 300.0) / 135.0).powi(2);
            if e1 <= 1.0 || e2 <= 1.0 || e3 <= 1.0 {
                put(x, y, 255);
            } else if e1 <= 1.08 || e2 <= 1.08 || e3 <= 1.08 {
                put(x, y, 0);
            }
        }
    }
    // Hollow letters inside the right (normal) balloon (6 letters, 30 px tall
    // so page `usual_ko_px` is clearly higher than the cramped left balloons).
    for y0 in [186u32, 224] {
        for x0 in [395u32, 426, 457, 488] {
            for y in y0..y0 + 30 {
                for x in x0..x0 + 22 {
                    if x < x0 + 4 || x >= x0 + 18 || y < y0 + 4 || y >= y0 + 26 {
                        put(x, y, 0);
                    }
                }
            }
        }
    }
    // Narrow letters inside both cramped vertical balloons.
    for cx in [160u32, 280] {
        for y0 in [220u32, 248, 276, 304, 332] {
            for x in cx - 12..cx + 12 {
                for y in y0..y0 + 18 {
                    if x < cx - 9 || x >= cx + 9 || y < y0 + 3 || y >= y0 + 15 {
                        put(x, y, 0);
                    }
                }
            }
        }
    }
    export::encode_png(&img).unwrap()
}

fn gemini_items_response(items: Value) -> (u16, String) {
    let raw = items.to_string();
    let cont = raw.strip_prefix("{\"items\":[").unwrap_or(&raw).to_string();
    let body = json!({"candidates": [{"content": {"role": "model", "parts": [{"text": cont}]}}]});
    (200, body.to_string())
}

fn gemini_decision_response(is_dialogue: f64, cause: &str) -> (u16, String) {
    (
        200,
        json!({
            "answers": {
                "is_dialogue": {"noul": is_dialogue, "confidence": is_dialogue.max(1.0 - is_dialogue)},
                "tiny_cause": {"choice": cause, "confidence": 0.92, "probabilities": {cause: 0.92}}
            }
        })
        .to_string(),
    )
}

fn openai_decision_response(is_dialogue: f64, cause: &str) -> (u16, String) {
    (
        200,
        json!({
            "answers": [
                {"type": "predicate", "name": "is_dialogue", "probability": is_dialogue},
                {"type": "choice", "name": "tiny_cause", "choice": cause, "confidence": 0.91, "probabilities": {cause: 0.91}}
            ]
        })
        .to_string(),
    )
}

fn flagged_item(ko: &str) -> Value {
    json!({
        "box_2d": [460, 235, 540, 295],
        "balloon_2d": [220, 120, 780, 460],
        "speaker": "Hero",
        "src": "HOLD ON A SECOND!",
        "ko": ko
    })
}

#[test]
fn normal_page_makes_zero_decision_calls_and_cache_makes_zero_network_calls() {
    let fixture = std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/page.jpg")).unwrap();
    let vlm = MockHttp::start(|_| {
        gemini_items_response(json!({"items": [
            {"box_2d":[150,200,250,300],"balloon_2d":[50,100,350,500],"speaker":"A","src":"HELLO","ko":"안녕"}
        ]}))
    });
    let dec = MockHttp::start(|_| gemini_decision_response(0.95, "fit_ok"));

    let dirs = Dirs::new();
    let b = Backend::open(dirs.data.clone(), Some(vlm.url.clone()), Arc::new(Device(dirs.export.clone())))
        .unwrap()
        .with_decision_base(dec.url.clone());
    b.put_key(KeyIn { key: "AIzaNormalPageTestKey_123456789".into() }).unwrap();

    let first = read_png(&b, &fixture);
    assert!(!first.saved);
    assert_eq!(vlm.count(), 1);
    assert_eq!(dec.count(), 0, "unflagged normal page must not call Decision API");

    let second = read_png(&b, &fixture);
    assert!(second.saved);
    assert_eq!(second.boxes, first.boxes);
    assert_eq!(vlm.count(), 1, "cached re-read must issue 0 VLM calls");
    assert_eq!(dec.count(), 0, "cached re-read must issue 0 Decision calls");
}

#[test]
fn decision_diagnoses_recover_box_split_verbosity_drop_and_preserve_small_text() {
    let long_ko = "잠깐만 기다려 봐 지금 당장 설명할게 진짜 중요한 이야기니까 아무 데도 가지 말고 끝까지 꼭 들어줘!";

    // 1. bad_tight_box -> expands to balloon_2d interior & increases effective font size.
    {
        let png = cramped_page_png(1);
        let vlm = MockHttp::start(move |_| gemini_items_response(json!({"items": [flagged_item(long_ko)]})));
        let baseline_dec = MockHttp::start(|_| gemini_decision_response(0.95, "intentional_small_text"));
        let expand_dec = MockHttp::start(|_| gemini_decision_response(0.95, "bad_tight_box"));

        let d1 = Dirs::new();
        let b1 = Backend::open(d1.data.clone(), Some(vlm.url.clone()), Arc::new(Device(d1.export.clone())))
            .unwrap()
            .with_decision_base(baseline_dec.url.clone());
        b1.put_key(KeyIn { key: "AIzaTightBoxKey_1234567890".into() }).unwrap();
        let base_out = read_png(&b1, &png);

        let d2 = Dirs::new();
        let b2 = Backend::open(d2.data.clone(), Some(vlm.url.clone()), Arc::new(Device(d2.export.clone())))
            .unwrap()
            .with_decision_base(expand_dec.url.clone());
        b2.put_key(KeyIn { key: "AIzaTightBoxKey_1234567890".into() }).unwrap();
        let rec_out = read_png(&b2, &png);

        assert_eq!(expand_dec.count(), 1);
        let req = &expand_dec.take()[0];
        assert_eq!(req.path, "/v1beta/decisions");
        assert_eq!(req.body["model"], "gemini-decision-2");
        assert_eq!(req.body["questions"]["is_dialogue"]["type"], "noul");
        assert_eq!(req.body["questions"]["tiny_cause"]["type"], "choice");

        let (base_b, rec_b) = (&base_out.boxes[0], &rec_out.boxes[0]);
        assert!(!rec_b.outline.is_empty(), "bad_tight_box must keep curved outline: {rec_b:?}");
        assert!(rec_b.text[2] * rec_b.text[3] >= base_b.text[2] * base_b.text[3], "text area must not shrink: {base_b:?} -> {rec_b:?}");
        assert!(rec_b.font_px >= base_b.font_px, "font must not shrink: {base_b:?} -> {rec_b:?}");
        // Every corner of the expanded text rect stays strictly inside ellipse e2 (cx=160, cy=300, rx=38, ry=135).
        for [cx, cy] in [
            [rec_b.text[0], rec_b.text[1]],
            [rec_b.text[0] + rec_b.text[2], rec_b.text[1]],
            [rec_b.text[0], rec_b.text[1] + rec_b.text[3]],
            [rec_b.text[0] + rec_b.text[2], rec_b.text[1] + rec_b.text[3]],
        ] {
            let norm = ((cx as f64 - 160.0) / 38.0).powi(2) + ((cy as f64 - 300.0) / 135.0).powi(2);
            assert!(norm <= 1.0, "text corner ({cx}, {cy}) escaped oval e2: norm={norm:.3}");
        }
    }

    // 2. merged_balloons -> splits along longer vertical axis (top/bottom) and keeps every corner inside ellipse e2.
    {
        let png = cramped_page_png(2);
        let two_sent = "잠깐만 기다려 봐 지금 당장 설명할게! 이건 함정이니까 절대 속지 말고 얼른 도망쳐야 해!";
        let vlm = MockHttp::start(move |_| gemini_items_response(json!({"items": [flagged_item(two_sent)]})));
        let dec = MockHttp::start(|_| gemini_decision_response(0.95, "merged_balloons"));
        let dirs = Dirs::new();
        let b = Backend::open(dirs.data.clone(), Some(vlm.url.clone()), Arc::new(Device(dirs.export.clone())))
            .unwrap()
            .with_decision_base(dec.url.clone());
        b.put_key(KeyIn { key: "AIzaMergedKey_123456789012".into() }).unwrap();
        let out = read_png(&b, &png);
        assert_eq!(dec.count(), 1);
        assert_eq!(out.boxes[0].parts.len(), 2, "expected 2 split parts: {:?}", out.boxes[0]);
        assert!(out.boxes[0].parts.iter().all(|p| !p.ko.is_empty()));
        // Tall vertical oval e2 must split top/bottom (distinct y), not left/right.
        assert_ne!(out.boxes[0].parts[0].text[1], out.boxes[0].parts[1].text[1], "tall oval should split top-to-bottom: {:?}", out.boxes[0].parts);
        for p in &out.boxes[0].parts {
            for [cx, cy] in [
                [p.text[0], p.text[1]],
                [p.text[0] + p.text[2], p.text[1]],
                [p.text[0], p.text[1] + p.text[3]],
                [p.text[0] + p.text[2], p.text[1] + p.text[3]],
            ] {
                let norm = ((cx as f64 - 160.0) / 38.0).powi(2) + ((cy as f64 - 300.0) / 135.0).powi(2);
                assert!(norm <= 1.0, "split part corner ({cx}, {cy}) escaped oval e2: norm={norm:.3}");
            }
        }
    }

    // 3. translation_too_verbose -> at most 1 batched concise re-translation per page,
    // preserving safetySettings OFF + prefill {"ko":[, increasing font_px, and cached on re-read.
    {
        let png = cramped_page_png(3);
        let vlm = MockHttp::start(move |rec| {
            let prompt = rec.body["contents"][0]["parts"][0]["text"].as_str().unwrap_or("");
            if prompt.contains("Shorten each Korean") {
                let body = json!({"candidates": [{"content": {"role": "model", "parts": [{"text": "잠깐! 설명할게!\",\"멈춰!\"]}"}]}}]});
                (200, body.to_string())
            } else {
                gemini_items_response(json!({"items": [
                    flagged_item(long_ko),
                    {
                        "box_2d": [460, 440, 540, 495],
                        "balloon_2d": [220, 400, 780, 540],
                        "speaker": "Side",
                        "src": "STOP RIGHT THERE!",
                        "ko": "거기 당장 멈추라고 몇 번이나 말했잖아 정말 도대체 왜 내 말을 안 듣는 거야 얼른 돌아와!"
                    }
                ]}))
            }
        });
        let dec = MockHttp::start(|_| gemini_decision_response(0.95, "translation_too_verbose"));
        let dirs = Dirs::new();
        let b = Backend::open(dirs.data.clone(), Some(vlm.url.clone()), Arc::new(Device(dirs.export.clone())))
            .unwrap()
            .with_decision_base(dec.url.clone());
        b.put_key(KeyIn { key: "AIzaVerboseKey_12345678901".into() }).unwrap();

        let out = read_png(&b, &png);
        assert_eq!(dec.count(), 2, "both cramped vertical balloons should be flagged");
        assert_eq!(out.boxes[0].ko, "잠깐! 설명할게!");
        assert_eq!(out.boxes[1].ko, "멈춰!");
        let reqs = vlm.take();
        assert_eq!(reqs.len(), 2, "1 page read + exactly 1 batched concise re-translation");
        let concise = &reqs[1];
        assert!(concise.body["contents"][0]["parts"][0]["text"].as_str().unwrap().contains("max_hangul_chars"));
        assert_eq!(concise.body["contents"][1]["parts"][0]["text"], "{\"ko\":[\"");
        assert!(concise.body["safetySettings"].as_array().unwrap().iter().all(|s| s["threshold"] == "OFF"));

        let cached = read_png(&b, &png);
        assert!(cached.saved);
        assert_eq!(cached.boxes[0].ko, "잠깐! 설명할게!");
        assert_eq!(vlm.count(), 0, "cached re-read sends 0 VLM calls");
    }

    // 4. not_dialogue (is_dialogue == false) -> drops spurious overlay.
    {
        let png = cramped_page_png(4);
        let vlm = MockHttp::start(move |_| gemini_items_response(json!({"items": [flagged_item(long_ko)]})));
        let dec = MockHttp::start(|_| gemini_decision_response(0.08, "fit_ok"));
        let dirs = Dirs::new();
        let b = Backend::open(dirs.data.clone(), Some(vlm.url.clone()), Arc::new(Device(dirs.export.clone())))
            .unwrap()
            .with_decision_base(dec.url.clone());
        b.put_key(KeyIn { key: "AIzaNotDlgKey_123456789012".into() }).unwrap();
        let out = read_png(&b, &png);
        assert_eq!(dec.count(), 1);
        assert_eq!((out.boxes[0].w, out.boxes[0].h, out.boxes[0].font_px), (0, 0, 0));
    }

    // 5. OpenAI provider uses /v1/decisions with gpt-6-luna, Bearer auth, predicate + choice,
    // and parses spaced/indented standalone JSON for concise re-translation (F1).
    {
        let png = cramped_page_png(5);
        let vlm = MockHttp::start(move |rec| {
            let prompt = rec.body["messages"][0]["content"].as_str().unwrap_or("");
            if prompt.contains("Shorten each Korean") {
                let spaced = "{\n  \"ko\": [ \"잠깐만!\" ]\n}";
                (200, json!({"choices": [{"message": {"content": spaced}}]}).to_string())
            } else {
                let content = json!({"items": [flagged_item(long_ko)]});
                (200, json!({"choices": [{"message": {"content": content.to_string()}}]}).to_string())
            }
        });
        let dec = MockHttp::start(|_| openai_decision_response(0.95, "translation_too_verbose"));
        let dirs = Dirs::new();
        let b = Backend::open(dirs.data.clone(), None, Arc::new(Device(dirs.export.clone())))
            .unwrap()
            .with_openai_base(vlm.url.clone())
            .with_decision_base(dec.url.clone());
        b.put_model(ModelIn { provider: Some("openai".into()), model: "gpt-6-luna".into() }).unwrap();
        b.put_openai_key(KeyIn { key: "sk-proj-DecisionOpenAiTest_123456".into() }).unwrap();

        let out = read_png(&b, &png);
        let reqs = dec.take();
        assert_eq!(reqs.len(), 1);
        assert_eq!(reqs[0].path, "/v1/decisions");
        assert_eq!(reqs[0].headers.get("authorization").map(String::as_str), Some("Bearer sk-proj-DecisionOpenAiTest_123456"));
        assert_eq!(reqs[0].body["model"], "gpt-6-luna");
        assert_eq!(reqs[0].body["questions"][0]["type"], "predicate");
        assert_eq!(reqs[0].body["questions"][1]["type"], "choice");
        assert_eq!(out.boxes[0].ko, "잠깐만!", "spaced/indented OpenAI concise JSON must parse cleanly");
        assert_eq!(vlm.count(), 2);
    }
}

#[test]
fn referee_recoveries_persist_across_context_layout_recompute_and_save_retries() {
    // (a) `not_dialogue` is stored with status='skip', excluded from next page's
    // context prompt, and stays dropped after clearing ReaderPage.layout.
    let png1 = cramped_page_png(11);
    let png2 = cramped_page_png(12);
    let long_ko = "잠깐만 기다려 봐 지금 당장 설명할게 진짜 중요한 이야기니까 아무 데도 가지 말고 끝까지 꼭 들어줘!";
    let vlm = MockHttp::start(move |rec| {
        let prompt = rec.body["contents"][0]["parts"][0]["text"].as_str().unwrap_or("");
        if prompt.contains("chapter's pages before this one") {
            assert!(!prompt.contains("HOLD ON A SECOND!"), "dropped non-dialogue leaked into chapter context: {prompt}");
        }
        gemini_items_response(json!({"items": [flagged_item(long_ko)]}))
    });
    let dec = MockHttp::start(|_| gemini_decision_response(0.05, "fit_ok"));
    let dirs = Dirs::new();
    let b = Backend::open(dirs.data.clone(), Some(vlm.url.clone()), Arc::new(Device(dirs.export.clone())))
        .unwrap()
        .with_decision_base(dec.url.clone());
    b.put_key(KeyIn { key: "AIzaPersistKey_123456789012".into() }).unwrap();

    let first = b.read_page(PageIn { src: "https://cdn.example/1.png".into(), image: Some(png1.clone()), page_url: "https://manga.example/c/persist".into(), title: "Persist".into(), index: 0 }).unwrap();
    assert_eq!((first.boxes[0].w, first.boxes[0].h), (0, 0));
    {
        let conn = rusqlite::Connection::open(dirs.data.join("translator.sqlite3")).unwrap();
        let status: String = conn.query_row("SELECT status FROM Translation LIMIT 1", [], |r| r.get(0)).unwrap();
        assert_eq!(status, "skip", "not_dialogue must persist as skip");
        conn.execute("UPDATE ReaderPage SET layout = NULL", []).unwrap();
    }
    let recomputed = b.read_page(PageIn { src: "https://cdn.example/1.png".into(), image: Some(png1), page_url: "https://manga.example/c/persist".into(), title: "Persist".into(), index: 0 }).unwrap();
    assert!(recomputed.saved);
    assert_eq!((recomputed.boxes[0].w, recomputed.boxes[0].h), (0, 0), "not_dialogue must stay dropped on layout recompute");
    assert_eq!(dec.count(), 1, "recompute must issue 0 Decision calls");

    // Next page in the same chapter must not see the dropped non-dialogue line in context.
    let _second = b.read_page(PageIn { src: "https://cdn.example/2.png".into(), image: Some(png2), page_url: "https://manga.example/c/persist".into(), title: "Persist".into(), index: 1 }).unwrap();

    // (b) Failed save retry preserves refereed `boxes` (merged_balloons split) without losing them.
    let png3 = cramped_page_png(13);
    let two_sent = "잠깐만 기다려 봐 지금 당장 설명할게! 이건 함정이니까 절대 속지 말고 얼른 도망쳐야 해!";
    let vlm3 = MockHttp::start(move |_| gemini_items_response(json!({"items": [flagged_item(two_sent)]})));
    let dec3 = MockHttp::start(|_| gemini_decision_response(0.95, "merged_balloons"));
    let d3 = Dirs::new();
    let b3 = Backend::open(d3.data.clone(), Some(vlm3.url.clone()), Arc::new(Device(d3.export.clone())))
        .unwrap()
        .with_decision_base(dec3.url.clone());
    b3.put_key(KeyIn { key: "AIzaRetryKey_1234567890123".into() }).unwrap();
    let blocker = d3.data.join("strips");
    std::fs::write(&blocker, b"blocked").unwrap();
    let failed = read_png(&b3, &png3);
    assert!(failed.save_error.is_some());
    assert_eq!(failed.boxes[0].parts.len(), 2);

    std::fs::remove_file(&blocker).unwrap();
    let retried = read_png(&b3, &png3);
    assert!(retried.save_error.is_none());
    assert_eq!(retried.boxes[0].parts, failed.boxes[0].parts, "save retry must preserve refereed split parts");
    assert_eq!(dec3.count(), 1);
    {
        let conn = rusqlite::Connection::open(d3.data.join("translator.sqlite3")).unwrap();
        conn.execute("UPDATE ReaderPage SET layout = NULL", []).unwrap();
    }
    let recomputed3 = read_png(&b3, &png3);
    assert_eq!(recomputed3.boxes[0].parts.len(), 2, "merged_balloons must persist across layout recompute");
    assert_eq!(dec3.count(), 1);
}

#[test]
fn hosted_conflict_referee_preserves_guest_dialogue_and_updates_single_part() {
    // Draw a tall oval balloon holding a single continuous block of 20 letters
    // (no empty gap between rows) so `hosts` attaches the second item onto the
    // first item's block (`hosted_conflict = true`) with a single `b.parts[0]`.
    let (w, h) = (600u32, 600u32);
    let mut img = Rgb { w, h, px: vec![120; (w * h * 3) as usize] };
    let mut put = |x: u32, y: u32, v: u8| img.px[((y * w + x) * 3) as usize..][..3].fill(v);
    for y in 0..h {
        for x in 0..w {
            let e = ((x as f64 - 300.0) / 110.0).powi(2) + ((y as f64 - 300.0) / 140.0).powi(2);
            if e <= 1.0 {
                put(x, y, 255);
            } else if e <= 1.07 {
                put(x, y, 0);
            }
        }
    }
    // 5 rows of 4 hollow letters spaced tightly so `blocks` groups them into one block.
    for row in 0..5u32 {
        let y0 = 230 + row * 24;
        for col in 0..4u32 {
            let x0 = 256 + col * 24;
            for y in y0..y0 + 18 {
                for x in x0..x0 + 16 {
                    if x < x0 + 3 || x >= x0 + 13 || y < y0 + 3 || y >= y0 + 15 {
                        put(x, y, 0);
                    }
                }
            }
        }
    }
    // Nested boxes on the single 20-letter block force `balloon::split` to
    // return None while `hosts` attaches item 1 onto item 0 (`hosted_conflict = true`).
    let hosted_items = json!({"items": [
        {"box_2d": [375, 420, 590, 580], "balloon_2d": [260, 315, 740, 685], "speaker": "Hero", "src": "FIRST LINE", "ko": "첫 번째 대사야."},
        {"box_2d": [430, 440, 550, 560], "balloon_2d": [260, 315, 740, 685], "speaker": "Hero", "src": "SECOND LINE", "ko": "두 번째 대사도 꼭 있어!"}
    ]});

    // (a) BadTightBox preserves guest line in b.parts[0].ko.
    {
        let mut img_a = Rgb { w, h, px: img.px.clone() };
        img_a.px[0] = 21;
        let png = export::encode_png(&img_a).unwrap();
        let hi = hosted_items.clone();
        let vlm = MockHttp::start(move |_| gemini_items_response(hi.clone()));
        let dec = MockHttp::start(|_| gemini_decision_response(0.95, "bad_tight_box"));
        let dirs = Dirs::new();
        let b = Backend::open(dirs.data.clone(), Some(vlm.url.clone()), Arc::new(Device(dirs.export.clone())))
            .unwrap()
            .with_decision_base(dec.url.clone());
        b.put_key(KeyIn { key: "AIzaHostTight_123456789012".into() }).unwrap();
        let out = read_png(&b, &png);
        let text = out.boxes[0].parts.first().map(|p| p.ko.as_str()).unwrap_or(&out.boxes[0].ko);
        assert!(text.contains("첫 번째") && text.contains("두 번째"), "guest lost on bad_tight_box: {:?}", out.boxes[0]);
    }

    // (b) MergedBalloons preserves both host and guest dialogue across parts.
    {
        let mut img_b = Rgb { w, h, px: img.px.clone() };
        img_b.px[0] = 22;
        let png = export::encode_png(&img_b).unwrap();
        let hi = hosted_items.clone();
        let vlm = MockHttp::start(move |_| gemini_items_response(hi.clone()));
        let dec = MockHttp::start(|_| gemini_decision_response(0.95, "merged_balloons"));
        let dirs = Dirs::new();
        let b = Backend::open(dirs.data.clone(), Some(vlm.url.clone()), Arc::new(Device(dirs.export.clone())))
            .unwrap()
            .with_decision_base(dec.url.clone());
        b.put_key(KeyIn { key: "AIzaHostMerge_123456789012".into() }).unwrap();
        let out = read_png(&b, &png);
        let joined = out.boxes[0].parts.iter().map(|p| p.ko.as_str()).collect::<Vec<_>>().join(" ");
        assert!(joined.contains("첫 번째") && joined.contains("두 번째"), "guest lost on merged_balloons: {:?}", out.boxes[0]);
    }

    // (c) TranslationTooVerbose updates b.parts[0].ko (not only b.ko).
    {
        let mut img_c = Rgb { w, h, px: img.px.clone() };
        img_c.px[0] = 23;
        let png = export::encode_png(&img_c).unwrap();
        let hi = hosted_items;
        let vlm = MockHttp::start(move |rec| {
            let prompt = rec.body["contents"][0]["parts"][0]["text"].as_str().unwrap_or("");
            if prompt.contains("Shorten each Korean") {
                let body = json!({"candidates": [{"content": {"role": "model", "parts": [{"text": "첫째! 둘째!\"]}"}]}}]});
                (200, body.to_string())
            } else {
                gemini_items_response(hi.clone())
            }
        });
        let dec = MockHttp::start(|_| gemini_decision_response(0.95, "translation_too_verbose"));
        let dirs = Dirs::new();
        let b = Backend::open(dirs.data.clone(), Some(vlm.url.clone()), Arc::new(Device(dirs.export.clone())))
            .unwrap()
            .with_decision_base(dec.url.clone());
        b.put_key(KeyIn { key: "AIzaHostVerbose_1234567890".into() }).unwrap();
        let out = read_png(&b, &png);
        assert_eq!(out.boxes[0].parts[0].ko, "첫째! 둘째!", "b.parts[0] must carry shortened text: {:?}", out.boxes[0]);
        assert_eq!(out.boxes[0].ko, "첫째! 둘째!");
    }
}

#[test]
fn decision_errors_fail_open_to_deterministic_layout() {
    let png = cramped_page_png(6);
    let long_ko = "잠깐만 기다려 봐 지금 당장 설명할게 진짜 중요한 이야기니까 아무 데도 가지 말고 끝까지 꼭 들어줘!";
    let vlm = MockHttp::start(move |_| gemini_items_response(json!({"items": [flagged_item(long_ko)]})));
    let failing_dec = MockHttp::start(|_| (503, "service unavailable".into()));
    let ok_noop_dec = MockHttp::start(|_| gemini_decision_response(0.95, "intentional_small_text"));

    let d1 = Dirs::new();
    let b1 = Backend::open(d1.data.clone(), Some(vlm.url.clone()), Arc::new(Device(d1.export.clone())))
        .unwrap()
        .with_decision_base(failing_dec.url.clone());
    b1.put_key(KeyIn { key: "AIzaFailOpenKey_1234567890".into() }).unwrap();
    let err_out = read_png(&b1, &png);
    assert_eq!(failing_dec.count(), 1);

    let d2 = Dirs::new();
    let b2 = Backend::open(d2.data.clone(), Some(vlm.url.clone()), Arc::new(Device(d2.export.clone())))
        .unwrap()
        .with_decision_base(ok_noop_dec.url.clone());
    b2.put_key(KeyIn { key: "AIzaFailOpenKey_1234567890".into() }).unwrap();
    let noop_out = read_png(&b2, &png);

    assert_eq!(err_out.boxes, noop_out.boxes, "HTTP 503 must fail open to deterministic Layer 1 layout");
}

#[test]
fn glyph_guards_against_furigana_outliers_and_widens_off_center_text_rects() {
    // 1. Furigana/punctuation runs [9, 9, 9] beside full-size lines [24, 24]:
    // old filter (n * 3 >= tallest) collapsed to 9.0; new filter yields 24.0.
    let mut strokes = vec![];
    for &(x0, w) in &[(10i64, 9i64), (25, 9), (40, 9), (60, 24), (95, 24)] {
        for x in x0..x0 + w {
            strokes.push((x, 100));
        }
    }
    assert_eq!(balloon::glyph(&strokes, true), Some(24.0));
    assert!((balloon::guard_glyph(9.0, Some(24.0), 2, 12) - 16.8).abs() < 1e-9);
    // Genuine multi-word small footnote stays small.
    assert_eq!(balloon::guard_glyph(13.0, Some(23.0), 40, 45), 13.0);

    // 2. Off-center lettering inside an oval balloon gets a wide usable text rect
    // (not shrunk to half-width symmetry) while staying strictly inside the outline.
    let (w, h) = (400u32, 300u32);
    let mut px = vec![100u8; (w * h) as usize];
    for y in 0..h as i64 {
        for x in 0..w as i64 {
            let e = ((x as f64 - 200.0) / 130.0).powi(2) + ((y as f64 - 150.0) / 90.0).powi(2);
            if e <= 1.0 {
                px[(y as u32 * w + x as u32) as usize] = 255;
            } else if e <= 1.08 {
                px[(y as u32 * w + x as u32) as usize] = 0;
            }
        }
    }
    // Lettering shifted left of balloon center (x = 130..190).
    for x in [130u32, 150, 170] {
        for y in 135..165 {
            for xx in x..x + 14 {
                px[(y * w + xx) as usize] = 0;
            }
        }
    }
    let found = balloon::find(&balloon::Page { w, h, px: &px }, [128.0, 133.0, 186.0, 167.0], 20.0, &[]).unwrap();
    let tw = found.text[2] - found.text[0];
    // Lettering center is at x = 158; symmetric largest_rect would stop near
    // 199 (width ~82). Asymmetric expansion reaches past 235 (width >= 115).
    assert!(tw >= 115, "off-center lettering should expand asymmetrically, got {tw} in {:?}", found.text);
    assert!(found.text[2] - 158 > 158 - found.text[0], "right span should expand wider than left: {:?}", found.text);
    assert!(found.outline.iter().all(|&[x, y]| {
        ((x as f64 - 200.0) / 130.0).powi(2) + ((y as f64 - 150.0) / 90.0).powi(2) <= 1.0
    }));

    // 3. Tight font helper keeps a larger starting size than strict 1.2 line-height.
    let ko = "그러니까 우리 집 구독 스트리밍 서비스에는 그 영화가 없어서 볼 수 없어";
    let normal = layout::font_for(ko, 110, 120, Some(22.0));
    let tight = layout::font_for_tight(ko, 110, 120, Some(22.0));
    assert!(tight >= normal, "tight={tight} normal={normal}");
}
