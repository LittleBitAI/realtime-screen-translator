"""Real browser UI check for /options on desktop and phone viewports against web-host.

Writes options-browser-report.json, options-desktop.png, and options-phone.png
into the output directory passed as argv[2] (default: this script's directory).
"""
import json
import os
import platform
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path
from playwright.sync_api import expect, sync_playwright

HERE = Path(__file__).resolve().parent
REPO_ROOT = Path(sys.argv[1]) if len(sys.argv) > 1 else HERE.parents[2]
OUT_DIR = Path(sys.argv[2]) if len(sys.argv) > 2 else HERE
OUT_DIR.mkdir(parents=True, exist_ok=True)
PORT = int(os.environ.get("RST_CHECK_PORT", "18082"))
BASE = f"http://127.0.0.1:{PORT}"


def sha256_file(path: Path) -> str:
    import hashlib
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def git_head() -> str:
    return subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=REPO_ROOT, text=True).strip()


def measure(page):
    return page.evaluate("""() => {
        const controls = [...document.querySelectorAll('button, input[type=text], label:has(input[type=radio])')];
        const minHeight = Math.min(...controls.map(el => el.getBoundingClientRect().height));
        const grid = document.querySelector('main > div');
        const cols = getComputedStyle(grid).gridTemplateColumns.split(' ').length;
        return {
            overflowX: document.documentElement.scrollWidth > window.innerWidth,
            scrollWidth: document.documentElement.scrollWidth,
            innerWidth: window.innerWidth,
            minTouchTarget: Math.round(minHeight),
            gridColumns: cols,
        };
    }""")


def fetch_status():
    with urllib.request.urlopen(f"{BASE}/status", timeout=5) as r:
        return json.loads(r.read().decode("utf-8"))


data_dir = Path(tempfile.mkdtemp(prefix="rst-options-receipt-"))
env = os.environ.copy()
env["PORT"] = str(PORT)
env["APP_DATA_DIR"] = str(data_dir)
env["DIST_DIR"] = str(REPO_ROOT / "dist")

web_host_bin = REPO_ROOT / "target" / "debug" / ("web-host.exe" if os.name == "nt" else "web-host")
proc = subprocess.Popen(
    [str(web_host_bin)],
    env=env,
    stdout=subprocess.PIPE,
    stderr=subprocess.PIPE,
    text=True,
)

checks = []


def record(name: str, expected, observed):
    passed = expected == observed
    checks.append({"name": name, "expected": expected, "observed": observed, "pass": passed})
    if not passed:
        raise AssertionError(f"{name}: expected {expected!r}, observed {observed!r}")


