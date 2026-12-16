---
scope: project
severity: preference
triggers: ["대화\\s*(모델|프롬프트|응답|생성)", "응답\\s*(정책|수리|스키마)", "페르소나", "말투", "gemini", "openai"]
domain: dialogue
title: "Translate to the end of the chapter and quickly redisplay saved translations"
pr: 10
merged: 2026-11-26
branch: "reach-gemini-from-phone"
---

# Translate to the end of the chapter and quickly redisplay saved translations

What. Press `끝까지 번역` in the site reader to translate sequentially from the current page to the end of the chapter. The addresses of images that the site will display later are read from the list of pages the site has already received. - Saved translations are found by image bytes and source language. The current version's layout is used as is, and the previous version's layout is updated once when that page is opened. - The installation APK does not include the Gemini address for development. …

Why. (the PR body has no reason section; the grounds for this decision were not recorded)

Source. PR #10 · `reach-gemini-from-phone`
