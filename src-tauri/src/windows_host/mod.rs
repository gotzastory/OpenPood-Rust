pub mod paste;

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tokio::sync::Mutex;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::oneshot;
use tokio::time::{timeout, Duration as TokioDuration};

const REQUEST_TIMEOUT_MS: u64 = 5_000;
const READY_TIMEOUT_MS: u64 = 15_000;
/// Win32 process creation flag; see `spawn_host`.
#[cfg(windows)]
pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const HOST_SCRIPT: &str = r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -TypeDefinition @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class OpenPoodNative {
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
  [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr hWnd);
  [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr hWnd);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hWnd);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
  [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint idAttach, uint idAttachTo, bool fAttach);
  [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);
  [DllImport("user32.dll")] public static extern uint GetClipboardSequenceNumber();
  [DllImport("user32.dll")] public static extern bool IsClipboardFormatAvailable(uint format);
  [DllImport("user32.dll", SetLastError=true)] static extern bool OpenClipboard(IntPtr owner);
  [DllImport("user32.dll")] static extern bool CloseClipboard();
  [DllImport("user32.dll", SetLastError=true)] static extern uint EnumClipboardFormats(uint format);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClipboardFormatName(uint format, StringBuilder name, int size);
  [DllImport("kernel32.dll")] static extern void SetLastError(uint error);
  [DllImport("user32.dll")] static extern IntPtr GetClipboardData(uint format);
  [DllImport("kernel32.dll")] static extern IntPtr GlobalLock(IntPtr handle);
  [DllImport("kernel32.dll")] static extern bool GlobalUnlock(IntPtr handle);
  [DllImport("kernel32.dll")] static extern UIntPtr GlobalSize(IntPtr handle);
  static bool HintAllows(uint format) {
    IntPtr handle = GetClipboardData(format);
    if (handle == IntPtr.Zero) return false;
    IntPtr data = GlobalLock(handle);
    if (data == IntPtr.Zero) return false;
    try { return GlobalSize(handle).ToUInt64() >= 4 && Marshal.ReadInt32(data) != 0; } finally { GlobalUnlock(handle); }
  }
  public static int ClipboardFlags() {
    if (!OpenClipboard(IntPtr.Zero)) throw new InvalidOperationException("clipboard unavailable");
    try {
      int flags = 0;
      uint format = 0;
      while (true) {
        SetLastError(0);
        format = EnumClipboardFormats(format);
        if (format == 0) {
          if (Marshal.GetLastWin32Error() != 0) throw new InvalidOperationException("clipboard enumeration failed");
          return flags;
        }
        flags |= 4;
        if (format == 15) flags |= 1;
        if (format == 1 || format == 2 || format == 7 || format == 8 || format == 9 || format == 13 || format == 16 || format == 17) continue;
        var name = new StringBuilder(256);
        GetClipboardFormatName(format, name, name.Capacity);
        string value = name.ToString();
        if (value == "HTML Format" || value == "Rich Text Format" || value == "PNG" || value == "JFIF") continue;
        if (value == "Chromium internal source URL" || value == "Chromium internal source RFH token") continue;
        if (value == "DataObject" || value == "Ole Private Data") continue;
        if ((value == "CanIncludeInClipboardHistory" || value == "CanUploadToCloudClipboard") && HintAllows(format)) continue;
        flags |= 2;
      }
    } finally { CloseClipboard(); }
  }
  [StructLayout(LayoutKind.Sequential)] public struct KEYBDINPUT { public ushort vk; public ushort scan; public uint flags; public uint time; public UIntPtr extra; }
  [StructLayout(LayoutKind.Sequential)] public struct MOUSEINPUT { public int x; public int y; public uint data; public uint flags; public uint time; public UIntPtr extra; }
  [StructLayout(LayoutKind.Explicit)] public struct INPUTUNION { [FieldOffset(0)] public KEYBDINPUT keyboard; [FieldOffset(0)] public MOUSEINPUT mouse; }
  [StructLayout(LayoutKind.Sequential)] public struct INPUT { public uint type; public INPUTUNION data; }
  [DllImport("user32.dll", SetLastError=true)] public static extern uint SendInput(uint count, INPUT[] inputs, int size);
  const ushort VK_CONTROL = 0x11;
  const ushort VK_V = 0x56;
  const uint KEYEVENTF_KEYUP = 0x0002;
  public static void CtrlV() {
    INPUT[] inputs = new INPUT[4];
    ushort[] keys = new ushort[] { VK_CONTROL, VK_V, VK_V, VK_CONTROL };
    for (int i = 0; i < inputs.Length; i++) {
      inputs[i].type = 1;
      inputs[i].data.keyboard.vk = keys[i];
      inputs[i].data.keyboard.flags = i < 2 ? 0 : KEYEVENTF_KEYUP;
    }
    if (SendInput(4, inputs, Marshal.SizeOf(typeof(INPUT))) != 4) {
      SendInput(2, new INPUT[] { inputs[2], inputs[3] }, Marshal.SizeOf(typeof(INPUT)));
      throw new InvalidOperationException("input injection blocked");
    }
  }
  // Windows blocks bare SetForegroundWindow from a background host — attach input queues first.
  public static bool RestoreForeground(IntPtr target) {
    if (target == IntPtr.Zero || !IsWindow(target)) return false;
    if (GetForegroundWindow() == target) return true;
    if (IsIconic(target)) ShowWindow(target, 9);
    IntPtr fg = GetForegroundWindow();
    uint thisThread = GetCurrentThreadId();
    uint unused = 0;
    uint targetThread = GetWindowThreadProcessId(target, out unused);
    uint fgThread = 0;
    if (fg != IntPtr.Zero) fgThread = GetWindowThreadProcessId(fg, out unused);
    bool attachedTarget = false;
    bool attachedFg = false;
    if (targetThread != 0 && targetThread != thisThread) attachedTarget = AttachThreadInput(thisThread, targetThread, true);
    if (fgThread != 0 && fgThread != thisThread && fgThread != targetThread) attachedFg = AttachThreadInput(thisThread, fgThread, true);
    BringWindowToTop(target);
    bool ok = SetForegroundWindow(target);
    if (attachedFg) AttachThreadInput(thisThread, fgThread, false);
    if (attachedTarget) AttachThreadInput(thisThread, targetThread, false);
    return ok && GetForegroundWindow() == target;
  }
}
"@
$out = [Console]::Out
$out.WriteLine("ready")
$out.Flush()
while ($true) {
  $line = [Console]::In.ReadLine()
  if ($null -eq $line) { break }
  $parts = $line.Split(' ', 2)
  $id = $parts[0]
  $cmd = if ($parts.Length -gt 1) { $parts[1] } else { '' }
  try {
    $commandParts = $cmd.Split(' ')
    switch ($commandParts[0]) {
      'fg' {
        $hwnd = [OpenPoodNative]::GetForegroundWindow()
        $procId = [uint32]0
        [OpenPoodNative]::GetWindowThreadProcessId($hwnd, [ref]$procId) | Out-Null
        $name = ''
        try { $name = [System.Diagnostics.Process]::GetProcessById([int]$procId).ProcessName } catch {}
        $out.WriteLine("$id ok $([int64]$hwnd) $name")
      }
      'paste' {
        if ($commandParts.Length -ne 3 -or $commandParts[1] -notmatch '^[1-9][0-9]*$' -or $commandParts[2] -notmatch '^[0-9]+$') { throw 'invalid paste target' }
        if ([OpenPoodNative]::GetClipboardSequenceNumber() -ne [uint32]$commandParts[2]) {
          $out.WriteLine("$id ok clipboard-changed")
        } else {
          $target = [IntPtr]([int64]$commandParts[1])
          if ([OpenPoodNative]::GetForegroundWindow().ToInt64() -ne [int64]$commandParts[1]) {
            if (-not [OpenPoodNative]::RestoreForeground($target)) {
              $out.WriteLine("$id ok focus-changed")
            } else {
              [OpenPoodNative]::CtrlV()
              $out.WriteLine("$id ok pasted")
            }
          } else {
            [OpenPoodNative]::CtrlV()
            $out.WriteLine("$id ok pasted")
          }
        }
      }
      'clipboard' {
        $sequence = [OpenPoodNative]::GetClipboardSequenceNumber()
        $flags = [OpenPoodNative]::ClipboardFlags()
        $out.WriteLine("$id ok $sequence $flags")
      }
      default { $out.WriteLine("$id err unknown command") }
    }
  } catch {
    $out.WriteLine("$id err $($_.Exception.Message -replace '[\r\n]+', ' ')")
  }
  $out.Flush()
}
"#;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForegroundWindow {
    pub hwnd: String,
    pub process_name: String,
}

