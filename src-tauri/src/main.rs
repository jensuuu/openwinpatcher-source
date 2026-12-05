#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::{Deserialize, Serialize};
use std::{io::{BufRead, BufReader, Read}, path::Path, process::{Command, Stdio}};
use tauri::{AppHandle, Emitter};

fn hidden_command(program: &str) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
}

#[derive(Debug, Serialize)]
struct ResultPayload {
    code: i32,
    out: String,
    message: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreatorRequest {
    source_iso: String,
    output_iso: String,
    work_dir: String,
    #[serde(default = "default_edition")]
    edition: String,
    #[serde(default)]
    remove_bloat: bool,
    #[serde(default)]
    privacy: bool,
    #[serde(default)]
    disable_bitlocker: bool,
    #[serde(default)]
    remove_onedrive: bool,
    #[serde(default)]
    local_account: bool,
    #[serde(default)]
    bypass_requirements: bool,
}

fn default_edition() -> String { "Pro".into() }

#[derive(Debug, Deserialize)]
struct DownloadRequest {
    url: String,
    edition: String,
}

#[derive(Debug, Deserialize)]
struct AppRef {
    id: String,
    choco: Option<String>,
}

fn resolve_program(program: &str) -> Option<String> {
    if Path::new(program).exists() {
        return Some(program.to_string());
    }
    if let Ok(output) = hidden_command("where.exe").arg(program).output() {
        if output.status.success() {
            if let Some(path) = String::from_utf8_lossy(&output.stdout).lines().next() {
                if !path.trim().is_empty() {
                    return Some(path.trim().to_string());
                }
            }
        }
    }
    if program.eq_ignore_ascii_case("winget.exe") || program.eq_ignore_ascii_case("winget") {
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            let path = Path::new(&local_app_data).join("Microsoft\\WindowsApps\\winget.exe");
            if path.exists() {
                return Some(path.to_string_lossy().into_owned());
            }
        }
    }
    None
}

fn run_program(program: &str, args: &[&str]) -> bool {
    let Some(program) = resolve_program(program) else {
        return false;
    };
    hidden_command(&program)
        .args(args)
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn powershell(script: &str) -> ResultPayload {
    let output = hidden_command("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .output();
    match output {
        Ok(o) => ResultPayload {
            code: o.status.code().unwrap_or(1),
            out: format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            ),
            message: "PowerShell completed".into(),
        },
        Err(e) => ResultPayload {
            code: 1,
            out: e.to_string(),
            message: "Could not start PowerShell".into(),
        },
    }
}

fn powershell_stream(script: &str, app: &AppHandle) -> ResultPayload {
    let child = hidden_command("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &format!("& {{ {} }} 2>&1", script)])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let Ok(mut child) = child else {
        return ResultPayload { code: 1, out: "Could not start PowerShell".into(), message: "Could not start PowerShell".into() };
    };
    let mut output = String::new();
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().flatten() {
            let progress = line.split_whitespace().find_map(|token| {
                token.trim_end_matches('%').parse::<u8>().ok().filter(|value| *value <= 100)
            });
            let _ = app.emit("win11-progress", serde_json::json!({ "line": line, "progress": progress }));
            output.push_str(&line);
            output.push('\n');
        }
    }
    if let Some(mut stderr) = child.stderr.take() {
        let mut errors = String::new();
        let _ = stderr.read_to_string(&mut errors);
        output.push_str(&errors);
    }
    let code = child.wait().ok().and_then(|status| status.code()).unwrap_or(1);
    ResultPayload { code, out: output, message: "PowerShell completed".into() }
}

#[tauri::command]
fn run_powershell(script: String) -> ResultPayload {
    powershell(&script)
}

#[tauri::command]
fn package_manager_status() -> serde_json::Value {
    let winget = resolve_program("winget.exe").is_some_and(|path| {
        hidden_command(&path)
            .arg("--version")
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false)
    });
    serde_json::json!({ "winget": winget, "choco": Path::new("C:\\ProgramData\\chocolatey\\bin\\choco.exe").exists() })
}

