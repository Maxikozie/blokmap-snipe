//! Windows: geplande taak, stroom/klep, pc wakker houden, meldingen.
use crate::util::*;
use base64::Engine as _;
use serde_json::Value;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI64, AtomicIsize, AtomicU32, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED};
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, TerminateProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE};
use windows_sys::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_LARGE_ICON, NIIF_USER, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NIN_BALLOONUSERCLICK, NIN_SELECT, NOTIFYICONDATAW, NOTIFYICON_VERSION_4,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, GetSystemMetrics, IsIconic, LoadIconW, LoadImageW, MessageBoxW, RegisterClassW, RegisterWindowMessageW,
    SetForegroundWindow, ShowWindow, TranslateMessage, HICON, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTCOLOR, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MSG,
    SM_CXICON, SM_CXSMICON, SW_RESTORE, SW_SHOW, SW_SHOWMINNOACTIVE, SW_SHOWNORMAL, WM_APP, WM_LBUTTONDBLCLK, WNDCLASSW, WS_OVERLAPPED,
};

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

/// De taak die "Vrije plaatsen" start als het kijkvenster begint (los van de taak van de reservatie).
pub fn watch_task_name() -> String { format!("{}Vrij", task_name()) }
/// Plant één start van de app (`--watch`) op `at_ms` (minstens 45 s van nu), die de pc ook wekt.
/// Geeft het tijdstip (klok van de pc) terug. Nagekeken: Windows moet de taak echt hebben, met die start.
pub fn schedule_watch(at_ms: i64) -> Res<String> {
    let local = schedule_once(&watch_task_name(), "--watch", "Blokmap Reserveren: vrije plaatsen (eenmalig)", at_ms)?;
    log(format!("vrije plaatsen: start gepland voor {local}"));
    Ok(local)
}
pub fn unschedule_watch() { unschedule_named(&watch_task_name()); }

/// De taak die de app start voor een moment van de Incheckwacht (waarschuwen, vrijgeven), ook als ze gesloten is.
pub fn guard_task_name() -> String { format!("{}Wacht", task_name()) }
/// Plant één start van de app (`--guard`) op `at_ms` (minstens 45 s van nu), die de pc ook wekt. Zoals `schedule_watch`.
pub fn schedule_guard(at_ms: i64) -> Res<String> {
    let local = schedule_once(&guard_task_name(), "--guard", "Blokmap Reserveren: Incheckwacht (eenmalig)", at_ms)?;
    log(format!("incheckwacht: start gepland voor {local}"));
    Ok(local)
}
pub fn unschedule_guard() { unschedule_named(&guard_task_name()); }

