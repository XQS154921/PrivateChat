import { invoke, isTauri } from "@tauri-apps/api/core";

export type Contact = { memberIds?:string[]; pendingMembers?:[string,string][]; pendingChanges?:number; members?: string[]; look?:string|null; mailboxId: string; displayName: string; last: string; time: number; unread: number };
export type ContactRequest = { members?: string[]; mailboxId: string; displayName: string; time: number };
export type Snapshot = { relayUrl: string | null; displayName: string | null; mailboxId: string | null; contacts: Contact[]; requests: ContactRequest[]; pending: number };
export type FileView = {
  id: string; thumbnail?: boolean; image: boolean; size: number; progress: number; active: boolean; recipients: number;
  state: "excluded" | "offered" | "partial" | "saved" | "received" | "staged" | "sent" | "revoked" | "gone" | "expired";
};
export type Message = { author?:string|null; seq: number; at: number; body: string; mine: boolean; state: string; file: FileView | null };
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
  const today = new Date();
  if (time.toDateString() === today.toDateString()) return "今天";
  const yesterday = new Date(today);
  yesterday.setDate(today.getDate() - 1);
  if (time.toDateString() === yesterday.toDateString()) return "昨天";
  return time.getFullYear() === today.getFullYear()
    ? time.toLocaleDateString("zh-CN", { month: "short", day: "numeric" })
    : time.toLocaleDateString("zh-CN");
}
export function size(bytes: number) {
  const i = Math.min(3, Math.floor(Math.log2(Math.max(1, bytes)) / 10));
  return `${(bytes / 1024 ** i).toFixed(i ? 1 : 0)} ${["B", "KiB", "MiB", "GiB"][i]}`;
}
