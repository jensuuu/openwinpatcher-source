// Tauri v2 command adapter. The invoke function is resolved lazily because
// the runtime bridge can be injected after the frontend module is evaluated.
const invoke = (command, args) => {
  const fn = window.__TAURI_INTERNALS__?.invoke;
  return fn
    ? fn(command, args)
    : Promise.reject(new Error("Tauri bridge is unavailable. Restart the native executable."));
};

export function installTauriBridge() {
  if (window.api) return;

  window.api = {
    min: () => invoke("window_minimize"),
    max: () => invoke("window_toggle_maximize"),
    close: () => invoke("window_close"),
    ps: (script) => invoke("run_powershell", { script }),
    pmStatus: () => invoke("package_manager_status"),
    chocoCheck: () => invoke("chocolatey_check"),
    installed: (apps) => invoke("installed_apps", { apps }),
    install: (list, manager) => invoke("install_apps", { list, manager }),
    upgradeAll: (manager) => invoke("upgrade_all", { manager }),
    sysInfo: () => invoke("system_info"),
    getStatus: (args) => invoke("get_status", args),
    onProgress: () => () => {},
    termAppend: () => {},
    termClear: () => {},
    win11Create: (req) => invoke("win11_create", { req }),
      onWin11Progress: (callback) => {
        const listen = window.__TAURI__?.event?.listen;
        if (!listen) return () => {};
        let unlisten;
        listen("win11-progress", (event) => callback(event.payload)).then((cleanup) => { unlisten = cleanup; });
        return () => { if (unlisten) unlisten(); };
      },
    creatorDefaults: () => invoke("creator_defaults"),
    pickIso: () => invoke("pick_iso"),
      downloadIso: (request) => invoke("download_iso", { request }),
  };
}
