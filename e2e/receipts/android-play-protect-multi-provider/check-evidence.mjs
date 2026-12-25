import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import test from 'node:test';

const folder = 'e2e/receipts/android-play-protect-multi-provider';
const testedSource = '87a37e099938db6e195e656effaf21ad8a950a33';
const receiptPath = `:(exclude,glob)${folder}/**`;
const pinned = {
  'apk-badging.txt': 'c5bd531499b2777e2c67a20a419d123156564172d24eea748f16f7356b1b57f2',
  'focused-tests.txt': '46a6f543cca16160a81220dd5ea15cd2cd5d498375014cd1b2db6d7e03c69809',
  'merged-manifest.xml': 'cd833a9e5d7d5b1502f100b5465905cc569bd1b55bb43a43599bbbdb049d053a',
  'options-browser-report.json': '2d0810439065763a7c813396f955d8214b2f2678d977c3abec4712ef1379a0b5',
  'options-desktop.png': '1729bbe256be5d8c7ebc002bd7b4fd63742544d78a0a719d05df87d5cb67f4e2',
  'options-phone.png': 'e737153d46427db41c4a8ac862def21a82624e31d6e5faf02d4bb27ca88359d4',
  'verify-options.py': '56403033462f6895e7abbd2df33d19d7f92763b6d8e24b61faa3042861ddba7b',
};
const bannedManifestTokens = [
  'OverlayService',
  'BIND_ACCESSIBILITY_SERVICE',
  'CaptureService',
  'FOREGROUND_SERVICE',
  'FOREGROUND_SERVICE_MEDIA_PROJECTION',
  'SYSTEM_ALERT_WINDOW',
  'POST_NOTIFICATIONS',
];

const git = (...args) => execFileSync('git', args);
const read = (name) => git('show', `HEAD:${folder}/${name}`);

test('source code at HEAD matches the tested commit', () => {
  git('diff', '--exit-code', '--no-renames', testedSource, 'HEAD', '--', '.',
    receiptPath,
    ':(exclude,glob).wiki/**');
});

test('all receipt artifacts match their recorded SHA-256 digests', () => {
  for (const [name, digest] of Object.entries(pinned)) {
    assert.equal(createHash('sha256').update(read(name)).digest('hex'), digest, name);
  }
});

test('merged manifest and APK badging omit legacy capture and accessibility declarations', () => {
  const manifest = read('merged-manifest.xml').toString('utf8');
  const badging = read('apk-badging.txt').toString('utf8');
  for (const token of bannedManifestTokens) {
    assert.ok(!manifest.includes(token), `merged manifest contains ${token}`);
    assert.ok(!badging.includes(token), `apk badging contains ${token}`);
  }
  assert.ok(manifest.includes('android.permission.WRITE_EXTERNAL_STORAGE'));
  assert.ok(badging.includes('android.permission.WRITE_EXTERNAL_STORAGE'));
});

test('browser /options report verifies layout, model switching, keys, and persistence', () => {
  const report = JSON.parse(read('options-browser-report.json').toString('utf8'));
  assert.equal(report.sourceCommit, testedSource);
  assert.equal(report.viewports.desktop.overflowX, false);
  assert.equal(report.viewports.desktop.gridColumns, 2);
  assert.ok(report.viewports.desktop.minTouchTarget >= 48);
  assert.equal(report.viewports.phone.overflowX, false);
  assert.equal(report.viewports.phone.gridColumns, 1);
  assert.ok(report.viewports.phone.minTouchTarget >= 48);
  assert.equal(report.checks.length, 10);
  assert.ok(report.checks.every((c) => c.pass === true));
  for (const [file, digest] of Object.entries(report.screenshots)) {
    assert.equal(pinned[file], digest, `screenshot digest mismatch for ${file}`);
  }
});

test('focused test log records passing results for the repaired source', () => {
  const log = read('focused-tests.txt').toString('utf8');
  assert.ok(log.startsWith(`Source: ${testedSource}\n`));
  for (const pattern of [
    /^test result: ok\. 11 passed; 0 failed/m,
    /^android_plugin_edges: test result: ok\. 3 passed; 0 failed/m,
    /^multi_provider_edges: test result: ok\. 6 passed; 0 failed/m,
    /^reader_edges: test result: ok\. 12 passed; 0 failed/m,
    /^web_host_files: test result: ok\. 5 passed; 0 failed/m,
    /^contract: test result: ok\. 4 passed; 0 failed/m,
    /^Tests  32 passed \(32\)$/m,
  ]) {
    assert.match(log, pattern);
  }
});
