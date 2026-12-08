//! Windows: geplande taak, stroom/klep, pc wakker houden, meldingen.
use crate::util::*;
use base64::Engine as _;
use serde_json::Value;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, HWND};
use windows_sys::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED};
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, TerminateProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, MessageBoxW, SetForegroundWindow, ShowWindow, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, SW_RESTORE, SW_SHOW, SW_SHOWNORMAL};

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DETACHED_PROCESS: u32 = 0x0000_0008;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

pub fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }

// ───────────────────────── PowerShell ─────────────────────────
pub fn ps_quote(s: &str) -> String { format!("'{}'", s.replace('\'', "''")) }
fn ps_command(script: &str) -> Command {
    let full = format!("$ProgressPreference='SilentlyContinue'; [Console]::OutputEncoding=[Text.Encoding]::UTF8; {script}");
    let utf16: Vec<u8> = full.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let enc = base64::engine::general_purpose::STANDARD.encode(utf16);
    let mut c = Command::new("powershell.exe");
    c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-OutputFormat", "Text", "-EncodedCommand", &enc])
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    c
}
/// Voert een PowerShell-script onzichtbaar uit en geeft wat het schreef (leeg bij een fout of te lang wachten).
pub fn ps(script: &str, timeout: Duration) -> String {
    let mut child = match ps_command(script).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
        Ok(c) => c,
        Err(_) => return String::new(),
    };
    let mut out = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut s = Vec::new();
        if let Some(o) = out.as_mut() { let _ = o.read_to_end(&mut s); }
        String::from_utf8_lossy(&s).trim().trim_start_matches('\u{feff}').to_string()
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() > timeout => { let _ = child.kill(); let _ = child.wait(); break; }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(_) => break,
        }
    }
    reader.join().unwrap_or_default()
}