try:
    for _ in range(80):
        try:
            with urllib.request.urlopen(f"{BASE}/status", timeout=1) as r:
                if r.status == 200:
                    break
        except Exception:
            time.sleep(0.25)
    else:
        raise RuntimeError(f"web-host did not start on {BASE}: {proc.stderr.read()}")

    with sync_playwright() as p:
        browser = p.chromium.launch()
        browser_version = browser.version
        errors = []

        # Desktop viewport (>= 62rem two-column layout)
        ctx = browser.new_context(viewport={"width": 1280, "height": 900})
        page = ctx.new_page()
        page.on("pageerror", lambda e: errors.append(f"pageerror: {e}"))
        page.on("console", lambda m: errors.append(f"console.error: {m.text}") if m.type == "error" else None)
        page.goto(f"{BASE}/options", wait_until="networkidle")

        expect(page.locator('input[name="translation-model"][value="gemini-3.1-flash-lite"]')).to_be_checked()
        expect(page.get_by_text("저장된 키가 없습니다.")).to_be_visible()
        expect(page.get_by_text("저장된 OpenAI 키가 없습니다.")).to_be_visible()
        s0 = fetch_status()
        record("initial_status", {"key_set": False, "openai_key_set": False, "model": "gemini-3.1-flash-lite", "provider": "gemini"},
               {"key_set": s0["key_set"], "openai_key_set": s0["openai_key_set"], "model": s0["model"], "provider": s0["provider"]})

        desktop_metrics = measure(page)
        record("desktop_layout", {"overflowX": False, "minTouchTargetAtLeast48": True, "gridColumns": 2},
               {"overflowX": desktop_metrics["overflowX"], "minTouchTargetAtLeast48": desktop_metrics["minTouchTarget"] >= 48, "gridColumns": desktop_metrics["gridColumns"]})

        # 1. Save Gemini AIza... key
        g_input = page.locator("#gemini-key-input")
        g_input.fill("AIzaSyBrowserTestKey_1234abcd")
        page.get_by_role("button", name="저장", exact=True).click()
        page.get_by_text("••••abcd").wait_for()
        record("gemini_aiza_saved_and_masked", {"inputCleared": True, "keySet": True, "tail": "abcd"},
               {"inputCleared": g_input.input_value() == "", "keySet": fetch_status()["key_set"], "tail": fetch_status()["key_tail"]})

        # 2. Replace with Gemini AQ. key
        g_input.fill("AQ.Ab8RN6BrowserToken.WithDots_5678wxyz")
        page.get_by_role("button", name="저장", exact=True).click()
        page.get_by_text("••••wxyz").wait_for()
        record("gemini_aq_replaced_and_masked", {"inputCleared": True, "keySet": True, "tail": "wxyz"},
               {"inputCleared": g_input.input_value() == "", "keySet": fetch_status()["key_set"], "tail": fetch_status()["key_tail"]})

        # 3. Switch model to gemini-3.5-flash-lite and reload
        page.locator('input[name="translation-model"][value="gemini-3.5-flash-lite"]').check()
        page.get_by_text("Gemini 3.5 Flash Lite로 번역합니다").wait_for()
        page.reload(wait_until="networkidle")
        expect(page.locator('input[name="translation-model"][value="gemini-3.5-flash-lite"]')).to_be_checked()
        expect(page.get_by_text("••••wxyz")).to_be_visible()
        record("reload_persists_gemini_3_5_and_aq_key", {"model": "gemini-3.5-flash-lite", "provider": "gemini", "tail": "wxyz"},
               {"model": fetch_status()["model"], "provider": fetch_status()["provider"], "tail": fetch_status()["key_tail"]})

        # 4. Save OpenAI sk-proj- key and switch to gpt-6-luna
        o_input = page.locator("#openai-key-input")
        o_input.fill("sk-proj-BrowserOpenAiKey_9876qwer")
        page.get_by_role("button", name="OpenAI 저장", exact=True).click()
        page.get_by_text("••••qwer").wait_for()
        o_cleared = o_input.input_value() == ""
        page.locator('input[name="translation-model"][value="gpt-6-luna"]').check()
        page.get_by_text("GPT-6 Luna로 번역합니다").wait_for()

        page.reload(wait_until="networkidle")
        expect(page.locator('input[name="translation-model"][value="gpt-6-luna"]')).to_be_checked()
        expect(page.get_by_text("••••wxyz")).to_be_visible()
        expect(page.get_by_text("••••qwer")).to_be_visible()
        s_both = fetch_status()
        record("reload_persists_openai_key_and_gpt_6_luna_without_breaking_gemini",
               {"model": "gpt-6-luna", "provider": "openai", "geminiTail": "wxyz", "openaiTail": "qwer", "inputCleared": True},
               {"model": s_both["model"], "provider": s_both["provider"], "geminiTail": s_both["key_tail"], "openaiTail": s_both["openai_key_tail"], "inputCleared": o_cleared})

        desktop_shot = OUT_DIR / "options-desktop.png"
        page.screenshot(path=str(desktop_shot), full_page=True)
        ctx.close()

        # Phone viewport (Galaxy S21: 360x800)
        pctx = browser.new_context(viewport={"width": 360, "height": 800})
        ppage = pctx.new_page()
        ppage.on("pageerror", lambda e: errors.append(f"phone pageerror: {e}"))
        ppage.on("console", lambda m: errors.append(f"phone console.error: {m.text}") if m.type == "error" else None)
        ppage.goto(f"{BASE}/options", wait_until="networkidle")
        expect(ppage.locator('input[name="translation-model"][value="gpt-6-luna"]')).to_be_checked()
        expect(ppage.get_by_text("••••wxyz")).to_be_visible()
        expect(ppage.get_by_text("••••qwer")).to_be_visible()

        phone_metrics = measure(ppage)
        record("phone_layout", {"overflowX": False, "minTouchTargetAtLeast48": True, "gridColumns": 1},
               {"overflowX": phone_metrics["overflowX"], "minTouchTargetAtLeast48": phone_metrics["minTouchTarget"] >= 48, "gridColumns": phone_metrics["gridColumns"]})
        phone_shot = OUT_DIR / "options-phone.png"
        ppage.screenshot(path=str(phone_shot), full_page=True)

        # Delete OpenAI key and verify Gemini AQ. key survives reload
        ppage.get_by_role("button", name="OpenAI 키 지우기", exact=True).click()
        ppage.get_by_text("저장된 OpenAI 키가 없습니다.").wait_for()
        ppage.reload(wait_until="networkidle")
        expect(ppage.get_by_text("••••wxyz")).to_be_visible()
        expect(ppage.get_by_text("저장된 OpenAI 키가 없습니다.")).to_be_visible()
        s_after_oai_del = fetch_status()
        record("delete_openai_preserves_gemini", {"keySet": True, "keyTail": "wxyz", "openaiKeySet": False},
               {"keySet": s_after_oai_del["key_set"], "keyTail": s_after_oai_del["key_tail"], "openaiKeySet": s_after_oai_del["openai_key_set"]})

        # Switch back to gemini-3.1-flash-lite and delete Gemini key
        ppage.locator('input[name="translation-model"][value="gemini-3.1-flash-lite"]').check()
        ppage.get_by_text("Gemini 3.1 Flash Lite로 번역합니다").wait_for()
        ppage.get_by_role("button", name="키 지우기", exact=True).click()
        ppage.get_by_text("저장된 키가 없습니다.").wait_for()
        ppage.reload(wait_until="networkidle")
        expect(ppage.locator('input[name="translation-model"][value="gemini-3.1-flash-lite"]')).to_be_checked()
        expect(ppage.get_by_text("저장된 키가 없습니다.")).to_be_visible()
        s_final = fetch_status()
        record("delete_gemini_and_reset_model", {"model": "gemini-3.1-flash-lite", "keySet": False, "openaiKeySet": False, "geminiRequests": 0},
               {"model": s_final["model"], "keySet": s_final["key_set"], "openaiKeySet": s_final["openai_key_set"], "geminiRequests": s_final["gemini_requests"]})

        record("console_and_page_errors", [], errors)
        pctx.close()
        browser.close()

    report = {
        "sourceCommit": git_head(),
        "environment": {
            "platform": platform.system().lower(),
            "architecture": platform.machine(),
            "browser": "chromium",
            "browserVersion": browser_version,
            "python": platform.python_version(),
        },
        "build": {
            "webHostSha256": sha256_file(web_host_bin),
            "distIndexSha256": sha256_file(REPO_ROOT / "dist" / "index.html"),
        },
        "viewports": {
            "desktop": desktop_metrics,
            "phone": phone_metrics,
        },
        "screenshots": {
            "options-desktop.png": sha256_file(desktop_shot),
            "options-phone.png": sha256_file(phone_shot),
        },
        "checks": checks,
    }
    report_path = OUT_DIR / "options-browser-report.json"
    report_path.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"Wrote {report_path} ({len(checks)} checks passed)")
finally:
    proc.terminate()
    try:
        proc.wait(timeout=5)
    except subprocess.TimeoutExpired:
        proc.kill()
    shutil.rmtree(data_dir, ignore_errors=True)
