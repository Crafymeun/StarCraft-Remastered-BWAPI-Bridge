using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Management;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Windows.Forms;

[assembly: AssemblyTitle("SCR AI Battle")]
[assembly: AssemblyDescription("BWAPI 4.4 bot launcher for StarCraft: Remastered")]
[assembly: AssemblyProduct("SCR AI Battle")]
[assembly: AssemblyVersion("1.0.0.0")]
[assembly: AssemblyFileVersion("1.0.0.0")]
[assembly: AssemblyInformationalVersion("1.0")]

namespace ScrAiBattleLauncher
{
    internal enum UiLanguage
    {
        Chinese,
        English
    }

    internal enum BotKind
    {
        AiModuleDll,
        ClientExe,
        ClientJar
    }

    internal sealed class BotCandidate
    {
        public string Path;
        public string RelativePath;
        public string DisplayName;
        public BotKind Kind;

        public bool IsClient
        {
            get { return Kind != BotKind.AiModuleDll; }
        }

        public string KindLabel
        {
            get
            {
                if (Kind == BotKind.ClientExe) return "EXE";
                if (Kind == BotKind.ClientJar) return "JAR";
                return "DLL";
            }
        }

        public override string ToString()
        {
            return DisplayName + " [" + KindLabel + "]";
        }
    }

    internal static class Paths
    {
        public static readonly string LocalRoot = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "SCR_AI_BATTLE", "Launcher");

        public static string ConfigFile { get { return Path.Combine(LocalRoot, "bwapi-gui.ini"); } }
        public static string ConfigsDirectory { get { return Path.Combine(LocalRoot, "configs"); } }
        public static string SettingsFile { get { return Path.Combine(LocalRoot, "settings.txt"); } }
        public static string LogsDirectory { get { return Path.Combine(LocalRoot, "logs"); } }
        public static string InstancesDirectory { get { return Path.Combine(LocalRoot, "instances"); } }