#[tauri::command]
fn chocolatey_check() -> bool {
    Path::new("C:\\ProgramData\\chocolatey\\bin\\choco.exe").exists()
}

#[tauri::command]
fn install_apps(list: Vec<AppRef>, manager: String) -> Vec<serde_json::Value> {
    let choco = "C:\\ProgramData\\chocolatey\\bin\\choco.exe";
    list.into_iter()
        .map(|app| {
            let mut ok = false;
            if manager != "choco" {
                ok = run_program(
                    "winget.exe",
                    &[
                        "install",
                        "-e",
                        "--id",
                        &app.id,
                        "--silent",
                        "--accept-package-agreements",
                        "--accept-source-agreements",
                        "--disable-interactivity",
                    ],
                );
            }
            if !ok && manager != "winget" {
                if let Some(package) = app.choco.as_deref() {
                    ok = run_program(choco, &["install", package, "-y", "--no-progress"]);
                }
            }
            serde_json::json!({ "id": app.id, "ok": ok })
        })
        .collect()
}

#[tauri::command]
fn upgrade_all(manager: String) -> bool {
    let winget_ok = manager == "choco"
        || run_program(
            "winget.exe",
            &[
                "upgrade",
                "--all",
                "--silent",
                "--accept-package-agreements",
                "--accept-source-agreements",
                "--disable-interactivity",
            ],
        );
    let choco_ok = manager == "winget"
        || run_program(
            "C:\\ProgramData\\chocolatey\\bin\\choco.exe",
            &["upgrade", "all", "-y", "--no-progress"],
        );
    winget_ok && choco_ok
}

#[tauri::command]
fn installed_apps(apps: Vec<AppRef>) -> Vec<String> {
    let winget = resolve_program("winget.exe");
    let choco = resolve_program("C:\\ProgramData\\chocolatey\\bin\\choco.exe");
    apps.into_iter()
        .filter_map(|app| {
            let winget_match = winget
                .as_ref()
                .and_then(|path| {
                    let output = hidden_command(path)
                        .args([
                            "list",
                            "--id",
                            &app.id,
                            "--exact",
                            "--accept-source-agreements",
                            "--disable-interactivity",
                        ])
                        .output()
                        .ok()?;
                    let text = format!(
                        "{}{}",
                        String::from_utf8_lossy(&output.stdout),
                        String::from_utf8_lossy(&output.stderr)
                    )
                    .to_lowercase();
                    Some(
                        output.status.success()
                            && text.contains(&app.id.to_lowercase())
                            && !text.contains("no installed package found"),
                    )
                })
                .unwrap_or(false);
            let choco_match = !winget_match
                && choco
                    .as_ref()
                    .and_then(|path| {
                        let package = app.choco.as_deref()?;
                        let output = hidden_command(path)
                            .args(["list", "--local-only", "--exact", package, "-r"])
                            .output()
                            .ok()?;
                        Some(
                            output.status.success()
                                && !String::from_utf8_lossy(&output.stdout).trim().is_empty(),
                        )
                    })
                    .unwrap_or(false);
            if winget_match || choco_match {
                Some(app.id)
            } else {
                None
            }
        })
        .collect()
}

#[tauri::command]
fn system_info(app: tauri::AppHandle) -> serde_json::Value {
    serde_json::json!({ "app": app.package_info().version.to_string(), "backend": "Tauri 2 / Rust", "os": std::env::consts::OS })
}