// ───────────────────────── geplande taak ─────────────────────────
pub fn self_exe() -> PathBuf { std::env::current_exe().unwrap_or_else(|_| PathBuf::from("Blokmap Reserveren.exe")) }
/// Plant de automatische start. Naast de hoofdstart (10 min vooraf) komen er reservestarts: mist Windows de
/// eerste of loopt de app vast, dan haalt een latere de wachtzaal nog. Draait de app al, dan doet zo'n start niets.
const START_OFFSETS_MIN: [i64; 5] = [-10, -5, -2, 3, 8];
pub fn schedule_task(rf_ms: i64) -> Res<String> {
    let times: Vec<i64> = START_OFFSETS_MIN.iter().map(|m| rf_ms + m * 60_000).filter(|t| *t > now_ms() + 45_000).collect();
    if times.is_empty() { return other("Plannen mislukt: het openingsuur is al te dichtbij."); }
    let exe = self_exe();
    let dir = exe.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    let triggers = times.iter().map(|t| format!("(New-ScheduledTaskTrigger -Once -At ([datetime]{}))", ps_quote(&fmt_local(*t)))).collect::<Vec<_>>().join(", ");
    let script = format!(
        "try {{ $ErrorActionPreference='Stop'\n\
$a = New-ScheduledTaskAction -Execute {exe} -Argument '--auto' -WorkingDirectory {dir}\n\
$t = @({triggers})\n\
$s = New-ScheduledTaskSettingsSet -WakeToRun -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable -MultipleInstances IgnoreNew -Priority 4 -ExecutionTimeLimit (New-TimeSpan -Hours 3)\n\
Register-ScheduledTask -TaskName {task} -Action $a -Trigger $t -Settings $s -Description 'Blokmap Reserveren (eenmalig)' -Force | Out-Null\n\
foreach ($n in @('BlokmapReserve','BlokmapReserveMaandag')) {{ Unregister-ScheduledTask -TaskName $n -Confirm:$false -ErrorAction SilentlyContinue }}\n\
'ok' }} catch {{ 'FOUT: ' + $_.Exception.Message }}",
        exe = ps_quote(&exe.to_string_lossy()),
        dir = ps_quote(&dir),
        task = ps_quote(task_name()),
    );
    let out = ps(&script, Duration::from_secs(30));
    if out.lines().last().map(|l| l.trim()) != Some("ok") {
        let why = out.lines().find(|l| l.starts_with("FOUT: ")).map(|l| l[6..].to_string()).unwrap_or_else(|| "Windows antwoordde niet".into());
        return other(format!("Plannen mislukt: {why}"));
    }
    // Nakijken dat Windows de taak echt heeft, met de juiste eerste start.
    let ok = sys_info().task.and_then(|t| t.next).map(|n| (n - times[0]).abs() <= 90_000).unwrap_or(false);
    if !ok {
        unschedule_task();
        return other("Plannen mislukt: Windows heeft de taak niet goed bewaard. Probeer opnieuw.");
    }
    let local = fmt_local(times[0]);
    let extra = if times.len() > 1 { format!(" (+ {} reservestarts tot {})", times.len() - 1, &fmt_local(times[times.len() - 1])[11..16]) } else { String::new() };
    log(format!("taak gepland voor {local}{extra}"));
    Ok(local)
}
pub fn unschedule_task() {
    ps(&format!("Unregister-ScheduledTask -TaskName {} -Confirm:$false -ErrorAction SilentlyContinue; 'ok'", ps_quote(task_name())), Duration::from_secs(30));
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct TaskInfo { pub next: Option<i64>, pub exe: String, pub args: String, pub state: String, pub triggers: i64, pub wake: bool }
#[derive(Clone, Debug, Default)]
pub struct SysInfo { pub task: Option<TaskInfo>, pub battery: Option<i64>, pub lid: Option<[i64; 2]>, pub failed: bool }
/// Eén PowerShell-oproep: de taak (volgende start, welk programma), de stroomtoestand (batterij of lader)
/// en wat Windows doet als de klep dichtgaat (lid = [op lader, op batterij]; 0 = niets doen, dus blijft aan).
pub fn sys_info() -> SysInfo {
    let script = format!(
        "$o = @{{ task = $null; battery = $null; lid = $null }}\n\
try {{ $m = [regex]::Matches([string]::Join(' ', (powercfg /qh SCHEME_CURRENT SUB_BUTTONS LIDACTION)), '0x[0-9a-fA-F]{{8}}'); if ($m.Count -ge 2) {{ $o.lid = @([Convert]::ToInt32($m[$m.Count - 2].Value, 16), [Convert]::ToInt32($m[$m.Count - 1].Value, 16)) }} }} catch {{}}\n\
$t = Get-ScheduledTask -TaskName {task} -ErrorAction SilentlyContinue\n\
if ($t) {{\n\
  $n = ($t | Get-ScheduledTaskInfo).NextRunTime\n\
  $o.task = @{{ next = $(if ($n) {{ $n.ToString('o') }} else {{ '' }}); exe = [string]$t.Actions[0].Execute; args = [string]$t.Actions[0].Arguments; state = [string]$t.State; triggers = @($t.Triggers).Count; wake = [bool]$t.Settings.WakeToRun }}\n\
}}\n\
try {{ $b = @(Get-CimInstance Win32_Battery -ErrorAction Stop); if ($b.Count) {{ $o.battery = [int]$b[0].BatteryStatus }} }} catch {{}}\n\
$o | ConvertTo-Json -Compress -Depth 4",
        task = ps_quote(task_name()),
    );
    let out = ps(&script, Duration::from_secs(30));
    let Some(o) = out.lines().rev().find_map(|l| serde_json::from_str::<Value>(l.trim()).ok()).filter(|v| v.is_object()) else {
        return SysInfo { failed: true, ..Default::default() };
    };
    let task = o.get("task").filter(|t| t.is_object()).map(|t| {
        let st = |k: &str| t.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        TaskInfo { next: parse_iso(&st("next")), exe: st("exe"), args: st("args"), state: st("state"), triggers: t.get("triggers").and_then(|v| v.as_i64()).unwrap_or(0), wake: t.get("wake").and_then(|v| v.as_bool()).unwrap_or(false) }
    });
    let lid = o.get("lid").and_then(|l| l.as_array()).filter(|a| a.len() >= 2).and_then(|a| Some([a[0].as_i64()?, a[1].as_i64()?]));
    SysInfo { task, battery: o.get("battery").and_then(|v| v.as_i64()), lid, failed: false }
}
/// De geplande start, of None als er geen (meer) is.
pub fn active_task(s: &SysInfo) -> Option<TaskInfo> {
    s.task.clone().filter(|t| t.next.is_some() && t.state != "Disabled")
}
pub fn task_info() -> Option<TaskInfo> { active_task(&sys_info()) }

// ───────────────────────── wakker houden ─────────────────────────
/// Houdt de pc wakker (geen slaapstand) zolang deze waarde bestaat.
pub struct KeepAwake { stop: Option<mpsc::Sender<()>> }
impl KeepAwake {
    pub fn start() -> KeepAwake {
        let (tx, rx) = mpsc::channel::<()>();
        std::thread::spawn(move || {
            // Geldt per draad: deze draad blijft bestaan tot het niet meer nodig is.
            unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED); }
            let _ = rx.recv();
            unsafe { SetThreadExecutionState(ES_CONTINUOUS); }
        });
        KeepAwake { stop: Some(tx) }
    }
}
impl Drop for KeepAwake {
    fn drop(&mut self) { self.stop.take(); }
}
fn pid_alive(pid: u32) -> bool {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() { return false; }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code) != 0 && code == 259; // STILL_ACTIVE
        CloseHandle(h);
        ok
    }
}
pub fn kill_pid(pid: u32) {
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if !h.is_null() { TerminateProcess(h, 0); CloseHandle(h); }
    }
}
pub fn awake_helper_pid() -> Option<u32> {
    std::fs::read_to_string(Files::awake_pid()).ok()?.trim().parse::<u32>().ok().filter(|p| *p > 0)
}
pub fn awake_alive() -> bool { awake_helper_pid().map(pid_alive).unwrap_or(false) }
pub fn stop_awake_helper() {
    if let Some(pid) = awake_helper_pid() { kill_pid(pid); }
    let _ = std::fs::remove_file(Files::awake());
    let _ = std::fs::remove_file(Files::awake_pid());
}
/// De exe zelf als onzichtbaar hulpproces dat de pc wakker houdt, ook als de app dicht is.
pub fn start_awake_helper(until_ms: i64) {
    stop_awake_helper();
    let _ = Command::new(self_exe())
        .args(["--keep-awake", &until_ms.to_string()])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn();
    let _ = write_atomic(&Files::awake(), &serde_json::json!({ "until": until_ms }).to_string());
}
/// Het hulpproces zelf (`--keep-awake <tot>`).
pub fn run_awake_helper(until_ms: i64) -> ! {
    let _ = write_atomic(&Files::awake_pid(), &std::process::id().to_string());
    unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED); }
    loop {
        let left = until_ms - now_ms();
        if left <= 0 { break; }
        sleep_ms(left.min(30_000));
    }
    let _ = std::fs::remove_file(Files::awake_pid());
    std::process::exit(0);
}

