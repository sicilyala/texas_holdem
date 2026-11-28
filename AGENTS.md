# AGENTS.md

## Non-negotiable Working Rules

- Do **NOT** delete any user files without explicit approval.
- Do **NOT** run destructive commands such as `rm -rf`, `git reset --hard`.
- Do **NOT** stage, commit, push, or pull unless the user explicitly approves.
- Do **NOT** edit or write outside repository except temporary files in `/tmp`.
- Do **NOT** use `Node/npm/Vite/Playwright` in python codes; the cross-runtime orchestration is only allowed in shell scripts.

- When adding a new user workflow:
  - Create a shell script in `script/module/feature_folder` with a descriptive file name.
  - Codes of one workflow in different modules should be structured with the same feature folder name.
  - Write only the purpose in no more than 30 words for the new workflow in `script/README.md` by using `writing-for-agents` skill.
- Talk in ASD-STE100 simplified technical language for explanations and instructions.
- Use `my-coding-practices` skill when coding.

## Repository Map

- Repo architecture and tool chains: `README.md`, do not edit it.
- Workflows
  - `script/README.md` describes all user workflows.
  - `script/crates`: Rust workflows
  - `script/rl`: Python workflows
  - `script/web`: web workflows
  - `script/orchestra`: workflows across different modules and languages
- Documents
  - Game rules: `docs/rule/TEXAS_HOLDEM_RULES.zh-CN.md`
  - Bot baseline strategy: `docs/rule/BOT_STRATEGY.zh-CN.md`

## Coding Scope Limits

=== These bound what you PROPOSE, never what you look for ===
Report anything that is actually wrong here — including a rare-looking case,
if this project actually produces it. Then keep the fix in scope:

1. This is not a security paper. Verification is welcome; over-defense is not.
   Unless this project states otherwise, assume a cooperating operator on their
   own machine; if it has a real adversary, it will say so and that scope wins.
2. Do not add hashes, checksums or fingerprints unless the hash replaces a
   materially more expensive operation AND its result changes what happens next.
3. No defensive scaffolding: no feature flags, migration frameworks, compact
   layers or wrappers for cases that do not occur here.
4. No corner-case obsession: exotic encoding, symlink races, RTL text and
   millisecond races are out of scope unless the case is reachable through this
   project's supported use — its documented inputs, its published interface, its
   real data. Reachable is enough; you do not need a reproduction. Constructible
   in principle is not enough.
5. Where judgement is needed, judge. Do not replace it with a scoring table, a
   checklist, or a re-verification loop over something already settled.
6. None of this override security, migration, verification or review that the
   user, this project's own conventions, or a higher-priority rule asked for.
   Those were requested; they are the work, not scope creep.
