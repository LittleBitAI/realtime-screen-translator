import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import test from 'node:test';

const folder = 'e2e/receipts/tiny-balloon-decision-referee';
const testedSource = 'e6b4968cdcd7d52c9ea089dbb68bf9e9e03eec0d';
const receiptPath = `:(exclude,glob)${folder}/**`;
const pinned = {
  'after.png': '3e8310419dd84f97bcc9bf34037baefd919ff1235b2b79edb16ae7181a323826',
  'api-report.json': 'c80b0ad9a00c079bca18da59d814acd56d995a7a8387347210e299803c37cd02',
  'before.png': 'ed3fee952d7d6dbd56b7b65127ce496c71fea8d0f3f47a0a33de08873f6d4798',
  'browser-report.json': '68de4cab1947358e2f2207a39e90e418d39661d281776cf0515003eb42f2a727',
  'focused-tests.txt': 'fab148f3b53c1d7d3d935769f69ed5561fc5566a1f56b4df96897dcb928d0e5f',
  'verification.txt': '660a81894ff70be8a430e96fefb5aa98ac7051d178130d0093f3dbebc6cebf17',
  'verify-balloons.mjs': '7cc1752d90ec56f090349a3a5e4805d2286152b7e479a6d700cd8c1bc3588d479',
};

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

test('isolated API report records all required assertions against the tested commit', () => {
  const report = JSON.parse(read('api-report.json').toString('utf8'));
  assert.equal(report.sourceCommit, testedSource);
  assert.equal(report.mode, 'isolated_loopback_http');
  assert.ok(report.assertions.length >= 10);
  assert.ok(report.assertions.every((a) => a.pass === true));
});

test('browser report verifies larger legible Korean text strictly inside balloon boxes', () => {
  const report = JSON.parse(read('browser-report.json').toString('utf8'));
  assert.equal(report.sourceCommit, testedSource);
  assert.equal(report.checks.length, 5);
  assert.ok(report.checks.every((c) => c.pass === true));
  for (const [file, digest] of Object.entries(report.screenshots)) {
    assert.equal(pinned[file], digest, `screenshot digest mismatch for ${file}`);
  }
});

test('focused offline test log records passing results for the tested commit', () => {
  const log = read('focused-tests.txt').toString('utf8').replace(/^\uFEFF/, '').replace(/\r\n/g, '\n').replace(/\x1b\[[0-9;]*m/g, '');
  assert.ok(log.startsWith(`Source: ${testedSource}\n`));
  for (const pattern of [
    /gemini::tests[\s\S]*?test result: ok\. 12 passed; 0 failed/,
    /balloon::tests[\s\S]*?test result: ok\. 23 passed; 0 failed/,
    /layout::tests[\s\S]*?test result: ok\. 5 passed; 0 failed/,
    /decision::tests[\s\S]*?test result: ok\. 2 passed; 0 failed/,
    /reader::tests[\s\S]*?test result: ok\. 23 passed; 0 failed/,
    /reader_edges[\s\S]*?test result: ok\. 12 passed; 0 failed/,
    /multi_provider_edges[\s\S]*?test result: ok\. 6 passed; 0 failed/,
    /decision_referee_edges[\s\S]*?test result: ok\. 6 passed; 0 failed/,
    /Tests\s+26 passed \(26\)/,
  ]) {
    assert.match(log, pattern);
  }
});
