import { useCallback, useEffect, useRef, useState } from "react";
import { call, preview } from "./api";

const ACTIVE_DELAY = 1800;
const IDLE_LIMIT = 12000;
const OFFLINE_DELAY = 10000;

type PollResult = { count: number; error?: unknown };

export function useAppPresence() {
  const [visible, setVisible] = useState(() => !document.hidden);
  const [foreground, setForeground] = useState(() => !document.hidden && document.hasFocus());
  useEffect(() => {
    const update = () => {
      document.documentElement.toggleAttribute("data-hidden", document.hidden);
      setVisible(!document.hidden);
      setForeground(!document.hidden && document.hasFocus());
    };
    update();
    document.addEventListener("visibilitychange", update);
    window.addEventListener("focus", update);
    window.addEventListener("blur", update);
    return () => {
      document.removeEventListener("visibilitychange", update);
      window.removeEventListener("focus", update);
      window.removeEventListener("blur", update);
    };
  }, []);
  return { visible, foreground };
}

export function useInboxPolling(
  configured: boolean,
  visible: boolean,
  refresh: () => Promise<void>,
  setNotice: (notice: string) => void,
  failed: (error: unknown) => void,
) {
  const [offline, setOffline] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const request = useRef<Promise<PollResult> | null>(null);

  const poll = useCallback(() => {
    if (request.current) return request.current;
    request.current = (async () => {
      try {
        const count = await call<number>("poll_inbox");
        setOffline(false);
        if (count) await refresh().catch(failed);
        return { count };
      } catch (error) {
        setOffline(true);
        await refresh().catch(failed);
        return { count: 0, error };
      } finally {
        request.current = null;
      }
    })();
    return request.current;
  }, [refresh, failed]);

  useEffect(() => {
    if (!configured || !visible || preview) return;
    let stopped = false;
    let timer: number | undefined;
    let delay = ACTIVE_DELAY;
    let running = false;
    async function tick() {
      if (stopped || document.hidden || running) return;
      running = true;
      const { count, error } = await poll();
      running = false;
      if (stopped || document.hidden) return;
      delay = error ? OFFLINE_DELAY : count ? ACTIVE_DELAY : Math.min(delay * 2, IDLE_LIMIT);
      timer = window.setTimeout(tick, delay);
    }
    function wake() {
      void refresh().catch(failed);
      clearTimeout(timer);
      delay = ACTIVE_DELAY;
      void tick();
    }
    wake();
    window.addEventListener("focus", wake);
    window.addEventListener("online", wake);
    return () => {
      stopped = true;
      clearTimeout(timer);
      window.removeEventListener("focus", wake);
      window.removeEventListener("online", wake);
    };
  }, [configured, visible, poll, refresh, failed]);

  async function refreshInbox() {
    if (preview || refreshing) return;
    setRefreshing(true);
    try {
      const { count, error } = await poll();
      if (error) throw error;
      if (!count) await refresh();
      setNotice(count ? `收到 ${count} 条消息` : "信箱已刷新");
    } catch (error) {
      failed(error);
    } finally {
      setRefreshing(false);
    }
  }

  return { offline, refreshing, refreshInbox };
}
