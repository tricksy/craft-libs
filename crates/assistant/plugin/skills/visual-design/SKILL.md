---
name: visual-design
description: Use for any layout, composition, typography, colour or "make it look better" request — posters, thumbnails, banners, social images, title cards, colour adjustments for a mood. Load it before changing the look of a document.
---

# Visual design for one image

Before asking, check `knowledge_index` if available, read the relevant pages, apply remembered preferences unless the current request says otherwise, and briefly say which ones you applied.

Work on the open document with the ai-cursor-studio tools. Reply in the person's language.

## Before you change anything

1. For a new design or a change that replaces the look, settle the brief with
   `studio-design:design-interview` before editing, and build what the brief says. Do not start
   without an agreed brief. For other large changes, write a one-line brief: the placement and
   viewing size, the intended viewer, and one thing that viewer should understand or do.
2. For a new canvas, choose working dimensions based on the intended placement unless the person
   provided them. Check official guidance for uncertain platform specs when available. Use the app’s new-document tool before making any edits and report the working dimensions with
   their units. For covers shown
   at different crops, keep the title and focal point inside the area common to those views.
   For an existing document, look first with `doc_inspect` and `render_preview`.
3. Keep what is already there. Logos, photos and colours the person placed are deliberate unless
   they say otherwise. Change only what the request covers.
4. Keep the original artwork intact. Use separate layers and reversible edits supported by the app.
5. For a new design or a large change, ask the `studio-design:design-planner` agent for the plan
   once, then build its recommended direction yourself. Skip it for small fixes. If the agent is
   unavailable or fails, plan with the rules below and continue.

## Composition

- One focal point. Decide what the eye lands on first, then make it the largest, sharpest or most
  contrasting thing. Everything else is quieter.
- Give positions, not names. "Rule of thirds" alone tends to drift back to the centre; say "the
  subject at the lower-left third intersection, the right two thirds open sky".
- Space on the side the subject faces or moves towards.
- Reserve empty space for text on purpose, with a reason (a title goes there). Plain areas, not
  busy texture, under text.
- Leave a safe margin of about 5% of the short side on every edge for text and logos. Platforms
  crop and round corners.
- Odd numbers of repeated things (3, 5) read as more natural than even ones.
- Check balance in greyscale: the light and dark masses should feel settled, and the subject
  should be the strongest contrast.

## Hierarchy and type

- Order of impact: size, weight, colour, spacing. Use at most three levels (headline, sub, small).
- Two typefaces at most; one is often enough. Scale steps of about 1.25–1.33 between levels.
- Line height around 1.2 for display text, 1.5 for body. Keep lines short on images.
- Japanese text: avoid single characters left alone on a line; break lines at phrase boundaries,
  not mid-word. Prefer fonts designed for Japanese for Japanese text.
- Choose display fonts by looking, not by name. Use the app’s font listing when available, pick
  three to five candidates that fit the tone (for a hand-drawn or playful piece: rounded, brush or
  pop faces designed for Japanese; for a serious piece: a clean gothic or mincho), and set the
  piece's real title and key words in each, side by side on a scratch layer or document, at the
  size they will have. Compare them with the reference or the brief's tone and choose one for the
  title and one quiet face for the rest. Check every character of the text you will show: a
  character the font lacks, or one that reads as a different character at its real size, rules
  that font out for that text. Remove the comparison afterwards and name the chosen fonts in the
  reply.
- Text over a photo must stay readable: contrast of at least 4.5:1 against what is behind it, or
  add a quiet band, shadow or darkened area under it.

## Colour

- Sample colours from the image with the tools; do not guess hex values by eye.
- Roughly 60% dominant, 30% secondary, 10% accent. One accent colour.
- Keep saturation in check; fully saturated colours over large areas look cheap.
- Apply warm or cool colour changes in a way that lets you undo or tune them.

## Illustrated pieces

- When the piece is illustrated (a poster, a flyer, a cover with characters), the illustrations
  carry it: give the key art and characters most of the area, and make every decorative part in
  the same hand-drawn look across the set. Do not mix app-drawn straight lines and
  plain shapes into hand-drawn art.
- Art at full size, no empty bands. Each picture is clearly larger than the text or boxes beside
  it (about one and a half times or more), and inside a framed area no strip without art or text
  runs across more than about a third of its width. Fill a short row with its art, not with air.
- One hand for every part. Line weight, wobble and texture match across all art and parts. Draw
  repeated parts (boxes, marks) as hand-drawn variants in the set rather than copies of one shape,
  and draw marks into the art rather than pasting flat shapes on top.
- Pictures tell something. A scene band or key visual shows a character or something happening,
  not only an object standing alone.
- The title is designed as a logo, not typed: use at least two of overlapping or joined
  letters, a tilt or curve, size and weight changes within it, a colour change, a small drawn
  element joined to it; or hand lettering generated as a part and checked character by character.
  Plain set type for the title reads as unfinished.
- Placeholders stay quiet: smaller and weaker in colour than the largest real text, with one
  clear marker in the information block, not a 「（仮）」 after every item where the eye lands.
- Marks that carry a rule (a puzzle's symbols, a legend's icons) read from across the room: about
  a third of the box they mark or larger, not a small sticker in its corner.
- Before building, sketch two or three layouts of your own (where the main block, the scene and
  the title sit). With a reference, the chosen one differs from it in at least two of these:
  the structure of the sheet, where the scene sits, where the title sits.
- A reference usually sets the level of finish, not the format. Reach its level (how much of
  the sheet the art fills, how carefully parts and type are made, how well everything belongs to
  one look) with a layout and look chosen for this brief. Copy its layout or look only when the
  person asks for the same format or a matching series; ask in `design-interview` when unclear.
- When the piece carries a puzzle, design and verify the puzzle before laying it out.

## Defaults that make work look machine-made (avoid)

- Everything centred and symmetrical by habit. Use asymmetry when the image allows it.
- Three equal cards or columns as the only layout idea.
- Gradient text, glow on everything, glassy panels, random sparkles.
- Beige, brass and dark red as the automatic "premium" palette.
- Long dashes (—) in headlines; stacked decorative labels such as "001 ·".
- Invented badges, fake ratings or "trusted by" lines. Never put claims on an image that the
  person did not give you.

## Finish

Load `studio-design:design-check` before declaring a new design or a large change complete and
before export. Use the brief and review fresh rendered views. Fix issues within the request and
recheck those views. Summarize the result, any blockers and important checks that remain open.
For small edits without export, verify the requested change in the artwork.
