import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const RECEIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(RECEIPT_DIR, '..', '..', '..');
const SOURCE_COMMIT = execFileSync('git', ['rev-parse', 'HEAD'], { cwd: REPO, encoding: 'utf8' }).trim();
const CHROME = process.env.CHROME_PATH || 'C:/Program Files/Google/Chrome/Application/chrome.exe';

const beforeJs = execFileSync('git', ['show', 'origin/main:src-tauri/src/reader.js'], { cwd: REPO, encoding: 'utf8' });
const afterJs = fs.readFileSync(path.join(REPO, 'src-tauri/src/reader.js'), 'utf8');

function ellipseOutline(cx, cy, rx, ry, steps = 40) {
  const pts = [];
  for (let i = 0; i < steps; i++) {
    const a = (i / steps) * Math.PI * 2;
    pts.push([Math.round(cx + Math.cos(a) * rx), Math.round(cy + Math.sin(a) * ry)]);
  }
  return pts;
}

const pageSvg = `
<svg xmlns="http://www.w3.org/2000/svg" width="600" height="800" viewBox="0 0 600 800">
  <rect width="600" height="800" fill="#cbd5e1"/>
  <rect x="16" y="16" width="568" height="768" fill="#94a3b8" stroke="#0f172a" stroke-width="4"/>
  <!-- Narrow vertical Japanese balloon -->
  <ellipse cx="120" cy="280" rx="68" ry="205" fill="#fff" stroke="#000" stroke-width="4"/>
  <!-- Touching double-balloon -->
  <ellipse cx="330" cy="280" rx="82" ry="130" fill="#fff" stroke="#000" stroke-width="4"/>
  <ellipse cx="470" cy="280" rx="82" ry="130" fill="#fff" stroke="#000" stroke-width="4"/>
  <rect x="370" y="210" width="60" height="140" fill="#fff"/>
  <!-- Off-center oval balloon -->
  <ellipse cx="300" cy="615" rx="200" ry="110" fill="#fff" stroke="#000" stroke-width="4"/>
  <!-- Normal greeting balloon -->
  <ellipse cx="480" cy="95" rx="78" ry="52" fill="#fff" stroke="#000" stroke-width="4"/>
</svg>`.trim();
const svgDataUrl = `data:image/svg+xml;base64,${Buffer.from(pageSvg).toString('base64')}`;

const beforeData = {
  width: 600,
  height: 800,
  saved: false,
  lettering_px: 22,
  save_error: null,
  boxes: [
    {
      x: 56, y: 80, w: 128, h: 400, radius: 0, font_px: 14, flow_px: 16,
      ko: '잠깐만 기다려 봐! 지금 당장 설명할게, 진짜 중요한 이야기니까 꼭 들어줘!',
      outline: ellipseOutline(120, 280, 62, 198),
      text: [84, 155, 72, 250],
    },
    {
      x: 254, y: 155, w: 292, h: 250, radius: 0, font_px: 15, flow_px: 16,
      ko: '이건 함정이야! 절대 뒤돌아보지 말고 지금 당장 저 출구로 뛰어!',
      outline: ellipseOutline(400, 280, 140, 118),
      text: [285, 225, 230, 110],
    },
    {
      x: 106, y: 510, w: 388, h: 210, radius: 0, font_px: 16, flow_px: 18,
      ko: '우리가 처음 만났던 그날부터 지금까지 단 한 순간도 후회한 적이 없었어!',
      outline: ellipseOutline(300, 615, 192, 102),
      text: [152, 570, 148, 90],
    },
    {
      x: 406, y: 48, w: 148, h: 94, radius: 0, font_px: 26, flow_px: 26,
      ko: '응!',
      outline: ellipseOutline(480, 95, 72, 46),
      text: [432, 65, 96, 60],
    },
  ],
};

