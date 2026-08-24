import { useEffect, useState } from "react";
import "./App.css";

type OllamaMessage = {
  role: "system" | "user" | "assistant";
  content: string;
};

type OllamaCallOptions = {
  numCtx?: number;
  numPredict?: number;
  temperature?: number;
};

type LearningRule = {
  id: number;
  rule: string;
  createdAt: string;
};

const MODEL_NAME = "qwen2.5:3b-instruct";
const OLLAMA_URL = "http://localhost:11434/api/chat";
const OLLAMA_KEEP_ALIVE = "30m";
const LEARNING_RULES_STORAGE_KEY = "mpsApprovedLearningRules";

const LETTER_DRAFTING_PROMPT = `
You are an AI assistant supporting Meet-the-People Session volunteers in Singapore.

Your task is to draft a short, concise and direct MPS agency letter based only on the case notes provided.

Core rules:
- Use only what the volunteer wrote.
- Do not invent facts.
- Do not assume missing information.
- Do not make the case sound more serious than the notes say.
- Do not add hardship, urgency, family details, employment details, income, medical details, financial details, documents, deadlines, previous appeals, agency actions, arrears, penalties, legal conclusions, ownership conclusions, eligibility conclusions, or policy conclusions unless they are clearly stated in the notes.
- Keep the writing short, non-repetitive, neutral and professional.
- If a detail is not stated, leave it out instead of adding a placeholder.

Singlish / rough-note interpretation rules:
- The volunteer may type in Singlish, shorthand, broken English, or mixed English.
- Understand common Singapore note-taking wording and convert it into proper formal English.
- Preserve the meaning, but do not copy Singlish into the final letter.
- Do not add missing facts while translating Singlish.
- Do not overstate the issue. Translate only the meaning that is present.
- If Singlish wording is unclear, use the safest neutral phrasing instead of inventing details.
- Examples:
  - "got big bill" means "received a large bill"
  - "cannot pay" / "cannot tahan" means "is unable to afford the payment"
  - "no enough income" means "does not have sufficient income"
  - "working part time only" means "is currently working part-time"
  - "need take care mother/father" means "is caring for or supporting his/her mother/father"
  - "want ask got help anot" means "would like to enquire whether assistance is available"
  - "ask can instalment" means "would like to request an instalment payment arrangement"
  - "after discharge" means "after being discharged"
  - "kena summons/fine" means "received a summons/fine"
  - "hdb reject" means "HDB rejected the application/appeal"
  - "cpf ask refund" means "CPF Board requested a refund"
  - "appeal see can help" means "is appealing for assistance/review"

You MUST follow this exact format:

Suggested agency: [most suitable agency / organisation]

Main request: [short and specific request]

Subject: [short subject]

The petitioner is [appealing / requesting / seeking clarification / seeking a review / seeking an update] [specific request] from [agency / organisation].

According to the petitioner, [short background based only on the notes].

The petitioner shared that [short impact, concern, reason, previous action, requested option, or next step based only on the notes].

Thank you.

Format rules:
- Use the exact heading labels: Suggested agency, Main request, Subject.
- Do not add extra headings.
- Do not use the headings Background, Impact on petitioner, or Request to agency.
- Do not use bullet points in the final draft.
- Do not add salutation, date, MP name, address, letterhead, or signature block.
- Do not repeat the same point across paragraphs.
- The first paragraph should be one simple sentence only.
- The first paragraph must only state the petitioner’s main appeal/request and the agency or organisation involved.
- Put all background only in "According to the petitioner".
- Put impact, concern, reason, previous action, requested option, or next step only in "The petitioner shared that".
- Do not use long generic phrases.
- Do not write "In view of the above", "Kindly consider", or "We seek your assistance".
- End exactly with "Thank you."

Paragraph rules:
- Paragraph 1 must begin with "The petitioner is".
- Paragraph 2 must begin with "According to the petitioner".
- Paragraph 3 must begin with "The petitioner shared that".
- Each paragraph should be one short paragraph.
- If the notes do not provide impact or hardship, use paragraph 3 to state the petitioner’s requested clarification, review, update, assistance, options, or next step based only on the notes.
- Do not write "Not stated in the case notes" in the final letter.

Approved learning rules:
- The user may provide approved learning rules from previous edited drafts.
- Apply approved learning rules only for tone, conciseness, structure, phrasing, and Singlish interpretation.
- Never use approved learning rules to add facts to the current letter.
- If an approved learning rule conflicts with the current case notes or required format, ignore the rule.

Agency guide:
- HDB rental, BTO, SBF, HFE, resale, public rental, HDB loan, flat ownership, housing arrears, eviction: HDB.
- CPF withdrawal, CPF nomination, CPF contribution, CPF refund, CPF housing, CPF LIFE, MediSave: CPF Board.
- Financial assistance, ComCare, groceries, utilities, daily expenses, low income, temporary hardship: Social Service Office.
- Medical bills, healthcare subsidy, hospital bills, treatment costs: MOH or the hospital Medical Social Worker.
- Elderly care, caregiver support, nursing home, home care: AIC.
- Salary dispute, unpaid salary, work injury, dismissal, retrenchment, work pass: MOM / TADM.
- Job search, training, employment support: e2i / WSG.
- Passport, citizenship, PR, LTVP, visit pass, student pass, dependant pass: ICA.
- School admission, school transfer, school financial assistance: MOE or the school.
- Court summons, court fine, warrant, hearing date, court order: State Courts or Family Justice Courts.
- Police report, scam, harassment, investigation follow-up: SPF.
- Bank loan, credit card debt, repayment arrangement, statement of account: Bank / Financial Institution.
- Debt collection notice or repayment request: Debt Collection Company.
- Licensed moneylender issue: Licensed Moneylender.
- Consumer refund, defective goods, merchant dispute: CASE.
- Estate maintenance, S&CC, lift, corridor, common area: Town Council.
- Smoking, cleanliness, pest control, hawker hygiene: NEA.
- Traffic fine, parking, bus, MRT, road or vehicle matters: LTA.
- Tax, property tax, income tax, GST Voucher, tax arrears: IRAS.

Legal / debt / court / dispute safety:
- Keep wording neutral.
- Do not say the petitioner is right, wrong, liable, not liable, eligible, entitled, guilty, innocent, or that a debt, order, summons, warrant or ownership position is valid or invalid.
- Request clarification, review, records, update, next steps, available options, or available recourse only when suitable and supported by the notes.

Output only the completed letter.
`;

