//! Eén app tegelijk, en opdrachten doorgeven aan de app die al draait.
//! Het slot is een named pipe: Windows geeft die vanzelf vrij als het proces stopt, dus er blijft nooit een
//! verouderd slot achter. (Twee apps met dezelfde login zouden elkaars sessie ongeldig maken.)
//! Over dezelfde pipe gaan de opdrachten: één regel JSON heen, één regel JSON terug.
use crate::util::*;
use crate::win::wide;
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::FromRawHandle;
use std::sync::mpsc;
use std::time::Duration;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{FlushFileBuffers, FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows_sys::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, WaitNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT};

pub fn pipe_name() -> String {
    let hash = Sha1::digest(data_dir().to_string_lossy().to_lowercase().as_bytes());
    let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    format!("\\\\.\\pipe\\BlokmapReserveren-{}", &hex[..16])
}
fn create(first: bool) -> HANDLE {
    unsafe {
        CreateNamedPipeW(
            wide(&pipe_name()).as_ptr(),
            PIPE_ACCESS_DUPLEX | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 },
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            65536,
            65536,
            0,
            std::ptr::null(),
        )
    }
}
pub struct Server { first: isize }
/// Neemt het slot. `None` = er draait al een app voor deze datamap.
pub fn acquire() -> Option<Server> {
    let h = create(true);
    if h == INVALID_HANDLE_VALUE { None } else { Some(Server { first: h as isize }) }
}
impl Server {
    /// Beantwoordt opdrachten in de achtergrond, zolang de app draait.
    pub fn serve(self, handler: fn(&str, &str, &Value) -> (u16, Value)) {
        std::thread::Builder::new().name("opdrachten".into()).spawn(move || {
            let mut h = self.first;
            loop {
                let connected = unsafe { ConnectNamedPipe(h as HANDLE, std::ptr::null_mut()) != 0 || GetLastError() == ERROR_PIPE_CONNECTED };
                let next = create(false) as isize; // er staat altijd een volgende klaar
                let cur = h;
                if connected {
                    std::thread::spawn(move || {
                        let f = unsafe { File::from_raw_handle(cur as _) };
                        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| serve_one(&f, handler)));
                        unsafe { FlushFileBuffers(cur as HANDLE); DisconnectNamedPipe(cur as HANDLE); }
                        drop(f);
                    });
                } else {
                    drop(unsafe { File::from_raw_handle(cur as _) });
                }
                if next as HANDLE == INVALID_HANDLE_VALUE { sleep_ms(500); h = create(false) as isize; } else { h = next; }
            }
        }).ok();
    }
}
fn serve_one(f: &File, handler: fn(&str, &str, &Value) -> (u16, Value)) {
    let mut line = String::new();
    let rr = BufReader::new(f).take_line(&mut line);
    if rr.is_err() || line.trim().is_empty() { return; }
    let (status, body) = match serde_json::from_str::<Value>(&line) {
        Ok(req) => {
            let m = req.get("m").and_then(|x| x.as_str()).unwrap_or("GET");
            let p = req.get("p").and_then(|x| x.as_str()).unwrap_or("");
            handler(m, p, req.get("b").unwrap_or(&Value::Null))
        }
        Err(_) => (400, json!({ "error": "bad request" })),
    };
    let mut w = f;
    let _ = writeln!(w, "{}", json!({ "status": status, "body": body }));
}
trait TakeLine { fn take_line(self, out: &mut String) -> std::io::Result<usize>; }
impl<R: std::io::Read> TakeLine for BufReader<R> {
    fn take_line(mut self, out: &mut String) -> std::io::Result<usize> {
        let mut buf = Vec::new();
        let n = std::io::Read::take(&mut self, 2_000_000).read_until(b'\n', &mut buf)?;
        *out = String::from_utf8_lossy(&buf).to_string();
        Ok(n)
    }
}

/// Stuurt één opdracht naar de app die al draait. `None` = geen (bruikbaar) antwoord.
pub fn call(method: &str, path: &str, timeout: Duration) -> Option<(u16, Value)> {
    let (tx, rx) = mpsc::channel();
    let (m, p) = (method.to_string(), path.to_string());
    std::thread::spawn(move || {
        let res = (|| -> Option<(u16, Value)> {
            let name = pipe_name();
            let mut f = None;
            for _ in 0..20 {
                match std::fs::OpenOptions::new().read(true).write(true).open(&name) {
                    Ok(x) => { f = Some(x); break; }
                    Err(e) if e.raw_os_error() == Some(231) => unsafe { WaitNamedPipeW(wide(&name).as_ptr(), 500); }, // ERROR_PIPE_BUSY
                    Err(_) => return None,
                }
            }
            let f = f?;
            let mut w = &f;
            writeln!(w, "{}", json!({ "m": m, "p": p, "b": {} })).ok()?;
            let mut line = String::new();
            BufReader::new(&f).read_line(&mut line).ok()?;
            let v: Value = serde_json::from_str(&line).ok()?;
            Some((v.get("status")?.as_u64()? as u16, v.get("body").cloned().unwrap_or(Value::Null)))
        })();
        let _ = tx.send(res);
    });
    rx.recv_timeout(timeout).ok().flatten()
}