const afterData = {
  width: 600,
  height: 800,
  saved: false,
  lettering_px: 22,
  save_error: null,
  boxes: [
    {
      x: 56, y: 80, w: 128, h: 400, radius: 0, font_px: 19, flow_px: 22,
      ko: '잠깐만 기다려 봐! 지금 당장 설명할게, 진짜 중요한 이야기니까 꼭 들어줘!',
      outline: ellipseOutline(120, 280, 62, 198),
      text: [72, 130, 96, 300],
    },
    {
      x: 254, y: 155, w: 292, h: 250, radius: 0, font_px: 19,
      ko: '이건 함정이야! 절대 뒤돌아보지 말고 지금 당장 저 출구로 뛰어!',
      outline: [
        ...ellipseOutline(330, 280, 74, 122),
        [404, 280],
        ...ellipseOutline(470, 280, 74, 122),
      ],
      text: [272, 200, 116, 160],
      parts: [
        { text: [424, 200, 92, 160], font_px: 24, ko: '이건 함정이야!' },
        { text: [284, 200, 92, 160], font_px: 19, ko: '절대 뒤돌아보지 말고 지금 당장 저 출구로 뛰어!' },
      ],
    },
    {
      x: 106, y: 510, w: 388, h: 210, radius: 0, font_px: 24, flow_px: 26,
      ko: '우리가 처음 만났던 그날부터 지금까지 단 한 순간도 후회한 적이 없었어!',
      outline: ellipseOutline(300, 615, 192, 102),
      text: [148, 548, 304, 134],
    },
    {
      x: 406, y: 48, w: 148, h: 94, radius: 0, font_px: 26, flow_px: 26,
      ko: '응!',
      outline: ellipseOutline(480, 95, 72, 46),
      text: [432, 65, 96, 60],
    },
  ],
};

function buildHtml(label, readerJs, pageOut) {
  const safeReader = readerJs.replace(/<\/script/gi, '<\\/script');
  return `<!doctype html>
<html lang="ko">
<head>
<meta charset="utf-8"/>
<title>${label}</title>
<style>
  body { margin: 0; padding: 16px; background: #1e293b; font-family: system-ui, 'Noto Sans KR', sans-serif; color: #fff; }
  h2 { margin: 0 0 12px; font-size: 16px; letter-spacing: -0.01em; }
  .stage { position: relative; width: 360px; height: 480px; }
  .stage img { display: block; width: 360px; height: 480px; }
  .rst-bar { display: none !important; }
  #metrics { margin-top: 12px; font: 11px/1.4 monospace; white-space: pre-wrap; color: #e2e8f0; }
</style>
</head>
<body>
  <h2>${label}</h2>
  <div class="stage">
    <img id="page" src="${svgDataUrl}" width="360" height="480" alt="manga"/>
  </div>
  <pre id="metrics"></pre>
  <script>
    window.fetch = () => Promise.reject(new TypeError('cors'));
    window.__TAURI_INTERNALS__ = {
      invoke: async (cmd) => {
        if (cmd === 'post_reader_page') return ${JSON.stringify(pageOut)};
        return null;
      }
    };
  </script>
  <script>${safeReader}</script>
  <script>
    setTimeout(() => {
      const range = document.createRange();
      const texts = [...document.querySelectorAll('.rst-text')].map((el, i) => {
        const cs = getComputedStyle(el);
        const fs = parseFloat(cs.fontSize);
        const tr = el.style.transform || '';
        const m = tr.match(/scale\\(([\\d.]+)\\)/);
        const scale = m ? Number(m[1]) : 1;
        const r = el.getBoundingClientRect();
        const box = el.closest('.rst-box').getBoundingClientRect();
        const target = el.querySelector('span') || el;
        range.selectNodeContents(target);
        const lr = range.getBoundingClientRect();
        return {
          idx: i,
          text: el.textContent.slice(0, 16),
          flow: el.classList.contains('rst-flow'),
          fontSize: Number(fs.toFixed(2)),
          scale,
          effectivePx: Number((fs * scale).toFixed(2)),
          lineHeight: el.style.lineHeight || cs.lineHeight,
          letterSpacing: el.style.letterSpacing || cs.letterSpacing,
          insideBox: r.left >= box.left - 1 && r.right <= box.right + 1 && r.top >= box.top - 1 && r.bottom <= box.bottom + 1,
          linesInsideBox: lr.width === 0 || (lr.left >= box.left - 1 && lr.right <= box.right + 1 && lr.top >= box.top - 1 && lr.bottom <= box.bottom + 1),
        };
      });
      document.getElementById('metrics').textContent = JSON.stringify(texts, null, 2);
    }, 1200);
  </script>
</body>
</html>`;
}