#[tauri::command]
fn get_status(_features: Option<bool>) -> serde_json::Value {
    let script = r#"
function eq($path,$name,$value) { try { return ((Get-ItemPropertyValue -Path $path -Name $name -ErrorAction Stop) -eq $value) } catch { return $false } }
$o=[ordered]@{}
$p=Get-MpPreference -ErrorAction SilentlyContinue
$o['defenderDevDrive']=([string]$p.PerformanceModeStatus -match 'Enabled|1')
$o['defenderCloud']=([int]$p.MAPSReporting -eq 2)
$o['defenderSamples']=([int]$p.SubmitSamplesConsent -eq 1 -or [int]$p.SubmitSamplesConsent -eq 3)
$o['dark']=((eq 'HKCU:/Software/Microsoft/Windows/CurrentVersion/Themes/Personalize' 'AppsUseLightTheme' 0) -and (eq 'HKCU:/Software/Microsoft/Windows/CurrentVersion/Themes/Personalize' 'SystemUsesLightTheme' 0))
$o['ext']=eq 'HKCU:/Software/Microsoft/Windows/CurrentVersion/Explorer/Advanced' 'HideFileExt' 0
$o['hidden']=eq 'HKCU:/Software/Microsoft/Windows/CurrentVersion/Explorer/Advanced' 'Hidden' 1
$o['classic']=Test-Path 'HKCU:/Software/Classes/CLSID/{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}/InprocServer32'
$o['search']=eq 'HKCU:/Software/Microsoft/Windows/CurrentVersion/Search' 'SearchboxTaskbarMode' 0
$o['taskview']=eq 'HKCU:/Software/Microsoft/Windows/CurrentVersion/Explorer/Advanced' 'ShowTaskViewButton' 0
$o['widgetbtn']=eq 'HKCU:/Software/Microsoft/Windows/CurrentVersion/Explorer/Advanced' 'TaskbarDa' 0
$o['left']=eq 'HKCU:/Software/Microsoft/Windows/CurrentVersion/Explorer/Advanced' 'TaskbarAl' 0
$o['thispc']=eq 'HKCU:/Software/Microsoft/Windows/CurrentVersion/Explorer/Advanced' 'LaunchTo' 1
$o['mouseaccel']=eq 'HKCU:/Control Panel/Mouse' 'MouseSpeed' '0'
$o['sticky']=eq 'HKCU:/Control Panel/Accessibility/StickyKeys' 'Flags' '506'
$o['numlock']=eq 'Registry::HKEY_USERS/.DEFAULT/Control Panel/Keyboard' 'InitialKeyboardIndicators' '2'
$o['telemetry']=eq 'HKLM:/SOFTWARE/Policies/Microsoft/Windows/DataCollection' 'AllowTelemetry' 0
$o['consumer']=eq 'HKLM:/SOFTWARE/Policies/Microsoft/Windows/CloudContent' 'DisableWindowsConsumerFeatures' 1
$o['widgets']=eq 'HKLM:/SOFTWARE/Policies/Microsoft/Dsh' 'AllowNewsAndInterests' 0
$o['chat']=eq 'HKLM:/SOFTWARE/Policies/Microsoft/Windows/Windows Chat' 'ChatIcon' 3
$o['copilot']=((eq 'HKLM:/SOFTWARE/Policies/Microsoft/Windows/WindowsCopilot' 'TurnOffWindowsCopilot' 1) -or (eq 'HKCU:/Software/Policies/Microsoft/Windows/WindowsCopilot' 'TurnOffWindowsCopilot' 1))
$o['gamedvr']=((eq 'HKCU:/System/GameConfigStore' 'GameDVR_Enabled' 0) -and (eq 'HKCU:/Software/Microsoft/Windows/CurrentVersion/GameDVR' 'AppCaptureEnabled' 0))
$o['hibernate']=(-not (Test-Path "$env:SystemDrive\hiberfil.sys"))
$o['noreboot']=eq 'HKLM:/SOFTWARE/Policies/Microsoft/Windows/WindowsUpdate/AU' 'NoAutoRebootWithLoggedOnUsers' 1
$o['nodrivers']=eq 'HKLM:/SOFTWARE/Policies/Microsoft/Windows/WindowsUpdate' 'ExcludeWUDriversInQualityUpdate' 1
foreach($f in @('NetFx3','Microsoft-Hyper-V-All','Microsoft-Windows-Subsystem-Linux','VirtualMachinePlatform','Containers-DisposableClientVM','TelnetClient','ServicesForNFS-ClientOnly')) { try { $o[$f]=((Get-WindowsOptionalFeature -Online -FeatureName $f -ErrorAction Stop).State -eq 'Enabled') } catch { $o[$f]=$false } }
[pscustomobject]$o|ConvertTo-Json -Compress
"#;
    let output = powershell(script);
    let json_line = output.out.lines().rev().find(|line| line.trim_start().starts_with('{')).unwrap_or("");
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(json_line) {
        value
    } else {
        serde_json::json!({})
    }
}

