---
name: learn
description: Save a lesson to CCC-DB only when the person explicitly requests it, such as 「この学びをCCC-DBに残して」 or "Save this lesson to CCC-DB."
---

# Save a lesson to CCC-DB

Start this workflow only when the person invokes `/learn` (the app's alias for `/studio-design:learn`) or expressly asks to save a lesson to CCC-DB. Use `$ARGUMENTS` when provided. Otherwise, use the lesson they identified in the current conversation. Ask which lesson they mean if it is unclear.

Use the person's language, Japanese or English. Keep the lesson specific and actionable. Remove secrets, credentials, and personal details before searching or preparing the record.

## Choose one category

- `bug` — a failure pattern or pitfall
- `tool` — how to use a tool
- `pattern` — a code or design pattern
- `workflow` — a process improvement
- `config` — configuration or environment setup
- `role` — how a CCC role should act or decide
- `ops` — operations, deployment, or infrastructure
- `content` — content production
- `ui` — UI or UX

## Check for duplicates

Call `mcp__ccc_db__search_lessons` with a relevant `keyword` and an explicit integer `limit` of `5`. If an equivalent lesson exists, tell the person and stop. If a similar lesson exists, explain what the proposed lesson adds before saving it. If the search fails, stop and report that the duplicate check could not finish.

If the CCC-DB tools are missing, explain that this feature uses the existing CCC installation's `ccc_db` registration in the user's global Claude Code configuration. If the tools fail to connect, report the connection failure. Use CCC-DB as the sole destination for this workflow.

## Prepare the record and confirm

Show the person the fields you propose to save. Use the same values for `mcp__ccc_db__add_lesson` so the person can approve the write in the app's confirmation card.

- `date` — today's local date in `YYYY-MM-DD` format
- `lesson` — what to remember, in one or two sentences
- `category` — one of the categories above
- `role` — the CCC role that learned it (`秘書`, `CEO`, `CTO`, `CCO`, `CPO`, `COO`, `CDO`, `CIO`, `PMO`, `Engineer`, `QA`, or `N/A` if none applies)
- `context` — when it matters, in one or two sentences
- `action` — what to do next time, in one or two sentences

After a successful write, give the category and a short summary. If the person declines, stop. If the write fails or its result is unclear, report the outcome and wait for the person before trying again.
