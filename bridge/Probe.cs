// Thermo. Private, read-only sensor adapter for LibreHardwareMonitor 0.9.6.
// Protocol: UTF-8 lines, a frame is BEGIN, D(device), T(sensor)..., END.
// Quitting the host closes the input pipe, which also ends the probe.
using System;
using System.IO;
using System.Text;
using System.Linq;
using System.Globalization;
using System.Collections.Generic;
using System.Management;
using System.Runtime.InteropServices;
using System.Threading;
using System.Security.Cryptography;
using Microsoft.Win32.SafeHandles;
using LibreHardwareMonitor.Hardware;

internal static class Probe
{
    static readonly CultureInfo Inv = CultureInfo.InvariantCulture;
    static readonly ManualResetEvent Stop = new ManualResetEvent(false);
    static readonly Dictionary<string, DateTime> LastError = new Dictionary<string, DateTime>();
    static void Warn(string area, Exception e)
    {
        DateTime previous;
        if (LastError.TryGetValue(area, out previous) && (DateTime.UtcNow-previous).TotalSeconds < 60) return;
        LastError[area] = DateTime.UtcNow;
        Console.Error.WriteLine(area + " / " + e.GetType().Name + " / " + Clean(e.Message));
    }
    static string Clean(string value)
    {
        return (value ?? "").Replace('\t',' ').Replace('\r',' ').Replace('\n',' ').Replace('\0',' ').Trim();
    }
    static string Key(string value)
    {
        using (var alg = SHA256.Create())
            return BitConverter.ToString(alg.ComputeHash(Encoding.UTF8.GetBytes(value)),0,12).Replace("-","");
    }
    class Disk
    {
        public int Number;
        public string Name, Serial, Interface;
        public string Letters = "";
    }

    // One entry per PHYSICAL drive. A volume letter is only a display hint.
    static Dictionary<int,Disk> Inventory()
    {
        var result = new Dictionary<int,Disk>();
        try
        {
            using (var q = new ManagementObjectSearcher("SELECT Index, Model, SerialNumber, InterfaceType FROM Win32_DiskDrive"))
            using (var rows = q.Get())
            foreach (ManagementObject row in rows)
            using (row)
            {
                int n;
                if (!int.TryParse(Convert.ToString(row["Index"], Inv),out n) || n < 0) continue;
                result[n] = new Disk {Number=n, Name=Clean(row["Model"] as string),
                    Serial=Clean(row["SerialNumber"] as string), Interface=Clean(row["InterfaceType"] as string)};
            }
            using (var q = new ManagementObjectSearcher("SELECT Antecedent, Dependent FROM Win32_LogicalDiskToPartition"))
            using (var rows = q.Get())
            foreach (ManagementObject row in rows)
            using (row)
            {
                string a = Convert.ToString(row["Antecedent"], Inv);
                string b = Convert.ToString(row["Dependent"], Inv);
                int start = a.LastIndexOf("Disk #",StringComparison.OrdinalIgnoreCase);
                int colon = b.LastIndexOf(':');
                if (start < 0 || colon <= 0 || colon != b.Length-2) continue;
                int end = a.IndexOf(',',start);
                int n; Disk disk;
                if (end < start+7 || !int.TryParse(a.Substring(start+6,end-start-6),out n) || !result.TryGetValue(n,out disk)) continue;
                string letter = b.Substring(colon-1,2);
                if (letter[0]>='A' && letter[0]<='Z' && !disk.Letters.Contains(letter)) disk.Letters += " " + letter;
            }
        }
        catch (Exception e) { Warn("WMI",e); }
        return result;
    }

    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern SafeFileHandle CreateFile(string path, uint access, uint share, IntPtr security, uint mode, uint flags, IntPtr template);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool DeviceIoControl(SafeFileHandle h, uint ioctl, byte[] input, int insize,
        [Out] byte[] output, int outsize, out int returned, IntPtr overlapped);

