---
scope: project
severity: contract
triggers: ["대화\\s*(모델|프롬프트|응답|생성)", "응답\\s*(정책|수리|스키마)", "페르소나", "말투", "gemini", "openai"]
domain: dialogue
title: "Fit the translation within the speech bubble outline at the same font size as the original text, and separate the lines of attached speech bubbles."
pr: 9
merged: 2026-11-25
branch: "fit-korean-dialogue-inside-manga-balloons"
---

# Fit the translation within the speech bubble outline at the same font size as the original text, and separate the lines of attached speech bubbles.

What. The cover is not rectangular but is cut in a curve along the speech bubble border printed on the page. The margin inward from the border increases in proportion to the speech bubble size, covering the edge characters, the last line, and even the faint smudging of the text, while not touching the border or adjacent speech bubbles. - Location: `src-tauri/src/balloon. …

Why. The manga reader app translates English and Japanese manga pages once, covers the speech bubbles where the original text was with white, and then places the Korean text on top. Until now, rectangular covers would obscure drawings outside the speech bubbles or leave edge characters, and two closely attached lines of dialogue would sometimes be mixed into one block. If the cover damaged the drawing or neighboring speech bubbles, left original text behind, or mixed up dialogue from different speakers, the scene could not be read even if the translation was correct. By deriving rules from the page's own borders and text shapes, the same method was applied correctly even to manga seen for the first time.

Source. PR #9 · `fit-korean-dialogue-inside-manga-balloons`
