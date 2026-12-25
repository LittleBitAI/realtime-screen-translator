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
        assert!(rec_b.w * rec_b.h > base_b.w * base_b.h, "expanded cover: {base_b:?} -> {rec_b:?}");
        assert!(rec_b.font_px > base_b.font_px, "larger font after bad_tight_box: {base_b:?} -> {rec_b:?}");
    }

    // 2. merged_balloons -> neck split + share_out produces 2 parts.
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

    // 5. OpenAI provider uses /v1/decisions with gpt-6-luna, Bearer auth, predicate + choice.
    {
        let png = cramped_page_png(5);
        let vlm = MockHttp::start(move |_| {
            let content = json!({"items": [flagged_item(long_ko)]});
            (200, json!({"choices": [{"message": {"content": content.to_string()}}]}).to_string())
        });
        let dec = MockHttp::start(|_| openai_decision_response(0.95, "bad_tight_box"));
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
        assert!(out.boxes[0].w > 0 && out.boxes[0].font_px > 0);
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
