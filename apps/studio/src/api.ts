import type { Book, Job, ProjectSummary, Theme } from "./types.ts";

export class ApiError extends Error {
  readonly code: string;
  readonly status: number;
  constructor(status: number, code: string, message: string) {
    super(message);
    this.status = status;
    this.code = code;
  }
}

async function request(method: string, path: string, init: RequestInit = {}): Promise<Response> {
  let response: Response;
  try {
    response = await fetch(`/api/v1${path}`, {
      ...init,
      method,
      headers: { "X-Metabiblos": "1", ...(init.headers as Record<string, string> | undefined) },
    });
  } catch (e) {
    if (e instanceof DOMException && e.name === "AbortError") throw e;
    throw new ApiError(0, "OFFLINE", "The METABIBLOS server is not responding. Check that it is still running.");
  }
  if (response.ok) return response;
  const body: unknown = await response.json().catch(() => null);
  const error = (body as { error?: { code?: string; message?: string } } | null)?.error;
  throw new ApiError(
    response.status,
    error?.code ?? "UNKNOWN",
    error?.message ?? `The server replied with status ${response.status}.`,
  );
}

const get = async <T>(path: string, signal?: AbortSignal) =>
  (await (await request("GET", path, signal ? { signal } : {})).json()) as T;

const send = (method: string, path: string, body: unknown, revision?: string, signal?: AbortSignal) =>
  request(method, path, {
    body: JSON.stringify(body),
    headers: { "Content-Type": "application/json", ...(revision ? { "If-Match": `"${revision}"` } : {}) },
    ...(signal ? { signal } : {}),
  });

export interface PreviewStyle {
  css: string;
  bodyClass: string;
}

export const api = {
  async projects(): Promise<ProjectSummary[]> {
    const all: ProjectSummary[] = [];
    for (;;) {
      const page = await get<{ projects: ProjectSummary[]; total: number }>(`/projects?limit=200&offset=${all.length}`);
      all.push(...page.projects);
      if (!page.projects.length || all.length >= page.total) return all;
    }
  },
  project: (id: string) => get<{ id: string; title: string; revision: string; theme: Theme }>(`/projects/${id}`),
  async document(id: string): Promise<{ book: Book; revision: string }> {
    const response = await request("GET", `/projects/${id}/document`);
    const revision = (response.headers.get("ETag") ?? "").replaceAll('"', "");
    return { book: (await response.json()) as Book, revision };
  },
  async saveDocument(id: string, book: Book, revision: string): Promise<string> {
    const response = await send("PUT", `/projects/${id}/document`, book, revision);
    return ((await response.json()) as { revision: string }).revision;
  },
  async saveTheme(id: string, theme: Theme, revision: string): Promise<string> {
    const response = await send("PUT", `/projects/${id}/theme`, theme, revision);
    return ((await response.json()) as { revision: string }).revision;
  },
  remove: (id: string) => request("DELETE", `/projects/${id}`),
  themes: async () => (await get<{ themes: Theme[] }>("/themes")).themes,
  async preview(id: string, theme: Theme): Promise<string> {
    const response = await send("POST", `/projects/${id}/preview`, { theme });
    return ((await response.json()) as { url: string }).url;
  },
  /** The theme alone, for a preview that is already open. */
  async previewStyle(id: string, theme: Theme, signal: AbortSignal): Promise<PreviewStyle> {
    const response = await send("POST", `/projects/${id}/preview`, { theme, styleOnly: true }, undefined, signal);
    return (await response.json()) as PreviewStyle;
  },
  async upload(file: File, signal: AbortSignal): Promise<string> {
    const form = new FormData();
    form.append("file", file);
    const response = await request("POST", "/imports", { body: form, signal });
    return ((await response.json()) as { jobId: string }).jobId;
  },
  async export(id: string, format: "html" | "site"): Promise<string> {
    const response = await send("POST", `/projects/${id}/exports`, { format });
    return ((await response.json()) as { jobId: string }).jobId;
  },
  cancel: (job: string) => request("POST", `/jobs/${job}/cancel`),
  assetUrl: (project: string, asset: string) => `/api/v1/projects/${project}/assets/${asset}`,
  downloadUrl: (exportId: string) => `/api/v1/exports/${exportId}/download`,
  /** Polls until the job ends. */
  async follow(id: string, onUpdate: (job: Job) => void): Promise<Job> {
    for (let wait = 100; ; wait = Math.min(wait * 1.4, 1000)) {
      const job = await get<Job>(`/jobs/${id}`);
      onUpdate(job);
      if (job.state !== "queued" && job.state !== "running") return job;
      await new Promise((resolve) => setTimeout(resolve, wait));
    }
  },
};