function runChrome(htmlPath, shotPath) {
  const fileUrl = `file:///${htmlPath.replaceAll('\\', '/')}`;
  execFileSync(CHROME, [
    '--headless=new',
    '--disable-gpu',
    '--no-sandbox',
    '--window-size=420,760',
    '--virtual-time-budget=4000',
    `--screenshot=${shotPath}`,
    fileUrl,
  ], { stdio: 'inherit' });
  const dom = execFileSync(CHROME, [
    '--headless=new',
    '--disable-gpu',
    '--no-sandbox',
    '--window-size=420,760',
    '--virtual-time-budget=4000',
    '--dump-dom',
    fileUrl,
  ], { encoding: 'utf8' });
  const m = dom.match(/<pre id="metrics">([\s\S]*?)<\/pre>/);
  return m ? JSON.parse(m[1].replace(/&quot;/g, '"').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&')) : [];
}

function sha256File(p) {
  return createHash('sha256').update(fs.readFileSync(p)).digest('hex');
}

const tmpDir = fs.mkdtempSync(path.join(process.env.TEMP || '/tmp', 'rst-balloon-verify-'));
try {
  const beforeHtml = path.join(tmpDir, 'before.html');
  const afterHtml = path.join(tmpDir, 'after.html');
  const beforePng = path.join(RECEIPT_DIR, 'before.png');
  const afterPng = path.join(RECEIPT_DIR, 'after.png');

  fs.writeFileSync(beforeHtml, buildHtml('BEFORE (origin/main reader.js + old layout)', beforeJs, beforeData));
  fs.writeFileSync(afterHtml, buildHtml('AFTER (fixed reader.js + layout + Decision split)', afterJs, afterData));

  const before = runChrome(beforeHtml, beforePng);
  const after = runChrome(afterHtml, afterPng);
  const report = {
    sourceCommit: SOURCE_COMMIT,
    viewport: { width: 360, height: 480 },
    browser: 'Chrome headless',
    screenshots: {
      'before.png': sha256File(beforePng),
      'after.png': sha256File(afterPng),
    },
    before,
    after,
    checks: [
      { id: 'narrow_vertical_larger', pass: after[0].effectivePx > before[0].effectivePx && after[0].linesInsideBox },
      { id: 'double_balloon_split_larger', pass: after[1].effectivePx > before[1].effectivePx && after[2].effectivePx > before[1].effectivePx && after[1].linesInsideBox && after[2].linesInsideBox },
      { id: 'off_center_oval_larger', pass: after[3].effectivePx > before[2].effectivePx && after[3].linesInsideBox },
      { id: 'normal_balloon_preserved', pass: after[4].effectivePx === before[3].effectivePx && after[4].linesInsideBox },
      { id: 'all_inside_box', pass: after.every((t) => t.insideBox && t.linesInsideBox) },
    ],
  };
  fs.writeFileSync(path.join(RECEIPT_DIR, 'browser-report.json'), JSON.stringify(report, null, 2) + '\n');
  console.log(JSON.stringify(report, null, 2));
} finally {
  fs.rmSync(tmpDir, { recursive: true, force: true });
}
