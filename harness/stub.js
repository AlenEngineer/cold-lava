// Test-only: stands in for Tauri's window.__TAURI__, answering invoke() through server.py.
(() => {
  const listeners = {};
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
  };
  window.__harnessEmit = (name, payload) => (listeners[name] ?? []).forEach((handler) => handler({ payload }));
})();
