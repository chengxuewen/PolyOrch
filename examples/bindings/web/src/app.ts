export interface ScoreResult {
  score: number;
  abiVersion: number;
}

export interface FetchResponse {
  ok: boolean;
  status: number;
  json(): Promise<unknown>;
}

export type FetchLike = (input: string, init?: RequestInit) => Promise<FetchResponse>;

export interface Controller {
  submit(): Promise<void>;
}

const I32_MIN = -2147483648;
const I32_MAX = 2147483647;

export function parseRaw(value: string): number | null {
  if (!/^-?[0-9]+$/.test(value.trim())) {
    return null;
  }
  const raw = Number(value.trim());
  if (!Number.isInteger(raw) || raw < I32_MIN || raw > I32_MAX) {
    return null;
  }
  return raw;
}

export function validateLabel(label: string): string | null {
  if (label.includes("\u0000")) {
    return "label must not contain NUL";
  }
  return null;
}

export async function requestScore(
  label: string | null,
  raw: number,
  fetchImpl: FetchLike = fetch as unknown as FetchLike,
): Promise<ScoreResult> {
  const response = await fetchImpl("/api/score", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ label, raw }),
  });
  const payload = (await response.json()) as Record<string, unknown>;
  if (!response.ok) {
    throw new Error(typeof payload.error === "string" ? payload.error : `request failed (${response.status})`);
  }
  if (typeof payload.score !== "number" || typeof payload.abiVersion !== "number") {
    throw new Error("invalid score response");
  }
  return { score: payload.score, abiVersion: payload.abiVersion };
}

export function mountApp(doc: Document, fetchImpl: FetchLike = fetch as unknown as FetchLike): Controller {
  const form = doc.getElementById("score-form") as HTMLFormElement | null;
  const labelInput = doc.getElementById("label") as HTMLInputElement | null;
  const rawInput = doc.getElementById("raw") as HTMLInputElement | null;
  const status = doc.getElementById("status") as HTMLElement | null;
  const result = doc.getElementById("result") as HTMLElement | null;

  const submit = async (): Promise<void> => {
    if (status === null || result === null || labelInput === null || rawInput === null) {
      return;
    }
    const label = labelInput.value;
    const labelError = validateLabel(label);
    const raw = parseRaw(rawInput.value);
    if (labelError !== null || raw === null) {
      status.textContent = labelError !== null ? labelError : "raw must be a 32-bit integer";
      result.textContent = "";
      return;
    }
    status.textContent = "requesting...";
    try {
      const response = await requestScore(label, raw, fetchImpl);
      status.textContent = "ok";
      result.textContent = `score=${response.score} abi=${response.abiVersion}`;
    } catch (error) {
      status.textContent = error instanceof Error ? error.message : "request failed";
      result.textContent = "";
    }
  };

  if (form !== null) {
    form.addEventListener("submit", (event: Event) => {
      event.preventDefault();
      void submit();
    });
  }
  return { submit };
}

if (typeof document !== "undefined") {
  mountApp(document);
}
