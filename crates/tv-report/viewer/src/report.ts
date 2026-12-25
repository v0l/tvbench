import { gunzipSync } from "fflate";
import { parseTar } from "nanotar";
import { nip19, nip44, verifyEvent, type Event } from "nostr-tools";
import { getPublicKey } from "nostr-tools/pure";

export const SUBJECT = "tvbench problem report";
export const FILE_MESSAGE = 15;
export const GIFT_WRAP = 1059;
export const SEAL = 13;
export const CIPHER = "aes-gcm";
export const DESCRIPTION_FILE = "description.txt";
export const DEVICE_FILE = "device.txt";
export const SOURCES_FILE = "sources.txt";
export const TRUSTED_BLOB_HOST = "nostr.download";
export const BLOB_LIMIT_BYTES = 64 * 1024 * 1024;

export type Rumor = {
  pubkey: string;
  created_at: number;
  kind: number;
  tags: string[][];
  content: string;
};

export type Pointer = {
  wrapId: string;
  device: string;
  sentAt: number;
  url: string;
  key: string;
  nonce: string;
  blobSha256: string;
  description: string;
};

export type ReportFile = { name: string; bytes: Uint8Array };

export type Reader = {
  publicKey: string;
  decrypt(from: string, ciphertext: string): Promise<string>;
};

export type SignerExtension = {
  getPublicKey(): Promise<string>;
  nip44?: { decrypt(pubkey: string, ciphertext: string): Promise<string> };
};

export function secretKeyFrom(text: string): Uint8Array {
  const typed = text.trim();
  if (typed.startsWith("nsec1")) {
    let decoded: ReturnType<typeof nip19.decode>;
    try {
      decoded = nip19.decode(typed);
    } catch {
      throw new Error("that nsec does not decode, check it was copied whole");
    }
    if (decoded.type !== "nsec") throw new Error("that is not a secret key");
    return decoded.data;
  }
  if (/^[0-9a-fA-F]{64}$/.test(typed)) return fromHex(typed);
  throw new Error("a secret key starts with nsec1, or is 64 hex characters");
}

export function readerFromSecret(secret: Uint8Array): Reader {
  return {
    publicKey: getPublicKey(secret),
    decrypt: async (from, ciphertext) =>
      nip44.decrypt(ciphertext, nip44.getConversationKey(secret, from)),
  };
}

export async function readerFromExtension(extension: SignerExtension): Promise<Reader> {
  const decrypt = extension.nip44?.decrypt.bind(extension.nip44);
  if (!decrypt) throw new Error("this signer extension cannot open wrapped messages (no NIP-44)");
  return { publicKey: await extension.getPublicKey(), decrypt };
}

export function fromHex(hex: string): Uint8Array {
  if (hex.length % 2 !== 0 || !/^[0-9a-fA-F]*$/.test(hex)) throw new Error("not hex");
  const out = new Uint8Array(hex.length / 2);
  for (let i = 0; i < out.length; i++) out[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  return out;
}

export function toHex(bytes: Uint8Array): string {
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

function tag(rumor: Rumor, name: string): string | undefined {
  return rumor.tags.find((t) => t[0] === name)?.[1];
}

export async function unwrap(wrap: Event, reader: Reader): Promise<Pointer | null> {
  if (wrap.kind !== GIFT_WRAP || !verifyEvent(wrap)) return null;
  let seal: Event;
  let rumor: Rumor;
  try {
    seal = JSON.parse(await reader.decrypt(wrap.pubkey, wrap.content));
    if (seal.kind !== SEAL || !verifyEvent(seal)) return null;
    rumor = JSON.parse(await reader.decrypt(seal.pubkey, seal.content));
  } catch {
    return null;
  }
  if (rumor.pubkey !== seal.pubkey) return null;
  if (rumor.kind !== FILE_MESSAGE || tag(rumor, "subject") !== SUBJECT) return null;
  const [key, nonce, blobSha256] = [
    tag(rumor, "decryption-key"),
    tag(rumor, "decryption-nonce"),
    tag(rumor, "x"),
  ];
  if (tag(rumor, "encryption-algorithm") !== CIPHER || !key || !nonce || !blobSha256) return null;
  return {
    wrapId: wrap.id,
    device: rumor.pubkey,
    sentAt: rumor.created_at,
    url: rumor.content,
    key,
    nonce,
    blobSha256,
    description: tag(rumor, "alt") ?? "",
  };
}

export function hostOf(url: string): string | null {
  try {
    const parsed = new URL(url);
    return parsed.protocol === "https:" ? parsed.hostname : null;
  } catch {
    return null;
  }
}

export function isTrusted(url: string): boolean {
  return hostOf(url) === TRUSTED_BLOB_HOST;
}

export async function sha256Hex(bytes: Uint8Array): Promise<string> {
  return toHex(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes as BufferSource)));
}

export async function openBlob(pointer: Pointer, blob: Uint8Array): Promise<ReportFile[]> {
  if (blob.length > BLOB_LIMIT_BYTES) {
    throw new Error(`the file is ${blob.length} bytes, this page opens up to ${BLOB_LIMIT_BYTES}`);
  }
  const got = await sha256Hex(blob);
  if (got !== pointer.blobSha256) {
    throw new Error(`the file hashes to ${got}, the message says ${pointer.blobSha256}`);
  }
  let bundle: Uint8Array;
  try {
    const key = await crypto.subtle.importKey(
      "raw",
      fromHex(pointer.key) as BufferSource,
      "AES-GCM",
      false,
      ["decrypt"],
    );
    bundle = new Uint8Array(
      await crypto.subtle.decrypt(
        { name: "AES-GCM", iv: fromHex(pointer.nonce) as BufferSource },
        key,
        blob as BufferSource,
      ),
    );
  } catch {
    throw new Error("the file did not decrypt: wrong key, or the file was changed");
  }
  return parseTar(gunzipSync(bundle))
    .filter((entry) => entry.type === undefined || entry.type === "file")
    .map((entry) => ({ name: entry.name, bytes: entry.data ?? new Uint8Array() }));
}

export function textOf(file: ReportFile): string {
  return new TextDecoder().decode(file.bytes);
}

export function newestFirst<T extends { sentAt: number }>(reports: T[]): T[] {
  return [...reports].sort((a, b) => b.sentAt - a.sentAt);
}

export function shortDevice(device: string): string {
  return device.slice(0, 8);
}

export function matching(text: string, needle: string): string[] {
  const lines = text.split("\n");
  const wanted = needle.trim().toLowerCase();
  return wanted === "" ? lines : lines.filter((line) => line.toLowerCase().includes(wanted));
}
