import React, { useCallback, useEffect, useState } from "react";
import { TWEAKS, FEATURES, PREFS, FIXES, PANELS, UPDATES } from "./tweaks/tweaks.js";
import {
  Btn, Checkbox, Grid, H1, H2, List, Note, Row, RowText, Scroll, Switch, Tile, Toolbar, textField,
} from "./components/ui.jsx";

import { ProgressPanel } from "./components/Shell.jsx";


// Reads system state through the main process (reg/fs, no PowerShell) once on mount and again whenever refresh() is called.
function useStatus(features = false) {
  const [status, setStatus] = useState(() => window.__openWinPatcherStatus || {});
  const [loading, setLoading] = useState(true);

  const refresh = useCallback(async () => {
    setLoading(true);
    try {
      const next = await window.api.getStatus({ features });
      window.__openWinPatcherStatus = next;
      setStatus(next);
    } catch {
      setStatus({});
    }
    setLoading(false);
  }, [features]);

  useEffect(() => { refresh(); }, [refresh]);
  return { status, loading, refresh };
}

// Small pill shown on each row. Items with no check (undefined) show nothing.
function Badge({ value }) {
  if (value === undefined) return null;
  return <span className={`badge ${value ? "badge-on" : "badge-off"}`}>{value ? "Applied" : "Not applied"}</span>;
}

function Checklist({ items, run, actions, status = {}, refresh }) {
  const [sel, setSel] = useState(new Set());

  const toggle = (id) =>
    setSel((s) => {
      const n = new Set(s);
      n.has(id) ? n.delete(id) : n.add(id);
      return n;
    });

  const chosen = () => items.filter((i) => sel.has(i.id));
  const allSelected = items.length > 0 && sel.size === items.length;

  const go = async (label, key) => {
    await run(chosen().filter((i) => i[key]).map((i) => i[key]).join("\n"), label);
    refresh?.(); // re-check so the badges update after the run finishes
  };

  return (
    <div className="flex h-full min-h-0 flex-col">
      {/* Selection header (fixed) */}
      <div className="flex flex-none items-center justify-between gap-3 pb-2">
        <label className="flex cursor-pointer items-center gap-2 text-sm text-muted select-none">
          <Checkbox
            checked={allSelected}
            onChange={() => setSel(allSelected ? new Set() : new Set(items.map((i) => i.id)))}
          />
          {allSelected ? "Deselect all" : "Select all"}
        </label>
        {refresh && (
          <Btn onClick={refresh}>Refresh Status</Btn>
        )}
      </div>

      {/* Only this part scrolls */}
      <div className="min-h-0 flex-1 overflow-y-auto">
        <List>
          {items.map((i) => (
            <Row key={i.id}>
              <Checkbox checked={sel.has(i.id)} onChange={() => toggle(i.id)} />
              <RowText title={i.name} desc={i.desc} />
              <Badge value={status[i.id]} />
            </Row>
          ))}
        </List>
      </div>

      {/* Action bar (fixed) */}
      <div className="flex flex-none items-center justify-between gap-3 border-t border-line bg-panel/80 px-1 pt-3 backdrop-blur">
        <span className="text-sm text-muted tabular-nums">
          {sel.size ? `${sel.size} of ${items.length} selected` : "Nothing selected"}
        </span>
        <div className="flex flex-wrap items-center justify-end gap-2">
          {sel.size > 0 && <Btn onClick={() => setSel(new Set())}>Clear</Btn>}
          {actions.map(([label, key, danger]) => (
            <Btn
              key={label}
              variant={danger ? "danger" : "default"}
              disabled={!sel.size}
              onClick={() => go(label, key)}
            >
              {label}
            </Btn>
          ))}
        </div>
      </div>
    </div>
  );
}