/// Eén eenmalige start van deze exe met `arg`, die de pc wekt en ook op batterij start. Een taak met dezelfde naam
/// wordt vervangen. Nagekeken: Windows moet de taak echt hebben, met die start (anders weer weg en een fout).
fn schedule_once(task: &str, arg: &str, desc: &str, at_ms: i64) -> Res<String> {
    let at = at_ms.max(now_ms() + 45_000);
    let exe = self_exe();
    let dir = exe.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    let script = format!(
        "try {{ $ErrorActionPreference='Stop'\n\
$a = New-ScheduledTaskAction -Execute {exe} -Argument {arg} -WorkingDirectory {dir}\n\
$t = New-ScheduledTaskTrigger -Once -At ([datetime]{when})\n\
$s = New-ScheduledTaskSettingsSet -WakeToRun -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable -MultipleInstances IgnoreNew -Priority 4 -ExecutionTimeLimit ([TimeSpan]::Zero)\n\
Register-ScheduledTask -TaskName {task} -Action $a -Trigger $t -Settings $s -Description {desc} -Force | Out-Null\n\
$n = (Get-ScheduledTask -TaskName {task} | Get-ScheduledTaskInfo).NextRunTime\n\
'ok ' + $(if ($n) {{ $n.ToString('o') }} else {{ '' }}) }} catch {{ 'FOUT: ' + $_.Exception.Message }}",
        exe = ps_quote(&exe.to_string_lossy()),
        arg = ps_quote(arg),
        dir = ps_quote(&dir),
        when = ps_quote(&fmt_local(at)),
        task = ps_quote(task),
        desc = ps_quote(desc),
    );
    let out = ps(&script, Duration::from_secs(30));
    let last = out.lines().last().map(|l| l.trim().to_string()).unwrap_or_default();
    let Some(next) = last.strip_prefix("ok") else {
        let why = out.lines().find(|l| l.starts_with("FOUT: ")).map(|l| l[6..].to_string()).unwrap_or_else(|| "Windows antwoordde niet".into());
        return other(format!("Plannen mislukt: {why}"));
    };
    if !parse_iso(next.trim()).map(|n| (n - at).abs() <= 90_000).unwrap_or(false) {
        unschedule_named(task);
        return other("Plannen mislukt: Windows heeft de taak niet goed bewaard. Probeer opnieuw.");
    }
    Ok(fmt_local(at))
}
fn unschedule_named(task: &str) {
    ps(&format!("Unregister-ScheduledTask -TaskName {} -Confirm:$false -ErrorAction SilentlyContinue; 'ok'", ps_quote(task)), Duration::from_secs(30));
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
/// Toont het hoofdvenster geminimaliseerd, zonder het naar voren te halen (start door de taak van "Vrije plaatsen").
/// Geeft terug of het nu geminimaliseerd is.
pub fn show_main_minimized() -> bool {
    let h = main_hwnd() as HWND;
    if h.is_null() { return false; }
    unsafe {
        ShowWindow(h, SW_SHOWMINNOACTIVE);
        IsIconic(h) != 0
    }
}
/// Is het hoofdvenster nu geminimaliseerd? Zonder venster (nog niet getoond): nee.
pub fn main_minimized() -> bool {
    let h = main_hwnd() as HWND;
    !h.is_null() && unsafe { IsIconic(h) != 0 }
}
pub fn message_box(text: &str, warning: bool) {
    unsafe {
        MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide("Blokmap Reserveren").as_ptr(), MB_OK | MB_SETFOREGROUND | if warning { MB_ICONWARNING } else { MB_ICONINFORMATION });
    }
}
// ───────────────────────── meldingen (systeemvak) ─────────────────────────
// Een pictogram in het systeemvak, van een onzichtbaar venster met een eigen draad en berichtenlus. Een
// "ballon" van dat pictogram toont Windows 10/11 als gewone melding (toast), ook met het venster geminimaliseerd.
// Geen registersleutels, geen snelkoppeling, geen extra crate.
const TRAY_CB: u32 = WM_APP + 1;
const TRAY_ID: u32 = 1;
const NIN_KEYSELECT: u32 = NIN_SELECT | 1; // NINF_KEY
static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
static TRAY_ICONS: Mutex<(isize, isize)> = Mutex::new((0, 0)); // (klein, groot)
static TRAY_START: Mutex<bool> = Mutex::new(false);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

