import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { finalizeEvent, generateSecretKey, nip44, type Event } from "nostr-tools";

import {
  DESCRIPTION_FILE,
  DEVICE_FILE,
  SOURCES_FILE,
  fromHex,
  hostOf,
  isTrusted,
  matching,
  newestFirst,
  openBlob,
  readerFromExtension,
  readerFromSecret,
  secretKeyFrom,
  textOf,
  unwrap,
} from "./report";
import { askAll, askRelay, distinctWraps, wrapsFilter, type Socket } from "./relays";

const dir = join(import.meta.dir, "fixture");
const wrap: Event = JSON.parse(readFileSync(join(dir, "wrap.json"), "utf8"));
const blob = new Uint8Array(readFileSync(join(dir, "blob.bin")));
const expected = JSON.parse(readFileSync(join(dir, "expect.json"), "utf8")) as {
  reader_secret_hex_for_tests_only: string;
  device: string;
  description: string;
  files: { name: string; bytes: number }[];
  log_line: string;
};
const secret = fromHex(expected.reader_secret_hex_for_tests_only);
const reader = readerFromSecret(secret);
const stranger = () => readerFromSecret(generateSecretKey());

test("a report made by the app opens whole with the reader's key", async () => {
  const pointer = await unwrap(wrap, reader);
  expect(pointer).not.toBeNull();
  expect(pointer!.device).toBe(expected.device);
  expect(pointer!.description).toBe(expected.description);
  expect(pointer!.url).toBe("https://blobs.example/fixture");
  const files = await openBlob(pointer!, blob);
  expect(files.map((f) => ({ name: f.name, bytes: f.bytes.length }))).toEqual(expected.files);
  const named = (name: string) => textOf(files.find((f) => f.name === name)!);
  expect(named(DESCRIPTION_FILE)).toBe(expected.description);
  expect(named(DEVICE_FILE)).toContain("gpu: Fixture Card");
  expect(named(SOURCES_FILE)).toContain("jellyfin: 1");
  expect(named("logs/tvbench.log")).toContain(expected.log_line);
});

test("a signer extension opens the same report without the page holding the key", async () => {
  const asked: string[] = [];
  const extension = {
    getPublicKey: async () => reader.publicKey,
    nip44: {
      decrypt: async (from: string, text: string) => {
        asked.push(from);
        return nip44.decrypt(text, nip44.getConversationKey(secret, from));
      },
    },
  };
  const through = await readerFromExtension(extension);
  expect(through.publicKey).toBe(reader.publicKey);
  expect((await unwrap(wrap, through))!.device).toBe(expected.device);
  expect(asked.length).toBe(2);
  await expect(readerFromExtension({ getPublicKey: async () => "" })).rejects.toThrow("NIP-44");
});

test("another key opens nothing and a wrap that was changed is ignored", async () => {
  expect(await unwrap(wrap, stranger())).toBeNull();
  expect(await unwrap({ ...wrap, content: wrap.content.slice(0, -4) + "AAAA" }, reader)).toBeNull();
  const note = finalizeEvent(
    { kind: 1, created_at: 1, tags: [["p", reader.publicKey]], content: "hello" },
    generateSecretKey(),
  );
  expect(await unwrap(note, reader)).toBeNull();
});

test("a file that was changed or is the wrong one is refused with the reason", async () => {
  const pointer = (await unwrap(wrap, reader))!;
  const changed = blob.slice();
  changed[changed.length - 1]! ^= 1;
  await expect(openBlob(pointer, changed)).rejects.toThrow("hashes to");
  await expect(openBlob({ ...pointer, key: "00".repeat(32) }, blob)).rejects.toThrow(
    "did not decrypt",
  );
  await expect(openBlob({ ...pointer, key: "zz" }, blob)).rejects.toThrow("did not decrypt");
});

