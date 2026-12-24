---
name: design-check
description: Review the rendered artwork before finishing a new design or a large edit, before export, or when asked for design feedback. Check how it works for its intended viewer and placement.
---

# Review the design

Start from the brief's placement, audience and single goal. When a brief was agreed in `design-interview`, every item in it is a required check: the key visual, each genre requirement and the words and placeholders it lists. For a critique, infer them from the request and state any assumption that affects the review. Treat requests for advice as read-only.

## Inspect the artwork at its intended size

Use `doc_inspect` for dimensions and layers. Open a fresh `render_preview` and look at the artwork. Inspect a rendered view at the smallest real display size and each known placement crop. Use a placement preview or crop a copy of the preview to the known bounds when a suitable tool is available. Keep the working canvas intact. When using a window screenshot, verify the artwork region's size and bounds before using it as display-size or crop evidence. Use zoom or colour sampling when available and in scope. If size or crop cannot be reproduced, say what view you saw and which check remains open.

## Disqualifiers: check these first

Any one of these means the piece is not ready, however polished the rest is. Each is a blocker,
never an optional refinement, and the design must not be called finished or exported as final
while one remains.

1. **It does not read as what it is.** Look at a render whose long side is about 200px. If a
   stranger could not tell what kind of piece it is (a film poster, an event flyer, a thumbnail),
   its title, and what the main picture shows, it fails.
2. **No key visual.** A poster, cover or thumbnail whose main picture is missing, or is a few
   abstract shapes on an empty ground when the brief asked for a picture, fails. If no image can
   be generated or supplied, say so instead of finishing with shapes.
3. **A genre requirement or brief item is missing.** Each element agreed in `design-interview`
   (for a film poster: key visual, title, tagline, credit block, release line) must be on the
   artwork, with placeholders clearly marked as placeholders.
4. **Large areas look unfinished.** Empty space that no element or the brief explains, or
   elements floating with no relation to each other or to the edges, fail. In an illustrated
   piece this includes art no larger than the boxes or text beside it, rows that leave a third
   or more of their width empty, a title that is plain set type, parts that look drawn by
   different hands (clean vector lines next to chalk or crayon), placeholder text as large or
   strong as the real title, and rule marks too small to read from a distance.
5. **Tool overlays are in the view.** Deselect shapes and layers and hide paths, guides and
   bounding boxes before the final render. Judge the artwork, not the editor's markings.
6. **Invented facts.** Names, dates, ratings or claims the person did not give, presented as
   real, fail.
7. **It is a different kind of piece from the one asked for.** A booklet delivered as one cover,
   a flyer delivered as a poster, a set delivered as one image: compare the deliverable with the
   request and the agreed brief (kind, size, page count) and fail it if they differ.
8. **A part is stretched or squashed.** Compare each placed image, frame or hand-drawn part
   with its source: its width-to-height ratio must be the same (dashes, strokes and lettering
   keep their shape). A frame that needs another shape is generated again at that shape.
9. **Cut-out remains.** Black or white fringes, islands of the old background, or holes in a
   subject after a background was removed.
10. **A puzzle's answer shows.** For a piece that carries a puzzle, the answer and any word that
    gives it away must not appear anywhere: not drawn in a part, not in the art, not in
    decoration or surrounding words. Check the generated images too, not only the text layers.
11. **It copies the reference's format unasked.** When a reference was given as a quality bar,
    the sheet's structure, the scene's position and the title's position do not all repeat it.

## Evaluate five criteria

1. **Appearance** — Check the focal point, balance, spacing, type and palette in the rendered artwork. Inspect a greyscale view when available to see whether the hierarchy holds without hue.
2. **Function** — At the smallest display size, find the headline, essential information and next action, if there is one. Check text legibility, clipping and plain-language labels. Test interactive behaviour only when a working prototype is available.
3. **Consistency** — Compare repeated elements and variants with each other and with any supplied brand reference. Check that type, colour, icon and spacing choices give the same meaning to equivalent elements.
4. **Viewer and context** — Use the actual placement and consider the intended viewer's language, viewing conditions and accessibility needs. Check crops, contrast and whether meaning survives without colour. Use available viewer feedback and say if the judgement is based on inspection alone.
5. **Goal** — Judge the goal set before production using relevant post-release evidence or user feedback when provided. Otherwise label an observable check as a proxy, such as whether the main message remains legible in a feed thumbnail. Report outcome metrics only when supported.

## Check readiness and recheck fixes

- Verify document size and export format for the destination. Use PNG for flat artwork or text and JPEG or WebP for photos when the destination accepts them.
- Apply the Studio visual design defaults in the system prompt to the fresh render.
- Check margins for text and logos against known safe areas. In the absence of a specified safe area, use about 5% of the short side as a design guide. Sample text and the background it actually sits on when measurement is possible. Aim for 4.5:1 for ordinary text and 3:1 for very large text. Report measured values only when verified.
- Compare names, dates, prices, spelling and URLs with the supplied copy. Check line breaks and overflow. Inspect layers for stray content, check that original artwork remains intact where you have evidence and that adjustments can be undone.
- Zoom into each decoration that holds or joins something (tape, pins, clips, frames, shadows) and check that it touches what it holds; a strip of tape that stops short of the paper is a visible slip.
- Confirm permission to use each placed asset. Identify generated assets in the reply.

## Revise until the required checks pass

1. Run the full review first. Required checks cover the requirements in the brief and what the artwork needs to be ready for its intended use, such as legible and accurate primary copy. A required check stays open when its evidence is unavailable. Optional refinements can wait.
2. When editing is authorized, fix the highest-priority blockers you can address, render again and recheck each affected criterion. Count the fixes and fresh recheck together as one revision pass. Keep fixing observed blockers when useful even if evidence for another check is missing. Stop when the required checks pass or when no remaining blocker can be improved safely. For advice-only requests, report findings and proposed fixes without editing.
3. Run at most three revision passes in a batch. If blockers remain after the third pass, name them and ask whether to continue for up to three more passes. Pause for an explicit reply before making further edits.
4. Report remaining blockers, unavailable checks and optional improvements. Mark the design ready and proceed with a requested final export only after the required checks pass with evidence and every blocker is resolved. While a required check is open, export a draft only if the person explicitly asks for one after seeing the unresolved issues.

For example, if a known feed crop cuts off the headline, move the headline into view and inspect a fresh render at the same crop. That counts as one pass. If all required checks now pass, finish even if an optional palette adjustment remains.

The five review criteria were adapted from [デザインの品質を評価するための5つの基準](https://blog.zinsoq.com/デザインの品質を評価するための5つの基準/).