export function Tweaks({ run }) {
  const { status, loading, refresh } = useStatus(false);

  return (
    <div className="flex h-full min-h-0 flex-col">
      {/* Header (fixed) */}
      <div className="flex flex-none items-center justify-between gap-4">
        <H1>Tweaks</H1>
        {loading && (
          <span className="flex items-center gap-2 text-xs text-muted">
            <span className="inline-block size-3 animate-spin-fast rounded-full border-2 border-accent/20 border-t-accent" />
            Checking current state…
          </span>
        )}
      </div>

      {/* Warning callout (fixed) */}
      <div
        role="note"
        className="mb-4 flex flex-none items-start gap-3 rounded-lg border border-danger/30 bg-danger/5 px-3.5 py-2.5 text-[13px] text-muted"
      >
        <span aria-hidden className="mt-px text-danger-strong">⚠</span>
        <p>
          <span className="font-medium text-danger-strong">Admin rights required.</span>{" "}
          Create a restore point before applying tweaks so you can roll back if something breaks.
        </p>
      </div>

      {/* Checklist owns the scroll area and the action bar */}
      <div className="min-h-0 flex-1">
        <Checklist
          items={TWEAKS}
          run={run}
          status={status}
          refresh={refresh}
          actions={[
            ["Run Tweaks", "apply"],
            ["Undo Selected", "undo"],
          ]}
        />
      </div>
    </div>
  );
}

function Switches({ run, status, refresh }) {
  const [on, setOn] = useState({});
  return (
    <List>
      {PREFS.map((p) => (
        <Row key={p.id}>
          <Switch
            // real system state wins; local state covers the moment before the re-check finishes
            checked={status[p.id] ?? !!on[p.id]}
            onChange={async (e) => {
              const v = e.target.checked;
              setOn({ ...on, [p.id]: v });
              await run(v ? p.on : p.off, p.name);
              refresh();
            }}
          />
          <RowText title={p.name} />
        </Row>
      ))}
    </List>
  );
}

const MANUAL_SERVICES = [
  ["SysMain", "SysMain / Superfetch"],
  ["DiagTrack", "Connected User Experiences and Telemetry"],
  ["MapsBroker", "Downloaded Maps Manager"],
  ["Fax", "Fax service"],
  ["WerSvc", "Windows Error Reporting"],
  ["XblAuthManager", "Xbox Live Auth Manager"],
  ["XblGameSave", "Xbox Live Game Save"],
  ["XboxNetApiSvc", "Xbox Live Networking Service"],
];

function ServiceStartup({ run }) {
  const [selected, setSelected] = useState(new Set());

  const toggle = (name) => setSelected((current) => {
    const next = new Set(current);
    next.has(name) ? next.delete(name) : next.add(name);
    return next;
  });

  const apply = (startupType, label) => {
    if (!selected.size) return;
    const names = [...selected].map((name) => `'${name}'`).join(",");
    run(
      `$names=@(${names});foreach($name in $names){Set-Service -Name $name -StartupType ${startupType} -ErrorAction SilentlyContinue;Write-Output "$name -> ${startupType}"}`,
      label,
    );
  };

  return (
    <div className="max-w-[780px]">
      <div className="mb-3 rounded-lg border border-warning/30 bg-warning/5 px-3.5 py-2.5 text-[13px] text-muted">
        <b className="text-warning-strong">Administrator rights required.</b> Only change services you understand. Some services may be restored automatically by Windows or required by hardware and applications.
      </div>
      <List>
        {MANUAL_SERVICES.map(([name, label]) => (
          <Row key={name}>
            <Checkbox checked={selected.has(name)} onChange={() => toggle(name)} />
            <RowText title={label} desc={name} />
          </Row>
        ))}
      </List>
      <div className="flex flex-wrap items-center gap-2 border-t border-line pt-3">
        <Btn disabled={!selected.size} onClick={() => apply("Manual", "Set services to Manual")}>Set selected to Manual</Btn>
        <Btn disabled={!selected.size} onClick={() => apply("Automatic", "Restore services to Automatic")}>Restore Automatic</Btn>
        <span className="text-xs text-muted">{selected.size ? `${selected.size} selected` : "Nothing selected"}</span>
      </div>
    </div>
  );
}

