import { render } from "preact";
import { useMemo, useState } from "preact/hooks";

import relayList from "./fixture/relays.json";
import { askAll, distinctWraps, wrapsFilter, type RelayAnswer, type Socket } from "./relays";
import {
  DESCRIPTION_FILE,
  hostOf,
  isTrusted,
  matching,
  newestFirst,
  openBlob,
  readerFromExtension,
  readerFromSecret,
  secretKeyFrom,
  shortDevice,
  textOf,
  unwrap,
  type Pointer,
  type Reader,
  type ReportFile,
  type SignerExtension,
} from "./report";
import "./style.css";

const RELAY_WAIT_MS = 8000;
const RELAYS: string[] = relayList;

type Opened = { files: ReportFile[] } | { error: string } | { asking: string } | "loading";

function when(seconds: number): string {
  return new Date(seconds * 1000).toLocaleString(undefined, {
    dateStyle: "medium",
    timeStyle: "short",
  });
}

function extension(): SignerExtension | undefined {
  return (window as unknown as { nostr?: SignerExtension }).nostr;
}

function save(file: ReportFile) {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(new Blob([file.bytes as BlobPart]));
  link.download = file.name.split("/").pop() ?? "file";
  link.click();
  URL.revokeObjectURL(link.href);
}

function browserSocket(url: string): Socket {
  const real = new WebSocket(url);
  const socket: Socket = {
    onopen: null,
    onmessage: null,
    onerror: null,
    onclose: null,
    send: (text) => real.send(text),
    close: () => real.close(),
  };
  real.onopen = () => socket.onopen?.();
  real.onmessage = (message) => socket.onmessage?.({ data: message.data });
  real.onerror = () => socket.onerror?.();
  real.onclose = () => socket.onclose?.();
  return socket;
}