test("only an https file on the known server is fetched without asking", () => {
  expect(isTrusted("https://nostr.download/abc")).toBe(true);
  for (const other of [
    "https://evil.example/abc",
    "https://nostr.download.evil.example/abc",
    "http://nostr.download/abc",
  ]) {
    expect(isTrusted(other)).toBe(false);
  }
  expect(hostOf("https://evil.example/abc")).toBe("evil.example");
  for (const never of ["http://nostr.download/abc", "file:///etc/passwd", "javascript:alert(1)", "nope"]) {
    expect(hostOf(never)).toBeNull();
  }
});

test("a secret key is taken as nsec or hex and anything else is refused", () => {
  const hex = expected.reader_secret_hex_for_tests_only;
  expect(readerFromSecret(secretKeyFrom(hex)).publicKey).toBe(reader.publicKey);
  expect(readerFromSecret(secretKeyFrom(`  ${hex.toUpperCase()}\n`)).publicKey).toBe(reader.publicKey);
  for (const bad of [
    "",
    "npub1v0lxxxxutpvrelsksy8cdhgfux9l6a42hsj2qzquu2zk7vc9qnkszrqj49",
    "abc",
    "nsec1nope",
  ]) {
    expect(() => secretKeyFrom(bad)).toThrow();
  }
});

test("reports are listed newest first and a log is filtered by line", () => {
  expect(newestFirst([{ sentAt: 1 }, { sentAt: 3 }, { sentAt: 2 }]).map((r) => r.sentAt)).toEqual([
    3, 2, 1,
  ]);
  const log = "INFO started\nWARN Stalled at 612 s\nINFO stopped";
  expect(matching(log, "stall")).toEqual(["WARN Stalled at 612 s"]);
  expect(matching(log, "  ").length).toBe(3);
  expect(matching(log, "absent")).toEqual([]);
});

type Script = (socket: Socket, sent: string) => void;

function fakeRelay(script: Script | "refuse") {
  return (_url: string): Socket => {
    const socket: Socket = {
      onopen: null,
      onmessage: null,
      onerror: null,
      onclose: null,
      send(text) {
        if (script !== "refuse") script(socket, text);
      },
      close() {},
    };
    queueMicrotask(() => (script === "refuse" ? socket.onerror?.() : socket.onopen?.()));
    return socket;
  };
}

const says = (socket: Socket, frame: unknown) => socket.onmessage?.({ data: JSON.stringify(frame) });

test("a relay is asked for wraps addressed to the reader and answers are merged by id", async () => {
  const me = reader.publicKey;
  const asked: string[] = [];
  const gives: Script = (socket, sent) => {
    asked.push(sent);
    says(socket, ["EVENT", "reports", wrap]);
    says(socket, ["EOSE", "reports"]);
  };
  const connect = (url: string) =>
    url.includes("down") ? fakeRelay("refuse")(url) : fakeRelay(gives)(url);
  const seen: string[] = [];
  const answers = await askAll(
    ["wss://a.example", "wss://b.example", "wss://down.example"],
    wrapsFilter(me),
    200,
    connect,
    (answer) => seen.push(answer.relay),
  );
  expect(JSON.parse(asked[0]!)).toEqual(["REQ", "reports", { kinds: [1059], "#p": [me] }]);
  expect(answers.map((a) => [a.relay, a.wraps.length, a.error])).toEqual([
    ["wss://a.example", 1, undefined],
    ["wss://b.example", 1, undefined],
    ["wss://down.example", 0, "could not connect"],
  ]);
  expect(seen.sort()).toEqual(["wss://a.example", "wss://b.example", "wss://down.example"]);
  expect(distinctWraps(answers).length).toBe(1);
});

test("a relay that never answers or refuses the request is named with the reason", async () => {
  const silent = await askRelay("wss://silent.example", wrapsFilter("00"), 30, fakeRelay(() => {}));
  expect(silent.error).toBe("no answer in 0.03 s");
  const closed = await askRelay(
    "wss://closed.example",
    wrapsFilter("00"),
    200,
    fakeRelay((socket) => says(socket, ["CLOSED", "reports", "auth-required: sign in"])),
  );
  expect(closed.error).toBe("auth-required: sign in");
});