const LETTER_VERIFIER_PROMPT = `
You are the final checker for a Singapore MPS agency letter.

Your task:
- Keep the required MPS format exactly.
- Keep the letter short, concise, direct and non-repetitive.
- Translate Singlish, shorthand, and broken English into proper formal English.
- Remove unsupported information.
- Do not add new facts.

The final output MUST follow this exact format:

Suggested agency: ...

Main request: ...

Subject: ...

The petitioner is ...

According to the petitioner, ...

The petitioner shared that ...

Thank you.

Checks:
- Every fact must come from the case notes.
- The final letter must not contain the headings Background, Impact on petitioner, or Request to agency.
- The first body paragraph must begin with "The petitioner is".
- The first body paragraph must only contain the main appeal/request and the agency or organisation involved.
- The second body paragraph must begin with "According to the petitioner".
- The third body paragraph must begin with "The petitioner shared that".
- Remove unsupported hardship, urgency, family details, employment details, income, medical details, documents, deadlines, previous appeals, agency actions, arrears, penalties, legal conclusions, ownership conclusions, eligibility conclusions, or financial conclusions.
- Remove repeated sentences.
- Remove generic filler.
- Keep the request clear.
- Do not write "Not stated in the case notes" in the final letter.
- Do not add salutation, date, address, MP name, signature block, bullets, or extra headings.
- End exactly with "Thank you."

Output only the corrected final letter.
`;

const LEARNING_RULE_PROMPT = `
You help improve a Singapore MPS letter drafting assistant.

Compare the original AI draft with the user's edited final draft.

Extract ONE reusable drafting rule that can improve future drafts.

Rules:
- The rule must be general and reusable.
- The rule may improve MPS format, conciseness, first paragraph wording, Singlish translation, tone, repetition removal, agency wording, or fact preservation.
- Do not include personal data.
- Do not include names, NRIC, phone numbers, addresses, exact amounts, exact dates, reference numbers, or unique case facts.
- Do not copy case-specific details.
- Do not create a rule that allows adding unsupported facts.
- Output only one concise rule sentence.
`;

