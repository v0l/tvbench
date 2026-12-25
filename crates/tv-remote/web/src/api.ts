export type RemoteKey = "up" | "down" | "left" | "right" | "select" | "back" | "home";

export type Command =
  | { cmd: "key"; key: RemoteKey }
  | { cmd: "text"; text: string }
  | { cmd: "backspace" }
  | { cmd: "play_pause" }
  | { cmd: "volume"; delta: number }
  | { cmd: "mute" }
  | { cmd: "power" }
  | { cmd: "info" }
  | { cmd: "stats" };

export interface Status {
  text_entry: boolean;
  playing: boolean;
  volume: number;
  muted: boolean;
  stats?: boolean;
}

export type Fetch = (input: string, init?: RequestInit) => Promise<Response>;

export type Failure = "unpaired" | "offline" | "rejected";

export class ApiError extends Error {
  constructor(
    readonly kind: Failure,
    message: string,
  ) {
    super(message);
  }
}

const TOKEN_KEY = "tvbench.remote.token";

export function savedToken(store: Pick<Storage, "getItem"> = localStorage): string | null {
  return store.getItem(TOKEN_KEY);
}

export function saveToken(token: string | null, store: Pick<Storage, "setItem" | "removeItem"> = localStorage) {
  if (token) store.setItem(TOKEN_KEY, token);
  else store.removeItem(TOKEN_KEY);
}

export const CODE_DIGITS = 6;
export const PAIR_KEY = "pair";

export function cleanCode(raw: string): string {
  return raw.replace(/\D/g, "").slice(0, CODE_DIGITS);
}

export function codeInLink(hash: string): string | null {
  const raw = new URLSearchParams(hash.replace(/^#/, "")).get(PAIR_KEY);
  const code = cleanCode(raw ?? "");
  return code.length === CODE_DIGITS ? code : null;
}

async function call<T>(f: Fetch, path: string, init: RequestInit, token?: string | null): Promise<T> {
  const headers: Record<string, string> = { "content-type": "application/json" };
  if (token) headers.authorization = `Bearer ${token}`;
  let res: Response;
  try {
    res = await f(path, { ...init, headers });
  } catch {
    throw new ApiError("offline", "Cannot reach the box");
  }
  const body = (await res.json().catch(() => ({}))) as { error?: string };
  if (res.status === 401) throw new ApiError("unpaired", body.error ?? "Not paired");
  if (!res.ok) throw new ApiError("rejected", body.error ?? "Rejected");
  return body as T;
}

export class Api {
  constructor(
    private token: string | null,
    private f: Fetch = (i, n) => fetch(i, n),
  ) {}

  async pair(code: string): Promise<string> {
    const r = await call<{ token: string }>(this.f, "/api/pair", {
      method: "POST",
      body: JSON.stringify({ code: cleanCode(code) }),
    });
    this.token = r.token;
    return r.token;
  }

  state(): Promise<Status> {
    return call<Status>(this.f, "/api/state", { method: "GET" }, this.token);
  }

  send(c: Command): Promise<Status> {
    return call<Status>(this.f, "/api/command", { method: "POST", body: JSON.stringify(c) }, this.token);
  }
}