    // STORAGE_TEMPERATURE_DATA_DESCRIPTOR contains both temperature limits and samples.
    // Only read TemperatureInfo[i].Temperature. No raw ATA commands or write access.
    static void ParseDescriptor(StringBuilder buf, byte[] data, int bytes)
    {
        if (bytes < 24 || bytes > data.Length) return;
        int n = BitConverter.ToUInt16(data,12);
        for (int i=0, p=24; i<n && p+16<=bytes; i++, p+=16)
        {
            int index=BitConverter.ToUInt16(data,p);
            int c=BitConverter.ToInt16(data,p+2);
            if (c>0 && c<=150) Sensor(buf,"win/"+index, "Windows Storage #"+index,c);
        }
    }
    static void ReadWindows(StringBuilder buf, int n)
    {
        if (n<0) return;
        using (var h=CreateFile(@"\\.\PhysicalDrive"+n.ToString(Inv),0,3,IntPtr.Zero,3,0,IntPtr.Zero))
        {
            if (h.IsInvalid) return;
            var query = new byte[12]; query[0]=52; // StorageDeviceTemperatureProperty
            byte[] data = new byte[4096]; int bytes;
            if (DeviceIoControl(h,0x002D1400,query,query.Length,data,data.Length,out bytes,IntPtr.Zero))
                ParseDescriptor(buf,data,bytes);
        }
    }
    static void Device(StringBuilder buf,string kind,string id,string name,string shortName)
    {
        buf.Append("D\t").Append(kind).Append('\t').Append(Clean(id)).Append('\t')
            .Append(Clean(name)).Append('\t').Append(Clean(shortName)).Append('\n');
    }
    static void Sensor(StringBuilder buf, string id, string name, float c)
    {
        buf.Append("T\t").Append(Clean(id)).Append('\t').Append(Clean(name)).Append('\t')
            .Append(c.ToString("0.###", Inv)).Append('\n');
    }
    static void Capture(StringBuilder buf, IHardware h)
    {
        try {
            h.Update();
            foreach (var s in h.Sensors) {
                if (s.SensorType != SensorType.Temperature) continue;
                float? value = s.Value;
                if (value.HasValue) Sensor(buf,s.Identifier.ToString(),s.Name,value.Value);
            }
        } catch (Exception e) { Warn(h.HardwareType.ToString(),e); }
        try { foreach (var sub in h.SubHardware) Capture(buf,sub); }
        catch (Exception e) { Warn("SubHardware",e); }
    }

    // Explicit char[] targets the overload provided by .NET Framework 4.7.2.
    // Split('/') can bind to Split(char, StringSplitOptions) under Mono.
    static bool TryDiskNumber(string identifier, out int number)
    {
        string suffix=identifier.Split(new[] { '/' }, StringSplitOptions.None).Last();
        return int.TryParse(suffix, NumberStyles.None, Inv, out number) && number>=0;
    }

    static string DiskFrame(IHardware[] list, Dictionary<int,Disk> inventory)
    {
        var buf = new StringBuilder();
        var rows = new SortedDictionary<int,IHardware>();
        foreach (var n in inventory.Keys) rows[n] = null;
        int unknown=-1;
        foreach (var h in list.Where(d=>d.HardwareType==HardwareType.Storage))
        {
            int n;
            if (!TryDiskNumber(h.Identifier.ToString(),out n)) n=unknown--;
            rows[n]=h;
        }
        foreach (var pair in rows)
        {
            int n=pair.Key; IHardware h=pair.Value; Disk d;
            inventory.TryGetValue(n,out d);
            string model=Clean(h==null ? null : h.Name);
            if (model.Length==0 && d!=null) model=d.Name;
            string path=h==null ? "" : h.Identifier.ToString().ToLowerInvariant();
            string kind=path.StartsWith("/nvme/") ? "nvme" : path.StartsWith("/ssd/") ? "ssd" :
                path.StartsWith("/hdd/") ? "hdd" : "disk";
            string caption=d!=null && d.Interface=="USB" ? "USB" : kind=="disk" ? "Диск" : kind=="nvme" ? "NVMe" : kind.ToUpperInvariant();
            string letters=d==null ? "" : d.Letters;
            string suffix=letters.Length>0 ? letters.Substring(0,3) : " "+n;
            bool serialOk=d!=null && d.Serial.Trim('0',' ','-').Length>0 && inventory.Values.Count(x=>x.Serial==d.Serial)==1;
            string key=Key(serialOk ? "serial|"+d.Serial : "slot|"+model+"|"+n);
            Device(buf,kind,"disk/"+key,model+"  ·  Диск "+n+letters,caption+suffix);
            if (h!=null) Capture(buf,h);
            try { ReadWindows(buf,n); } catch (Exception e) { Warn("Windows Storage",e); }
        }
        return buf.ToString();
    }