#[derive(Debug, Clone)]
pub struct ClipboardState {
    pub sequence: String,
    pub has_files: bool,
    pub has_unsupported: bool,
    pub has_formats: bool,
}

struct Pending {
    sender: oneshot::Sender<Result<String, String>>,
}

struct WinHostInner {
    child: Option<Child>,
    next_id: u64,
    pending: HashMap<u64, Pending>,
    ready: bool,
    /// Bumped per spawn so a dead host's reader cannot reset its replacement.
    generation: u64,
}

pub struct WinHost {
    inner: Arc<Mutex<WinHostInner>>,
}

impl WinHost {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(WinHostInner {
                child: None,
                next_id: 1,
                pending: HashMap::new(),
                ready: false,
                generation: 0,
            })),
        }
    }

    pub fn warm(&self) {
        let host = self.clone_handle();
        tauri::async_runtime::spawn(async move {
            let _ = host.ensure_ready().await;
        });
    }

    fn clone_handle(&self) -> WinHostHandle {
        WinHostHandle {
            inner: Arc::clone(&self.inner),
        }
    }

    pub async fn get_foreground_window(&self) -> ForegroundWindow {
        match self.request("fg").await {
            Ok(payload) => {
                let mut parts = payload.splitn(2, ' ');
                let hwnd = parts.next().unwrap_or("0").trim();
                let process_name = parts
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                ForegroundWindow {
                    hwnd: if hwnd.is_empty() { "0".into() } else { hwnd.to_string() },
                    process_name,
                }
            }
            Err(_) => ForegroundWindow {
                hwnd: "0".into(),
                process_name: String::new(),
            },
        }
    }

    pub async fn get_clipboard_state(&self) -> Result<ClipboardState, String> {
        let payload = self.request("clipboard").await?;
        let mut parts = payload.split_whitespace();
        let sequence = parts.next().ok_or("invalid clipboard reply")?;
        let flags: u8 = parts
            .next()
            .ok_or("invalid clipboard reply")?
            .parse()
            .map_err(|_| "invalid clipboard reply")?;
        Ok(ClipboardState {
            sequence: sequence.to_string(),
            has_files: flags & 1 != 0,
            has_unsupported: flags & 2 != 0,
            has_formats: flags & 4 != 0,
        })
    }

    pub async fn send_ctrl_v(&self, hwnd: &str, sequence: &str) -> Result<String, String> {
        let valid_hwnd = hwnd.parse::<u64>().is_ok_and(|v| v > 0) && !hwnd.starts_with(['+', '0']);
        let valid_seq = !sequence.is_empty() && sequence.bytes().all(|b| b.is_ascii_digit());
        if !valid_hwnd || !valid_seq {
            return Err("invalid paste target".into());
        }
        self.request(&format!("paste {hwnd} {sequence}")).await
    }

    async fn request(&self, cmd: &str) -> Result<String, String> {
        self.clone_handle().request(cmd).await
    }
}