function App() {
  const [typed, setTyped] = useState("");
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState(false);
  const [answers, setAnswers] = useState<RelayAnswer[]>([]);
  const [reports, setReports] = useState<Pointer[] | null>(null);
  const [skipped, setSkipped] = useState(0);
  const [chosen, setChosen] = useState<string | null>(null);
  const [opened, setOpened] = useState<Record<string, Opened>>({});
  const [tab, setTab] = useState(DESCRIPTION_FILE);
  const [find, setFind] = useState("");

  async function fetchFor(reader: Reader) {
    setBusy(true);
    setProblem("");
    setAnswers([]);
    setReports(null);
    const got = await askAll(
      RELAYS,
      wrapsFilter(reader.publicKey),
      RELAY_WAIT_MS,
      browserSocket,
      (answer) => setAnswers((seen) => [...seen, answer]),
    );
    const wraps = distinctWraps(got);
    const pointers = (await Promise.all(wraps.map((wrap) => unwrap(wrap, reader)))).filter(
      (p): p is Pointer => p !== null,
    );
    setSkipped(wraps.length - pointers.length);
    setReports(newestFirst(pointers));
    setBusy(false);
  }

  async function start(make: () => Promise<Reader> | Reader) {
    try {
      const reader = await make();
      setTyped("");
      await fetchFor(reader);
    } catch (e) {
      setBusy(false);
      setProblem(e instanceof Error ? e.message : String(e));
    }
  }

  async function open(pointer: Pointer, allowed: boolean) {
    setChosen(pointer.wrapId);
    setTab(DESCRIPTION_FILE);
    setFind("");
    const now = opened[pointer.wrapId];
    if (now && now !== "loading" && "files" in now) return;
    const put = (state: Opened) => setOpened((all) => ({ ...all, [pointer.wrapId]: state }));
    const host = hostOf(pointer.url);
    if (host === null) return put({ error: `${pointer.url} is not an https address` });
    if (!allowed && !isTrusted(pointer.url)) return put({ asking: host });
    put("loading");
    try {
      const answer = await fetch(pointer.url, { referrerPolicy: "no-referrer", credentials: "omit" });
      if (!answer.ok) throw new Error(`${host} answered ${answer.status}`);
      put({ files: await openBlob(pointer, new Uint8Array(await answer.arrayBuffer())) });
    } catch (e) {
      put({ error: e instanceof Error ? e.message : String(e) });
    }
  }

  const current = reports?.find((r) => r.wrapId === chosen) ?? null;
  const state = current ? opened[current.wrapId] : undefined;
  const files = state && state !== "loading" && "files" in state ? state.files : null;
  const file = files?.find((f) => f.name === tab) ?? files?.[0] ?? null;
  const lines = useMemo(() => (file ? matching(textOf(file), find) : []), [file, find]);
  const total = useMemo(() => (file ? textOf(file).split("\n").length : 0), [file]);

  if (reports === null) {
    return (
      <main class="gate">
        <h1>tvbench problem reports</h1>
        <p class="lede">
          Reports are encrypted to your Nostr key. This page asks {RELAYS.length} relays for them
          and opens them here, in this tab. Nothing is sent anywhere else.
        </p>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void start(() => readerFromSecret(secretKeyFrom(typed)));
          }}
        >
          <label for="key">Your secret key</label>
          <input
            id="key"
            type="password"
            autocomplete="off"
            spellcheck={false}
            placeholder="nsec1…"
            value={typed}
            onInput={(e) => setTyped(e.currentTarget.value)}
          />
          <div class="actions">
            <button type="submit" disabled={busy || typed.trim() === ""}>
              Fetch reports
            </button>
            {extension() && (
              <button
                type="button"
                class="quiet"
                disabled={busy}
                onClick={() => void start(() => readerFromExtension(extension()!))}
              >
                Use signer extension
              </button>
            )}
          </div>
        </form>
        <p class="note">
          The key stays in this tab's memory and is gone when you close or reload it. It is never
          stored and never leaves the page.
        </p>
        {problem && <p class="bad" role="alert">{problem}</p>}
        {busy && (
          <p class="note" role="status">
            Asking relays: {answers.length} of {RELAYS.length} answered
          </p>
        )}
      </main>
    );
  }

  const answered = answers.filter((a) => !a.error).length;
  return (
    <main class="desk">
      <header>
        <h1>Problem reports</h1>
        <p class="note" role="status">
          {reports.length} {reports.length === 1 ? "report" : "reports"} from {answered} of{" "}
          {RELAYS.length} relays
          {skipped > 0 && `, ${skipped} other wrapped ${skipped === 1 ? "message" : "messages"} ignored`}
        </p>
        <button class="quiet" onClick={() => location.reload()}>
          Lock
        </button>
      </header>
      <nav aria-label="Reports">
        {reports.length === 0 && (
          <p class="empty">
            No report is addressed to this key on the relays that answered. Check the key is the one
            reports are sent to.
          </p>
        )}
        {reports.map((r) => (
          <button
            key={r.wrapId}
            class={r.wrapId === chosen ? "row on" : "row"}
            aria-current={r.wrapId === chosen}
            onClick={() => void open(r, false)}
          >
            <span class="said">{r.description.split("\n")[0] || "No description"}</span>
            <span class="meta">
              {when(r.sentAt)} · device {shortDevice(r.device)}
            </span>
          </button>
        ))}
        <details>
          <summary>Relays</summary>
          <ul>
            {answers.map((a) => (
              <li key={a.relay} class={a.error ? "bad" : ""}>
                {a.relay.replace("wss://", "")}: {a.error ?? `${a.wraps.length} wrapped`}
              </li>
            ))}
          </ul>
        </details>
      </nav>
      <section aria-label="Report">
        {!current && <p class="empty">Choose a report to open it.</p>}
        {current && state === "loading" && <p class="note" role="status">Fetching and decrypting</p>}
        {current && state && state !== "loading" && "error" in state && (
          <p class="bad" role="alert">Not opened: {state.error}</p>
        )}
        {current && state && state !== "loading" && "asking" in state && (
          <div class="ask">
            <p>
              This report's file is stored at <b>{state.asking}</b>, not nostr.download. Fetching it
              shows that server your address.
            </p>
            <button onClick={() => void open(current, true)}>Fetch from {state.asking}</button>
          </div>
        )}
        {current && files && file && (
          <>
            <div class="tabs" role="tablist">
              {files.map((f) => (
                <button
                  key={f.name}
                  role="tab"
                  aria-selected={f.name === file.name}
                  class={f.name === file.name ? "on" : ""}
                  onClick={() => {
                    setTab(f.name);
                    setFind("");
                  }}
                >
                  {f.name.replace("logs/", "")}
                </button>
              ))}
            </div>
            <div class="tools">
              <input
                type="search"
                placeholder="Filter lines"
                aria-label="Filter lines"
                value={find}
                onInput={(e) => setFind(e.currentTarget.value)}
              />
              <span class="note">
                {find.trim() === "" ? `${total} lines` : `${lines.length} of ${total} lines`}
              </span>
              <button class="quiet" onClick={() => save(file)}>
                Save file
              </button>
            </div>
            <pre tabIndex={0}>{lines.join("\n")}</pre>
          </>
        )}
      </section>
    </main>
  );
}

render(<App />, document.getElementById("app")!);
