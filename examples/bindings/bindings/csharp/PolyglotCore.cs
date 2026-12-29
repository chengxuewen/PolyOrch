using System;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;

namespace PolyglotBindings;

public static class PolyglotCore
{
    public const uint AbiVersion = 1;
    private const string LibraryName = "polyglot_core";

    static PolyglotCore()
    {
        NativeLibrary.SetDllImportResolver(typeof(PolyglotCore).Assembly, Resolve);
    }

    [DllImport(LibraryName, EntryPoint = "polyglot_core_abi_version", CallingConvention = CallingConvention.Cdecl)]
    private static extern uint NativeAbiVersion();

    [DllImport(LibraryName, EntryPoint = "polyglot_core_score", CallingConvention = CallingConvention.Cdecl)]
    private static extern uint NativeScore([MarshalAs(UnmanagedType.LPUTF8Str)] string? label, int raw);

    public static uint GetAbiVersion()
    {
        return NativeAbiVersion();
    }

    public static uint Score(string? label, int raw)
    {
        return NativeScore(label, raw);
    }

    private static IntPtr Resolve(string libraryName, Assembly assembly, DllImportSearchPath? searchPath)
    {
        if (libraryName != LibraryName)
        {
            return IntPtr.Zero;
        }
        string? overridePath = Environment.GetEnvironmentVariable("POLYGLOT_CORE_LIB");
        if (!string.IsNullOrEmpty(overridePath) && File.Exists(overridePath))
        {
            return NativeLibrary.Load(overridePath);
        }
        string rid = RuntimeIdentifier();
        string nativeName = OperatingSystem.IsWindows()
            ? "polyglot_core.dll"
            : OperatingSystem.IsMacOS() ? "libpolyglot_core.dylib" : "libpolyglot_core.so";
        string[] packagedCandidates =
        {
            Path.Combine(AppContext.BaseDirectory, "runtimes", rid, "native", nativeName),
            Path.Combine(Path.GetDirectoryName(assembly.Location) ?? string.Empty, "..", "..", "..", "runtimes", rid, "native", nativeName),
        };
        foreach (string candidate in packagedCandidates)
        {
            if (File.Exists(candidate))
            {
                return NativeLibrary.Load(Path.GetFullPath(candidate));
            }
        }
        string? workspaceRoot = FindWorkspaceRoot();
        if (workspaceRoot is null)
        {
            return IntPtr.Zero;
        }
        string buildDir = Path.Combine(workspaceRoot, ".polyorch", "build", "rust_core");
        if (!Directory.Exists(buildDir))
        {
            return IntPtr.Zero;
        }
        foreach (string candidate in Directory.EnumerateFiles(buildDir, "libpolyglot_core*", SearchOption.AllDirectories))
        {
            if (candidate.EndsWith(".so", StringComparison.Ordinal)
                || candidate.EndsWith(".dylib", StringComparison.Ordinal)
                || candidate.EndsWith(".dll", StringComparison.Ordinal))
            {
                return NativeLibrary.Load(candidate);
            }
        }
        return IntPtr.Zero;
    }

    private static string RuntimeIdentifier()
    {
        string os = OperatingSystem.IsWindows() ? "win"
            : OperatingSystem.IsMacOS() ? "osx"
            : OperatingSystem.IsLinux() ? "linux" : "unknown";
        string arch = RuntimeInformation.ProcessArchitecture switch
        {
            Architecture.X64 => "x64",
            Architecture.Arm64 => "arm64",
            Architecture.X86 => "x86",
            Architecture.Arm => "arm",
            _ => "unknown",
        };
        return $"{os}-{arch}";
    }

    private static string? FindWorkspaceRoot()
    {
        string? dir = AppContext.BaseDirectory;
        while (!string.IsNullOrEmpty(dir))
        {
            if (Directory.Exists(Path.Combine(dir, ".polyorch", "build", "rust_core")))
            {
                return dir;
            }
            dir = Directory.GetParent(dir)?.FullName;
        }
        return null;
    }
}
