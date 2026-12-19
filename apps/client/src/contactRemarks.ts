import { useCallback, useEffect, useState } from "react";

export const REMARK_MAX_LENGTH = 48;
const STORAGE_PREFIX = "privatechat.contact-remarks.v1:";

export type ContactRemarks = Record<string, string>;

const blank = () => Object.create(null) as ContactRemarks;

export function contactRemarksKey(accountId: string | null | undefined) {
  return `${STORAGE_PREFIX}${accountId || "preview"}`;
}

function normalizeRemark(value: string) {
  return value.trim().slice(0, REMARK_MAX_LENGTH);
}

function sanitize(value: unknown): ContactRemarks {
  const remarks = blank();
  if (!value || typeof value !== "object" || Array.isArray(value)) return remarks;
  for (const [contactId, raw] of Object.entries(value)) {
    if (!contactId || typeof raw !== "string") continue;
    const alias = normalizeRemark(raw);
    if (alias) remarks[contactId] = alias;
  }
  return remarks;
}

function loadRemarks(key: string): ContactRemarks {
  try {
    const raw = localStorage.getItem(key);
    return raw ? sanitize(JSON.parse(raw)) : blank();
  } catch {
    return blank();
  }
}

function saveRemarks(key: string, remarks: ContactRemarks) {
  try {
    if (Object.keys(remarks).length) localStorage.setItem(key, JSON.stringify(remarks));
    else localStorage.removeItem(key);
    return true;
  } catch {
    return false;
  }
}

export function remarkFor(remarks: ContactRemarks, contactId: string) {
  return Object.hasOwn(remarks, contactId) ? remarks[contactId] : "";
}

export function useContactRemarks(accountId: string | null | undefined) {
  const key = contactRemarksKey(accountId);
  const [state, setState] = useState(() => ({ key, remarks: loadRemarks(key) }));
  const remarks = state.key === key ? state.remarks : loadRemarks(key);

  useEffect(() => {
    setState(current => current.key === key ? current : { key, remarks: loadRemarks(key) });
  }, [key]);

  useEffect(() => {
    function sync(event: StorageEvent) {
      if (event.key === key || event.key === null) setState({ key, remarks: loadRemarks(key) });
    }
    window.addEventListener("storage", sync);
    return () => window.removeEventListener("storage", sync);
  }, [key]);

  const change = useCallback((contactId: string, value: string | null) => {
    if (!contactId) return false;
    const next = loadRemarks(key);
    const alias = value === null ? "" : normalizeRemark(value);
    if (alias) next[contactId] = alias;
    else delete next[contactId];
    if (!saveRemarks(key, next)) return false;
    setState({ key, remarks: next });
    return true;
  }, [key]);

  const setRemark = useCallback((contactId: string, value: string) => change(contactId, value), [change]);
  const clearRemark = useCallback((contactId: string) => change(contactId, null), [change]);

  return { remarks, setRemark, clearRemark };
}
