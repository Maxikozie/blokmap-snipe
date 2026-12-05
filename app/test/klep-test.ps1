# Kleptest: bewijst dat de pc blijft doorwerken met de klep dicht.
# Schrijft elke seconde een regel (tijd, klep open/dicht) en test elke 5 s de internetverbinding met blokmap.com.
# Sluit tijdens de test de klep een halve minuut en doe ze weer open; daarna toont het script of er een gat viel.
# Gebruik (Windows PowerShell):  powershell -ExecutionPolicy Bypass -File klep-test.ps1 -Seconds 300 -Log C:\pad\klep.log
param([int]$Seconds = 300, [string]$Log = "$env:TEMP\blokmap-klep.log")
Add-Type -ReferencedAssemblies System.Windows.Forms -TypeDefinition @"
using System; using System.IO; using System.Net.Sockets; using System.Runtime.InteropServices; using System.Threading; using System.Windows.Forms;
public class LidWatch : NativeWindow {
  [DllImport("user32.dll")] static extern IntPtr RegisterPowerSettingNotification(IntPtr h, ref Guid g, int flags);
  [StructLayout(LayoutKind.Sequential, Pack = 4)] struct PBS { public Guid PowerSetting; public uint DataLength; public byte Data; }
  static Guid LID = new Guid("ba3e0f4d-b817-4094-a2d1-d56379e6a0f3");
  public static volatile int Lid = -1;
  public static volatile string Net = "?";
  public LidWatch() { CreateHandle(new CreateParams()); RegisterPowerSettingNotification(Handle, ref LID, 0); }
  protected override void WndProc(ref Message m) {
    if (m.Msg == 0x218 && m.WParam.ToInt32() == 0x8013) { PBS s = (PBS)Marshal.PtrToStructure(m.LParam, typeof(PBS)); if (s.PowerSetting == LID) Lid = s.Data; }
    base.WndProc(ref m);
  }
  public static void Run(int seconds, string log) {
    LidWatch w = new LidWatch();
    DateTime end = DateTime.UtcNow.AddSeconds(seconds);
    int n = 0;
    System.Windows.Forms.Timer t = new System.Windows.Forms.Timer(); t.Interval = 1000;
    t.Tick += delegate {
      n++;
      if (n % 5 == 1) ThreadPool.QueueUserWorkItem(delegate {
        try { using (TcpClient c = new TcpClient()) { DateTime t0 = DateTime.UtcNow; IAsyncResult ar = c.BeginConnect("blokmap.com", 443, null, null); bool ok = ar.AsyncWaitHandle.WaitOne(3000) && c.Connected; Net = ok ? "ok(" + (int)(DateTime.UtcNow - t0).TotalMilliseconds + "ms)" : "GEEN"; } }
        catch { Net = "GEEN"; }
      });
      try { File.AppendAllText(log, DateTime.Now.ToString("HH:mm:ss.fff") + " klep=" + (Lid == 0 ? "DICHT" : Lid == 1 ? "open" : "?") + " net=" + Net + "\r\n"); } catch { }
      if (DateTime.UtcNow >= end) Application.Exit();
    };
    t.Start();
    Application.Run();
  }
}
"@
Set-Content -Path $Log -Value "start $(Get-Date -Format o) ($Seconds s)"
[LidWatch]::Run($Seconds, $Log)
# Samenvatting
$rows = Get-Content $Log | Select-Object -Skip 1 | ForEach-Object { if ($_ -match '^(\d\d):(\d\d):(\d\d)\.(\d+) klep=(\S+) net=(\S+)') { [pscustomobject]@{ t = [int]$Matches[1] * 3600 + [int]$Matches[2] * 60 + [int]$Matches[3] + [int]$Matches[4] / 1000; lid = $Matches[5]; net = $Matches[6] } } }
$closed = @($rows | Where-Object lid -eq 'DICHT')
$gap = 0; for ($i = 1; $i -lt $rows.Count; $i++) { $d = $rows[$i].t - $rows[$i - 1].t; if ($d -gt $gap) { $gap = $d } }
$netBad = @($closed | Where-Object { $_.net -eq 'GEEN' }).Count
"regels: $($rows.Count) | klep dicht gedurende: $($closed.Count) s | grootste gat tussen twee regels: $([math]::Round($gap, 1)) s | geen internet tijdens klep dicht: $netBad s"