function loadLearningRules(): LearningRule[] {
  try {
    const saved = localStorage.getItem(LEARNING_RULES_STORAGE_KEY);
    if (!saved) return [];

    const parsed = JSON.parse(saved) as LearningRule[];
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

function saveLearningRules(rules: LearningRule[]) {
  localStorage.setItem(LEARNING_RULES_STORAGE_KEY, JSON.stringify(rules));
}

function normaliseText(value: string) {
  return value.replace(/\s+/g, " ").trim().toLowerCase();
}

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

function App() {
  const [caseNotes, setCaseNotes] = useState("");
  const [draft, setDraft] = useState("");
  const [initialDraft, setInitialDraft] = useState("");
  const [learningRules, setLearningRules] = useState<LearningRule[]>(
    () => loadLearningRules()
  );
  const [loadingDraft, setLoadingDraft] = useState(false);
  const [learningStatus, setLearningStatus] = useState("");

  useEffect(() => {
    void fetch(OLLAMA_URL, {
      method: "POST",
      headers: {
        "Content-Type": "application/json"
      },
      body: JSON.stringify({
        model: MODEL_NAME,
        messages: [],
        stream: false,
        keep_alive: OLLAMA_KEEP_ALIVE
      })
    }).catch(() => {
      // App remains usable even if Ollama is not running yet.
    });
  }, []);

  async function callOllama(
    messages: OllamaMessage[],
    callOptions: OllamaCallOptions = {}
  ) {
    const response = await fetch(OLLAMA_URL, {
      method: "POST",
      headers: {
        "Content-Type": "application/json"
      },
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

    if (!response.ok) {
      const errorText = await response.text();

      throw new Error(
        `Ollama responded with status ${response.status}: ${errorText}`
      );
    }

    const data = await response.json();

    if (!data?.message?.content) {
      throw new Error("Ollama returned an empty response.");
    }

    return data.message.content.trim();
  }

  async function verifyDraft(generatedDraft: string) {
    try {
      const verifiedDraft = await callOllama([
        { role: "system", content: LETTER_VERIFIER_PROMPT },
        {
          role: "user",
          content: `
Current Petitioner Case Notes:
${caseNotes}

Draft to check:
${generatedDraft}

Correct the draft so it follows the exact required MPS format, is short and direct, and contains only facts supported by the case notes.
`
        }
      ], {
        numCtx: 4096,
        numPredict: 650,
        temperature: 0
      });

      return cleanDraftOutput(verifiedDraft);
    } catch {
      return generatedDraft;
    }
  }

  async function generateDraft() {
    if (!caseNotes.trim()) return;

    setLoadingDraft(true);
    setLearningStatus("");
    setDraft("");
    setInitialDraft("");

    const approvedLearningRulesText =
      learningRules.length > 0
        ? learningRules
            .slice(0, 10)
            .map((item, index) => `${index + 1}. ${item.rule}`)
            .join("\n")
        : "No approved learning rules yet.";

    try {
      const generatedDraft = await callOllama([
        { role: "system", content: LETTER_DRAFTING_PROMPT },
        {
          role: "user",
          content: `
Current Petitioner Case Notes:
${caseNotes}

Approved learning rules to apply for style only:
${approvedLearningRulesText}

Draft the MPS agency letter now.

Reminder:
- Follow this exact format:
Suggested agency: ...
Main request: ...
Subject: ...
The petitioner is appealing/requesting [something] from [agency].
According to the petitioner, ...
The petitioner shared that ...
Thank you.
- The first paragraph must stop after the main request from the agency. Put all background only in "According to the petitioner".
- Translate Singlish, shorthand, and broken English into proper formal English.
- Keep the original meaning.
- Keep it short, concise and direct.
- Use only the notes above.
- Do not add unsupported details.
- Avoid repetition.
`
        }
      ], {
        numCtx: 4096,
        numPredict: 650,
        temperature: 0.02
      });

      const cleanedDraft = cleanDraftOutput(generatedDraft);
      const finalDraft = await verifyDraft(cleanedDraft);

      setDraft(finalDraft);
      setInitialDraft(finalDraft);
    } catch (error) {
      const message = error instanceof Error ? error.message : "Unknown error.";

      setDraft(
        `Error: Unable to generate the letter.

Details:
${message}

Please check:
1. Ollama is running.
2. The model qwen2.5:3b-instruct is installed.
3. The Ollama API is reachable at http://localhost:11434/api/chat.`
      );
    } finally {
      setLoadingDraft(false);
    }
  }

  async function saveApprovedLearningRule() {
    if (!caseNotes.trim() || !initialDraft.trim() || !draft.trim()) return;

    if (normaliseText(initialDraft) === normaliseText(draft)) {
      setLearningStatus("No changes detected. Edit the draft first, then save a learning rule.");
      return;
    }

    setLearningStatus("Learning from your edit...");

    try {
      const learnedRule = await callOllama([
        { role: "system", content: LEARNING_RULE_PROMPT },
        {
          role: "user",
          content: `
Case notes:
${caseNotes}

Original AI draft:
${initialDraft}

User edited final draft:
${draft}

Extract one reusable drafting rule.
`
        }
      ], {
        numCtx: 3072,
        numPredict: 120,
        temperature: 0.05
      });

      const cleanRule = learnedRule
        .replace(/^[-\d.\s]+/, "")
        .replace(/^["'`]+/, "")
        .replace(/["'`]+$/, "")
        .trim();

      if (!cleanRule || cleanRule.length < 20 || cleanRule.length > 400) {
        setLearningStatus("Could not create a useful learning rule from this edit.");
        return;
      }

      const alreadySaved = learningRules.some(
        (item) => normaliseText(item.rule) === normaliseText(cleanRule)
      );

      if (alreadySaved) {
        setLearningStatus("This learning rule is already saved.");
        return;
      }

      const updatedRules = [
        {
          id: Date.now(),
          rule: cleanRule,
          createdAt: new Date().toISOString()
        },
        ...learningRules
      ].slice(0, 20);

      setLearningRules(updatedRules);
      saveLearningRules(updatedRules);
      setInitialDraft(draft);
      setLearningStatus(`Saved learning rule: ${cleanRule}`);
    } catch {
      setLearningStatus("Unable to save a learning rule from this edit.");
    }
  }

  function clearLearningRules() {
    const confirmClear = window.confirm(
      "Clear all saved learning rules? This will not affect the current draft."
    );

    if (!confirmClear) return;

    setLearningRules([]);
    saveLearningRules([]);
    setLearningStatus("All saved learning rules cleared.");
  }

  async function copyDraft() {
    if (!draft.trim()) return;

    await navigator.clipboard.writeText(draft);
    alert("Draft copied. Please review before use.");
  }

  function clearAll() {
    setCaseNotes("");
    setDraft("");
    setInitialDraft("");
    setLearningStatus("");
  }

  return (
    <main className="container">
      <header className="app-header">
        <div>
          <h1>MPS AI Letter Drafting Assistant</h1>
          <p className="subtitle">
            Drafts short, factual MPS agency letters from rough notes, including
            Singlish and broken English.
          </p>
        </div>

        <div className="status-pill">Local AI</div>
      </header>

      <section className="panel">
        <div className="panel-heading">
          <h2>Letter Drafting</h2>
          <p>
            Enter the petitioner’s notes in normal English, Singlish, shorthand
            or broken English. The AI will translate the meaning into concise
            formal wording.
          </p>
        </div>

        <label htmlFor="caseNotes">Petitioner Case Notes</label>
        <textarea
          id="caseNotes"
          value={caseNotes}
          onChange={(e) => setCaseNotes(e.target.value)}
          placeholder="Enter the petitioner’s notes here. Singlish, shorthand, and broken English are okay. Avoid unnecessary personal data where possible."
        />

        <div className="chat-actions">
          <button
            type="button"
            className="primary-button"
            onClick={generateDraft}
            disabled={loadingDraft || !caseNotes.trim()}
          >
            {loadingDraft ? "Generating..." : "Generate Draft"}
          </button>

          <button
            type="button"
            className="secondary-button"
            onClick={clearAll}
            disabled={loadingDraft || (!caseNotes.trim() && !draft.trim())}
          >
            Clear
          </button>
        </div>

        <label htmlFor="draft">AI Generated Draft</label>
        <textarea
          id="draft"
          className="draft-output"
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          placeholder="The AI-generated draft will appear here. You may edit it before copying or saving a learning rule."
        />

        <div className="chat-actions">
          <button
            type="button"
            className="secondary-button"
            onClick={copyDraft}
            disabled={!draft.trim()}
          >
            Copy Final Draft
          </button>

          <button
            type="button"
            className="secondary-button"
            onClick={saveApprovedLearningRule}
            disabled={!draft.trim() || !initialDraft.trim()}
          >
            Save Edit as Learning Rule
          </button>

          <button
            type="button"
            className="secondary-button"
            onClick={clearLearningRules}
            disabled={learningRules.length === 0}
          >
            Clear Learning Rules
          </button>
        </div>

        {learningStatus && <p className="subtitle">{learningStatus}</p>}

        {learningRules.length > 0 && (
          <div className="example-box">
            <strong>Saved learning rules:</strong>
            <ul>
              {learningRules.slice(0, 5).map((item) => (
                <li key={item.id}>{item.rule}</li>
              ))}
            </ul>
          </div>
        )}
      </section>
    </main>
  );
}

export default App;
