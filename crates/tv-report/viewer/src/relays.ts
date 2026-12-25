import type { Event, Filter } from "nostr-tools";

import { GIFT_WRAP } from "./report";

export type RelayAnswer = { relay: string; wraps: Event[]; error?: string };

export type Socket = {
  send(text: string): void;
  close(): void;
  onopen: (() => void) | null;
  onmessage: ((message: { data: unknown }) => void) | null;
  onerror: (() => void) | null;
  onclose: (() => void) | null;
};

export type Connect = (url: string) => Socket;

export function wrapsFilter(recipient: string): Filter {
  return { kinds: [GIFT_WRAP], "#p": [recipient] };
}

export function askRelay(
  relay: string,
  filter: Filter,
  waitMs: number,
  connect: Connect,
): Promise<RelayAnswer> {
  return new Promise((resolve) => {
    const wraps: Event[] = [];
    let done = false;
    let socket: Socket;
    const finish = (error?: string) => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      try {
        socket.close();
      } catch {
        // already closed
      }
      resolve({ relay, wraps, error });
    };
    const timer = setTimeout(
      () => finish(wraps.length === 0 ? `no answer in ${waitMs / 1000} s` : undefined),
      waitMs,
    );
    try {
      socket = connect(relay);
    } catch (e) {
      finish(e instanceof Error ? e.message : "could not connect");
      return;
    }
    socket.onopen = () => socket.send(JSON.stringify(["REQ", "reports", filter]));
    socket.onerror = () => finish("could not connect");
    socket.onclose = () => finish(wraps.length === 0 ? "closed without an answer" : undefined);
    socket.onmessage = (message) => {
      let frame: unknown;
      try {
        frame = JSON.parse(String(message.data));
      } catch {
        return;
      }
      if (!Array.isArray(frame)) return;
      if (frame[0] === "EVENT" && frame[2]) wraps.push(frame[2] as Event);
      if (frame[0] === "EOSE") finish();
      if (frame[0] === "CLOSED") finish(String(frame[2] ?? "the relay closed the request"));
      if (frame[0] === "NOTICE" && wraps.length === 0) finish(String(frame[1] ?? "notice"));
    };
  });
}

export async function askAll(
  relays: string[],
  filter: Filter,
  waitMs: number,
  connect: Connect,
  onAnswer?: (answer: RelayAnswer) => void,
): Promise<RelayAnswer[]> {
  return Promise.all(
    relays.map(async (relay) => {
      const answer = await askRelay(relay, filter, waitMs, connect);
      onAnswer?.(answer);
      return answer;
    }),
  );
}

export function distinctWraps(answers: RelayAnswer[]): Event[] {
  const seen = new Map<string, Event>();
  for (const answer of answers) for (const wrap of answer.wraps) seen.set(wrap.id, wrap);
  return [...seen.values()];
}