fn copy_w(dst: &mut [u16], s: &str) {
    let v: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
    dst[..v.len()].copy_from_slice(&v);
    dst[v.len()] = 0;
}
fn tray_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    d.hWnd = hwnd;
    d.uID = TRAY_ID;
    d
}
/// Het pictogram van de app (bron 1 in de exe, zie build.rs), in de gevraagde grootte.
unsafe fn app_icon(size_metric: i32) -> HICON {
    let px = GetSystemMetrics(size_metric).max(16);
    let h = LoadImageW(GetModuleHandleW(std::ptr::null()), 1usize as *const u16, IMAGE_ICON, px, px, LR_DEFAULTCOLOR);
    if h.is_null() { LoadIconW(std::ptr::null_mut(), IDI_APPLICATION) } else { h as HICON }
}
unsafe fn tray_add(hwnd: HWND) -> bool {
    let mut d = tray_data(hwnd);
    d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    d.uCallbackMessage = TRAY_CB;
    d.hIcon = lock(&TRAY_ICONS).0 as HICON;
    copy_w(&mut d.szTip, "Blokmap Reserveren");
    if Shell_NotifyIconW(NIM_ADD, &d) == 0 { return false; }
    d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    Shell_NotifyIconW(NIM_SETVERSION, &d);
    true
}
unsafe extern "system" fn tray_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == TRAY_CB {
        // NOTIFYICON_VERSION_4: het soort gebeurtenis staat in het lage woord van lParam.
        let ev = (lp as usize & 0xffff) as u32;
        // Niet in deze draad: het venster tonen mag de berichtenlus van het pictogram nooit ophouden.
        // Een klik op de melding zelf mag naar "Mijn reservaties" (melding van de Incheckwacht); op het pictogram niet.
        if ev == NIN_BALLOONUSERCLICK { std::thread::spawn(crate::show_from_notice); }
        else if matches!(ev, NIN_SELECT | NIN_KEYSELECT | WM_LBUTTONDBLCLK) { std::thread::spawn(crate::show_window); }
        return 0;
    }
    let tc = TASKBAR_CREATED.load(Ordering::SeqCst);
    if tc != 0 && msg == tc {
        tray_add(hwnd); // Verkenner herstart: pictogram opnieuw plaatsen
        return 0;
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}
/// Start (eenmalig) de draad met het onzichtbare venster en het pictogram. Geeft het venster, of None.
fn tray() -> Option<HWND> {
    let h = TRAY_HWND.load(Ordering::SeqCst);
    if h != 0 { return Some(h as HWND); }
    let mut started = lock(&TRAY_START);
    if !*started {
        *started = true;
        std::thread::Builder::new().name("meldingen".into()).spawn(|| unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let class = wide("BlokmapReserverenMeldingen");
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(tray_proc);
            wc.hInstance = hinst;
            wc.lpszClassName = class.as_ptr();
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(0, class.as_ptr(), wide("Blokmap Reserveren").as_ptr(), WS_OVERLAPPED, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), hinst, std::ptr::null());
            if hwnd.is_null() { return; }
            TASKBAR_CREATED.store(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), Ordering::SeqCst);
            *lock(&TRAY_ICONS) = (app_icon(SM_CXSMICON) as isize, app_icon(SM_CXICON) as isize);
            tray_add(hwnd);
            TRAY_HWND.store(hwnd as isize, Ordering::SeqCst);
            let mut m: MSG = std::mem::zeroed();
            while GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }).ok()?;
    }
    drop(started);
    for _ in 0..60 {
        let h = TRAY_HWND.load(Ordering::SeqCst);
        if h != 0 { return Some(h as HWND); }
        sleep_ms(50);
    }
    None
}
/// Windows-melding (toast) met een titel en een tekst. Werkt ook als het venster geminimaliseerd is; een klik
/// op de melding haalt de app naar voren (`crate::show_window`). Geeft terug of de melding getoond kon worden.
/// Met BLOKMAP_NO_TOAST (tests) komt ze alleen in het logboek.
pub fn notify(title: &str, body: &str) -> bool {
    crate::guard::clear_show_tab();
    log(format!("melding: {title} — {body}"));
    if env("BLOKMAP_NO_TOAST").is_some() { return false; }
    let Some(hwnd) = tray() else { warn("melding tonen lukte niet (systeemvak)"); return false; };
    unsafe {
        let mut d = tray_data(hwnd);
        d.uFlags = NIF_INFO;
        copy_w(&mut d.szInfoTitle, title);
        copy_w(&mut d.szInfo, if body.is_empty() { " " } else { body });
        d.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON;
        d.hBalloonIcon = lock(&TRAY_ICONS).1 as HICON;
        let mut ok = Shell_NotifyIconW(NIM_MODIFY, &d) != 0;
        if !ok && tray_add(hwnd) { ok = Shell_NotifyIconW(NIM_MODIFY, &d) != 0; } // pictogram was weg
        if ok { LAST_SHOWN.store(now_ms(), Ordering::SeqCst); } else { warn("melding tonen lukte niet (systeemvak)"); }
        ok
    }
}
/// Wanneer de laatste melding echt getoond werd (0 = nog geen).
static LAST_SHOWN: AtomicI64 = AtomicI64::new(0);
/// Werd er in de laatste `ms` een melding echt getoond? Dan mag de app niet vanzelf stoppen: met het pictogram
/// verdwijnt ook de melding.
pub fn shown_within(ms: i64) -> bool {
    let t = LAST_SHOWN.load(Ordering::SeqCst);
    t != 0 && now_ms() - t < ms
}
/// Ruimt op wat de meldingen nodig hadden (het pictogram in het systeemvak). Opgeroepen net voor de app stopt.
pub fn notify_shutdown() {
    let h = TRAY_HWND.swap(0, Ordering::SeqCst);
    if h == 0 { return; }
    unsafe {
        let d = tray_data(h as HWND);
        Shell_NotifyIconW(NIM_DELETE, &d);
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