export function Config({ run }) {
  const { status, refresh } = useStatus(true); // true = also check Windows features

  return (
    <Scroll>
      <H1>Config</H1>
      <H2>Features</H2>
      <Checklist items={FEATURES} run={run} actions={[["Install Features", "apply"]]} status={status} refresh={refresh} />

      <H2>Customize Preferences</H2>
      <Switches run={run} status={status} refresh={refresh} />

      <H2>Service startup</H2>
      <ServiceStartup run={run} />

      <H2>Fixes</H2>
      <Grid>
        {FIXES.map((f) => (
          <Tile key={f.name} col onClick={() => run(f.run, f.name)}>
            <b>{f.name}</b>
            <small className="text-xs text-muted">{f.desc}</small>
          </Tile>
        ))}
      </Grid>

      <H2>Legacy Windows Panels</H2>
      <Grid>
        {PANELS.map((p) => (
          <Tile key={p.name} onClick={() => run(p.run, p.name)}>
            <b>{p.name}</b>
          </Tile>
        ))}
      </Grid>
    </Scroll>
  );
}

const CREATOR_OPTIONS = [
  ["removeBloat", "Remove inbox bloat apps", "Clipchamp, Teams, Dev Home, Bing apps, Solitaire and similar provisioned apps."],
  ["privacy", "Apply privacy defaults", "Disable telemetry policies, cloud suggestions and consumer experience policies."],
  ["disableBitlocker", "Disable automatic BitLocker", "Prevents automatic device encryption during setup."],
  ["removeOnedrive", "Remove OneDrive setup", "Removes OneDriveSetup.exe from the offline image."],
  ["localAccount", "Enable local account setup", "Adds the OOBE local-account bypass policy to the staged image."],
  ["bypassRequirements", "Bypass Windows 11 requirements", "Adds LabConfig bypass entries for TPM, Secure Boot, RAM, CPU and storage checks."],
];

const WINDOWS_11_ISO_URL = "https://software.download.prss.microsoft.com/dbazure/Windows11_Client_x64_en-us_26300_9457.iso?t=96f7640a-abff-4438-98a1-1f0cc6db5680&P1=1796595360&P2=602&P3=2&P4=WVpLgQ4%2F5zbdE3vlR8E1qAJgp3sP061yVW2%2FNQnuZiT9Z367o%2FDfTHU5yIic3P9DGKvwyLv65l5BteAaafU0Ua7t6%2Bu8JaLXoir7oa1zh4LbLw07hR2fY6XAUGHA5pmbA153Ri%2BILrT1Wy8a3wErQgQyQs9F9Q96qSocOfz75Upd2F1rcBlvUsvlhY83Q%2B2iNVZq5ezkvRT7GTX3bzq5HW86XtCFcY%2FhSfhCybwMB%2F5V7Xt0X5oEHA8LMYF1ULw3bTDQGKKLcBO6n5qRqHYmNG1VkUOBSs4Aoz8PP004t8dEzCToFkyrKCqRFvZKwk8s5cjI2W%2Brbw9iRZQkv40NTg%3D%3D";
const ISO_EDITIONS = ["Home", "Pro", "Enterprise"];

