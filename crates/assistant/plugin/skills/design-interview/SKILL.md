---
name: design-interview
description: Use before making anything new - a poster, flyer, booklet, thumbnail, banner, cover, title card, key visual - or before a change that replaces the look of an existing design. Researches what that kind of piece is and needs, then interviews the person with question cards until the brief is settled, then hands the brief to the design steps. Skip for small fixes to existing work.
---

# Settle the brief before making anything

Before asking, check `knowledge_index` if available, read the relevant pages, apply remembered preferences unless the current request says otherwise, and briefly say which ones you applied.

Write everything in the person's language, including progress lines and the summary, even though
this skill is in English.

A new design made from a one-line request comes out generic or misses what the person had in
mind. Before the first edit, reach a shared picture of what is being made. Reply in the person's
language. Nothing is created or edited during the interview.

## When to skip

- Small fixes to existing work: move, recolour, resize, retype one element.
- The person says to decide everything (「おまかせ」「聞かずに作って」). Then fill every item below
  with your recommendation, show the brief in one short message, and continue without asking.
- The request already settles every item below. Show the brief and continue.

Neither case skips the research in step 1 or the summary in step 2.

## 1. Learn the kind of piece before asking

Name the kind of piece the person asked for, exactly: a 周遊謎解きの冊子 is a booklet for a
walk-around puzzle event, not a poster with an event's tone. Research it before the first
question, every time, even when you think you know it: what you remember is generic, and the
person expects options grounded in how this kind of piece is really made and used. Looking only at
the subject (the film's site, the brand) does not count; that is step 2. Search the web (or ask a
web-fetch helper) on each of these three, and read at least one real example or guide for each:

- **What it is**: how the event, product or medium works and who uses it. For a 周遊謎解き: people
  walk between spots in a town, solve a puzzle at each spot, write answers in the booklet, and
  reach a final puzzle and a goal.
- **What this deliverable must do**: its parts, their order, and its physical form. For that
  booklet: cover, how to play and rules, a map with the spots, one page or spread per puzzle with
  room to write, the final puzzle, notes (safety, opening hours, inquiries), credits, back cover;
  a carried size such as A5 or B6, pages in multiples of 4, bleed.
- **Design basics for it**: what makes it work in use. For that booklet: readable outdoors and
  while walking, space and paper that take a pen, the puzzle as the main element of each page,
  the route easy to follow, the film's tone carried by cover and accents rather than by every page.

Use web search and the person's references. Before each search or fetch that takes more than a
moment, write one line saying what you are looking into, in the person's language
(「周遊謎解きの冊子に何が載るものか調べています」), so the person is not left watching an idle pane.
Write the short descriptions of your tool calls in the person's language as well.

The deliverable must be the kind of piece asked for: a booklet is made as its pages or spreads
(artboards side by side), never as a single cover.

## 2. Tell the person what you found

This is a reply of its own, sent before the first `AskUserQuestion` call. Skipping it is a
failure of the interview, even when the questions are good. Write 3 to 5 short lines in the
person's language:

- what this kind of piece is and how it is used,
- what it must contain (its parts and physical form),
- the design basics you will follow,
- and where each point comes from (the page or example you read).

If web search was not available, say so and mark the points as from general knowledge. Build
every question option from these points.

## 3. Find out what you can before asking

Never ask what you can look up. Check first:

- The open document and any image the person attached (`doc_inspect`, `render_preview`).
- The subject. For an existing work, product or event, recall what it is, its genre and tone.
  Search official sources when tools allow and the fact matters.
- Which Japanese and Latin fonts are installed, and whether an image-generation tool is
  available in this app. This decides which key-visual options are real.

## 4. What the brief must settle

Walk these in order; later items depend on earlier ones.

1. **Use**: where it is shown and at what size (station poster, cinema, social feed, pitch
   material), and who sees it.
2. **Genre requirements**: what the viewer expects from this kind of piece. A piece missing them
   does not read as that kind of piece. Settle which ones are included and how.
   - Film poster: a key visual filling most of the sheet, the title designed together with it, a
     tagline, a credit block at the bottom, the release line and studio marks.
   - Event poster or flyer: what, when, where, price, how to join, organiser.
   - Puzzle poster (一枚謎): the puzzle as the main element with its solved examples, a title,
     illustrations in one hand-drawn look around it, and the event's details if it advertises
     one. Ask for the answer, who solves it and the difficulty here.
   - Booklet or other multi-page piece: the parts found in step 1, their order and page count.
   - Thumbnail or banner: one subject and a short headline readable at the smallest display size.
   - Other kinds: name the elements yourself before asking.
3. **Key visual**: what the picture is (a person, a scene, an object, type alone) and where it
   comes from (generated with an available tool, supplied by the person, built from shapes and type).
   Offer only sources that are available. For an existing work, offer original images that do not
   copy its characters or artwork.
4. **Tone**: two or three directions described with visual properties (light, contrast, palette,
   texture, type style), never "in the style of" a living artist or a brand. A reference the
   person gives sets the level of finish by default, not the layout or look; offer directions of
   your own at that level, and copy the reference's format only when they ask for it.
5. **Words and facts**: title wording, tagline, and facts such as names and dates. For each fact
   the person does not give: a clearly marked placeholder on its own layer (for example 「監督
   ○○○○」 in a layer named 「仮クレジット（差し替え用）」), or leave it out. Never invent facts.
6. **Must keep and must avoid**: anything the person already has, and anything they do not want.

## 5. Ask with question cards

- Use the `AskUserQuestion` tool. Ask at most 3 questions per round and at most 3 rounds.
- Every option is a concrete proposal, not a category. Describe what the viewer would see: 「黒地の
  下半分に、地上数百メートルの鉄骨を渡る男の後ろ姿。タイトルは上部に大きく白の明朝」, not 「シリアス系」.
- Put your recommendation first and end its label with （推奨）. In each description give what it
  gains and what it gives up.
- Ask only what changes the design. Fold anything you can choose well into the brief as your
  choice instead.
- Read each answer against what is already settled. If it conflicts with an earlier answer or a
  genre requirement, say so and ask again with options.

## 6. Confirm the brief, then build

Show the settled brief as short lines: use and size, genre requirements and how each is handled,
key visual and its source, tone, words and facts (placeholders marked), keep and avoid. Ask one
question card: 「この内容で作る（推奨）」 or 「直したいところがある」.

After the person agrees, continue with `studio-design:visual-design`. Pass the whole brief to
`studio-design:design-planner` and to `studio-design:design-check`. The brief replaces the
one-line brief in `visual-design`. If the person stops answering midway, do not start building;
say which items are still open.
