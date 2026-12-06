# studio-design

A Claude Code plugin embedded in craft-assistant. The Assistant pane writes the plugin to a
private temporary directory and passes it with `--plugin-dir`. The directory is removed when the
assistant process is cleaned up.

- `design-interview`: before making anything new, settle the brief with the person through
  question cards (use, genre requirements, key visual, tone, words and facts, keep and avoid).
- `visual-design`: brief, composition, hierarchy, type and colour for one image.
- `art-direction`: a short tone brief that keeps several images or variants consistent.
- `copywriting`: words that go on an image (headlines, catch copy, labels).
- `design-check`: review rendered artwork for its intended viewer and placement before finishing
  or exporting. Also handles requests for feedback.
- `learn`: check for duplicates and save a lesson to CCC-DB on request. With an existing global
  Claude Code `ccc_db` setup, use `/learn` in the app (full command `/studio-design:learn`) and
  approve the proposed record in the pane.

Agent:

- `design-planner` (runs on Opus): plans one image once at the start of a new design; the main
  session (Sonnet) builds it.

The text originated in AI Cursor Photo Studio’s bundled assistant plugin and is licensed under
MIT OR Apache-2.0.
