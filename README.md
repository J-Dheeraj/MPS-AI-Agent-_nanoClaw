# MPS AI Agent — nanoClaw

A local desktop assistant for drafting **Meet-the-People Session (MPS)** agency letters. A volunteer types rough case notes — Singlish, shorthand, and broken English are fine — and the app produces a short, formal letter addressed to the right Singapore government agency.

Everything runs on the machine. Drafting uses a local [Ollama](https://ollama.com) model. There is no cloud API, no API key, and (for the drafting path) no network call that leaves `localhost`.

> **Status (2026-08-24).** This is v0.1.0 — a single-window Tauri + React prototype, not the production system this repository used to hold. There is no server, no login, no audit log, and no vetter workflow. Every draft must be read by a human before it is used. See [History](#history) for what this replaced, and [Limitations](#limitations) before relying on it for real casework.

---

## Table of Contents

1. [What this app does — overview](#what-this-app-does--overview)
2. [Drafting cycle — step by step](#drafting-cycle--step-by-step)
3. [Architecture](#architecture)
4. [App.tsx explained](#apptsx-explained)
   - [The three prompts](#the-three-prompts)
   - [callOllama() — the model call](#callollama--the-model-call)
   - [cleanDraftOutput() — mechanical format repair](#cleandraftoutput--mechanical-format-repair)
   - [The learning loop](#the-learning-loop)
   - [React state and UI flow](#react-state-and-ui-flow)
5. [Configuration](#configuration)
6. [src-tauri/src/lib.rs — the Rust search backend](#src-taurisrclibrs--the-rust-search-backend)
   - [Why it is currently unreachable](#why-it-is-currently-unreachable)
   - [SSRF and retrieval guards](#ssrf-and-retrieval-guards)
   - [Search ranking](#search-ranking)
7. [Installation and setup](#installation-and-setup)
   - [Prerequisites](#prerequisites)
   - [Development mode](#development-mode)
   - [Production build](#production-build)
8. [Using the app — a full walkthrough](#using-the-app--a-full-walkthrough)
9. [Security](#security)
10. [Project structure](#project-structure)
11. [Troubleshooting](#troubleshooting)
12. [Limitations](#limitations)
13. [History](#history)
14. [References](#references)
15. [License](#license)

---

## What this app does — overview

During an MPS session, a volunteer sits with a resident (the "petitioner") and takes notes on their issue — often in Singlish, shorthand, or a mix of English and dialect, because that is how a fast face-to-face conversation gets recorded. Someone still has to turn those notes into a short, neutral, formal letter to the right agency (HDB, CPF Board, MOM, ICA, and so on) before it can go anywhere.

`MPS AI Agent` does that translation step. It is a single Tauri window with one screen:

1. The volunteer pastes or types the case notes into **Petitioner Case Notes**.
2. They click **Generate Draft**.
3. The app sends the notes to a local Ollama model (`qwen2.5:3b-instruct`) with a long, detailed system prompt that fixes the letter's structure, forbids inventing facts, and translates common Singlish phrases.
4. A second model call — the **verifier** — re-reads the draft against the same notes and strips anything not supported by them.
5. The cleaned, verified draft appears in **AI Generated Draft**, fully editable.
6. The volunteer edits it if needed, clicks **Copy Final Draft**, and pastes it into whatever system actually sends the letter (this app does not send anything itself).
7. If the volunteer's edit taught the app something reusable — a tone fix, a phrasing preference — they can click **Save Edit as Learning Rule**, and a third model call distills the edit into one general rule that gets applied (style only) to future drafts on that machine.

There is no server, no shared state between machines, and no record of who drafted what. Everything happens in this one window, backed by Ollama running on the same computer.

---

## Drafting cycle — step by step

```
INPUT
-----
1. Volunteer types case notes into the "Petitioner Case Notes" box.
   Singlish, shorthand, and broken English are fine — e.g.
     "cannot pay hdb bill liao, income drop after retrench"

2. Volunteer clicks "Generate Draft".
   generateDraft() fires. UI shows "Generating...", draft area clears.

PASS 1 — DRAFT (temperature 0.02)
----------------------------------
3. callOllama() sends a chat request to Ollama:
     system:  LETTER_DRAFTING_PROMPT (rules, format, Singlish table, agency guide)
     user:    the case notes + up to 10 approved learning rules (style-only) +
              a reminder of the exact required format

4. Ollama (qwen2.5:3b-instruct) returns a draft letter.

5. cleanDraftOutput() mechanically repairs the format:
     - trims anything before the first "Suggested agency:" line
     - strips wrapping quote characters
     - collapses 3+ blank lines to 1
     - appends "Thank you." if the model didn't end with it

PASS 2 — VERIFY (temperature 0)
---------------------------------
6. verifyDraft() sends a second chat request:
     system:  LETTER_VERIFIER_PROMPT (the same format, phrased as checks)
     user:    the case notes + the cleaned draft, asked to correct it

7. Ollama returns a corrected draft. cleanDraftOutput() runs again.
   (If this call throws for any reason, the pass-1 draft is used as-is —
   verification failure does not block the volunteer.)

8. Final draft appears in "AI Generated Draft". Both the raw model output
   and this final version are kept in state (draft, initialDraft).

HUMAN REVIEW (always)
-----------------------
9. Volunteer reads the draft. Edits directly in the textarea if needed.

10. Volunteer clicks "Copy Final Draft".
    navigator.clipboard writes the text; an alert reminds them to review
    before use. Nothing is sent anywhere by this app.

LEARNING (optional, per edit)
--------------------------------
11. If the volunteer edited the draft, they can click
    "Save Edit as Learning Rule".

12. saveApprovedLearningRule() compares the normalised original vs. edited
    text. If unchanged, it refuses with a message — there is nothing to
    learn from an unedited draft.

PASS 3 — LEARN (temperature 0.05)
------------------------------------
13. callOllama() sends a third request:
      system:  LEARNING_RULE_PROMPT (extract one general, style-only rule;
               explicitly forbidden from encoding facts, names, NRIC,
               amounts, dates, or case-specific details)
      user:    case notes + original draft + edited draft

14. The returned rule is cleaned, length-checked (20-400 chars), and
    deduplicated against existing rules (case-insensitive, whitespace-
    normalised comparison).

15. Accepted rules are prepended to a list capped at 20 entries and saved
    to localStorage under "mpsApprovedLearningRules". Only the first 10
    are ever injected into a future drafting prompt (step 3).

NEXT DRAFT
-----------
16. The next time "Generate Draft" runs on this machine, the up-to-10
    most recent learning rules are included in the system prompt, applied
    for tone/format/phrasing only — the prompt explicitly forbids using
    them to add facts.
```

---

## Architecture

```
+-- React window (src/App.tsx) --------------------------------+
|                                                                |
|  Petitioner Case Notes  [textarea]                            |
|       |                                                       |
|       v                                                       |
|  generateDraft() --> callOllama() --> cleanDraftOutput()      |
|       |                                    |                  |
|       |                                    v                  |
|       |                             verifyDraft()             |
|       |                             callOllama() (temp 0)     |
|       |                                    |                  |
|       v                                    v                  |
|  AI Generated Draft  [editable textarea] <-+                  |
|       |                                                       |
|       +--> Copy Final Draft --> navigator.clipboard           |
|       |                                                       |
|       +--> Save Edit as Learning Rule                         |
|                |                                              |
|                v                                              |
|          saveApprovedLearningRule()                           |
|          callOllama() (LEARNING_RULE_PROMPT)                  |
|                |                                              |
|                v                                              |
|          localStorage: mpsApprovedLearningRules               |
|          (feeds back into the next generateDraft() call)      |
+----------------------------------------------------------------+
       |
       | fetch() -- HTTP POST http://localhost:11434/api/chat
       v
+-- Ollama (local) ----------------------------------------------+
|   Model: qwen2.5:3b-instruct                                   |
|   keep_alive: 30m (warmed once on app startup)                 |
+------------------------------------------------------------------+


+-- Tauri Rust backend (src-tauri/src/lib.rs) --------------------+
|   #[tauri::command] greet          — scaffold leftover, unused  |
|   #[tauri::command] fetch_web_page — fetch + extract one URL    |
|   #[tauri::command] search_web     — SearXNG search + rank      |
|                                                                  |
|   *** NOT CURRENTLY CALLED FROM src/App.tsx — see below ***     |
+-------------------------------------------------------------------+
       |
       | reqwest -- HTTP GET http://127.0.0.1:8080/search (if wired up)
       v
+-- SearXNG (local, not bundled) ----------------------------------+
|   Self-hosted meta-search instance, not part of this repo         |
+---------------------------------------------------------------------+
```

Two independent local-first halves exist in this codebase: the React side talks to Ollama, and the Rust side talks to SearXNG. They share the same architectural intent (nothing leaves the machine) but as of this version they are **not wired together** — see the next section.

---

## `App.tsx` explained

`src/App.tsx` is the entire application: types, prompts, Ollama calls, the learning loop, and the UI, in one 616-line file. There is no router, no other component, and no separate API module.

### The three prompts

Three long system prompts drive the whole app. They are string constants at the top of the file, not configuration — changing behaviour means editing these directly and rebuilding.

**`LETTER_DRAFTING_PROMPT`** — the main drafting instructions. It:

- Forbids inventing hardship, urgency, family details, employment details, income, medical details, financial details, documents, deadlines, previous appeals, agency actions, arrears, penalties, or any legal/ownership/eligibility/policy conclusion not stated in the notes.
- Carries an explicit Singlish/shorthand interpretation table, for example:

  | Notes | Meaning |
  |---|---|
  | `cannot pay` / `cannot tahan` | is unable to afford the payment |
  | `no enough income` | does not have sufficient income |
  | `kena summons/fine` | received a summons/fine |
  | `hdb reject` | HDB rejected the application/appeal |
  | `cpf ask refund` | CPF Board requested a refund |
  | `want ask got help anot` | would like to enquire whether assistance is available |

- Fixes the exact output shape (see below) and forbids salutations, letterheads, signature blocks, or bullet points.
- Includes an agency-routing guide mapping issue keywords to the right destination — HDB for rental/BTO/resale/arrears, CPF Board for withdrawal/nomination/refund, MOM/TADM for salary/work-injury/work-pass disputes, ICA for passport/PR/visa matters, LTA for traffic/parking/transport, IRAS for tax, and a dozen more, down to Town Councils for S&CC and NEA for hawker hygiene.
- Ends with a legal/debt/court neutrality rule: never assert that the petitioner is right, wrong, liable, entitled, guilty, or that a debt/order/summons is valid — request clarification or review instead.

**`LETTER_VERIFIER_PROMPT`** — a second, shorter pass that re-states the same format as a checklist and is told to *remove* unsupported content rather than add it. It runs at `temperature: 0` for the least variance.

**`LEARNING_RULE_PROMPT`** — given the original draft and the volunteer's edited version, extracts exactly one reusable rule. It is explicitly barred from encoding names, NRIC, phone numbers, addresses, exact amounts, exact dates, reference numbers, or any case-specific detail — only general style guidance survives.

### The required letter format

Every letter is forced into this shape:

```
Suggested agency: [most suitable agency / organisation]

Main request: [short and specific request]

Subject: [short subject]

The petitioner is [appealing / requesting / seeking clarification / seeking a review / seeking an update] [specific request] from [agency / organisation].

According to the petitioner, [short background based only on the notes].

The petitioner shared that [short impact, concern, reason, previous action, requested option, or next step based only on the notes].

Thank you.
```

Paragraph 1 must be one sentence and contain only the request and the agency — all background goes in paragraph 2 ("According to the petitioner"), and impact/next-steps go in paragraph 3 ("The petitioner shared that"). The prompt explicitly bans the headings *Background*, *Impact on petitioner*, and *Request to agency*, and bans stock phrases like "In view of the above" or "Kindly consider".

### `callOllama()` — the model call

```ts
const response = await fetch(OLLAMA_URL, {
  method: "POST",
  headers: { "Content-Type": "application/json" },
  body: JSON.stringify({
    model: MODEL_NAME,
    messages,
    stream: false,
    keep_alive: OLLAMA_KEEP_ALIVE,
    options: {
      temperature: callOptions.temperature ?? 0.02,
      top_p: 0.7,
      repeat_penalty: 1.16,
      num_ctx: callOptions.numCtx ?? 4096,
      num_predict: callOptions.numPredict ?? 650
    }
  })
});
```

One function, reused for all three passes (draft, verify, learn) with different `temperature`/`num_predict` overrides. `stream: false` — the whole response is awaited at once, so there is no token-by-token UI update. `keep_alive: "30m"` keeps the model loaded in Ollama between calls; a fire-and-forget empty chat request on app mount warms the model before the volunteer's first click.

### `cleanDraftOutput()` — mechanical format repair

The model does not always perfectly follow the prompt. This function backstops it deterministically, without another model call:

```ts
function cleanDraftOutput(value: string) {
  let cleaned = value.trim();
  const firstFormatIndex = cleaned.search(/Suggested agency:/i);
  if (firstFormatIndex > 0) {
    cleaned = cleaned.slice(firstFormatIndex).trim();
  }
  cleaned = cleaned
    .replace(/^["'`]+/, "")
    .replace(/["'`]+$/, "")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
  if (!/Thank you\.\s*$/i.test(cleaned)) {
    cleaned = `${cleaned}\n\nThank you.`;
  }
  return cleaned;
}
```

It runs once after the drafting pass and once more after the verification pass.

### The learning loop

`saveApprovedLearningRule()` only fires from a human edit — an unchanged draft is explicitly refused (`"No changes detected..."`). The accepted rule then goes through several guards before it is stored:

- **Length**: 20–400 characters, or it is discarded as not useful.
- **Deduplication**: compared against every existing rule with whitespace collapsed and case folded.
- **Cap**: the stored list is capped at 20 rules (oldest dropped first); only the 10 most recent are ever injected into a drafting prompt.
- **Storage**: `localStorage.setItem("mpsApprovedLearningRules", ...)` — plain JSON, per-browser-profile, per-machine. Nothing is synced, shared, reviewed, or version-controlled.

### React state and UI flow

Six pieces of `useState`, no external state library:

| State | Purpose |
|---|---|
| `caseNotes` | the raw textarea input |
| `draft` | the current (editable) draft — what the volunteer sees and can edit |
| `initialDraft` | the model's own output, kept unedited, to diff against for the learning loop |
| `learningRules` | loaded once from `localStorage` at startup |
| `loadingDraft` | disables buttons and shows "Generating..." during pass 1 + pass 2 |
| `learningStatus` | inline feedback text under the buttons (e.g. "Saved learning rule: ...") |

The UI is a single `<main className="container">` with one panel: a case-notes textarea, a Generate/Clear button row, a draft textarea, and a Copy/Save-rule/Clear-rules button row. There is no routing, no multi-page flow, and no settings screen — every configurable value is a constant at the top of the file.

---

## Configuration

There is no config file. Everything that would normally be an environment variable or settings screen is a constant:

**`src/App.tsx`**

| Constant | Value | Meaning |
|---|---|---|
| `MODEL_NAME` | `"qwen2.5:3b-instruct"` | the Ollama model tag requested on every call |
| `OLLAMA_URL` | `"http://localhost:11434/api/chat"` | fixed, not configurable at runtime |
| `OLLAMA_KEEP_ALIVE` | `"30m"` | how long Ollama keeps the model loaded between requests |
| `LEARNING_RULES_STORAGE_KEY` | `"mpsApprovedLearningRules"` | the `localStorage` key for saved rules |

**`src-tauri/src/lib.rs`** (used only if the search backend is wired up — see below)

| Constant | Value | Meaning |
|---|---|---|
| `DEFAULT_SEARXNG_BASE_URL` | `http://127.0.0.1:8080` | overridable via the `SEARXNG_BASE_URL` env var |
| `MAX_QUERY_CHARS` | 500 | rejects longer search queries |
| `MAX_DIRECT_PAGE_CHARS` / `MAX_SEARCH_OUTPUT_CHARS` | 12,000 / 18,000 | truncation caps before content reaches the model |
| `MAX_DOWNLOAD_BYTES` | 5 MiB | streamed download cap per page |
| `MAX_REDIRECTS` | 5 | manual redirect-following limit, each hop re-validated |
| `MAX_SEARXNG_RESULTS` / `MAX_RESULTS_TO_RETURN` | 10 / 6 | how many raw results are considered vs. returned |
| `MAX_RESULT_PAGES_TO_FETCH` | 3 | only the top-ranked results get their page content fetched |

To change the model or endpoint, edit the constants in `src/App.tsx` and rebuild — there is currently no `.env` or settings UI for it.

---

## `src-tauri/src/lib.rs` — the Rust search backend

Three Tauri commands are implemented and registered:

```rust
.invoke_handler(tauri::generate_handler![
    greet,
    fetch_web_page,
    search_web
])
```

- **`greet(name)`** — the unmodified `create-tauri-app` scaffold command. Not used by the UI.
- **`fetch_web_page(url)`** — fetches one URL, extracts readable text from the largest matching content region (`main`, `article`, `[role='main']`, common content class/id selectors, falling back to `body`), and strips boilerplate phrases (cookie banners, "skip to content", social-share links).
- **`search_web(query)`** — queries a local [SearXNG](https://docs.searxng.org) instance, ranks results, fetches page content for the top few, and returns a structured, source-attributed block of evidence.

### Why it is currently unreachable

> **Nothing in `src/` calls `invoke()`.** There is no `@tauri-apps/api` import and no `invoke("search_web", ...)` call anywhere in `App.tsx`. The comment directly above `search_web` in `lib.rs` — *"Main web-search tool used by App.tsx. App.tsx calls invoke(\"search_web\", { query })"* — describes intended, not current, behaviour.

Treat this backend as work in progress. If it is wired up in a future version, the app's network posture changes: it currently makes no request outside `localhost:11434` (Ollama); once `search_web` is reachable, it will also reach whatever SearXNG instance is configured and, through it, the public internet.

### SSRF and retrieval guards

`fetch_web_page` and `search_web` both route through `validate_public_https_url()`, which:

- Requires `https://` only, with no `username:password@` userinfo.
- Rejects a fixed blocklist of hostnames — `localhost`, `*.localhost`, `*.local`, `metadata`, `metadata.google.internal`, and the cloud metadata IP `169.254.169.254`.
- Rejects a request whose hostname is itself a private, loopback, link-local, unspecified, broadcast, documentation, or multicast IPv4/IPv6 address.
- If the hostname is a domain name, resolves it and applies the same private/reserved-IP check to **every resolved address** — a DNS answer pointing at an internal IP is rejected even if the hostname looks public.
- Follows redirects **manually**, one hop at a time (`redirect(Policy::none())` on the underlying client), re-running the full validation on each redirect target — a safe URL that redirects to an internal address is caught.
- Enforces a 5 MiB streamed download cap (checked both via `Content-Length` and while reading the body) and a text/HTML-only content-type allowlist.

### Search ranking

`search_web` combines three signals into one score:

```rust
(normalized_searxng_score * 0.35)
    + (official_component * 0.35)
    + (lexical_score.min(6.0) / 6.0 * 0.30)
    + content_bonus   // +0.12 if page content was successfully fetched
```

`official_source_score_for_host()` hardcodes a Singapore government-domain authority table (`parliament.gov.sg`, `cpf.gov.sg`, `hdb.gov.sg`, `moh.gov.sg`, and around twenty more, each scored 100, with any other `*.gov.sg` at 95 and `*.edu.sg` at 70) — the same institutional list the letter-drafting prompt's agency guide implicitly assumes. Results are also capped at 2 per hostname for source diversity before the top `MAX_RESULTS_TO_RETURN` are kept.

---

## Installation and setup

### Prerequisites

| | |
|---|---|
| Ollama | running locally, reachable at `http://localhost:11434` |
| Model | `qwen2.5:3b-instruct` |
| Node.js | 18+ (the project uses Vite 7) |
| Rust | stable toolchain (Tauri 2 requires it to build the desktop shell) |

```bash
ollama pull qwen2.5:3b-instruct
```

### Development mode

```bash
git clone https://github.com/J-Dheeraj/MPS-AI-Agent-_nanoClaw.git
cd MPS-AI-Agent-_nanoClaw
npm install
npm run tauri dev
```

This starts Vite on a fixed port (`1420`, set in `tauri.conf.json`'s `devUrl`) and opens the Tauri window pointed at it. The window opens and stays usable even if Ollama is not yet running — you will see an error message inside the draft pane instead of a crash, telling you to check that Ollama is running, the model is installed, and the API is reachable.

### Production build

```bash
npm run tauri build
```

Produces a platform installer/binary under `src-tauri/target/release/bundle/`. The app identifier is `com.foong.mps-ai-agent`; the window opens at 800×600.

---

## Using the app — a full walkthrough

```
1. Start Ollama (if not already running as a service):
     ollama serve

2. Launch the app (dev or the built binary).
   On startup it silently sends an empty chat request to warm the model
   into memory — the first real draft should not be slow.

3. Paste the petitioner's case notes into "Petitioner Case Notes".
   Example: "resident kena retrench, cannot pay hdb rental,
             ask can defer or got scheme help anot"

4. Click "Generate Draft".
   Button shows "Generating..." while two model calls run in sequence
   (draft, then verify). This typically takes a few seconds on a
   reasonably recent machine with the 3B model already warmed.

5. Read the draft carefully. Check:
   - Is "Suggested agency" actually correct for this case?
   - Does every sentence trace back to something in the notes?
   - Is there anything that reads more serious/certain than the notes say?

6. Edit the draft directly in the textarea if anything needs fixing.

7. Click "Copy Final Draft" to copy it to your clipboard, then paste it
   into whatever system your MPS office actually uses to send letters.
   This app has no send capability of its own.

8. If you made a meaningful edit, optionally click
   "Save Edit as Learning Rule" so future drafts on this machine benefit
   from what you just fixed. You'll see a one-line confirmation of the
   rule that was extracted, or a message explaining why one wasn't
   (e.g. the edit was too small, or the rule already exists).

9. Click "Clear" to reset the notes and draft for the next case.
```

There is no session boundary, no per-case record, and no way to retrieve a previous draft once cleared — treat the clipboard paste in step 7 as the only durable output.

---

## Security

| Control | Implementation |
|---|---|
| **No cloud inference** | All drafting via local Ollama at `localhost:11434`. No Anthropic/OpenAI key, no cloud call, in the drafting path. |
| **Anti-hallucination, layer 1** | The drafting prompt enumerates categories of detail it must never invent (hardship, income, medical, legal conclusions, etc.) unless stated in the notes. |
| **Anti-hallucination, layer 2** | A second model pass (`verifyDraft`, `temperature: 0`) re-checks the draft against the notes and removes unsupported content. |
| **Anti-hallucination, layer 3** | Near-deterministic sampling (`temperature 0.02` / `0`, `top_p 0.7`, `repeat_penalty 1.16`) for repeatable output from the same notes. |
| **Learning rules are style-only** | The extraction prompt explicitly forbids encoding facts, names, NRIC, amounts, dates, or case-specific details into a saved rule. |
| **SSRF guards on the search backend** | HTTPS-only, no userinfo, hostname blocklist, private/reserved-IP rejection on both literal IPs and DNS-resolved addresses, per-hop redirect revalidation, size and content-type limits — see [above](#ssrf-and-retrieval-guards). Currently moot in practice, since the backend is unreachable from the UI. |
| **No accounts, no roles** | There is no server, so there is nothing to authenticate against. Anyone with the app open can draft and edit. |
| **No enforced PII handling** | The UI placeholder asks volunteers to avoid unnecessary personal data, and the prompt does not ask the model to echo NRIC, but nothing masks, validates, or blocks a full NRIC if one is pasted in. |
| **`security.csp` is `null`** | Set explicitly in `tauri.conf.json`; no Content-Security-Policy is enforced on the webview. |
| **No audit trail** | Nothing records who drafted what, when, or what was sent. |

---

## Project structure

```
MPS-AI-Agent-_nanoClaw/
|
+-- src/
|   +-- App.tsx              <- entire app: prompts, Ollama calls, learning loop, UI
|   +-- App.css               <- styling
|   +-- main.tsx               <- React entry point (ReactDOM.createRoot)
|   +-- vite-env.d.ts
|   +-- assets/
|       +-- react.svg          <- scaffold asset, not referenced by the UI
|
+-- src-tauri/
|   +-- src/
|   |   +-- lib.rs             <- greet / fetch_web_page / search_web (see above)
|   |   +-- main.rs             <- Tauri entry point, calls mps_ai_agent_lib::run()
|   +-- capabilities/
|   |   +-- default.json       <- core:default + opener:default only
|   +-- icons/                 <- app icon set (unmodified Tauri logo artwork)
|   +-- Cargo.toml              <- tauri, tauri-plugin-opener, reqwest, scraper, serde
|   +-- tauri.conf.json         <- window size, dev/build commands, csp: null
|   +-- build.rs
|
+-- public/
|   +-- tauri.svg, vite.svg     <- scaffold brand marks
|
+-- index.html
+-- package.json                <- react 19, vite 7, @tauri-apps/api ^2
+-- tsconfig.json, tsconfig.node.json
+-- vite.config.ts
```

---

## Troubleshooting

**The draft area shows "Error: Unable to generate the letter."**

Ollama is not reachable, the model is not installed, or the request failed for another reason. Check:
```bash
curl http://localhost:11434/api/tags
# Should list qwen2.5:3b-instruct. If not:
ollama pull qwen2.5:3b-instruct
```

**Generation is slow every time, not just the first request**

`keep_alive: "30m"` should keep the model resident in Ollama between calls. If it still reloads every time, confirm nothing else is evicting the model (another app also calling Ollama with a shorter `keep_alive`, or insufficient RAM/VRAM to keep it loaded).

**"Save Edit as Learning Rule" always says "No changes detected"**

The comparison in `normaliseText()` collapses whitespace and lowercases before comparing — it is checking for a real content change, not a formatting one. Make an actual wording change to the draft before saving.

**Learning rules seem to have no effect on new drafts**

Only the 10 most recent rules (of up to 20 stored) are injected into the drafting prompt, and the prompt tells the model to ignore any rule that conflicts with the current case or required format. Check `localStorage.getItem("mpsApprovedLearningRules")` in the browser devtools to confirm what is actually stored.

**I want to reset everything**

Click "Clear Learning Rules" to wipe saved rules, and "Clear" to reset the current notes/draft. There is no other persisted state to reset.

**`cargo`/Rust build errors on `npm run tauri build`**

Ensure the Rust stable toolchain is installed (`rustup show`) and that your platform's Tauri system dependencies are installed — see the [Tauri prerequisites guide](https://v2.tauri.app/start/prerequisites/) for your OS.

---

## Limitations

Read these before using this for real casework.

- **No accounts, no roles, no audit trail.** There is no server, so there is nothing to authenticate against and nothing recording who drafted what, or when.
- **No letter freezing.** Drafts stay editable indefinitely; nothing marks a letter as final or immutable, and nothing prevents re-copying an old draft.
- **No enforced PII handling.** Do not paste a full, unmasked NRIC into the case notes — nothing in this app detects or blocks it.
- **Learning rules are local, unreviewed, and unshared.** No approval step, no signing, no sync between machines. A bad rule silently affects every later draft on that machine until it is manually cleared.
- **A 3B model makes mistakes.** The verifier pass materially reduces hallucination; it does not eliminate it. Every letter needs a human read before use.
- **The search backend is unreachable.** See [Why it is currently unreachable](#why-it-is-currently-unreachable) — do not assume the app performs any web lookup today.
- **`security.csp` is `null`.** No Content-Security-Policy is enforced in the Tauri webview.

---

## History

This repository previously held a different, considerably more built-out system: a FastAPI backend (`mps_server`) with JWT + TOTP multi-factor authentication, role-based access control, a SHA-256 hash-chained audit log with Ed25519-signed checkpoints and an external forwarding outbox, a signed and versioned policy store, durable generation-job ownership, a deterministic post-draft letter validator, Alembic migrations, a release-signing and evaluation-gate pipeline, and roughly 2,300 lines of Python and shell tests. Independent architecture/security review had scored that system 9.4/10.

It was replaced by the current standalone app on **2026-08-24**. The two systems share no code and solve the problem differently: the previous one enforced correctness and process at the server; this one is a fast, local drafting aid with no server at all.

The previous system is preserved in full on the branch **[`pre-react-rewrite-backup`](https://github.com/J-Dheeraj/MPS-AI-Agent-_nanoClaw/tree/pre-react-rewrite-backup)**.

A companion repository, [MPS-AI-Agent-Hermes](https://github.com/J-Dheeraj/MPS-AI-Agent-Hermes), implements a weekly policy-correction review pipeline (GEPA) for the previous system's server-side SKILL/policy files. It has not been adapted for this version, which has no server-side policy store to correct.

---

## References

- [Ollama](https://ollama.com)
- [Tauri v2 docs](https://v2.tauri.app)
- [SearXNG docs](https://docs.searxng.org)
- [MPS-AI-Agent-Hermes](https://github.com/J-Dheeraj/MPS-AI-Agent-Hermes) — companion policy-review pipeline for the previous server-based system
- [HDB](https://www.hdb.gov.sg) | [CPF](https://www.cpf.gov.sg) | [MOM](https://www.mom.gov.sg) | [MOH](https://www.moh.gov.sg) | [MSF](https://www.msf.gov.sg) | [ICA](https://www.ica.gov.sg) | [IRAS](https://www.iras.gov.sg) | [LTA](https://www.lta.gov.sg)

---

## License

MIT
