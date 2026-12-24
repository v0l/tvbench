import { expect, test } from "bun:test";
import { Api, ApiError, type Fetch, cleanCode, codeInLink, saveToken, savedToken } from "./api";

type Call = { path: string; init: RequestInit };

function fake(status: number, body: unknown, calls: Call[] = []): Fetch {
  return (async (path: string, init: RequestInit) => {
    calls.push({ path, init });
    return new Response(JSON.stringify(body), { status });
  }) as unknown as Fetch;
}

test("cleanCode keeps six digits", () => {
  expect(cleanCode("12 34-56 78")).toBe("123456");
});

test("a link scanned from the TV carries the pairing code", () => {
  expect(codeInLink("#pair=482913")).toBe("482913");
  expect(codeInLink("#pair=482%20913")).toBe("482913");
});

test("a link with no code or a short one gives no code", () => {
  for (const hash of ["", "#", "#pair=", "#pair=4829", "#other=482913"]) {
    expect(codeInLink(hash)).toBeNull();
  }
});

test("pair posts the code and keeps the token for later calls", async () => {
  const calls: Call[] = [];
  const api = new Api(null, fake(200, { token: "abc" }, calls));
  expect(await api.pair("123 456")).toBe("abc");
  expect(JSON.parse(calls[0]!.init.body as string)).toEqual({ code: "123456" });
  await api.send({ cmd: "play_pause" });
  const headers = calls[1]!.init.headers as Record<string, string>;
  expect(headers.authorization).toBe("Bearer abc");
});

test("401 means unpaired and 500 means rejected", async () => {
  const err = await new Api("x", fake(401, { error: "not paired" })).state().catch((e) => e);
  expect(err).toBeInstanceOf(ApiError);
  expect(err.kind).toBe("unpaired");
  const rej = await new Api("x", fake(403, { error: "wrong code" })).pair("111111").catch((e) => e);
  expect(rej.kind).toBe("rejected");
  expect(rej.message).toBe("wrong code");
});

test("network failure is offline", async () => {
  const f = (async () => {
    throw new Error("down");
  }) as unknown as Fetch;
  const err = await new Api("x", f).state().catch((e) => e);
  expect(err.kind).toBe("offline");
});

test("token storage round trips", () => {
  const m = new Map<string, string>();
  const store = {
    getItem: (k: string) => m.get(k) ?? null,
    setItem: (k: string, v: string) => void m.set(k, v),
    removeItem: (k: string) => void m.delete(k),
  };
  saveToken("t", store);
  expect(savedToken(store)).toBe("t");
  saveToken(null, store);
  expect(savedToken(store)).toBeNull();
});
