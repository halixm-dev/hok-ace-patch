---
name: ask-gemini
description: Delegate a read-only review, debugging check, or second opinion to Google Antigravity via agy when the user asks to use Antigravity, agy, or Gemini through Antigravity.
---

# Ask Antigravity

1. From the repo root, use Google's unmodified `agy` CLI. Give it one question and the specific paths it may read. Keep credentials, signing keys, and local device data out of the task.

   ```powershell
   $agyPrompt = 'Read VERSION only. Report the version. Do not run shell commands or edit files.'
   $agyOutput = & agy -p $agyPrompt --model gemini-4-hydrogen-medium --mode plan --output-format json --print-timeout 240s
   $agyExitCode = $LASTEXITCODE
   $agyResult = $agyOutput | ConvertFrom-Json -ErrorAction Stop
   ```

   Default to Gemini 4 Hydrogen Medium. Use `gemini-4-hydrogen-high` with at least 300s for deeper reviews or when asked for High. If either model is unavailable or the user requests another Gemini model, use `agy models` to select an available Medium or High variant. Give the shell call enough time to collect the result. If the Codex sandbox blocks Antigravity's local port or profile files, request escalation for the specific CLI call.

2. Accept the result only when the exit code is zero, `status` is `SUCCESS`, `denied_actions` is absent or empty, and the requested output is present. For denied actions, narrow the prompt to file reads and retry once. For a timeout, retry once with a longer limit. If the CLI reports an authentication error, ask the user to sign in with interactive `agy`.

3. Check findings against the named files before acting on them. Use `-r <conversation_id>` only to follow up on the same task. When the caller needs structured output, pass `--json-schema <schema-file>` and check `structured_output`.

Keep `--mode plan` and the prompt's read-only instruction together. Leave `--disable-slash-commands` and `--dangerously-skip-permissions` unset.
