using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text.Unicode;
using BwrApi.Client;
using BwrApi.Native;

namespace InGameOverlay;

// Draws the game frame number at the top left of the game screen and tints the screen, from inside the game.
public static unsafe partial class Module
{
    private const uint GetModuleHandleFromAddress = 0x4;
    private const uint GetModulePin = 0x1;

    private static BwrSession? session;
    private static uint frames;

    // The game calls this WH_CALLWNDPROC hook procedure on its own thread once the module is injected.
    [UnmanagedCallersOnly(EntryPoint = "overlay_callwndproc", CallConvs = [typeof(CallConvStdcall)])]
    public static nint Hook(int code, nint wParam, nint lParam)
    {
        if (session is null)
            Start();
        return CallNextHookEx(0, code, wParam, lParam);
    }

    private static void Start()
    {
        BwrSession? opened = null;
        try
        {
            if (GetModuleHandleExW(GetModuleHandleFromAddress | GetModulePin, (nint)(delegate* unmanaged[Cdecl]<nint, void>)&OnFrame, out _) == 0)
                return;
            opened = BwrSession.OpenSelf();
            opened.FrameCallbackSet(&OnFrame);
            opened.FilterSet(BwrFilterKind.Tint, 0.15f, [0f, 0.2f, 0.6f, 1f]);
            session = opened;
        }
        catch (Exception error) when (error is BwrException or BwrLibraryException)
        {
            opened?.Dispose(); // nothing can be shown from here; the next message tries again
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnFrame(nint user)
    {
        Span<byte> text = stackalloc byte[48];
        Utf8.TryWrite(text, $"overlay frame {++frames}", out int length);
        Span<BwrShape> shapes = [new() { Kind = BwrShapeKind.Text, Coordinates = BwrShapeCoordinates.Screen, X1 = 8, Y1 = 8, TextSize = 1, DataLen = (uint)length }];
        Span<uint> textColors = stackalloc uint[3];
        textColors[2] = 0xFFFFFFFF; // a text starts in color code 2
        try
        {
            session?.Draw(shapes, text[..length], BwrDrawColors.Rgba, textColors);
        }
        catch (BwrException)
        {
            session?.Dispose();
            session = null;
        }
    }

    [LibraryImport("kernel32")]
    private static partial int GetModuleHandleExW(uint flags, nint address, out nint module);

    [LibraryImport("user32")]
    private static partial nint CallNextHookEx(nint hook, int code, nint wParam, nint lParam);
}