// ───────────────────────── venster & meldingen ─────────────────────────
static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
pub fn set_main_hwnd(h: isize) { MAIN_HWND.store(h, Ordering::SeqCst); }
pub fn main_hwnd() -> isize { MAIN_HWND.load(Ordering::SeqCst) }
/// Toont het hoofdvenster (ook als het verborgen of geminimaliseerd was) en zet het vooraan.
pub fn show_main_window() -> bool {
    let h = main_hwnd() as HWND;
    if h.is_null() { return false; }
    unsafe {
        ShowWindow(h, if IsIconic(h) != 0 { SW_RESTORE } else { SW_SHOW });
        SetForegroundWindow(h);
    }
    true
}
pub fn message_box(text: &str, warning: bool) {
    unsafe {
        MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide("Blokmap Reserveren").as_ptr(), MB_OK | MB_SETFOREGROUND | if warning { MB_ICONWARNING } else { MB_ICONINFORMATION });
    }
}
/// Opent een link in de gewone browser. Alleen https en alleen bekende sites.
pub fn open_url(url: &str) -> bool {
    const OK_HOSTS: [&str; 4] = ["blokmap.com", "chromewebstore.google.com", "microsoftedge.microsoft.com", "github.com"];
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.contains('@') || host.contains(':') || !OK_HOSTS.iter().any(|h| host == *h || host.ends_with(&format!(".{h}"))) { return false; }
    unsafe { ShellExecuteW(std::ptr::null_mut(), wide("open").as_ptr(), wide(url).as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
    true
}
/// Opent de map met het logboek.
pub fn open_data_dir() {
    unsafe { ShellExecuteW(std::ptr::null_mut(), wide("open").as_ptr(), wide(&data_dir().to_string_lossy()).as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
}
/// Edge of Chrome, voor de reserve-manier om in te loggen.
pub fn find_browser() -> Option<PathBuf> {
    let l = env("LOCALAPPDATA").unwrap_or_default();
    let c = [
        "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe".to_string(),
        "C:\\Program Files\\Microsoft\\Edge\\Application\\msedge.exe".to_string(),
        format!("{l}\\Microsoft\\Edge\\Application\\msedge.exe"),
        "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe".to_string(),
        "C:\\Program Files (x86)\\Google\\Chrome\\Application\\chrome.exe".to_string(),
        format!("{l}\\Google\\Chrome\\Application\\chrome.exe"),
    ];
    c.into_iter().map(PathBuf::from).find(|p| p.is_file())
}
