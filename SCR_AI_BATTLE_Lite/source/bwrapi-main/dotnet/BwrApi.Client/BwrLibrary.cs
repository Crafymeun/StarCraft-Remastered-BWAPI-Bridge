using System.ComponentModel;
using System.Diagnostics;
using System.Reflection.PortableExecutable;
using System.Runtime.InteropServices;
using BwrApi.Native;

namespace BwrApi.Client;

/// <summary>The native <c>bwrapi.dll</c> cannot be used: it is not found, is not a bwrapi.dll, is of the other pointer width, or implements another ABI major version than this binding.</summary>
public sealed class BwrLibraryException(string message) : Exception(message);

/// <summary>Finds and checks <c>bwrapi.dll</c>. <see cref="BwrSession.Open"/> and <see cref="BwrSession.StartGame"/> do it on first use; call <see cref="Load"/> first to name the file.</summary>
public static unsafe class BwrLibrary
{
    private static readonly object gate = new();
    private static volatile bool loaded;
    private static string? loadedFrom;

    private static string OwnWidth => Environment.Is64BitProcess ? "x64" : "x86";

    /// <summary>Loads <c>bwrapi.dll</c> and checks that its ABI major version is the one this binding was generated for; later calls with the same path (or none) do nothing.</summary>
    /// <param name="path">The file to load; null takes the <c>bwrapi.dll</c> beside the program or in the package's <c>runtimes</c> folder for this process's pointer width. It must be given before the first use of the library.</param>
    /// <exception cref="BwrLibraryException">The file is not found, is of the other pointer width, is not a bwrapi.dll, implements another ABI major version, or the library is already loaded from elsewhere.</exception>
    public static void Load(string? path = null)
    {
        lock (gate)
        {
            string? full = path is null ? null : Path.GetFullPath(path);
            if (loaded)
            {
                if (full is not null && !string.Equals(full, loadedFrom, StringComparison.OrdinalIgnoreCase))
                    throw new BwrLibraryException($"bwrapi.dll is already in use from {loadedFrom ?? "the default location"}; call BwrLibrary.Load({full}) before any other BwrApi call");
                return;
            }
            string source = full ?? $"bwrapi.dll for {OwnWidth} processes";
            nint library = OpenFile(full, source);
            CheckAbiMajor(ReadAbiVersion(library, source), source);
            if (full is not null)
                NativeLibrary.SetDllImportResolver(typeof(BwrNative).Assembly, (name, _, _) => name == BwrNative.Library ? library : 0);
            loadedFrom = full;
            loaded = true;
        }
    }

    /// <summary>The C ABI version of the loaded <c>bwrapi.dll</c> (<c>bwr_abi_version</c>): the major is the one this binding was generated for, the minor is what the DLL adds to it. Loads the library first when it is not.</summary>
    /// <exception cref="BwrLibraryException">The library cannot be loaded (see <see cref="Load"/>).</exception>
    public static Version AbiVersion()
    {
        EnsureLoaded();
        uint version = BwrNative.AbiVersion();
        return new Version((int)(version >> 16), (int)(version & 0xFFFF));
    }

    internal static void EnsureLoaded()
    {
        if (!loaded)
            Load();
    }

    internal static nint OpenFile(string? full, string source)
    {
        if (!OperatingSystem.IsWindows())
            throw new BwrLibraryException("BwrApi.Client works only on Windows: bwrapi.dll is a Windows library");
        try
        {
            return full is not null ? NativeLibrary.Load(full) : NativeLibrary.Load(BwrNative.Library, typeof(BwrNative).Assembly, null);
        }
        catch (BadImageFormatException)
        {
            throw new BwrLibraryException($"{source} cannot be loaded: it is not a {OwnWidth} DLL, and this process is {OwnWidth}. " +
                                          $"Use the {OwnWidth} bwrapi.dll of this BwrApi.Client version (the package carries it in runtimes/{Runtime(OwnWidth)}/native), " +
                                          "or run the program as the other pointer width.");
        }
        catch (DllNotFoundException)
        {
            throw new BwrLibraryException($"{source} is not found, or a DLL it needs is missing. Put the bwrapi.dll of this BwrApi.Client version (the package carries it in " +
                                          "runtimes/win-x64/native and runtimes/win-x86/native) where the program finds it, or name it with BwrLibrary.Load(path).");
        }
    }

    internal static uint ReadAbiVersion(nint library, string source)
    {
        if (!NativeLibrary.TryGetExport(library, "bwr_abi_version", out nint export))
            throw new BwrLibraryException($"{source} has no bwr_abi_version, so it is not a bwrapi.dll; use the bwrapi.dll of this BwrApi.Client version.");
        return ((delegate* unmanaged[Cdecl]<uint>)export)();
    }

    internal static void CheckAbiMajor(uint version, string source)
    {
        uint major = version >> 16;
        if (major != BwrNative.AbiMajor)
            throw new BwrLibraryException($"{source} implements C ABI {major}.{version & 0xFFFF} but this BwrApi.Client is built for C ABI {BwrNative.AbiMajor}.x; use the bwrapi.dll that ships with this package version.");
    }

    internal static string Runtime(string width) => $"win-{width}";

    internal static string? GameWidth(string executable)
    {
        try
        {
            using FileStream stream = File.OpenRead(executable);
            using PEReader image = new(stream);
            return image.PEHeaders.CoffHeader.Machine switch
            {
                Machine.Amd64 => "x64",
                Machine.I386 => "x86",
                _ => null,
            };
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or BadImageFormatException)
        {
            return null;
        }
    }

    internal static string? LibraryForProcess(uint processId)
    {
        try
        {
            using Process game = Process.GetProcessById((int)processId);
            string? executable = game.MainModule?.FileName;
            return executable is null ? null : LibraryForGame(executable);
        }
        catch (Exception error) when (error is ArgumentException or InvalidOperationException or Win32Exception)
        {
            return null;
        }
    }

    internal static string? LibraryForGame(string executable)
    {
        string? width = GameWidth(executable);
        if (width is null || width == OwnWidth)
            return null;
        string file = Path.Combine(AppContext.BaseDirectory, "runtimes", Runtime(width), "native", "bwrapi.dll");
        if (!File.Exists(file))
            throw new BwrLibraryException($"{executable} is a {width} game, so it needs the {width} bwrapi.dll, which is not at {file}; pass its path as the bwrapi argument.");
        return file;
    }
}