    static int Run(int delay, bool once)
    {
        var computer = new Computer();
        try
        {
            // Isolate failures so a single unsupported vendor does not disable every group.
            computer.Open();
            try { computer.IsCpuEnabled=true; } catch(Exception e) { Warn("CPU",e); }
            try { computer.IsGpuEnabled=true; } catch(Exception e) { Warn("GPU",e); }
            try { computer.IsMotherboardEnabled=true; } catch(Exception e) { Warn("Motherboard",e); }
            try { computer.IsStorageEnabled=true; } catch(Exception e) { Warn("Storage",e); }
            var clock = System.Diagnostics.Stopwatch.StartNew();
            long diskDue=0, inventoryDue=0;
            Dictionary<int,Disk> inventory=new Dictionary<int,Disk>();
            string disks="";
            do {
                var buf = new StringBuilder("BEGIN\n");
                var list = computer.Hardware.ToArray();
                foreach (var h in list)
                {
                    string kind;
                    switch (h.HardwareType) {
                        case HardwareType.Cpu: kind="cpu"; break;
                        case HardwareType.GpuNvidia:
                        case HardwareType.GpuIntel:
                        case HardwareType.GpuAmd: kind="gpu"; break;
                        case HardwareType.Motherboard: kind="board"; break;
                        default: continue;
                    }
                    Device(buf,kind,h.Identifier.ToString()+"/"+Key(h.Name),h.Name,"");
                    Capture(buf,h);
                }
                if (clock.ElapsedMilliseconds>=inventoryDue) {
                    inventory=Inventory(); inventoryDue=clock.ElapsedMilliseconds+30000;
                    diskDue=0;
                }
                if (clock.ElapsedMilliseconds>=diskDue) {
                    // A storage provider error must not discard the CPU/GPU/board frame.
                    try {
                        disks=DiskFrame(list,inventory);
                    } catch (Exception e) {
                        disks="";
                        Warn("DiskFrame",e);
                    }
                    diskDue=clock.ElapsedMilliseconds+10000;
                }
                buf.Append(disks).Append("END");
                Console.WriteLine(buf.ToString());
                Console.Out.Flush();
            } while (!once && !Stop.WaitOne(delay));
        } finally { computer.Close(); }
        return 0;
    }
    static int Check()
    {
        byte[] data = new byte[56];
        data[8]=96; data[10]=80; data[12]=2; data[26]=42; data[40]=1; data[42]=51;
        var buf=new StringBuilder(); ParseDescriptor(buf,data,data.Length);
        if (buf.ToString()!="T\twin/0\tWindows Storage #0\t42\nT\twin/1\tWindows Storage #1\t51\n") return 2;
        buf.Length=0; ParseDescriptor(buf,data,39); if(buf.Length!=0) return 3;
        int drive;
        if (!TryDiskNumber("/nvme/12", out drive) || drive!=12 ||
            !TryDiskNumber("/hdd/0", out drive) || drive!=0 ||
            TryDiskNumber("/ssd/", out drive) || TryDiskNumber("/hdd/-1", out drive)) return 6;
        if (DiskFrame(new IHardware[0],new Dictionary<int,Disk>())!="") return 7;
        var probe=new Computer();
        if (probe.Hardware.Count()!=0) return 4;
        Console.WriteLine("OK: LibreHardwareMonitor "+typeof(Computer).Assembly.GetName().Version+", storage binary decoder, disk IDs and DiskFrame.");
        return 0;
    }
    static int Main(string[] args)
    {
        try {
            // Do not change the console code page. A CREATE_NO_WINDOW child has
            // redirected pipes, and may have no console handle at all.
            var utf8=new UTF8Encoding(false);
            Console.SetOut(new StreamWriter(Console.OpenStandardOutput(),utf8) {AutoFlush=true});
            Console.SetError(new StreamWriter(Console.OpenStandardError(),utf8) {AutoFlush=true});
            Console.SetIn(new StreamReader(Console.OpenStandardInput(),utf8));
            if (args.Length==1 && args[0]=="--check") return Check();
#if INTEGRATION_TEST
            if (args.Length==1 && args[0]=="--fixture")
            {
                var demo=new StringBuilder("BEGIN\n");
                Device(demo,"gpu","adapter","Проверка\tGPU","GPU");
                Sensor(demo,"1","GPU Hot Spot",79.6f);
                Sensor(demo,"2","GPU Memory Junction",83);
                Device(demo,"nvme","disk/a","Example","NVMe C:");
                Sensor(demo,"1","Critical Temperature",97);
                var descriptor=new byte[40];descriptor[12]=1;descriptor[26]=48;
                ParseDescriptor(demo,descriptor,descriptor.Length);
                Console.WriteLine(demo.Append("END").ToString());
                return 0;
            }
#endif
            if (args.Length==1 && args[0]=="--once") return Run(2000,true);
            int delay;
            if (args.Length!=1 || !int.TryParse(args[0],out delay) || delay<1000 || delay>30000) return 1;
            new Thread(delegate() {
                try { Console.ReadLine(); } catch { }
                Stop.Set();
            }) {IsBackground=true}.Start();
            return Run(delay,false);
        } catch(Exception e) { Console.Error.WriteLine(e.ToString()); return 5; }
    }
}
