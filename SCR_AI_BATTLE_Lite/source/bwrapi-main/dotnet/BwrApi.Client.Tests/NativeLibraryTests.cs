using BwrApi.Native;
using Xunit;

namespace BwrApi.Client.Tests;

public unsafe class NativeLibraryTests
{
    [Fact]
    public void TheDefaultLibraryLoadsAgainHarmlesslyAndHasTheMajorVersionTheBindingWasGeneratedFor()
    {
        BwrLibrary.Load();
        BwrLibrary.Load();
        Assert.Equal(BwrNative.AbiMajor, BwrNative.AbiVersion() >> 16);
    }

    [Fact]
    public void TheAbiVersionIsTheOneTheBindingWasGeneratedFor()
    {
        Assert.Equal(BwrNative.AbiMajor, (uint)BwrLibrary.AbiVersion().Major);
    }

    [Fact]
    public void OpeningAProcessThatDoesNotExistIsGoneWithTheNativeMessage()
    {
        BwrException error = Assert.Throws<BwrException>(() => BwrSession.Open(uint.MaxValue));
        Assert.Equal(BwrStatus.Gone, error.Status);
        Assert.NotEqual(nameof(BwrStatus.Gone), error.Message);
    }

    [Fact]
    public void AttachingToAProcessThatDoesNotExistStopsAtOnce()
    {
        System.Diagnostics.Stopwatch time = System.Diagnostics.Stopwatch.StartNew();
        BwrException error = Assert.Throws<BwrException>(() => BwrSession.Attach(uint.MaxValue, TimeSpan.FromSeconds(30)));
        Assert.Equal(BwrStatus.Gone, error.Status);
        Assert.True(time.Elapsed < TimeSpan.FromSeconds(10));
    }

    [Fact]
    public void OpeningSelfOutsideAGameThrowsWithTheNativeMessage()
    {
        BwrException error = Assert.Throws<BwrException>(() => BwrSession.OpenSelf());
        Assert.NotEqual(BwrStatus.Ok, error.Status);
        Assert.NotEqual(error.Status.ToString(), error.Message);
    }

    [Fact]
    public void StartingAMissingExecutableFailsWithTheNativeMessage()
    {
        BwrException error = Assert.Throws<BwrException>(() => BwrSession.StartGame(new BwrGameStartOptions(@"C:\bwrapi-no-such-folder\StarCraft.exe") { Flags = BwrStartFlags.OtherInstances }));
        Assert.Equal(BwrStatus.Failed, error.Status);
        Assert.NotEqual(nameof(BwrStatus.Failed), error.Message);
    }

    [Fact]
    public void ACallWithoutASessionIsInvalid()
    {
        Assert.Equal(BwrStatus.Invalid, BwrNative.Subscribe(0, BwrSource.Units));
        Assert.Equal("session is NULL", System.Runtime.InteropServices.Marshal.PtrToStringUTF8(BwrNative.LastError(0)));
        Assert.Equal(BwrStatus.Invalid, BwrNative.Submit(0, null, 0, 0, null));
        Assert.Equal(BwrStatus.Invalid, BwrNative.Acquire(0, out BwrFrame* frame));
        Assert.True(frame == null);
        Assert.Equal(BwrStatus.Invalid, BwrNative.PanelHtmlSet(0, "OptionsPanel", null));
        Assert.Equal(BwrStatus.Invalid, BwrNative.MenuHide(0, "IDD_OPTIONS_POPUP", 1, 1));
        Assert.Equal(BwrStatus.Invalid, BwrNative.PictureRead(null, BwrGameImage.CommandIcon, null, 0, 0, BwrImageFlags.Nearest, out BwrPictures* pictures));
        Assert.True(pictures == null);
        BwrNative.PictureRelease(null);
        Assert.Equal(BwrStatus.Failed, Assert.Throws<BwrException>(() => BwrSession.PictureRead(null, BwrGameImage.CommandIcon, [0u])).Status);
        Assert.Equal(BwrStatus.Invalid, BwrNative.DatRead(null, BwrSource.Units, out BwrFrame* dat));
        Assert.True(dat == null);
        Assert.Equal(BwrStatus.Failed, Assert.Throws<BwrException>(() => BwrSession.DatRead(null, BwrSource.DatTech)).Status);
    }

    [Fact]
    public void AConfigurationValueIsCutAtTheBufferAndItsLengthIsReported()
    {
        byte* buffer = stackalloc byte[8];
        new Span<byte>(buffer, 8).Fill(0x55);
        Assert.Equal(BwrStatus.Invalid, BwrNative.ConfigString(null!, "ai", buffer, 8, out _));
        Assert.Equal(BwrStatus.Invalid, BwrNative.ConfigString("ai", "ai", null, 8, out _));
        Assert.Equal(BwrStatus.Ok, BwrNative.ConfigString("ai", "ai", null, 0, out uint whole));
        Assert.Equal(BwrStatus.Ok, BwrNative.ConfigString("ai", "ai", buffer, 8, out uint length));
        Assert.Equal(whole, length);
        Assert.Equal(0, buffer[Math.Min(length, 7u)]);
    }
}