#[tauri::command]
fn window_minimize(window: tauri::Window) -> Result<(), String> {
    window.minimize().map_err(|e| e.to_string())
}

#[tauri::command]
fn window_toggle_maximize(window: tauri::Window) -> Result<(), String> {
    if window.is_maximized().unwrap_or(false) {
        window.unmaximize()
    } else {
        window.maximize()
    }
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn window_close(window: tauri::Window) -> Result<(), String> {
    window.close().map_err(|e| e.to_string())
}

#[tauri::command]
fn creator_defaults() -> serde_json::Value {
    let desktop = std::env::var("USERPROFILE")
        .map(|profile| Path::new(&profile).join("Desktop"))
        .unwrap_or_else(|_| Path::new(".").to_path_buf());
    let work = desktop.join("OpenWinPatcher\\Win11ISO_Work");
    let output = desktop.join("Win11_Modified.iso");
    serde_json::json!({
        "workDir": work.to_string_lossy(),
        "outputIso": output.to_string_lossy()
    })
}

#[tauri::command]
fn pick_iso() -> Result<String, String> {
    let script = r#"Add-Type -AssemblyName System.Windows.Forms; $dialog = New-Object System.Windows.Forms.OpenFileDialog; $dialog.Filter = 'Windows 11 ISO (*.iso)|*.iso|All files (*.*)|*.*'; $dialog.Title = 'Select an official Windows 11 ISO'; if ($dialog.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { Write-Output $dialog.FileName }"#;
    let output = hidden_command("powershell.exe")
        .args([
            "-NoProfile",
            "-STA",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .output()
        .map_err(|error| error.to_string())?;
    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if path.is_empty() {
        Err("ISO selection was cancelled.".into())
    } else {
        Ok(path)
    }
}

#[tauri::command]
fn download_iso(app: AppHandle, request: DownloadRequest) -> ResultPayload {
    let edition = match request.edition.as_str() {
        "Home" | "Pro" | "Enterprise" => request.edition,
        _ => return ResultPayload { code: 1, out: "Edition must be Home, Pro, or Enterprise.".into(), message: "Invalid edition".into() },
    };
    if !request.url.starts_with("https://software.download.prss.microsoft.com/") {
        return ResultPayload { code: 1, out: "Only the official Microsoft download host is allowed.".into(), message: "Invalid download source".into() };
    }
    let profile = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into());
    let destination = Path::new(&profile).join(format!("Desktop\\Windows11_{}_en-us.iso", edition));
    let url = request.url.replace('\'', "''");
    let output = destination.to_string_lossy().replace('\'', "''");
    let script = format!("$ErrorActionPreference='Stop';Write-Output 'Downloading official Windows 11 ISO...';Invoke-WebRequest -Uri '{}' -OutFile '{}' -UseBasicParsing;Write-Output 'Download completed.'", url, output);
    let mut result = powershell_stream(&script, &app);
    if result.code == 0 { result.message = format!("Windows 11 {} ISO downloaded to {}", edition, destination.display()); }
    result
}

#[tauri::command]
fn win11_create(app: AppHandle, req: CreatorRequest) -> ResultPayload {
    let source = req.source_iso.replace('"', "");
    let output = req.output_iso.replace('"', "");
    let work = req.work_dir.replace('"', "");
    let edition_id = match req.edition.as_str() {
        "Home" => "Core",
        "Enterprise" => "Enterprise",
        _ => "Professional",
    };
    let remove_bloat = if req.remove_bloat { "$true" } else { "$false" };
    let privacy = if req.privacy { "$true" } else { "$false" };
    let disable_bitlocker = if req.disable_bitlocker {
        "$true"
    } else {
        "$false"
    };
    let remove_onedrive = if req.remove_onedrive {
        "$true"
    } else {
        "$false"
    };
    let local_account = if req.local_account { "$true" } else { "$false" };
    let bypass_requirements = if req.bypass_requirements {
        "$true"
    } else {
        "$false"
    };
    let script = format!(
        r#"
$ErrorActionPreference = 'Stop'
Write-Output 'Windows 11 ISO modification started.'
$sourcePath = (Resolve-Path -LiteralPath '{source}').Path
if (-not (Test-Path -LiteralPath $sourcePath -PathType Leaf)) {{ throw "ISO not found: $sourcePath" }}
Write-Output "Source ISO: $sourcePath"
$iso = Mount-DiskImage -ImagePath $sourcePath -StorageType ISO -PassThru
$sourceRoot = $null
for ($attempt = 0; $attempt -lt 40 -and -not $sourceRoot; $attempt++) {{
  Start-Sleep -Milliseconds 500
  $candidates = @()
  $candidates += @(Get-CimInstance Win32_LogicalDisk -Filter "DriveType=5" -ErrorAction SilentlyContinue | ForEach-Object DeviceID)
  $candidates += @(Get-CimInstance Win32_Volume -Filter "DriveType=5" -ErrorAction SilentlyContinue | ForEach-Object Name)
  $candidates += @(Get-Volume -ErrorAction SilentlyContinue | Where-Object DriveType -eq 'CD-ROM' | ForEach-Object {{ if ($_.DriveLetter) {{ "$($_.DriveLetter):\\" }} elseif ($_.Path) {{ $_.Path }} }})
  foreach ($candidate in ($candidates | Where-Object {{ $_ }} | Select-Object -Unique)) {{
    if ((Test-Path -LiteralPath (Join-Path $candidate 'sources\install.wim')) -or (Test-Path -LiteralPath (Join-Path $candidate 'sources\install.esd'))) {{
      $sourceRoot = $candidate
      break
    }}
  }}
}}
if (-not $sourceRoot) {{ throw 'Windows mounted the ISO but no accessible Windows installation volume was found. Check that the ISO is valid and that the Windows Virtual Disk service is running.' }}
Write-Output "Mounted ISO source at $sourceRoot"
$mount = '{work}\\mount'; $staging = '{work}\\staging'
Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $mount,$staging
New-Item -ItemType Directory -Force -Path $mount,$staging | Out-Null
robocopy.exe "$sourceRoot" "$staging" /E /COPY:DT /R:2 /W:1 /NFL /NDL /NJH /NJS | Out-Null
if ($LASTEXITCODE -gt 7) {{ throw "Could not copy the mounted ISO contents. robocopy exit code: $LASTEXITCODE" }}
attrib.exe -R "$staging\*" /S /D | Out-Null
$editionId = '{edition_id}'
@"
[EditionID]
$editionId
[Channel]
Retail
[VL]
0
"@ | Set-Content "$staging\sources\ei.cfg" -Encoding ASCII -Force
Write-Output "Pinned setup edition: $editionId"
$image = "$staging\\sources\\install.wim"
if (-not (Test-Path $image)) {{ $image = "$staging\\sources\\install.esd" }}
if (-not (Test-Path $image)) {{ throw 'Neither sources\\install.wim nor sources\\install.esd was found in the selected ISO.' }}
$wim = "$staging\\sources\\install.wim"
if ($image -like '*.esd') {{
  Write-Output 'Converting install.esd to a writable install.wim.'
  Export-WindowsImage -SourceImagePath $image -SourceIndex 1 -DestinationImagePath $wim -CheckIntegrity | Out-Null
}}
if ((Get-Item -LiteralPath $wim).IsReadOnly) {{ Set-ItemProperty -LiteralPath $wim -Name IsReadOnly -Value $false }}
$setup = Join-Path $staging 'sources\\$OEM$\\$$\\Setup\\Scripts'
New-Item -ItemType Directory -Force -Path $setup | Out-Null
$postInstall = @'
$ErrorActionPreference = 'Continue'
$packages = @('Clipchamp.Clipchamp','Microsoft.BingNews','Microsoft.BingSearch','Microsoft.BingWeather','Microsoft.GetHelp','Microsoft.MicrosoftOfficeHub','Microsoft.MicrosoftSolitaireCollection','Microsoft.MicrosoftStickyNotes','Microsoft.OutlookForWindows','Microsoft.PowerAutomateDesktop','Microsoft.Todos','Microsoft.Windows.DevHome','Microsoft.WindowsFeedbackHub','Microsoft.WindowsSoundRecorder','Microsoft.ZuneMusic','MicrosoftCorporationII.QuickAssist','MSTeams')
if ({remove_bloat}) {{ foreach ($package in $packages) {{ Get-AppxProvisionedPackage -Online | Where-Object DisplayName -like "*$package*" | ForEach-Object {{ Remove-AppxProvisionedPackage -Online -PackageName $_.PackageName -ErrorAction SilentlyContinue | Out-Null }} }} }}
if ({privacy}) {{ New-Item 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\DataCollection' -Force | Out-Null; New-ItemProperty 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\DataCollection' -Name AllowTelemetry -PropertyType DWord -Value 0 -Force | Out-Null; New-Item 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\CloudContent' -Force | Out-Null; New-ItemProperty 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\CloudContent' -Name DisableWindowsConsumerFeatures -PropertyType DWord -Value 1 -Force | Out-Null }}
if ({disable_bitlocker}) {{ New-Item 'HKLM:\SOFTWARE\Policies\Microsoft\FVE' -Force | Out-Null; New-ItemProperty 'HKLM:\SOFTWARE\Policies\Microsoft\FVE' -Name EnableBDEWithNoTPM -PropertyType DWord -Value 0 -Force | Out-Null }}
if ({remove_onedrive}) {{ Start-Process "$env:SystemRoot\System32\OneDriveSetup.exe" '/uninstall' -Wait -WindowStyle Hidden -ErrorAction SilentlyContinue; Remove-Item "$env:SystemRoot\System32\OneDriveSetup.exe","$env:SystemRoot\SysWOW64\OneDriveSetup.exe" -Force -ErrorAction SilentlyContinue }}
'@
Set-Content (Join-Path $setup 'WinUtil-PostInstall.ps1') $postInstall -Encoding UTF8
Write-Output 'OWP post-install customization script staged.'
if ({bypass_requirements}) {{
  Write-Output 'Adding Windows 11 setup requirement bypass script.'
}}
$setupLines = @('@echo off')
if ({bypass_requirements}) {{ $setupLines += 'reg add HKLM\\SYSTEM\\Setup\\LabConfig /v BypassTPMCheck /t REG_DWORD /d 1 /f','reg add HKLM\\SYSTEM\\Setup\\LabConfig /v BypassSecureBootCheck /t REG_DWORD /d 1 /f','reg add HKLM\\SYSTEM\\Setup\\LabConfig /v BypassCPUCheck /t REG_DWORD /d 1 /f','reg add HKLM\\SYSTEM\\Setup\\LabConfig /v BypassRAMCheck /t REG_DWORD /d 1 /f','reg add HKLM\\SYSTEM\\Setup\\LabConfig /v BypassStorageCheck /t REG_DWORD /d 1 /f' }}
$setupLines += 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%WINDIR%\\Setup\\Scripts\\WinUtil-PostInstall.ps1"'
Set-Content (Join-Path $setup 'SetupComplete.cmd') $setupLines -Encoding ASCII
if ({local_account}) {{
  Write-Output 'Adding local-account OOBE defaults.'
  @'
<?xml version="1.0" encoding="utf-8"?>
<unattend xmlns="urn:schemas-microsoft-com:unattend"><settings pass="oobeSystem"><component name="Microsoft-Windows-Shell-Setup" processorArchitecture="amd64" language="neutral" versionScope="nonSxS"><OOBE><HideOnlineAccountScreens>true</HideOnlineAccountScreens><HideWirelessSetupInOOBE>true</HideWirelessSetupInOOBE></OOBE></component></settings></unattend>
'@ | Set-Content (Join-Path $staging 'autounattend.xml') -Encoding UTF8
}}
Dismount-DiskImage -ImagePath $sourcePath
$oscdimgPath = $null
$command = Get-Command oscdimg.exe -ErrorAction SilentlyContinue
if ($command) {{ $oscdimgPath = $command.Source }}
$oscdimgCandidates = @(
  "$env:ProgramFiles(x86)\\Windows Kits\\10\\Assessment and Deployment Kit\\Deployment Tools\\amd64\\Oscdimg\\oscdimg.exe",
  "$env:ProgramFiles(x86)\\Windows Kits\\10\\Assessment and Deployment Kit\\Deployment Tools\\x86\\Oscdimg\\oscdimg.exe",
  "$env:ProgramFiles\\Windows Kits\\10\\Assessment and Deployment Kit\\Deployment Tools\\amd64\\Oscdimg\\oscdimg.exe",
  "$env:ProgramFiles\\Windows Kits\\10\\Assessment and Deployment Kit\\Deployment Tools\\x86\\Oscdimg\\oscdimg.exe"
)
if (-not $oscdimgPath) {{ $oscdimgPath = $oscdimgCandidates | Where-Object {{ Test-Path -LiteralPath $_ }} | Select-Object -First 1 }}
if (-not $oscdimgPath) {{
  $winget = Get-Command winget.exe -ErrorAction SilentlyContinue
  if ($winget) {{
    Write-Output 'oscdimg.exe not found; installing Microsoft.OSCDIMG through WinGet.'
    & $winget.Source install --exact --id Microsoft.OSCDIMG --silent --accept-source-agreements --accept-package-agreements | ForEach-Object {{ Write-Output $_ }}
    $command = Get-Command oscdimg.exe -ErrorAction SilentlyContinue
    if ($command) {{ $oscdimgPath = $command.Source }}
    if (-not $oscdimgPath) {{ $oscdimgPath = $oscdimgCandidates | Where-Object {{ Test-Path -LiteralPath $_ }} | Select-Object -First 1 }}
  }}
}}
if (-not $oscdimgPath) {{ throw 'oscdimg.exe is required to export a bootable ISO. Install the Windows ADK Deployment Tools or Microsoft.OSCDIMG with WinGet, then retry.' }}
Write-Output "Using oscdimg: $oscdimgPath"
$outputPath = [IO.Path]::GetFullPath('{output}')
$outputParent = Split-Path -Parent $outputPath
if ($outputParent) {{ New-Item -ItemType Directory -Force -Path $outputParent | Out-Null }}
& $oscdimgPath -m -o -u2 -udfver102 "$staging\\" $outputPath
if ($LASTEXITCODE -ne 0) {{ throw "oscdimg failed with exit code $LASTEXITCODE." }}
Write-Output 'OWP ISO export completed.'
"#
    );
    let mut result = powershell_stream(&script, &app);
    result.message = if result.code == 0 {
        "Debloated Windows 11 ISO created".into()
    } else {
        "ISO build failed; see output".into()
    };
    result
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            run_powershell,
            package_manager_status,
            chocolatey_check,
            install_apps,
            upgrade_all,
            installed_apps,
            system_info,
            get_status,
            window_minimize,
            window_toggle_maximize,
            window_close,
            creator_defaults,
            pick_iso,
            download_iso,
            win11_create
        ])
        .run(tauri::generate_context!())
        .expect("error while running OpenWinPatcher");
}
