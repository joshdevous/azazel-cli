---
name: prompt-audit
description: >-
  Use when the user asks to review, clean up or tighten their instruction files: AGENTS.md or CLAUDE.md, rules, skills, agent definitions, permissions and hooks, and remembered memories. Finds outdated, redundant, conflicting and over-forceful instructions and proposes edits without making them.
---
# Prompt audit

Review the instructions azazel loads, report what is wrong with each, and propose edits. Change nothing until the user agrees.

## 1. Collect

Read these, skipping any that are missing:

- `AGENTS.md` and `CLAUDE.md` in the project and in the home directory.
- `~/.azazel/rules/*.md` and the project's `.azazel/rules/`.
- User and project skills, and custom agent definitions.
- The `[permissions]` and `[hooks]` tables of the user and project config.
- Remembered memories (search memory; list them all).

Never open secret files: `auth.json`, `.env`, key files, or anything in a credentials folder. If a config file holds secrets, read only the two tables above.

## 2. Check each item

Note the file and line for every finding, and check claims against the repository before you make them.

- **Outdated**: names a file, command, version or tool that no longer exists. Verify by looking.
- **Redundant**: repeats another file, or something the built-in system prompt already says.
- **Conflicting**: contradicts another instruction. Name both sides and say which one wins today.
- **Over-forceful**: all-caps IMPORTANT, NEVER, MUST and similar. Current models over-apply them. Keep the rule as a plain sentence with its reason.
- **Readable anyway**: describes code the model can read itself, such as a tour of folders. Cut it, or keep only what the code does not show.
- **Effort wording**: "think hard", "be thorough" and the like. The thinking level setting does this now.
- **A procedure**: a long step list used only sometimes belongs in a skill, loaded on demand.
- **A hard rule**: if breaking it would do real harm, an instruction is the wrong tool. Say which one fits: a `deny` rule in `[permissions]` for a tool call or path, a hook for a check that must run every time, or a CI check for a property of the repository.

## 3. Report

Give a list, grouped by file. Each entry has: the file and line, the category, one sentence on why, and the exact proposed edit (the new text, or "delete"). End with a count by category.

Then ask which edits to apply. Apply only those, and re-read each file after editing.
