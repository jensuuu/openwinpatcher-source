#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::{Deserialize, Serialize};
use std::{path::Path, process::Command};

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
    preset: String,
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
    let Some(program) = resolve_program(program) else { return false };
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

#[tauri::command]
fn run_powershell(script: String) -> ResultPayload {
    powershell(&script)
}

#[tauri::command]
fn package_manager_status() -> serde_json::Value {
    let winget = resolve_program("winget.exe").is_some_and(|path| hidden_command(&path).arg("--version").output().map(|output| output.status.success()).unwrap_or(false));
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
            let winget_match = winget.as_ref().and_then(|path| {
                let output = hidden_command(path)
                    .args(["list", "--id", &app.id, "--exact", "--accept-source-agreements", "--disable-interactivity"])
                    .output()
                    .ok()?;
                let text = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr)).to_lowercase();
                Some(output.status.success() && text.contains(&app.id.to_lowercase()) && !text.contains("no installed package found"))
            }).unwrap_or(false);
            let choco_match = !winget_match && choco.as_ref().and_then(|path| {
                let package = app.choco.as_deref()?;
                let output = hidden_command(path).args(["list", "--local-only", "--exact", package, "-r"]).output().ok()?;
                Some(output.status.success() && !String::from_utf8_lossy(&output.stdout).trim().is_empty())
            }).unwrap_or(false);
            if winget_match || choco_match { Some(app.id) } else { None }
        })
        .collect()
}

#[tauri::command]
fn system_info(app: tauri::AppHandle) -> serde_json::Value {
    serde_json::json!({ "app": app.package_info().version.to_string(), "backend": "Tauri 2 / Rust", "os": std::env::consts::OS })
}

#[tauri::command]
fn get_status(_features: Option<bool>) -> serde_json::Value {
    serde_json::json!({})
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
fn win11_create(req: CreatorRequest) -> ResultPayload {
    let source = req.source_iso.replace('"', "");
    let output = req.output_iso.replace('"', "");
    let work = req.work_dir.replace('"', "");
    let preset = match req.preset.as_str() {
        "minimal" => "minimal",
        "clean" => "clean",
        _ => "balanced",
    };
    let script = format!(
        r#"
$ErrorActionPreference = 'Stop'
$iso = Mount-DiskImage -ImagePath '{source}' -PassThru
$drive = ($iso | Get-Volume).DriveLetter + ':'
$mount = '{work}\\mount'; $staging = '{work}\\staging'
Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $mount,$staging
New-Item -ItemType Directory -Force -Path $mount,$staging | Out-Null
Copy-Item "$drive\\*" $staging -Recurse -Force
$wim = "$staging\\sources\\install.wim"
$index = (Get-WindowsImage -ImagePath $wim | Select-Object -First 1).ImageIndex
Mount-WindowsImage -ImagePath $wim -Index $index -Path $mount
$remove = @('Microsoft.BingNews','Microsoft.BingWeather','Microsoft.GamingApp','Microsoft.GetHelp','Microsoft.Getstarted','Microsoft.MicrosoftOfficeHub','Microsoft.MicrosoftSolitaireCollection','Microsoft.People','Microsoft.Todos','Microsoft.WindowsFeedbackHub','Microsoft.Xbox.TCUI','Microsoft.XboxGamingOverlay','Microsoft.XboxIdentityProvider','Microsoft.XboxSpeechToTextOverlay','Microsoft.ZuneMusic','Microsoft.ZuneVideo')
if ('{preset}' -eq 'minimal') {{ $remove = $remove[0..7] }}
foreach ($name in $remove) {{ Get-AppxProvisionedPackage -Path $mount | Where-Object DisplayName -eq $name | Remove-AppxProvisionedPackage -Path $mount -ErrorAction SilentlyContinue | Out-Null }}
if ('{preset}' -eq 'clean') {{ dism /Image:$mount /Disable-Feature /FeatureName:Internet-Explorer-Optional-amd64 /NoRestart | Out-Null }}
Dismount-WindowsImage -Path $mount -Save
Dismount-DiskImage -ImagePath '{source}'
if (-not (Get-Command oscdimg.exe -ErrorAction SilentlyContinue)) {{ throw 'oscdimg.exe was not found. Install the Windows ADK Deployment Tools.' }}
oscdimg.exe -m -o -u2 -udfver102 "$staging\\" '{output}'
"#
    );
    let mut result = powershell(&script);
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
            win11_create
        ])
        .run(tauri::generate_context!())
        .expect("error while running OpenWinPatcher");
}