        public static void EnsureDirectories()
        {
            Directory.CreateDirectory(LocalRoot);
            Directory.CreateDirectory(LogsDirectory);
            Directory.CreateDirectory(ConfigsDirectory);
            Directory.CreateDirectory(InstancesDirectory);
        }
    }

    internal sealed class RuntimeInfo
    {
        public string Root;
        public string PythonExe;
        public string Source;
    }

    internal static class RuntimeProvisioner
    {
        private const string ResourceName = "SCR_AI_BATTLE.runtime.zip";

        public static RuntimeInfo EnsureRuntime(out string message)
        {
            string exeDir = Path.GetDirectoryName(Application.ExecutablePath);
            RuntimeInfo adjacent = CheckRoot(Path.Combine(exeDir, "runtime"), "adjacent runtime");
            if (adjacent != null)
            {
                message = "使用启动器同目录的 BWRAPI 运行时。";
                return adjacent;
            }

            Assembly assembly = Assembly.GetExecutingAssembly();
            using (Stream source = assembly.GetManifestResourceStream(ResourceName))
            {
                if (source == null) throw new InvalidOperationException("EXE 没有内嵌 BWRAPI 运行时。");
                string hash;
                using (SHA256 sha = SHA256.Create())
                {
                    hash = BitConverter.ToString(sha.ComputeHash(source)).Replace("-", "").ToLowerInvariant();
                    source.Position = 0;
                }

                string runtimeParent = Path.Combine(
                    Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                    "SCR_AI_BATTLE", "LauncherRuntime");
                string destination = Path.Combine(runtimeParent, hash.Substring(0, 16));
                string marker = Path.Combine(destination, ".complete");

                if (!File.Exists(marker))
                {
                    Directory.CreateDirectory(runtimeParent);
                    string temporary = destination + ".tmp-" + Process.GetCurrentProcess().Id;
                    if (Directory.Exists(temporary))
                    {
                        ClearReadOnly(temporary);
                        Directory.Delete(temporary, true);
                    }
                    Directory.CreateDirectory(temporary);
                    try
                    {
                        using (ZipArchive archive = new ZipArchive(source, ZipArchiveMode.Read, false))
                        {
                            foreach (ZipArchiveEntry entry in archive.Entries)
                            {
                                string relative = entry.FullName.Replace('/', Path.DirectorySeparatorChar);
                                string target = Path.GetFullPath(Path.Combine(temporary, relative));
                                string prefix = Path.GetFullPath(temporary) + Path.DirectorySeparatorChar;
                                if (!target.StartsWith(prefix, StringComparison.OrdinalIgnoreCase))
                                    throw new InvalidDataException("运行时压缩包包含非法路径：" + entry.FullName);
                                if (entry.FullName.EndsWith("/", StringComparison.Ordinal)
                                    || entry.FullName.EndsWith("\\", StringComparison.Ordinal))
                                {
                                    Directory.CreateDirectory(target);
                                }
                                else
                                {
                                    Directory.CreateDirectory(Path.GetDirectoryName(target));
                                    entry.ExtractToFile(target, true);
                                }
                            }
                        }
                        File.WriteAllText(Path.Combine(temporary, ".complete"), hash, Encoding.ASCII);
                        if (Directory.Exists(destination))
                        {
                            ClearReadOnly(destination);
                            Directory.Delete(destination, true);
                        }
                        Directory.Move(temporary, destination);
                    }
                    catch
                    {
                        try
                        {
                            if (Directory.Exists(temporary))
                            {
                                ClearReadOnly(temporary);
                                Directory.Delete(temporary, true);
                            }
                        }
                        catch { }
                        throw;
                    }
                }

                RuntimeInfo embedded = CheckRoot(destination, "embedded runtime");
                if (embedded == null)
                    throw new InvalidOperationException("内嵌运行时解包不完整：" + destination);
                message = "首次使用：已将内嵌 BWRAPI 运行时解包到 " + destination;
                return embedded;
            }
        }

        private static RuntimeInfo CheckRoot(string root, string source)
        {
            string python = Path.Combine(root, "python", "python.exe");
            string launcher = Path.Combine(root, "python", "Lib", "site-packages", "bwrapi_bwapi", "launcher");
            if (!File.Exists(python) || !Directory.Exists(launcher)) return null;
            return new RuntimeInfo { Root = root, PythonExe = python, Source = source };
        }

        private static void ClearReadOnly(string directory)
        {
            foreach (string file in Directory.EnumerateFiles(directory, "*", SearchOption.AllDirectories))
                File.SetAttributes(file, FileAttributes.Normal);
        }
    }

    internal static class JavaRuntime
    {
        public static string Find(RuntimeInfo runtime)
        {
            List<string> candidates = new List<string>();
            if (runtime != null && !string.IsNullOrEmpty(runtime.Root))
                candidates.Add(Path.Combine(runtime.Root, "jre", "bin", "java.exe"));
            string exeDir = Path.GetDirectoryName(Application.ExecutablePath);
            candidates.Add(Path.Combine(exeDir, "jre", "bin", "java.exe"));
            candidates.Add(Path.Combine(exeDir, "runtime", "jre", "bin", "java.exe"));
            string javaHome = Environment.GetEnvironmentVariable("JAVA_HOME");
            if (!string.IsNullOrEmpty(javaHome))
                candidates.Add(Path.Combine(javaHome, "bin", "java.exe"));
            string path = Environment.GetEnvironmentVariable("PATH") ?? "";
            foreach (string entry in path.Split(new[] { ';' }, StringSplitOptions.RemoveEmptyEntries))
            {
                try { candidates.Add(Path.Combine(entry.Trim().Trim('"'), "java.exe")); }
                catch { }
            }
            foreach (string candidate in candidates)
                if (File.Exists(candidate)) return Path.GetFullPath(candidate);
            return null;
        }

        public static void ConfigureEnvironment(ProcessStartInfo start, string javaExe)
        {
            if (string.IsNullOrEmpty(javaExe)) return;
            string bin = Path.GetDirectoryName(javaExe);
            string home = Path.GetDirectoryName(bin);
            if (!string.IsNullOrEmpty(home)) start.EnvironmentVariables["JAVA_HOME"] = home;
            string path = Environment.GetEnvironmentVariable("PATH") ?? "";
            start.EnvironmentVariables["PATH"] = bin + ";" + path;
        }
    }

    internal static class PeInspector
    {
        public static bool IsX86BwapiAiModule(string path)
        {
            try
            {
                byte[] data = File.ReadAllBytes(path);
                if (data.Length < 0x100 || data[0] != 'M' || data[1] != 'Z') return false;
                int pe = BitConverter.ToInt32(data, 0x3C);
                if (pe < 0 || pe + 24 > data.Length || data[pe] != 'P' || data[pe + 1] != 'E') return false;
                int machine = BitConverter.ToUInt16(data, pe + 4);
                if (machine != 0x14C) return false;
                int optional = pe + 24;
                if (optional + 104 > data.Length || BitConverter.ToUInt16(data, optional) != 0x10B) return false;
                int sectionCount = BitConverter.ToUInt16(data, pe + 6);
                int optionalSize = BitConverter.ToUInt16(data, pe + 20);
                int sections = optional + optionalSize;
                uint exportRva = BitConverter.ToUInt32(data, optional + 96);
                if (exportRva == 0) return false;
                int export = RvaToOffset(data, sections, sectionCount, exportRva);
                if (export < 0 || export + 40 > data.Length) return false;
                uint nameCount = BitConverter.ToUInt32(data, export + 24);
                uint namesRva = BitConverter.ToUInt32(data, export + 32);
                int names = RvaToOffset(data, sections, sectionCount, namesRva);
                if (names < 0 || nameCount > 100000) return false;
                HashSet<string> exports = new HashSet<string>(StringComparer.Ordinal);
                for (uint i = 0; i < nameCount; i++)
                {
                    long slot = names + (long)i * 4;
                    if (slot < 0 || slot + 4 > data.Length) break;
                    int nameOffset = RvaToOffset(data, sections, sectionCount, BitConverter.ToUInt32(data, (int)slot));
                    if (nameOffset < 0) continue;
                    int end = nameOffset;
                    while (end < data.Length && data[end] != 0) end++;
                    if (end > nameOffset)
                        exports.Add(Encoding.ASCII.GetString(data, nameOffset, end - nameOffset));
                }
                return exports.Contains("gameInit") && exports.Contains("newAIModule");
            }
            catch
            {
                return false;
            }
        }

        private static int RvaToOffset(byte[] data, int sections, int count, uint rva)
        {
            for (int i = 0; i < count; i++)
            {
                int header = sections + i * 40;
                if (header + 40 > data.Length) return -1;
                uint virtualSize = BitConverter.ToUInt32(data, header + 8);
                uint virtualAddress = BitConverter.ToUInt32(data, header + 12);
                uint rawSize = BitConverter.ToUInt32(data, header + 16);
                uint rawPointer = BitConverter.ToUInt32(data, header + 20);
                uint span = Math.Max(virtualSize, rawSize);
                if (rva >= virtualAddress && rva < virtualAddress + span)
                {
                    long offset = (long)rawPointer + (rva - virtualAddress);
                    return offset >= 0 && offset < data.Length ? (int)offset : -1;
                }
            }
            return -1;
        }
    }

    internal static class BotDiscovery
    {
        private static readonly HashSet<string> SkippedDirectories = new HashSet<string>(
            new[] { ".git", ".venv", "runtime", "build", "vendor", "replays", "logs", "data", "read", "write", "node_modules", "obj" },
            StringComparer.OrdinalIgnoreCase);

        public static List<BotCandidate> Find(string directory)
        {
            List<BotCandidate> result = new List<BotCandidate>();
            HashSet<string> seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            List<string> preferred = new List<string>();
            preferred.Add(Path.Combine(directory, "bwapi-data", "AI"));
            preferred.Add(Path.Combine(directory, "bwapi-data", "bin"));
            if (string.Equals(Path.GetFileName(directory.TrimEnd(Path.DirectorySeparatorChar)), "bwapi-data", StringComparison.OrdinalIgnoreCase))
            {
                preferred.Add(Path.Combine(directory, "AI"));
                preferred.Add(Path.Combine(directory, "bin"));
            }
            foreach (string folder in preferred) AddDirect(folder, directory, result, seen);
            ScanRecursive(directory, directory, 0, 6, result, seen);
            return result.OrderBy(x => x.RelativePath, StringComparer.OrdinalIgnoreCase).ToList();
        }

        private static void AddDirect(string folder, string root, List<BotCandidate> result, HashSet<string> seen)
        {
            if (!Directory.Exists(folder)) return;
            AddModules(folder, root, result, seen);
            AddClients(folder, root, result, seen);
        }

        private static void ScanRecursive(string directory, string root, int depth, int maxDepth, List<BotCandidate> result, HashSet<string> seen)
        {
            if (depth > maxDepth) return;
            try
            {
                AddModules(directory, root, result, seen);
                AddClients(directory, root, result, seen);
                foreach (string child in Directory.EnumerateDirectories(directory, "*", SearchOption.TopDirectoryOnly))
                {
                    if (SkippedDirectories.Contains(Path.GetFileName(child))) continue;
                    FileAttributes attributes = File.GetAttributes(child);
                    if ((attributes & FileAttributes.ReparsePoint) != 0) continue;
                    ScanRecursive(child, root, depth + 1, maxDepth, result, seen);
                }
            }
            catch { }
        }

        private static void AddModules(string folder, string root, List<BotCandidate> result, HashSet<string> seen)
        {
            try
            {
                foreach (string file in Directory.EnumerateFiles(folder, "*.dll", SearchOption.TopDirectoryOnly))
                    AddModule(file, root, result, seen);
            }
            catch { }
        }

        private static void AddModule(string file, string root, List<BotCandidate> result, HashSet<string> seen)
        {
            string full = Path.GetFullPath(file);
            if (!seen.Add(full)) return;
            if (!PeInspector.IsX86BwapiAiModule(full)) return;
            AddCandidate(full, root, BotKind.AiModuleDll, result);
        }

        private static bool IsClientFolder(string folder)
        {
            string trimmed = folder.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
            string name = Path.GetFileName(trimmed);
            string parent = Path.GetDirectoryName(trimmed);
            string parentName = string.IsNullOrEmpty(parent) ? "" : Path.GetFileName(parent);
            return string.Equals(parentName, "bwapi-data", StringComparison.OrdinalIgnoreCase)
                && (string.Equals(name, "AI", StringComparison.OrdinalIgnoreCase)
                    || string.Equals(name, "bin", StringComparison.OrdinalIgnoreCase));
        }

        private static void AddClients(string folder, string root, List<BotCandidate> result, HashSet<string> seen)
        {
            if (!IsClientFolder(folder)) return;
            try
            {
                List<string> exes = Directory.EnumerateFiles(folder, "*.exe", SearchOption.TopDirectoryOnly)
                    .OrderBy(x => Path.GetFileName(x), StringComparer.OrdinalIgnoreCase).ToList();
                if (exes.Count > 0)
                {
                    foreach (string file in exes) AddClient(file, root, BotKind.ClientExe, result, seen);
                    return;
                }
                string jar = Directory.EnumerateFiles(folder, "*.jar", SearchOption.TopDirectoryOnly)
                    .OrderByDescending(x => Path.GetFileName(x), StringComparer.OrdinalIgnoreCase).FirstOrDefault();
                if (jar != null) AddClient(jar, root, BotKind.ClientJar, result, seen);
            }
            catch { }
        }

        private static void AddClient(string file, string root, BotKind kind, List<BotCandidate> result, HashSet<string> seen)
        {
            string full = Path.GetFullPath(file);
            if (!seen.Add(full)) return;
            AddCandidate(full, root, kind, result);
        }

        private static void AddCandidate(string full, string root, BotKind kind, List<BotCandidate> result)
        {
            string relative;
            try { relative = full.Substring(root.TrimEnd(Path.DirectorySeparatorChar).Length).TrimStart(Path.DirectorySeparatorChar); }
            catch { relative = Path.GetFileName(full); }
            result.Add(new BotCandidate { Path = full, RelativePath = relative, DisplayName = DisplayNameFor(full), Kind = kind });
        }

        private static string DisplayNameFor(string botPath)
        {
            string full = Path.GetFullPath(botPath);
            string[] parts = full.Split(new[] { Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar }, StringSplitOptions.RemoveEmptyEntries);
            for (int i = 1; i < parts.Length; i++)
            {
                if (string.Equals(parts[i], "bwapi-data", StringComparison.OrdinalIgnoreCase))
                    return parts[i - 1];
            }
            return Path.GetFileNameWithoutExtension(full);
        }

        public static string ResolveWorkingDirectory(string selectedDirectory, string botPath)
        {
            string cursor = selectedDirectory;
            while (!string.IsNullOrEmpty(cursor))
            {
                if (string.Equals(Path.GetFileName(cursor.TrimEnd(Path.DirectorySeparatorChar)), "bwapi-data", StringComparison.OrdinalIgnoreCase))
                {
                    string parent = Path.GetDirectoryName(cursor);
                    if (!string.IsNullOrEmpty(parent)) return parent;
                }
                if (Directory.Exists(Path.Combine(cursor, "bwapi-data"))) return cursor;
                cursor = Path.GetDirectoryName(cursor);
            }
            cursor = Path.GetDirectoryName(botPath);
            while (!string.IsNullOrEmpty(cursor))
            {
                if (string.Equals(Path.GetFileName(cursor.TrimEnd(Path.DirectorySeparatorChar)), "bwapi-data", StringComparison.OrdinalIgnoreCase))
                {
                    string parent = Path.GetDirectoryName(cursor);
                    if (!string.IsNullOrEmpty(parent)) return parent;
                }
                cursor = Path.GetDirectoryName(cursor);
            }
            return selectedDirectory;
        }
    }

    internal static class GameLocator
    {
        public static string Resolve(string selectedRoot)
        {
            string[] candidates = new[]
            {
                Path.Combine(selectedRoot, "x86_64", "StarCraft.exe"),
                Path.Combine(selectedRoot, "StarCraft.exe"),
                Path.Combine(selectedRoot, "x86", "StarCraft.exe")
            };
            foreach (string candidate in candidates)
                if (File.Exists(candidate)) return Path.GetFullPath(candidate);
            return null;
        }

        public static string AutoDetectRoot()
        {
            List<string> candidates = new List<string>();
            string pf86 = Environment.GetEnvironmentVariable("ProgramFiles(x86)");
            string pf = Environment.GetEnvironmentVariable("ProgramFiles");
            if (!string.IsNullOrEmpty(pf86)) candidates.Add(Path.Combine(pf86, "Battle.net", "StarCraft"));
            if (!string.IsNullOrEmpty(pf)) candidates.Add(Path.Combine(pf, "Battle.net", "StarCraft"));
            candidates.Add(@"D:\StarCraft");
            candidates.Add(@"C:\StarCraft");
            foreach (string candidate in candidates)
                if (Directory.Exists(candidate) && Resolve(candidate) != null) return candidate;
            return "";
        }
    }

    internal static class ConfigWriter
    {
        public static void Write(string path, string botDll, bool windowed)
        {
            Paths.EnsureDirectories();
            string text =
                "[ai]\r\n" +
                "ai = " + botDll + "\r\n" +
                "tournament =\r\n\r\n" +
                "[auto_menu]\r\n" +
                "auto_menu = OFF\r\n" +
                "auto_restart = OFF\r\n\r\n" +
                "[config]\r\n" +
                "holiday = OFF\r\n" +
                "shared_memory = ON\r\n\r\n" +
                "[window]\r\n" +
                "windowed = " + (windowed ? "ON" : "OFF") + "\r\n" +
                "left = 40\r\n" +
                "top = 40\r\n" +
                "width = 960\r\n" +
                "height = 720\r\n\r\n" +
                "[starcraft]\r\n" +
                "sound = OFF\r\n";
            File.WriteAllText(path, text, new UTF8Encoding(false));
        }
    }

    internal static class CommandLine
    {
        public static string Quote(string value)
        {
            if (value.Length > 0 && value.IndexOfAny(new[] { ' ', '\t', '\n', '\v', '"' }) < 0) return value;
            StringBuilder result = new StringBuilder();
            result.Append('"');
            int backslashes = 0;
            foreach (char c in value)
            {
                if (c == '\\') backslashes++;
                else if (c == '"')
                {
                    result.Append('\\', backslashes * 2 + 1);
                    result.Append('"');
                    backslashes = 0;
                }
                else
                {
                    result.Append('\\', backslashes);
                    result.Append(c);
                    backslashes = 0;
                }
            }
            result.Append('\\', backslashes * 2);
            result.Append('"');
            return result.ToString();
        }

        public static string Join(IEnumerable<string> args)
        {
            return string.Join(" ", args.Select(Quote).ToArray());
        }
    }

    internal static class StaleClientCleanup
    {
        public static void Run()
        {
            try
            {
                int currentPid = Process.GetCurrentProcess().Id;
                using (ManagementObjectSearcher searcher = new ManagementObjectSearcher(
                    "SELECT ProcessId, ParentProcessId, ExecutablePath, CommandLine FROM Win32_Process WHERE Name = 'java.exe'"))
                {
                    foreach (ManagementObject item in searcher.Get())
                    {
                        try
                        {
                            int pid = Convert.ToInt32(item["ProcessId"]);
                            int parentPid = Convert.ToInt32(item["ParentProcessId"]);
                            string executable = Convert.ToString(item["ExecutablePath"]) ?? "";
                            string commandLine = Convert.ToString(item["CommandLine"]) ?? "";
                            if (pid == currentPid || parentPid == currentPid) continue;
                            bool fromLauncherRuntime = executable.IndexOf("SCR_AI_BATTLE\\LauncherRuntime\\", StringComparison.OrdinalIgnoreCase) >= 0
                                || commandLine.IndexOf("SCR_AI_BATTLE\\LauncherRuntime\\", StringComparison.OrdinalIgnoreCase) >= 0
                                || executable.IndexOf("SCR_AI_BATTLE_Package\\runtime\\jre\\", StringComparison.OrdinalIgnoreCase) >= 0;
                            if (!fromLauncherRuntime) continue;
                            bool parentAlive = true;
                            try { Process.GetProcessById(parentPid); } catch { parentAlive = false; }
                            if (!parentAlive) Process.GetProcessById(pid).Kill();
                        }
                        catch { }
                    }
                }
            }
            catch { }
        }
    }

    internal sealed class MainForm : Form
    {
        private readonly TextBox _botRoot = new TextBox();
        private readonly ComboBox _bots = new ComboBox();
        private readonly Label _botInfo = new Label();
        private readonly TextBox _gameRoot = new TextBox();
        private readonly Label _gameInfo = new Label();
        private readonly CheckBox _multi = new CheckBox();
        private readonly CheckBox _windowed = new CheckBox();
        private readonly Button _launch = new Button();
        private readonly Button _openLogs = new Button();
        private readonly Label _status = new Label();
        private readonly TextBox _log = new TextBox();
        private readonly ComboBox _languageBox = new ComboBox();
        private Label _titleLabel;
        private Label _subtitleLabel;
        private GroupBox _botGroup;
        private Label _botLabel;
        private Button _botBrowse;
        private GroupBox _gameGroup;
        private Label _gameLabel;
        private Button _gameBrowse;
        private readonly List<Process> _runners = new List<Process>();
        private readonly List<Process> _clients = new List<Process>();
        private readonly Dictionary<Process, string> _runnerWorkspaces = new Dictionary<Process, string>();
        private readonly Dictionary<Process, Process> _runnerClients = new Dictionary<Process, Process>();
        private readonly Dictionary<Process, string> _clientWorkspaces = new Dictionary<Process, string>();
        private readonly Dictionary<string, int> _workspaceRefCounts = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
        private readonly HashSet<string> _activeClientWorkspaces = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        private PendingClient _pendingClient;
        private bool _starting;
        private bool _restoring;
        private UiLanguage _languageMode = UiLanguage.Chinese;
        private RuntimeInfo _runtime;

        private sealed class PendingClient
        {
            public readonly BotCandidate Bot;
            public readonly string WorkingDirectory;
            public readonly string BotName;
            public Process Runner;
            public Process ClientProcess;
            public int TargetPid;
            private readonly ManualResetEvent _ready = new ManualResetEvent(false);
            private volatile bool _injected;
            private volatile bool _exited;
            private int _clientStartRequested;

            public PendingClient(BotCandidate bot, string workingDirectory, string botName)
            {
                Bot = bot;
                WorkingDirectory = workingDirectory;
                BotName = botName;
            }

            public bool TryClaimClientStart()
            {
                return Interlocked.Exchange(ref _clientStartRequested, 1) == 0;
            }

            public void MarkInjected(int pid)
            {
                TargetPid = pid;
                _injected = true;
                _ready.Set();
            }

            public void MarkExited()
            {
                _exited = true;
                _ready.Set();
            }

            public bool WaitForInjection(int milliseconds)
            {
                return _ready.WaitOne(milliseconds) && _injected && !_exited;
            }
        }

        public MainForm()
        {
            Text = "SCR AI Battle 1.0 Launcher";
            ClientSize = new Size(760, 626);
            MinimumSize = new Size(776, 665);
            StartPosition = FormStartPosition.CenterScreen;
            BackColor = Color.FromArgb(244, 247, 251);
            Font = new Font("Microsoft YaHei UI", 9F, FontStyle.Regular, GraphicsUnit.Point);
            AutoScaleMode = AutoScaleMode.None;

            Panel header = new Panel();
            header.Dock = DockStyle.Top;
            header.Height = 88;
            header.BackColor = Color.FromArgb(24, 40, 59);
            Controls.Add(header);
            _titleLabel = new Label();
            _titleLabel.Text = "SCR AI Battle 1.0";
            _titleLabel.ForeColor = Color.White;
            _titleLabel.Font = new Font("Microsoft YaHei UI", 17F, FontStyle.Bold, GraphicsUnit.Point);
            _titleLabel.AutoSize = true;
            _titleLabel.Location = new Point(22, 9);
            header.Controls.Add(_titleLabel);
            _subtitleLabel = new Label();
            _subtitleLabel.Text = "";
            _subtitleLabel.ForeColor = Color.FromArgb(202, 216, 232);
            _subtitleLabel.AutoSize = true;
            _subtitleLabel.Location = new Point(24, 51);
            header.Controls.Add(_subtitleLabel);
            _languageBox.DropDownStyle = ComboBoxStyle.DropDownList;
            _languageBox.Items.AddRange(new object[] { "中文", "English" });
            _languageBox.SelectedIndex = 0;
            _languageBox.Location = new Point(628, 18);
            _languageBox.Size = new Size(108, 26);
            _languageBox.Anchor = AnchorStyles.Top | AnchorStyles.Right;
            _languageBox.SelectedIndexChanged += delegate
            {
                if (_restoring) return;
                _languageMode = _languageBox.SelectedIndex == 1 ? UiLanguage.English : UiLanguage.Chinese;
                ApplyLanguage();
                SaveSelections();
            };
            header.Controls.Add(_languageBox);

            _botGroup = MakeGroup("", 18, 104, 724, 150);
            GroupBox botGroup = _botGroup;
            _botLabel = MakeLabel("", 16, 26);
            botGroup.Controls.Add(_botLabel);
            ConfigurePathBox(_botRoot, 16, 48, 588);
            botGroup.Controls.Add(_botRoot);
            _botBrowse = MakeBrowse("", 614, 46, 94);
            Button botBrowse = _botBrowse;
            botBrowse.Click += delegate { BrowseBot(); };
            botGroup.Controls.Add(botBrowse);
            _botInfo.Text = "尚未选择机器人目录";
            _botInfo.ForeColor = Color.FromArgb(92, 105, 120);
            _botInfo.AutoSize = true;
            _botInfo.Location = new Point(16, 82);
            botGroup.Controls.Add(_botInfo);
            _bots.DropDownStyle = ComboBoxStyle.DropDownList;
            _bots.Location = new Point(16, 106);
            _bots.Size = new Size(692, 28);
            _bots.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;
            _bots.SelectedIndexChanged += delegate { UpdateStatus(); };
            botGroup.Controls.Add(_bots);
            Controls.Add(botGroup);

            _gameGroup = MakeGroup("", 18, 264, 724, 126);
            GroupBox gameGroup = _gameGroup;
            _gameLabel = MakeLabel("", 16, 26);
            gameGroup.Controls.Add(_gameLabel);
            ConfigurePathBox(_gameRoot, 16, 48, 588);
            gameGroup.Controls.Add(_gameRoot);
            _gameBrowse = MakeBrowse("", 614, 46, 94);
            Button gameBrowse = _gameBrowse;
            gameBrowse.Click += delegate { BrowseGame(); };
            gameGroup.Controls.Add(gameBrowse);
            _gameInfo.Text = "尚未选择游戏目录";
            _gameInfo.ForeColor = Color.FromArgb(92, 105, 120);
            _gameInfo.AutoSize = true;
            _gameInfo.Location = new Point(16, 86);
            gameGroup.Controls.Add(_gameInfo);
            Controls.Add(gameGroup);

            _multi.Text = "允许多开（已有游戏进程时启动独立实例）";
            _multi.Location = new Point(24, 402);
            _multi.AutoSize = true;
            Controls.Add(_multi);
            _windowed.Text = "以窗口化方式打开";
            _windowed.Location = new Point(400, 402);
            _windowed.AutoSize = true;
            _windowed.Checked = true;
            _windowed.CheckedChanged += delegate { if (!_restoring) SaveSelections(); };
            Controls.Add(_windowed);

            _launch.Text = "启动";
            _launch.Location = new Point(22, 438);
            _launch.Size = new Size(176, 42);
            _launch.FlatStyle = FlatStyle.Flat;
            _launch.FlatAppearance.BorderSize = 0;
            _launch.BackColor = Color.FromArgb(23, 119, 255);
            _launch.ForeColor = Color.White;
            _launch.Font = new Font("Microsoft YaHei UI", 10F, FontStyle.Bold, GraphicsUnit.Point);
            _launch.Cursor = Cursors.Hand;
            _launch.Click += delegate { StartLaunch(); };
            Controls.Add(_launch);

            _openLogs.Text = "打开日志目录";
            _openLogs.Location = new Point(212, 440);
            _openLogs.Size = new Size(124, 38);
            _openLogs.FlatStyle = FlatStyle.Flat;
            _openLogs.FlatAppearance.BorderColor = Color.FromArgb(190, 200, 213);
            _openLogs.BackColor = Color.White;
            _openLogs.Click += delegate { OpenLogs(); };
            Controls.Add(_openLogs);

            _status.Text = "就绪";
            _status.AutoSize = true;
            _status.Font = new Font("Microsoft YaHei UI", 9F, FontStyle.Bold, GraphicsUnit.Point);
            _status.ForeColor = Color.FromArgb(48, 128, 88);
            _status.Location = new Point(360, 454);
            Controls.Add(_status);

            _log.Multiline = true;
            _log.ReadOnly = true;
            _log.ScrollBars = ScrollBars.Vertical;
            _log.BackColor = Color.FromArgb(15, 23, 42);
            _log.ForeColor = Color.FromArgb(216, 227, 240);
            _log.Font = new Font("Consolas", 9F, FontStyle.Regular, GraphicsUnit.Point);
            _log.Location = new Point(22, 494);
            _log.Size = new Size(716, 114);
            _log.Anchor = AnchorStyles.Top | AnchorStyles.Bottom | AnchorStyles.Left | AnchorStyles.Right;
            Controls.Add(_log);

            ApplyLanguage();
            Load += delegate { StaleClientCleanup.Run(); RestoreSelections(); };
            FormClosing += OnClosing;
        }

        private static GroupBox MakeGroup(string text, int x, int y, int width, int height)
        {
            GroupBox group = new GroupBox();
            group.Text = text;
            group.Location = new Point(x, y);
            group.Size = new Size(width, height);
            group.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;
            group.BackColor = Color.White;
            return group;
        }

        private static Label MakeLabel(string text, int x, int y)
        {
            Label label = new Label();
            label.Text = text;
            label.AutoSize = true;
            label.Location = new Point(x, y);
            return label;
        }

        private static void ConfigurePathBox(TextBox box, int x, int y, int width)
        {
            box.ReadOnly = true;
            box.Location = new Point(x, y);
            box.Size = new Size(width, 28);
            box.BackColor = Color.FromArgb(248, 250, 252);
            box.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;
        }

        private static Button MakeBrowse(string text, int x, int y, int width)
        {
            Button button = new Button();
            button.Text = text;
            button.Location = new Point(x, y);
            button.Size = new Size(width, 31);
            button.FlatStyle = FlatStyle.Flat;
            button.FlatAppearance.BorderColor = Color.FromArgb(190, 200, 213);
            button.BackColor = Color.White;
            button.Anchor = AnchorStyles.Top | AnchorStyles.Right;
            return button;
        }

        private string L(string chinese, string english)
        {
            return _languageMode == UiLanguage.English ? english : chinese;
        }

        private void ApplyLanguage()
        {
            Text = L("SCR AI Battle 1.0 启动器", "SCR AI Battle 1.0 Launcher");
            _titleLabel.Text = "SCR AI Battle 1.0";
            _subtitleLabel.Text = L(
                "选择机器人目录与重制版根目录，自动拉起游戏并加载 BWAPI 4.4 DLL 或 EXE/JAR 客户端",
                "Select bot and game folders; launch BWAPI 4.4 DLL or EXE/JAR bots");
            _botGroup.Text = L("机器人目录", "Bot directory");
            _botLabel.Text = L("包含 bwapi-data\\AI 或 bwapi-data\\bin 的目录", "Folder containing bwapi-data\\AI or bwapi-data\\bin");
            _botBrowse.Text = L("浏览...", "Browse...");
            _gameGroup.Text = L("星际争霸：重制版目录", "StarCraft: Remastered directory");
            _gameLabel.Text = L("可选择安装根目录，或直接选择 x86_64 / x86 目录", "Select install root, or the x86_64 / x86 folder");
            _gameBrowse.Text = L("浏览...", "Browse...");
            _multi.Text = L("允许多开（已有游戏进程时启动独立实例）", "Allow multiple instances when another game is running");
            _windowed.Text = L("以窗口化方式打开", "Open in windowed mode");
            _launch.Text = L("启动", "Start");
            _openLogs.Text = L("打开日志目录", "Open logs");
            _languageBox.AccessibleName = L("界面语言", "Interface language");
            RefreshSelectionInfo();
            UpdateStatus();
        }

        private void RefreshSelectionInfo()
        {
            if (string.IsNullOrEmpty(_botRoot.Text))
            {
                _botInfo.Text = L("尚未选择机器人目录", "No bot directory selected");
                _botInfo.ForeColor = Color.FromArgb(92, 105, 120);
            }
            else if (_bots.Items.Count > 0)
            {
                int dllCount = _bots.Items.OfType<BotCandidate>().Count(x => x.Kind == BotKind.AiModuleDll);
                int clientCount = _bots.Items.Count - dllCount;
                _botInfo.Text = string.Format(L(
                    "检测到 {0} 个机器人：DLL {1}，EXE/JAR 客户端 {2}",
                    "Detected {0} bots: {1} DLL, {2} EXE/JAR clients"), _bots.Items.Count, dllCount, clientCount);
                _botInfo.ForeColor = Color.FromArgb(35, 128, 84);
            }
            else
            {
                _botInfo.Text = L(
                    "未找到可注入的 32 位 BWAPI DLL，也未找到 bwapi-data\\AI 或 bin 下的 EXE/JAR 客户端",
                    "No injectable 32-bit BWAPI DLL or EXE/JAR client was found in bwapi-data\\AI or bin");
                _botInfo.ForeColor = Color.FromArgb(194, 65, 65);
            }
            if (string.IsNullOrEmpty(_gameRoot.Text))
            {
                _gameInfo.Text = L("尚未选择游戏目录", "No game directory selected");
                _gameInfo.ForeColor = Color.FromArgb(92, 105, 120);
            }
            else
            {
                string exe = GameLocator.Resolve(_gameRoot.Text);
                if (exe != null)
                {
                    _gameInfo.Text = "StarCraft.exe: " + exe;
                    _gameInfo.ForeColor = Color.FromArgb(35, 128, 84);
                }
                else
                {
                    _gameInfo.Text = L(
                        "该目录中未找到 StarCraft.exe（支持根目录、x86_64 或 x86）",
                        "StarCraft.exe was not found (install root, x86_64 or x86 is supported)");
                    _gameInfo.ForeColor = Color.FromArgb(194, 65, 65);
                }
            }
        }

        private void RestoreSelections()
        {
            string bot = "";
            string game = "";
            bool windowed = true;
            string language = "Chinese";
            try
            {
                if (File.Exists(Paths.SettingsFile))
                {
                    string[] lines = File.ReadAllLines(Paths.SettingsFile);
                    if (lines.Length > 0) bot = Encoding.UTF8.GetString(Convert.FromBase64String(lines[0]));
                    if (lines.Length > 1) game = Encoding.UTF8.GetString(Convert.FromBase64String(lines[1]));
                    if (lines.Length > 2) Boolean.TryParse(lines[2], out windowed);
                    if (lines.Length > 3) language = lines[3].Trim();
                }
            }
            catch { }
            _languageMode = string.Equals(language, "English", StringComparison.OrdinalIgnoreCase)
                ? UiLanguage.English : UiLanguage.Chinese;
            _restoring = true;
            _languageBox.SelectedIndex = _languageMode == UiLanguage.English ? 1 : 0;
            _windowed.Checked = windowed;
            _restoring = false;
            ApplyLanguage();
            if (Directory.Exists(bot)) SetBotDirectory(bot);
            if (Directory.Exists(game)) SetGameDirectory(game);
            else
            {
                string detected = GameLocator.AutoDetectRoot();
                if (!string.IsNullOrEmpty(detected)) SetGameDirectory(detected);
            }
            UpdateStatus();
        }

        private void SaveSelections()
        {
            try
            {
                Paths.EnsureDirectories();
                string a = Convert.ToBase64String(Encoding.UTF8.GetBytes(_botRoot.Text));
                string b = Convert.ToBase64String(Encoding.UTF8.GetBytes(_gameRoot.Text));
                File.WriteAllLines(Paths.SettingsFile, new[] { a, b, _windowed.Checked ? "True" : "False", _languageMode == UiLanguage.English ? "English" : "Chinese" }, Encoding.ASCII);
            }
            catch { }
        }

        private void BrowseBot()
        {
            using (FolderBrowserDialog dialog = new FolderBrowserDialog())
            {
                dialog.Description = L("选择机器人目录（例如包含 bwapi-data 的目录）", "Select a bot directory (for example one containing bwapi-data)");
                dialog.ShowNewFolderButton = false;
                if (Directory.Exists(_botRoot.Text)) dialog.SelectedPath = _botRoot.Text;
                if (dialog.ShowDialog(this) == DialogResult.OK) SetBotDirectory(dialog.SelectedPath);
            }
        }

        private void SetBotDirectory(string directory)
        {
            _botRoot.Text = Path.GetFullPath(directory);
            _bots.Items.Clear();
            List<BotCandidate> found = BotDiscovery.Find(_botRoot.Text);
            foreach (BotCandidate candidate in found) _bots.Items.Add(candidate);
            if (_bots.Items.Count > 0) _bots.SelectedIndex = 0;
            RefreshSelectionInfo();
            SaveSelections();
            UpdateStatus();
        }

        private void BrowseGame()
        {
            using (FolderBrowserDialog dialog = new FolderBrowserDialog())
            {
                dialog.Description = L("选择星际争霸：重制版安装根目录（包含 x86_64 或 StarCraft.exe）", "Select the StarCraft: Remastered install folder (containing x86_64 or StarCraft.exe)");
                dialog.ShowNewFolderButton = false;
                if (Directory.Exists(_gameRoot.Text)) dialog.SelectedPath = _gameRoot.Text;
                if (dialog.ShowDialog(this) == DialogResult.OK) SetGameDirectory(dialog.SelectedPath);
            }
        }

        private void SetGameDirectory(string directory)
        {
            _gameRoot.Text = Path.GetFullPath(directory);
            RefreshSelectionInfo();
            SaveSelections();
            UpdateStatus();
        }

        private void UpdateStatus()
        {
            int active = ActiveRunnerCount();
            bool ready = SelectedBot() != null && GameLocator.Resolve(_gameRoot.Text) != null;
            _launch.Enabled = ready && !_starting;
            _launch.BackColor = ready ? Color.FromArgb(23, 119, 255) : Color.FromArgb(160, 172, 186);
            if (_starting && _pendingClient != null) SetStatus(L("正在等待机器人连接...", "Waiting for bot connection..."), Color.FromArgb(20, 105, 210));
            else if (_starting) SetStatus(L("正在启动游戏并加载机器人...", "Starting game and bot..."), Color.FromArgb(20, 105, 210));
            else if (active > 0) SetStatus(L("运行中（" + active + "）", "Running (" + active + ")"), Color.FromArgb(20, 105, 210));
            else if (ready) SetStatus(L("就绪", "Ready"), Color.FromArgb(48, 128, 88));
            else SetStatus(L("就绪", "Ready"), Color.FromArgb(92, 105, 120));
        }

        private int ActiveRunnerCount()
        {
            _runners.RemoveAll(delegate(Process process) { return process.HasExited; });
            return _runners.Count;
        }

        private BotCandidate SelectedBot()
        {
            return _bots.SelectedItem as BotCandidate;
        }

        private void SetStatus(string text, Color color)
        {
            _status.Text = text;
            _status.ForeColor = color;
        }

        private void AppendLog(string text)
        {
            if (IsDisposed) return;
            if (InvokeRequired)
            {
                BeginInvoke(new Action<string>(AppendLog), text);
                return;
            }
            if (!string.IsNullOrEmpty(text)) _log.AppendText(text + Environment.NewLine);
        }

        private static int ExtractPid(string line)
        {
            int marker = line.IndexOf("pid=", StringComparison.OrdinalIgnoreCase);
            if (marker < 0) return 0;
            int start = marker + 4;
            int end = start;
            while (end < line.Length && char.IsDigit(line[end])) end++;
            int pid;
            return end > start && int.TryParse(line.Substring(start, end - start), out pid) ? pid : 0;
        }

        private string CreateIsolatedClientWorkspace(BotCandidate bot, string originalWorking)
        {
            string leaf = Path.GetFileName(originalWorking.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar));
            if (string.IsNullOrEmpty(leaf)) leaf = bot.DisplayName;
            string root = Path.Combine(Paths.InstancesDirectory,
                DateTime.Now.ToString("yyyyMMdd-HHmmss-fff") + "-" + Guid.NewGuid().ToString("N").Substring(0, 6), leaf);
            CopyDirectoryWithoutWrite(originalWorking, root);
            Directory.CreateDirectory(Path.Combine(root, "bwapi-data", "write"));
            return Path.GetFullPath(root);
        }

        private static void CopyDirectoryWithoutWrite(string source, string destination)
        {
            string sourceFull = Path.GetFullPath(source).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
            Directory.CreateDirectory(destination);
            foreach (string file in Directory.EnumerateFiles(sourceFull, "*", SearchOption.TopDirectoryOnly))
                File.Copy(file, Path.Combine(destination, Path.GetFileName(file)), false);
            foreach (string directory in Directory.EnumerateDirectories(sourceFull, "*", SearchOption.TopDirectoryOnly))
            {
                string full = Path.GetFullPath(directory);
                if (string.Equals(Path.GetFileName(full), "write", StringComparison.OrdinalIgnoreCase)
                    && string.Equals(Path.GetFileName(Path.GetDirectoryName(full)), "bwapi-data", StringComparison.OrdinalIgnoreCase)) continue;
                if ((File.GetAttributes(full) & FileAttributes.ReparsePoint) != 0) continue;
                CopyDirectoryWithoutWrite(full, Path.Combine(destination, Path.GetFileName(full)));
            }
        }

        private void StartLaunch()
        {
            BotCandidate bot = SelectedBot();
            string game = GameLocator.Resolve(_gameRoot.Text);
            if (bot == null || game == null) return;
            bool existingGame = ActiveRunnerCount() > 0 || Process.GetProcessesByName("StarCraft").Length > 0;
            if (existingGame && !_multi.Checked)
            {
                SetStatus(L("已有游戏在运行，请勾选“允许多开”", "A game is already running; enable Allow multiple instances"), Color.FromArgb(194, 65, 65));
                MessageBox.Show(this,
                    L("检测到已有星际争霸进程正在运行。\n\n如果要同时启动另一个独立游戏实例，请先勾选“允许多开”。", "A StarCraft process is already running.\n\nSelect Allow multiple instances before launching another independent game."),
                    L("需要勾选“允许多开”", "Allow multiple instances required"), MessageBoxButtons.OK, MessageBoxIcon.Warning);
                return;
            }
            bool isClient = bot.IsClient;
            string reservedClientWorkspace = null;
            try
            {
                Paths.EnsureDirectories();
                _starting = true;
                UpdateStatus();
                string runtimeMessage;
                _runtime = RuntimeProvisioner.EnsureRuntime(out runtimeMessage);
                AppendLog("[runtime] " + runtimeMessage);
                string working = BotDiscovery.ResolveWorkingDirectory(_botRoot.Text, bot.Path);
                if (isClient)
                {
                    if (_activeClientWorkspaces.Contains(working))
                    {
                        string original = working;
                        working = CreateIsolatedClientWorkspace(bot, original);
                        AppendLog(L("[isolated] 并发客户端使用独立工作目录：", "[isolated] Using a separate workspace for the concurrent client: ") + working);
                    }
                    _activeClientWorkspaces.Add(working);
                    _workspaceRefCounts[working] = (_workspaceRefCounts.ContainsKey(working) ? _workspaceRefCounts[working] : 0) + 1;
                    reservedClientWorkspace = working;
                }
                string botName = Path.GetFileNameWithoutExtension(bot.Path);
                string stamp = DateTime.Now.ToString("yyyyMMdd-HHmmss-fff");
                string configPath = Path.Combine(Paths.ConfigsDirectory, stamp + "-" + botName + ".ini");
                ConfigWriter.Write(configPath, isClient ? "" : bot.Path, _windowed.Checked);
                string logPath = Path.Combine(Paths.LogsDirectory, stamp + "-" + botName + ".run.jsonl");
                List<string> args = new List<string>();
                args.Add("-u");
                args.Add("-m");
                args.Add("bwrapi_bwapi.launcher");
                args.Add("run");
                if (!isClient) args.Add(bot.Path);
                args.Add("--directory");
                args.Add(working);
                args.Add("--game");
                args.Add(game);
                args.Add("--log");
                args.Add(logPath);
                bool multiInstance = _multi.Checked;
                if (multiInstance) args.Add("--multi-instance");

                ProcessStartInfo start = new ProcessStartInfo();
                start.FileName = _runtime.PythonExe;
                start.Arguments = CommandLine.Join(args);
                start.WorkingDirectory = _runtime.Root;
                start.UseShellExecute = false;
                start.CreateNoWindow = true;
                start.RedirectStandardOutput = true;
                start.RedirectStandardError = true;
                start.StandardOutputEncoding = Encoding.UTF8;
                start.StandardErrorEncoding = Encoding.UTF8;
                start.EnvironmentVariables["BWAPI_CONFIG_INI"] = configPath;
                start.EnvironmentVariables["PYTHONUTF8"] = "1";
                start.EnvironmentVariables["PYTHONIOENCODING"] = "utf-8";

                PendingClient pending = isClient ? new PendingClient(bot, working, botName) : null;
                Process runner = new Process();
                runner.StartInfo = start;
                runner.EnableRaisingEvents = true;
                runner.OutputDataReceived += delegate(object sender, DataReceivedEventArgs e)
                {
                    if (e.Data == null) return;
                    AppendLog("[" + botName + "] " + e.Data);
                    if (pending != null && e.Data.IndexOf("[Injected]", StringComparison.OrdinalIgnoreCase) >= 0)
                    {
                        int pid = ExtractPid(e.Data);
                        if (pid > 0) pending.MarkInjected(pid);
                    }
                };
                runner.ErrorDataReceived += delegate(object sender, DataReceivedEventArgs e)
                {
                    if (!string.IsNullOrEmpty(e.Data)) AppendLog("[" + botName + ":stderr] " + e.Data);
                };
                runner.Exited += delegate(object sender, EventArgs eventArgs)
                {
                    if (pending != null) pending.MarkExited();
                    RunnerExited(sender, eventArgs);
                };
                AppendLog("[bot] " + bot.KindLabel + ": " + bot.Path);
                AppendLog("[working] " + working);
                AppendLog("[game] " + game);
                AppendLog("[config] " + configPath);
                AppendLog("[run log] " + logPath);
                runner.Start();
                _runners.Add(runner);
                if (pending != null)
                {
                    pending.Runner = runner;
                    _runnerWorkspaces[runner] = working;
                    _pendingClient = pending;
                }
                runner.BeginOutputReadLine();
                runner.BeginErrorReadLine();
                if (pending != null)
                {
                    ThreadPool.QueueUserWorkItem(delegate
                    {
                        if (!pending.WaitForInjection(90000))
                        {
                            try { if (!IsDisposed) BeginInvoke(new Action(delegate { CompleteClientLaunch(pending, false, L("等待 BWRAPI 服务器注入超时或游戏已退出", "Timed out waiting for BWRAPI server injection, or the game exited")); })); }
                            catch { }
                            return;
                        }
                        try
                        {
                            if (!IsDisposed)
                            {
                                BeginInvoke(new Action(delegate
                                {
                                    if (pending.TryClaimClientStart()) StartClientProcess(pending);
                                }));
                            }
                        }
                        catch { }
                    });
                }
                if (pending == null) _starting = false;
                UpdateStatus();
            }
            catch (Exception error)
            {
                if (!string.IsNullOrEmpty(reservedClientWorkspace))
                    ReleaseWorkspaceReference(reservedClientWorkspace);
                _pendingClient = null;
                _starting = false;
                AppendLog("[error] " + error.Message);
                SetStatus(L("启动失败", "Launch failed"), Color.FromArgb(194, 65, 65));
                MessageBox.Show(this, error.Message, L("启动失败", "Launch failed"), MessageBoxButtons.OK, MessageBoxIcon.Error);
                UpdateStatus();
            }
        }

        private static bool UsesPurpleWaveRuntime(BotCandidate bot)
        {
            return bot.Kind == BotKind.ClientExe
                && string.Equals(Path.GetFileName(bot.Path), "PurpleWaveSCHNAIL.exe", StringComparison.OrdinalIgnoreCase);
        }

        private void StartClientProcess(PendingClient pending)
        {
            try
            {
                Thread.Sleep(250);
                string javaExe = JavaRuntime.Find(_runtime);
                string jarPath = pending.Bot.Kind == BotKind.ClientJar ? pending.Bot.Path : null;
                if (UsesPurpleWaveRuntime(pending.Bot))
                {
                    string companionJar = Path.Combine(Path.GetDirectoryName(pending.Bot.Path), "PurpleWave.jar");
                    if (File.Exists(companionJar)) jarPath = companionJar;
                }
                ProcessStartInfo start = new ProcessStartInfo();
                start.WorkingDirectory = pending.WorkingDirectory;
                start.UseShellExecute = false;
                start.CreateNoWindow = true;
                start.RedirectStandardOutput = true;
                start.RedirectStandardError = true;
                start.StandardOutputEncoding = Encoding.UTF8;
                start.StandardErrorEncoding = Encoding.UTF8;
                if (!string.IsNullOrEmpty(jarPath))
                {
                    if (string.IsNullOrEmpty(javaExe))
                        throw new InvalidOperationException(L("未找到 Java 运行时，无法启动 JAR 机器人。请安装 Java 或使用带内置 JRE 的启动器。", "Java runtime was not found, so the JAR bot cannot start. Install Java or use the launcher with the bundled JRE."));
                    start.FileName = javaExe;
                    List<string> javaArgs = new List<string>();
                    if (UsesPurpleWaveRuntime(pending.Bot))
                    {
                        javaArgs.Add("-XX:MaxGCPauseMillis=15");
                        javaArgs.Add("-Xms1536m");
                        javaArgs.Add("-Xmx2048m");
                        javaArgs.Add("-XX:+AlwaysPreTouch");
                        javaArgs.Add("--add-opens=java.base/java.nio=ALL-UNNAMED");
                    }
                    javaArgs.Add("-jar");
                    javaArgs.Add(jarPath);
                    start.Arguments = CommandLine.Join(javaArgs);
                }
                else
                {
                    start.FileName = pending.Bot.Path;
                    start.Arguments = "";
                }
                JavaRuntime.ConfigureEnvironment(start, javaExe);

                Process client = new Process();
                client.StartInfo = start;
                client.EnableRaisingEvents = true;
                client.OutputDataReceived += delegate(object sender, DataReceivedEventArgs e)
                {
                    if (e.Data != null) AppendLog("[" + pending.BotName + ":client] " + e.Data);
                };
                client.ErrorDataReceived += delegate(object sender, DataReceivedEventArgs e)
                {
                    if (!string.IsNullOrEmpty(e.Data)) AppendLog("[" + pending.BotName + ":client:stderr] " + e.Data);
                };
                client.Exited += delegate(object sender, EventArgs eventArgs)
                {
                    Process finished = sender as Process;
                    if (finished == null) return;
                    int code = 0;
                    try { finished.WaitForExit(); code = finished.ExitCode; } catch { }
                    if (!IsDisposed) BeginInvoke(new Action(delegate
                    {
                        _clients.Remove(finished);
                        string clientWorkspace;
                        if (_clientWorkspaces.TryGetValue(finished, out clientWorkspace))
                        {
                            _clientWorkspaces.Remove(finished);
                            ReleaseWorkspaceReference(clientWorkspace);
                        }
                        Process ownerRunner = null;
                        foreach (KeyValuePair<Process, Process> pair in _runnerClients)
                        {
                            if (pair.Value == finished)
                            {
                                ownerRunner = pair.Key;
                                break;
                            }
                        }
                        if (ownerRunner != null) _runnerClients.Remove(ownerRunner);
                        AppendLog(L("[client exit] ", "[client exit] ") + pending.BotName + L(" 退出码 ", " exit code ") + code);
                    }));
                };
                AppendLog("[client] " + start.FileName + " " + start.Arguments);
                client.Start();
                pending.ClientProcess = client;
                _clients.Add(client);
                if (pending.Runner != null) _runnerClients[pending.Runner] = client;
                _clientWorkspaces[client] = pending.WorkingDirectory;
                _workspaceRefCounts[pending.WorkingDirectory] = (_workspaceRefCounts.ContainsKey(pending.WorkingDirectory) ? _workspaceRefCounts[pending.WorkingDirectory] : 0) + 1;
                client.BeginOutputReadLine();
                client.BeginErrorReadLine();
                ThreadPool.QueueUserWorkItem(delegate
                {
                    bool connected = WaitForClientConnected(pending, 20000);
                    try
                    {
                        if (!IsDisposed)
                            BeginInvoke(new Action(delegate
                            {
                                CompleteClientLaunch(pending, connected,
                                    connected ? "" : L("客户端未在 20 秒内连接到本实例的 BWRAPI 服务器（游戏 PID " + pending.TargetPid + "）", "The client did not connect to this instance's BWRAPI server within 20 seconds (game PID " + pending.TargetPid + ")"));
                            }));
                    }
                    catch { }
                });
            }
            catch (Exception error)
            {
                CompleteClientLaunch(pending, false, error.Message);
            }
        }

        private static bool WaitForClientConnected(PendingClient pending, int timeoutMilliseconds)
        {
            string statusPath = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                "BWRAPI", pending.TargetPid.ToString(), "bwrapi_bwapi.status.jsonl");
            DateTime deadline = DateTime.UtcNow.AddMilliseconds(timeoutMilliseconds);
            while (DateTime.UtcNow < deadline)
            {
                if (pending.ClientProcess != null && pending.ClientProcess.HasExited) return false;
                if (pending.Runner != null && pending.Runner.HasExited) return false;
                try
                {
                    if (File.Exists(statusPath))
                    {
                        string[] lines;
                        using (FileStream stream = new FileStream(statusPath, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                        using (StreamReader reader = new StreamReader(stream, Encoding.UTF8))
                            lines = reader.ReadToEnd().Split(new[] { '\r', '\n' }, StringSplitOptions.RemoveEmptyEntries);
                        for (int i = lines.Length - 1; i >= 0; i--)
                        {
                            if (lines[i].IndexOf("\"connected\":", StringComparison.OrdinalIgnoreCase) >= 0)
                            {
                                if (lines[i].IndexOf("\"connected\":true", StringComparison.OrdinalIgnoreCase) >= 0) return true;
                                break;
                            }
                        }
                    }
                }
                catch { }
                Thread.Sleep(100);
            }
            return false;
        }

        private void CompleteClientLaunch(PendingClient pending, bool connected, string message)
        {
            if (_pendingClient == pending)
            {
                _pendingClient = null;
                _starting = false;
            }
            if (connected)
                AppendLog("[connected] " + pending.BotName + L(" 已连接到游戏 PID ", " connected to game PID ") + pending.TargetPid);
            else
                AppendLog("[client error] " + message);
            UpdateStatus();
            if (!connected)
            {
                SetStatus(L("客户端连接失败", "Client connection failed"), Color.FromArgb(194, 65, 65));
                MessageBox.Show(this, message, L("客户端连接失败", "Client connection failed"), MessageBoxButtons.OK, MessageBoxIcon.Error);
            }
        }

        private void ReleaseWorkspaceReference(string workspace)
        {
            int count;
            if (!_workspaceRefCounts.TryGetValue(workspace, out count)) return;
            if (count <= 1)
            {
                _workspaceRefCounts.Remove(workspace);
                _activeClientWorkspaces.Remove(workspace);
            }
            else
            {
                _workspaceRefCounts[workspace] = count - 1;
            }
        }

        private void RunnerExited(object sender, EventArgs e)
        {
            Process process = sender as Process;
            if (process == null) return;
            try { process.WaitForExit(); } catch { }
            int code = process.ExitCode;
            if (!IsDisposed) BeginInvoke(new Action(delegate { FinishRun(process, code); }));
        }

        private void FinishRun(Process process, int code)
        {
            _runners.Remove(process);
            Process client;
            if (_runnerClients.TryGetValue(process, out client))
            {
                _runnerClients.Remove(process);
                try
                {
                    if (!client.HasExited)
                    {
                        client.Kill();
                        AppendLog(L("[client stop] 游戏已退出，结束对应客户端进程", "[client stop] Game exited; terminating its client process"));
                    }
                }
                catch { }
            }
            string workspace;
            if (_runnerWorkspaces.TryGetValue(process, out workspace))
            {
                _runnerWorkspaces.Remove(process);
                ReleaseWorkspaceReference(workspace);
            }
            if (_pendingClient != null && _pendingClient.Runner == process)
            {
                _pendingClient = null;
                _starting = false;
            }
            AppendLog(L("[exit] BWRAPI launcher 退出码 ", "[exit] BWRAPI launcher exit code ") + code);
            UpdateStatus();
            if (ActiveRunnerCount() == 0 && code != 0)
                SetStatus(L("启动或运行失败（退出码 " + code + "）", "Launch or run failed (exit code " + code + ")"), Color.FromArgb(194, 65, 65));
        }

        private void OpenLogs()
        {
            Paths.EnsureDirectories();
            Process.Start(new ProcessStartInfo("explorer.exe", Paths.LogsDirectory) { UseShellExecute = true });
        }

        private void OnClosing(object sender, FormClosingEventArgs e)
        {
            if (ActiveRunnerCount() > 0)
            {
                DialogResult answer = MessageBox.Show(this,
                    L("启动器仍在管理游戏运行。关闭本窗口不会关闭已拉起的游戏。确定退出启动器吗？", "The launcher is managing running games. Closing this window will not close those games. Exit the launcher?"),
                    L("退出启动器", "Exit launcher"), MessageBoxButtons.YesNo, MessageBoxIcon.Question);
                if (answer != DialogResult.Yes) e.Cancel = true;
            }
        }
    }

    internal static class SelfCheck
    {
        public static int Run(string botDirectory, string gameRoot, string resultFile)
        {
            StringBuilder report = new StringBuilder();
            try
            {
                Paths.EnsureDirectories();
                string runtimeMessage;
                RuntimeInfo runtime = RuntimeProvisioner.EnsureRuntime(out runtimeMessage);
                List<BotCandidate> bots = BotDiscovery.Find(botDirectory);
                string game = GameLocator.Resolve(gameRoot);
                report.AppendLine("runtime_source=" + runtime.Source);
                report.AppendLine("runtime_root=" + runtime.Root);
                report.AppendLine("runtime_message=" + runtimeMessage);
                report.AppendLine("bots=" + bots.Count);
                int dllCount = bots.Count(x => x.Kind == BotKind.AiModuleDll);
                int exeCount = bots.Count(x => x.Kind == BotKind.ClientExe);
                int jarCount = bots.Count(x => x.Kind == BotKind.ClientJar);
                report.AppendLine("bot_counts=dll:" + dllCount + ",exe:" + exeCount + ",jar:" + jarCount);
                string javaExe = JavaRuntime.Find(runtime);
                report.AppendLine("java=" + (javaExe ?? "NOT_FOUND"));
                foreach (BotCandidate bot in bots)
                    report.AppendLine("bot=" + bot.Path + "|kind=" + bot.KindLabel + "|label=" + bot.ToString() + "|" + BotDiscovery.ResolveWorkingDirectory(botDirectory, bot.Path));
                report.AppendLine("game=" + (game ?? "NOT_FOUND"));
                if (bots.Count == 0 || game == null)
                {
                    File.WriteAllText(resultFile, report.ToString(), new UTF8Encoding(false));
                    return 2;
                }
                BotCandidate doctorBot = bots.FirstOrDefault(x => x.Kind == BotKind.AiModuleDll)
                    ?? bots.FirstOrDefault(x => x.Kind == BotKind.ClientExe);
                ConfigWriter.Write(Paths.ConfigFile, doctorBot != null && doctorBot.Kind == BotKind.AiModuleDll ? doctorBot.Path : "", true);
                List<string> doctorArgs = new List<string> { "-u", "-m", "bwrapi_bwapi.launcher", "doctor" };
                if (doctorBot != null) doctorArgs.Add(doctorBot.Path);
                ProcessStartInfo start = new ProcessStartInfo();
                start.FileName = runtime.PythonExe;
                start.Arguments = CommandLine.Join(doctorArgs);
                start.WorkingDirectory = runtime.Root;
                start.UseShellExecute = false;
                start.CreateNoWindow = true;
                start.RedirectStandardOutput = true;
                start.RedirectStandardError = true;
                start.StandardOutputEncoding = Encoding.UTF8;
                start.StandardErrorEncoding = Encoding.UTF8;
                start.EnvironmentVariables["BWAPI_CONFIG_INI"] = Paths.ConfigFile;
                start.EnvironmentVariables["PYTHONUTF8"] = "1";
                using (Process process = Process.Start(start))
                {
                    string output = process.StandardOutput.ReadToEnd();
                    string error = process.StandardError.ReadToEnd();
                    process.WaitForExit();
                    report.AppendLine("doctor_exit=" + process.ExitCode);
                    report.AppendLine("doctor_output=" + output.Replace("\r", "").Replace("\n", " | "));
                    report.AppendLine("doctor_stderr=" + error.Replace("\r", "").Replace("\n", " | "));
                    File.WriteAllText(resultFile, report.ToString(), new UTF8Encoding(false));
                    return process.ExitCode;
                }
            }
            catch (Exception error)
            {
                report.AppendLine("exception=" + error.ToString());
                File.WriteAllText(resultFile, report.ToString(), new UTF8Encoding(false));
                return 1;
            }
        }
    }

    internal static class Program
    {
        [STAThread]
        private static int Main(string[] args)
        {
            if (args.Length >= 4 && string.Equals(args[0], "--check", StringComparison.OrdinalIgnoreCase))
                return SelfCheck.Run(args[1], args[2], args[3]);
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            Application.Run(new MainForm());
            return 0;
        }
    }
}