#[derive(Clone)]
struct WinHostHandle {
    inner: Arc<Mutex<WinHostInner>>,
}

impl WinHostHandle {
    async fn ensure_ready(&self) -> Result<(), String> {
        {
            let guard = self.inner.lock().await;
            if guard.ready && guard.child.is_some() {
                return Ok(());
            }
        }
        self.spawn_host().await
    }

    async fn spawn_host(&self) -> Result<(), String> {
        let mut guard = self.inner.lock().await;
        if let Some(child) = guard.child.as_mut() {
            let _ = child.kill().await;
        }
        guard.pending.clear();
        guard.ready = false;
        guard.generation += 1;
        let generation = guard.generation;

        let mut command = Command::new("powershell.exe");
        // CREATE_NO_WINDOW: give the host no console at all. Without it,
        // Windows 11 opens a Windows Terminal window for powershell.exe,
        // and `-WindowStyle Hidden` cannot hide that window.
        #[cfg(windows)]
        command.creation_flags(CREATE_NO_WINDOW);
        let mut child = command
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                HOST_SCRIPT,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;

        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "win host stdout missing".to_string())?;
        let reader_host = self.clone();
        tauri::async_runtime::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                reader_host.handle_line(generation, &line).await;
            }
            reader_host.fail_generation(generation, "win host exited").await;
        });

        guard.child = Some(child);
        drop(guard);

        match timeout(TokioDuration::from_millis(READY_TIMEOUT_MS), async {
            loop {
                if self.inner.lock().await.ready {
                    return;
                }
                tokio::time::sleep(TokioDuration::from_millis(20)).await;
            }
        })
        .await
        {
            Ok(_) => Ok(()),
            Err(_) => {
                self.fail_generation(generation, "win host did not become ready").await;
                Err("win host did not become ready".into())
            }
        }
    }

    async fn handle_line(&self, generation: u64, line: &str) {
        if line == "ready" {
            let mut guard = self.inner.lock().await;
            if guard.generation == generation {
                guard.ready = true;
            }
            return;
        }
        let (id_str, rest) = match line.split_once(' ') {
            Some(v) => v,
            None => (line, ""),
        };
        let Ok(id) = id_str.parse::<u64>() else {
            return;
        };
        let pending = {
            let mut guard = self.inner.lock().await;
            guard.pending.remove(&id)
        };
        let Some(pending) = pending else {
            return;
        };
        let result = if let Some(payload) = rest.strip_prefix("ok ") {
            Ok(payload.to_string())
        } else if let Some(msg) = rest.strip_prefix("err ") {
            Err(msg.to_string())
        } else {
            Err(format!("unexpected host reply: {line}"))
        };
        let _ = pending.sender.send(result);
    }

    async fn fail_all(&self, message: &str) {
        let generation = self.inner.lock().await.generation;
        self.fail_generation(generation, message).await;
    }

    /// Tear down only if `generation` is still the live host (it may have been replaced).
    async fn fail_generation(&self, generation: u64, message: &str) {
        let mut guard = self.inner.lock().await;
        if guard.generation != generation {
            return;
        }
        guard.ready = false;
        if let Some(child) = guard.child.as_mut() {
            let _ = child.start_kill();
        }
        guard.child = None;
        for (_, pending) in guard.pending.drain() {
            let _ = pending.sender.send(Err(message.to_string()));
        }
    }

    async fn request(&self, cmd: &str) -> Result<String, String> {
        self.ensure_ready().await?;
        let (tx, rx) = oneshot::channel();
        let id = {
            let mut guard = self.inner.lock().await;
            let id = guard.next_id;
            guard.next_id += 1;
            guard.pending.insert(id, Pending { sender: tx });
            id
        };
        let written: Result<(), String> = async {
            let mut guard = self.inner.lock().await;
            let stdin = guard
                .child
                .as_mut()
                .and_then(|child| child.stdin.as_mut())
                .ok_or_else(|| "win host unavailable".to_string())?;
            stdin
                .write_all(format!("{id} {cmd}\n").as_bytes())
                .await
                .map_err(|e| e.to_string())?;
            stdin.flush().await.map_err(|e| e.to_string())
        }
        .await;
        if let Err(err) = written {
            // Dead pipe: drop the host so the next request respawns it.
            self.fail_all("win host write failed").await;
            return Err(err);
        }

        match timeout(TokioDuration::from_millis(REQUEST_TIMEOUT_MS), rx).await {
            Ok(Ok(Ok(payload))) => Ok(payload),
            Ok(Ok(Err(err))) => Err(err),
            Ok(Err(_)) => {
                self.fail_all("win host request cancelled").await;
                Err("win host request cancelled".into())
            }
            Err(_) => {
                self.fail_all("win host timeout").await;
                Err("win host timeout".into())
            }
        }
    }
}

pub fn known_foreground(window: &ForegroundWindow) -> bool {
    window.hwnd.parse::<u64>().ok().filter(|&v| v > 0).is_some()
}

pub async fn capture_foreground(host: &WinHost) -> Option<ForegroundWindow> {
    for _ in 0..2 {
        let window = host.get_foreground_window().await;
        if known_foreground(&window) {
            return Some(window);
        }
    }
    None
}

pub fn check_abort(abort: &AtomicBool) -> Result<(), String> {
    if abort.load(Ordering::SeqCst) {
        Err("ยกเลิกการทำงานแล้ว".into())
    } else {
        Ok(())
    }
}