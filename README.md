# MPS AI Agent

A local desktop assistant for drafting **Meet-the-People Session (MPS)** agency letters. A volunteer types rough case notes — Singlish, shorthand and broken English are fine — and the app produces a short, formal letter addressed to the right Singapore agency.

Everything runs on the machine. Drafting uses a local [Ollama](https://ollama.com) model; there is no cloud API and no API key.

> [!IMPORTANT]
> This is v0.1.0, and it is a drafting aid, not an approval system. Every draft is editable and must be read by a human before use. There is no login, no role separation, no audit log and no vetter workflow — see [Limitations](#limitations).

---

## Requirements

| | |
|---|---|
| Ollama | running locally, reachable at `http://localhost:11434` |
| Model | `qwen2.5:3b-instruct` |
| Node | 18+ (Vite 7) |
| Rust | stable toolchain (Tauri 2) |

```bash
ollama pull qwen2.5:3b-instruct
```

## Run it

```bash
npm install
```

```bash
npm run tauri dev
```

Build a distributable binary:

```bash
npm run tauri build
```

The app warms the model on startup so the first draft is not slow. If Ollama is not running the window still opens and stays usable — you get an error message in the draft pane instead of a crash.

---

## How drafting works

Paste case notes, press **Generate MPS Letter**. Three model passes:

```mermaid
flowchart TD
    NOTES["Case notes<br/>(Singlish / shorthand OK)"] --> DRAFT["Pass 1 — draft<br/>temp 0.02"]
    RULES["Approved learning rules<br/>top 10, style only"] --> DRAFT
    DRAFT --> CLEAN1["cleanDraftOutput()<br/>re-anchor format"]
    CLEAN1 --> VERIFY["Pass 2 — verify<br/>temp 0"]
    VERIFY --> CLEAN2["cleanDraftOutput()"]
    CLEAN2 --> EDIT["Editable draft"]
    EDIT --> COPY["Copy Final Draft"]
    EDIT --> LEARN["Pass 3 — learn from edit<br/>temp 0.05"]
    LEARN --> STORE["localStorage rule"]
    STORE --> RULES
```

### Fixed output format

Every letter is forced into the same shape:

```
Suggested agency: ...
Main request: ...
Subject: ...

The petitioner is [appealing / requesting / seeking a review] [request] from [agency].
According to the petitioner, ...
The petitioner shared that ...

Thank you.
```

The first paragraph carries only the request and the agency; all background goes under *According to the petitioner*. `cleanDraftOutput()` enforces this mechanically — it trims anything the model emits before `Suggested agency:`, strips wrapping quotes, collapses blank lines, and appends `Thank you.` if the model dropped it.

### Anti-hallucination

The single biggest risk is a letter that sounds more serious than the notes justify. Four layers push against it:

1. **Prompt constraints.** The drafting prompt forbids inventing hardship, urgency, family, employment, income, medical or financial details, documents, deadlines, previous appeals, agency actions, arrears, penalties, or any eligibility, ownership, legal or policy conclusion not stated in the notes.
2. **A second verifier pass** re-checks the draft against the notes at `temperature: 0` and strips unsupported claims.
3. **Near-deterministic sampling** — `temperature 0.02`, `top_p 0.7`, `repeat_penalty 1.16` — so the same notes give substantially the same letter.
4. **Learning rules are style-only.** They can change format, conciseness, tone or phrasing. They are explicitly barred from adding facts.

### Singlish and rough notes

The prompt carries an explicit interpretation table, so volunteers can type the way they actually take notes:

| Notes | Letter |
|---|---|
| `cannot pay` / `cannot tahan` | is unable to afford the payment |
| `no enough income` | does not have sufficient income |
| `kena summons` | received a summons |
| `hdb reject` | HDB rejected the application/appeal |
| `cpf ask refund` | CPF Board requested a refund |
| `want ask got help anot` | would like to enquire whether assistance is available |

Meaning is preserved. Where wording is unclear the model is told to use the safest neutral phrasing rather than invent detail.

### Agency routing

The prompt includes a routing guide so the *Suggested agency* line is usually right:

| Matter | Agency |
|---|---|
| Rental, BTO, SBF, HFE, resale, HDB loan, housing arrears, eviction | HDB |
| Withdrawal, nomination, contribution, refund, CPF housing, CPF LIFE, MediSave | CPF Board |
| Medical bills, healthcare subsidy, treatment costs | MOH or hospital Medical Social Worker |
| Unpaid salary, work injury, dismissal, retrenchment, work pass | MOM / TADM |
| Passport, citizenship, PR, LTVP, visit/student/dependant pass | ICA |
| Traffic fine, parking, bus, MRT, road or vehicle matters | LTA |

### The learning loop

Edit a draft, then press **Save Learning Rule**. The app diffs your edit against the original, asks the model to extract one reusable drafting rule, and stores it.

Guards: an unchanged draft is rejected; rules must be 20–400 characters; duplicates are dropped on normalised comparison; the store is capped at **20 rules**, and only the **first 10** are injected into later prompts.

Rules live in `localStorage` under `mpsApprovedLearningRules`. They are per-machine, per-user, and not shared or version-controlled.

---

## Web search backend

`src-tauri/src/lib.rs` implements three Tauri commands — `greet`, `fetch_web_page` and `search_web` — backed by a local [SearXNG](https://docs.searxng.org) instance at `http://127.0.0.1:8080`.

It is carefully built. Results are ranked by a weighted combination of official-source score, lexical relevance and engine score, with a cap of two results per hostname for diversity. Retrieval is guarded by an HTTPS-only allowlist, rejection of userinfo URLs and blocked hostnames (including `169.254.169.254`), post-DNS rejection of private and reserved IP ranges, per-hop redirect revalidation with `MAX_REDIRECTS = 5`, a 5 MB streamed download cap, and a text-only content-type allowlist.

> [!WARNING]
> **Nothing in `src/` currently calls these commands.** There is no `invoke()` anywhere in the frontend, so the search backend is registered but unreachable. Treat it as work in progress. Wiring it up would also change the app's network posture from local-only to outbound, which is worth a deliberate decision rather than an accident.

---

## Project layout

```
src/
  App.tsx            all UI, prompts, Ollama calls, learning loop
  App.css            styling
  main.tsx           React entry
src-tauri/
  src/lib.rs         SearXNG search + page retrieval (see caveat above)
  src/main.rs        Tauri entry
  tauri.conf.json    app config
  capabilities/      Tauri permission set
```

Configuration lives in constants at the top of `src/App.tsx` — `MODEL_NAME`, `OLLAMA_URL`, `OLLAMA_KEEP_ALIVE` — and at the top of `src-tauri/src/lib.rs` for the search limits.

---

## Limitations

Read these before using it for real casework.

- **No accounts, no roles, no audit trail.** There is no server, so there is nothing to authenticate against and nothing recording who drafted what. Volunteer and vetter are not distinguished.
- **No letter freezing.** Drafts stay editable; nothing marks a letter as final and immutable.
- **No enforced PII handling.** The prompt asks volunteers to avoid unnecessary personal data and tells the model not to echo it, but nothing masks or validates NRIC numbers. Do not paste a full NRIC.
- **Learning rules are local and unreviewed.** No approval step, no sharing, no signing. A bad rule silently affects every later draft on that machine until it is deleted.
- **A 3B model gets things wrong.** The verifier pass reduces this; it does not eliminate it. Every letter needs a human read.
- **`security.csp` is `null`** in `tauri.conf.json`.

## History

This repository previously held a client–server system: a FastAPI backend with JWT + TOTP authentication, RBAC, a SHA-256 hash-chained audit log with Ed25519-signed checkpoints, a signed policy store, and a Python test suite. It was replaced by this app on 2026-08-24.

That system is preserved in full on branch **`pre-react-rewrite-backup`**.

## Licence

MIT
