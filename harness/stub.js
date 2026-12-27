// Test-only: stands in for Tauri's window.__TAURI__, answering invoke() through server.py.
(() => {
  const listeners = {};
  const closing = [];
  window.__TAURI__ = {
    core: {
      async invoke(cmd, args = {}) {
        if (cmd === "startup") return window.__HARNESS?.startup ?? null;
        const res = await fetch(`/invoke/${cmd}`, { method: "POST", body: JSON.stringify(args) });
        const body = await res.json();
        if ("err" in body) throw body.err;
        return body.ok;
      },
    },
    event: {
      async listen(name, handler) {
        (listeners[name] ??= []).push(handler);
        return () => {};
      },
    },
    window: {
      getCurrentWindow: () => ({
        onCloseRequested: async (handler) => closing.push(handler),
        destroy: async () => (window.__harnessClosed = true),
      }),
    },
  };
  /** Asks the window to close, as Tauri does: it closes unless a handler prevents it. Whether it closed. */
  window.__harnessClose = async () => {
    let held = false;
    for (const handler of closing) await handler({ preventDefault: () => (held = true) });
    if (!held) window.__harnessClosed = true;
    return !held;
  };
  window.__harnessEmit = (name, payload) => (listeners[name] ?? []).forEach((handler) => handler({ payload }));
})();
