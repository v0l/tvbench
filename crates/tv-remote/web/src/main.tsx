import { render } from "preact";
import { useCallback, useEffect, useRef, useState } from "preact/hooks";
import { Api, ApiError, CODE_DIGITS, cleanCode, codeInLink, saveToken, savedToken, type Command, type RemoteKey, type Status } from "./api";

const api = new Api(savedToken());

const idle: Status = { text_entry: false, playing: false, volume: 0, muted: false };

function buzz() {
  navigator.vibrate?.(8);
}

function useHold(fire: () => void) {
  const timer = useRef<number>(0);
  const stop = useCallback(() => {
    clearTimeout(timer.current);
    clearInterval(timer.current);
  }, []);
  const start = useCallback(
    (e: Event) => {
      e.preventDefault();
      fire();
      stop();
      timer.current = window.setTimeout(() => {
        timer.current = window.setInterval(fire, 110);
      }, 380);
    },
    [fire, stop],
  );
  return { onPointerDown: start, onPointerUp: stop, onPointerLeave: stop, onPointerCancel: stop, onContextMenu: (e: Event) => e.preventDefault() };
}

function Pair({ onPaired }: { onPaired: () => void }) {
  const [code, setCode] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  const pairWith = useCallback(
    async (entered: string) => {
      setBusy(true);
      setError("");
      try {
        saveToken(await api.pair(entered));
        onPaired();
      } catch (err) {
        setError(err instanceof ApiError ? err.message : "Something went wrong");
        setCode("");
      } finally {
        setBusy(false);
      }
    },
    [onPaired],
  );

  useEffect(() => {
    const scanned = codeInLink(location.hash);
    if (!scanned) return;
    history.replaceState(null, "", location.pathname);
    setCode(scanned);
    void pairWith(scanned);
  }, [pairWith]);

  const submit = (e: Event) => {
    e.preventDefault();
    if (code.length < CODE_DIGITS || busy) return;
    void pairWith(code);
  };

  return (
    <main class="pair">
      <p class="brand">tvbench</p>
      <h1>Pair this phone</h1>
      <p class="lede">Scan the code on your TV, or type its six digits here.</p>
      <form onSubmit={submit}>
        <input
          class="code"
          inputMode="numeric"
          autoComplete="one-time-code"
          autoFocus
          maxLength={7}
          placeholder="000000"
          aria-label="Pairing code"
          value={code}
          onInput={(e) => setCode(cleanCode((e.target as HTMLInputElement).value))}
        />
        <p class="error" role="alert">{error}</p>
        <button class="primary" type="submit" disabled={code.length < CODE_DIGITS || busy}>
          {busy ? "Pairing" : "Pair"}
        </button>
      </form>
    </main>
  );
}

function Remote({ onUnpaired }: { onUnpaired: () => void }) {
  const [status, setStatus] = useState<Status>(idle);
  const [offline, setOffline] = useState(false);
  const [text, setText] = useState("");

  const handle = useCallback(
    (err: unknown) => {
      if (err instanceof ApiError && err.kind === "unpaired") {
        saveToken(null);
        onUnpaired();
      } else setOffline(true);
    },
    [onUnpaired],
  );

  const send = useCallback(
    (c: Command) => {
      buzz();
      api
        .send(c)
        .then((s) => {
          setStatus(s);
          setOffline(false);
        })
        .catch(handle);
    },
    [handle],
  );

  useEffect(() => {
    const poll = () =>
      api
        .state()
        .then((s) => {
          setStatus(s);
          setOffline(false);
        })
        .catch(handle);
    poll();
    const id = setInterval(poll, 2000);
    return () => clearInterval(id);
  }, [handle]);

  const key = (k: RemoteKey) => () => send({ cmd: "key", key: k });
  const up = useHold(key("up"));
  const down = useHold(key("down"));
  const left = useHold(key("left"));
  const right = useHold(key("right"));
  const volUp = useHold(() => send({ cmd: "volume", delta: 5 }));
  const volDown = useHold(() => send({ cmd: "volume", delta: -5 }));
  const back = useHold(() => send({ cmd: "key", key: "back" }));

  const typed = (e: Event) => {
    const el = e.target as HTMLInputElement;
    const next = el.value;
    if (next.length > text.length && next.startsWith(text)) send({ cmd: "text", text: next.slice(text.length) });
    else if (next.length < text.length) for (let i = 0; i < text.length - next.length; i++) send({ cmd: "backspace" });
    else if (next !== text) send({ cmd: "text", text: next });
    setText(next);
  };

  return (
    <main class="remote">
      <header>
        <p class="brand">tvbench</p>
        <p class={offline ? "pill down" : "pill live"}>{offline ? "Box not reachable" : "Connected"}</p>
      </header>

      <section class="pad" aria-label="Direction pad">
        <button class="dir up" aria-label="Up" {...up}>
          <i />
        </button>
        <button class="dir left" aria-label="Left" {...left}>
          <i />
        </button>
        <button class="dir right" aria-label="Right" {...right}>
          <i />
        </button>
        <button class="dir down" aria-label="Down" {...down}>
          <i />
        </button>
        <button class="ok" aria-label="Select" onClick={key("select")}>
          OK
        </button>
      </section>

      <section class="row">
        <button class="ghost" aria-label="Back" {...back}>
          Back
        </button>
        <button class="play" aria-label={status.playing ? "Pause" : "Play"} onClick={() => send({ cmd: "play_pause" })}>
          {status.playing ? "Pause" : "Play"}
        </button>
        <button class="ghost" aria-label="Home" onClick={key("home")}>
          Home
        </button>
      </section>

      <section class="volume" aria-label="Volume">
        <button class="round" aria-label="Volume down" {...volDown}>
          &minus;
        </button>
        <button class={status.muted ? "mute on" : "mute"} aria-pressed={status.muted} onClick={() => send({ cmd: "mute" })}>
          {status.muted ? "Muted" : `Volume ${status.volume}`}
        </button>
        <button class="round" aria-label="Volume up" {...volUp}>
          +
        </button>
      </section>

      <section class="extra">
        <button class="ghost" aria-label="Playback info" onClick={() => send({ cmd: "info" })}>
          Info
        </button>
        <button
          class={status.stats ? "mute on" : "mute"}
          aria-pressed={!!status.stats}
          aria-label="Stats overlay"
          onClick={() => send({ cmd: "stats" })}
        >
          {status.stats ? "Stats on" : "Stats"}
        </button>
        <button class="ghost" aria-label="Power menu" onClick={() => send({ cmd: "power" })}>
          Power
        </button>
      </section>

      <section class={status.text_entry ? "typing live" : "typing"}>
        <label for="t">{status.text_entry ? "Type into the search box" : "Text entry"}</label>
        <div class="line">
          <input
            id="t"
            type="text"
            autoComplete="off"
            autoCapitalize="none"
            spellcheck={false}
            enterKeyHint="search"
            placeholder="Search"
            value={text}
            onInput={typed}
            onKeyDown={(e) => {
              if (e.key === "Enter") send({ cmd: "key", key: "select" });
            }}
          />
          <button
            class="ghost"
            aria-label="Clear"
            onClick={() => {
              for (let i = 0; i < text.length; i++) api.send({ cmd: "backspace" }).catch(handle);
              setText("");
            }}
          >
            Clear
          </button>
        </div>
      </section>
    </main>
  );
}

function App() {
  const [paired, setPaired] = useState(savedToken() !== null);
  return paired ? <Remote onUnpaired={() => setPaired(false)} /> : <Pair onPaired={() => setPaired(true)} />;
}

render(<App />, document.getElementById("app")!);