export function IsoDownloads() {
  const [edition, setEdition] = useState(() => localStorage.getItem("openwinpatcher.isoEdition") || "Pro");
  const [running, setRunning] = useState(false);
  const [status, setStatus] = useState("Ready to download");

  const download = async () => {
    setRunning(true);
    localStorage.setItem("openwinpatcher.isoEdition", edition);
    setStatus(`Downloading Windows 11 ${edition} ISO to Desktop…`);
    try {
      const result = await window.api.downloadIso({ url: WINDOWS_11_ISO_URL, edition });
      setStatus(result?.code === 0 ? (result.message || "ISO download completed.") : (result?.out || "ISO download failed."));
    } catch (error) {
      setStatus(error?.message || String(error));
    } finally {
      setRunning(false);
    }
  };

  return (
    <Scroll>
      <H1 aside="Official Microsoft media">ISO Downloads</H1>
      <Note>Download the official Windows 11 x64 English ISO, then open Win11 Creator to debloat and customize it. The edition selection is remembered for the creator.</Note>
      <div className="max-w-[780px] rounded-xl border border-line bg-panel p-5">
        <h2 className="font-display text-xl font-semibold">Windows 11 x64 English</h2>
        <p className="mt-1 text-sm text-muted">Choose the edition to pin during setup.</p>
        <div className="mt-4 flex flex-wrap items-center gap-3">
          <label className="text-sm text-muted" htmlFor="iso-edition">Edition</label>
          <select id="iso-edition" className="h-9 rounded-lg border border-line-2 bg-panel-2 px-3 text-text" value={edition} onChange={(event) => setEdition(event.target.value)} disabled={running}>
            {ISO_EDITIONS.map((item) => <option key={item} value={item}>{item}</option>)}
          </select>
          <Btn variant="primary" disabled={running} onClick={download}>{running ? "Downloading…" : `Download ${edition} ISO`}</Btn>
        </div>
        <p className="mt-4 break-all text-xs text-faint">Source: Microsoft software.download.prss.microsoft.com</p>
        <p className="mt-2 text-sm text-muted">{status}</p>
      </div>
    </Scroll>
  );
}

