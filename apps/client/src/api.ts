import { invoke, isTauri } from "@tauri-apps/api/core";

export type Contact = { mailboxId: string; displayName: string; verified: boolean; code: string; last: string; time: number; unread: number };
export type ContactRequest = { mailboxId: string; displayName: string; code: string; time: number };
export type Snapshot = { relayUrl: string | null; displayName: string | null; mailboxId: string | null; contacts: Contact[]; requests: ContactRequest[]; pending: number };
export type FileView = {
  id: string; image: boolean; size: number; progress: number; active: boolean; recipients: number;
  state: "offered" | "partial" | "saved" | "received" | "staged" | "sent" | "revoked" | "gone" | "expired";
};
export type Message = { seq: number; at: number; body: string; mine: boolean; state: string; file: FileView | null };
export const preview = !isTauri();
export const empty: Snapshot = { mailboxId: null, relayUrl: null, displayName: null, contacts: [], requests: [], pending: 0 };
export const call = <T,>(cmd: string, args?: Record<string, unknown>) => {
  if (preview) return Promise.reject(new Error("请在 Windows 或安卓客户端中使用此功能"));
  return invoke<T>(cmd, args);
};
export const friendly = (e: unknown) => e instanceof Error ? e.message : String(e);
export const clock = (seconds: number) => new Date(seconds * 1000).toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit", hour12: false });
export function day(seconds: number) {
  const time = new Date(seconds * 1000);
  return time.toDateString() === new Date().toDateString() ? "今天" : time.toLocaleDateString("zh-CN");
}
export function size(bytes: number) {
  const i = Math.min(3, Math.floor(Math.log2(Math.max(1, bytes)) / 10));
  return `${(bytes / 1024 ** i).toFixed(i ? 1 : 0)} ${["B", "KiB", "MiB", "GiB"][i]}`;
}
const now = Math.floor(Date.now()/1000);
export const demo: Snapshot = {
  ...empty, displayName: "本机预览", contacts: [{ mailboxId: "demo", displayName: "小林", verified: true, code: "", last: "好，我来看看。", time: now, unread: 0 }],
};
export const samples: Message[] = [
  { seq: 1, at: now - 245, body: "给你发一份周末的徒步路线。", mine: false, state: "received", file: null },
  { seq: 2, at: now - 120, body: "周末徒步路线.pdf", mine: false, state: "received", file: { id: "demo-file", image: false, size: 2467000, progress: 0, active: false, recipients: 1, state: "offered" } },
  { seq: 3, at: now, body: "好，我来看看。", mine: true, state: "sent", file: null },
];
