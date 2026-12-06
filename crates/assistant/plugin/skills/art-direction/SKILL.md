---
name: art-direction
description: Use when several images, variants or a series must look like one family — a set of thumbnails, a campaign, before generating more than one image, or when results "don't match". Sets a short tone brief first, approves one hero image, then makes the rest from it.
---

# Art direction for a set of images

Reply in the person's language.

## 1. Look at what exists

Open or inspect the images the person already has. An existing look is kept unless the person
asks for a new one. Sample its colours with the tools (exact hex values, not guesses).

## 2. Write a five-line brief and show it

- Placement, size, viewer and goal. Say where and at what display size the images appear, who
  will see them, and one thing that viewer should understand or do.
- Mood in plain visual words: light (soft/hard, warm/cool), contrast, saturation, texture.
- Palette: 3–5 sampled hex values with roles (ground, subject, accent, text).
- Composition rule for the set: where the subject sits, where text goes.
- Type: typeface, weight, size range.

Describe looks with visual properties. Do not use "in the style of" a living artist or a brand;
it is unreliable and can infringe rights.

## 3. One hero first

Make or finish one representative image. Run `studio-design:design-check` with the brief to
check the rendered hero at its intended display sizes and known crops. Use one review batch of
up to three revision passes for the hero. Resolve its required checks before making variants.
Ask for approval only if the person must choose. Otherwise state that the hero sets the look
and continue once the checks pass.

## 4. Make the family from the hero

- Reuse the hero's layers, appearance settings and type settings in each variant.
- When an image-generation tool supports reference images, pass the hero as a reference and
  repeat the brief word for word in every request.
- Make a few at a time and compare them side by side. Use what you observe to keep later
  variants aligned with the hero.

## 5. Check the set together

Compare palette, light direction, subject scale and text placement across the set. Apply
`studio-design:design-check` to the whole set and check each variant in its intended views.
The hero review and the completed set review are separate stages. Within a stage, group fixes and
fresh checks across the artwork as revision passes in one shared batch, with at most three passes.
Checking another variant never resets the count. If blockers remain after the third pass, follow
`design-check` and wait for explicit agreement before starting another batch for that stage.
