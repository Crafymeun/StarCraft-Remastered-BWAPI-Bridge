using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
using BwrApi.Native;

namespace BwrApi.Client;

internal sealed class BwrSessionHandle : SafeHandleZeroOrMinusOneIsInvalid
{
    public BwrSessionHandle(nint session) : base(true) => SetHandle(session);

    protected override bool ReleaseHandle()
    {
        BwrNative.Close(handle);
        return true;
    }
}

internal readonly ref struct HandleLease
{
    private readonly SafeHandle owner;

    public readonly nint Value;

    public HandleLease(SafeHandle owner)
    {
        bool added = false;
        try
        {
            owner.DangerousAddRef(ref added);
        }
        catch (ObjectDisposedException)
        {
            throw new ObjectDisposedException(nameof(BwrSession), "the session is closed");
        }
        this.owner = owner;
        Value = owner.DangerousGetHandle();
    }

    public void Check(BwrStatus status)
    {
        if (status != BwrStatus.Ok)
            throw Fail(status);
    }

    public BwrException Fail(BwrStatus status) => BwrSession.Fail(status, Value);

    public void Dispose() => owner.DangerousRelease();
}