export function Win11Creator() {
  const [sourceIso, setSourceIso] = useState("");
  const [outputIso, setOutputIso] = useState("");
  const [workDir, setWorkDir] = useState("");
  const [edition, setEdition] = useState(() => localStorage.getItem("openwinpatcher.isoEdition") || "Pro");
  const [status, setStatus] = useState("Ready");
  const [running, setRunning] = useState(false);
  const [progress, setProgress] = useState(0);
  const [progressLine, setProgressLine] = useState("Ready to build");
  const [options, setOptions] = useState({
    removeBloat: true,
    privacy: true,
    disableBitlocker: true,
    removeOnedrive: true,
    localAccount: true,
    bypassRequirements: false,
  });

  useEffect(() => {
    window.api?.creatorDefaults?.().then((defaults) => {
      setWorkDir(defaults?.workDir || "");
      setOutputIso(defaults?.outputIso || "");
    }).catch(() => {});
  }, []);

  useEffect(() => {
    const cleanup = window.api?.onWin11Progress?.((event) => {
      const value = Number(event?.progress);
      if (Number.isFinite(value)) setProgress(Math.max(0, Math.min(100, value)));
      if (event?.line) setProgressLine(event.line);
    });
    return () => cleanup?.();
  }, []);

  const toggle = (id) => setOptions((current) => ({ ...current, [id]: !current[id] }));

  const build = async () => {
    if (!sourceIso || !outputIso || !workDir) {
      setStatus("Source ISO, working folder, and output ISO are required.");
      return;
    }
    setRunning(true);
    setProgress(0);
    setProgressLine("Starting Windows 11 ISO build");
    setStatus("Mounting and servicing Windows image…");
    try {
      const result = await window.api.win11Create({
        sourceIso,
        outputIso,
        workDir,
        edition,
        preset: "winutil",
        ...options,
      });
      setProgress(100);
      setProgressLine("ISO export completed");
      const details = result?.out?.trim();
      setStatus(details ? `${result?.message || "ISO build failed"}: ${details.slice(-500)}` : (result?.message || "ISO created."));
    } catch (error) {
      setStatus(error?.message || String(error));
    } finally {
      setRunning(false);
    }
  };

  const chooseIso = async () => {
    try {
      setSourceIso(await window.api.pickIso());
      setStatus("ISO selected. Ready to modify.");
    } catch (error) {
      if (!String(error?.message || error).toLowerCase().includes("cancel")) {
        setStatus(error?.message || String(error));
      }
    }
  };

  return (
    <Scroll>
      <H1 aside="OWP offline servicing">Win11 Creator</H1>
      <Note>Use an official Windows 11 ISO. The source is copied to a fresh staging directory, serviced offline with DISM, and exported as a new bootable ISO.</Note>
      <div className="mb-4 rounded-xl border border-danger/30 bg-danger/5 px-4 py-3 text-[13px] text-muted">
        <b className="text-danger-strong">Administrator rights required.</b> Keep at least 25 GB free for the source, staging files, mounted image, and output ISO. This is for clean installs, not in-place upgrades.
      </div>
      <H2>1. Select ISO</H2>
      <div className="max-w-[780px] rounded-xl border border-line bg-panel p-4">
        <div className="flex flex-wrap items-center gap-3">
          <Btn onClick={chooseIso}>Browse for official Windows 11 ISO</Btn>
          <span className="min-w-0 flex-1 truncate text-sm text-muted">{sourceIso || "No ISO selected"}</span>
        </div>
        <div className="mt-3 grid gap-1 text-xs text-muted">
          <span>Working directory: {workDir || "Detecting Desktop…"}</span>
          <span>Output ISO: {outputIso || "Detecting Desktop…"}</span>
        </div>
      </div>
      <div className="mt-3 max-w-[780px] rounded-xl border border-line bg-panel p-4">
        <label className="flex items-center gap-3 text-sm text-muted" htmlFor="creator-edition">
          Setup edition
          <select id="creator-edition" className="h-9 rounded-lg border border-line-2 bg-panel-2 px-3 text-text" value={edition} onChange={(event) => { setEdition(event.target.value); localStorage.setItem("openwinpatcher.isoEdition", event.target.value); }} disabled={running}>
            {ISO_EDITIONS.map((item) => <option key={item} value={item}>{item}</option>)}
          </select>
        </label>
      </div>
      <H2>2. Offline tweaks</H2>
      <div className="grid max-w-[780px] gap-2">
        {CREATOR_OPTIONS.map(([id, title, description]) => (
          <Row key={id}>
            <Checkbox checked={options[id]} onChange={() => toggle(id)} />
            <RowText title={title} desc={description} />
          </Row>
        ))}
      </div>
      <div className="mt-5 max-w-[780px] rounded-xl border border-line bg-panel p-4" aria-live="polite">
        <div className="mb-2 flex items-center justify-between gap-3 text-sm">
          <span className="truncate text-muted">{progressLine}</span>
          <span className="font-semibold tabular-nums text-text">{progress}%</span>
        </div>
        <div className="h-2 overflow-hidden rounded-full bg-panel-3" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow={progress}>
          <div className="h-full rounded-full bg-accent-strong transition-[width] duration-300" style={{ width: `${progress}%` }} />
        </div>
        <div className="mt-2 text-xs text-faint">PowerShell output is streamed while the ISO is being created.</div>
      </div>
      <div className="mt-5 flex items-center gap-3">
        <Btn variant="primary" disabled={running} onClick={build}>{running ? "Building ISO…" : "Run modification and export ISO"}</Btn>
        <span className="text-sm text-muted">{status}</span>
      </div>
    </Scroll>
  );
}

export function Updates({ run }) {
  return (
    <>
      <H1>Updates</H1>
      <Toolbar>
        <Btn onClick={() => run("Start-Process ms-settings:windowsupdate", "Open Windows Update")}>
          Open Windows Update
        </Btn>
      </Toolbar>
      <Grid wide>
        {UPDATES.map((u) => (
          <Tile key={u.name} col bad={u.danger} onClick={() => run(u.run, u.name)}>
            <b>{u.name}</b>
            <small className="text-xs text-muted">{u.desc}</small>
          </Tile>
        ))}
      </Grid>
    </>
  );
}
