using System.Runtime.InteropServices;
using System.Text;
using BwrApi.Native;
using Xunit;

namespace BwrApi.Client.Tests;

internal static class TestSession
{
    public static BwrSession Closed()
    {
        BwrSession session = new(new BwrSessionHandle(0));
        session.Dispose();
        return session;
    }
}

public class SessionLifetimeTests
{
    [Fact]
    public void ACallOnAClosedSessionThrowsBeforeReachingNative()
    {
        BwrSession session = TestSession.Closed();
        ObjectDisposedException closed = Assert.Throws<ObjectDisposedException>(() => session.Subscribe(BwrSource.Units));
        Assert.DoesNotContain("Handle", closed.Message);
        Assert.Equal(nameof(BwrSession), closed.ObjectName);
        Assert.Throws<ObjectDisposedException>(() => session.Step(TimeSpan.Zero));
        Assert.Throws<ObjectDisposedException>(() => session.TryAcquire(out _));
        Assert.Throws<ObjectDisposedException>(() => session.Stage());
        Assert.Throws<ObjectDisposedException>(() => session.Capabilities());
        Assert.Throws<ObjectDisposedException>(() => session.LobbyRead());
        Assert.Throws<ObjectDisposedException>(() => session.LobbyMove(0, 8));
        Assert.Throws<ObjectDisposedException>(() => session.MenuRead());
        Assert.Throws<ObjectDisposedException>(() => session.PanelClose("GameCreatePanel"));
        Assert.Throws<ObjectDisposedException>(() => session.PanelHtmlSet("OptionsPanel", "<p></p>"));
        Assert.Throws<ObjectDisposedException>(() => session.Submit(new BwrCommandBatch().Stop([1ul])));
        Assert.Throws<ObjectDisposedException>(() => session.Submit(new BwrCommandBatch().Pause()));
        Assert.Throws<ObjectDisposedException>(() => session.ResultPoll(1));
        Assert.Throws<ObjectDisposedException>(() => session.ResultWait(1, TimeSpan.Zero));
        Assert.Throws<ObjectDisposedException>(() => session.ConfigApply());
        Assert.Throws<ObjectDisposedException>(() => session.TryAcquireLast(out _));
        Assert.Throws<ObjectDisposedException>(() => session.Key('S', BwrKeyAction.Press));
        Assert.Throws<ObjectDisposedException>(() => session.Mouse(1, 2, BwrMouseAction.Move));
        Assert.Throws<ObjectDisposedException>(() => session.UiHide(BwrPart.Hud));
        Assert.Throws<ObjectDisposedException>(() => session.MenuHide("IDD_OPTIONS_POPUP", 1));
        Assert.Throws<ObjectDisposedException>(() => session.FilterSet(BwrFilterKind.Vignette, 0.5f));
        Assert.Throws<ObjectDisposedException>(() => session.TargetRead(BwrShapeTarget.Unit, 1));
        Assert.Throws<ObjectDisposedException>(() => session.TargetUnwatch(BwrShapeTarget.Unit, 1));
        Assert.Throws<ObjectDisposedException>(() => session.ImageGame(1, BwrGameImage.Wireframe, 37));
        Assert.Throws<ObjectDisposedException>(() => session.EventsSubscribe([BwrEventKind.UnitDestroy]));
        Assert.Throws<ObjectDisposedException>(() => session.EventsPoll(new BwrEvent[4], out _));
        Assert.Throws<ObjectDisposedException>(() => session.SoundSet(1, new byte[44]));
        Assert.Throws<ObjectDisposedException>(() => session.SoundPlay(1));
        Assert.Throws<ObjectDisposedException>(() => session.SoundStop());
        Assert.Throws<ObjectDisposedException>(() => session.SoundRule(12, BwrSoundRule.Mute));
        Assert.Throws<ObjectDisposedException>(() => session.ReplayCommands(0, new byte[1024], out _));
        Assert.Throws<ObjectDisposedException>(() => session.GameSave("save"));
        Assert.Throws<ObjectDisposedException>(() => session.FileCopy("arr/units.dat", "units.dat"));
        Assert.Throws<ObjectDisposedException>(() => session.Handle);
    }

    [Fact]
    public void DisposingAClosedSessionAgainIsHarmless()
    {
        BwrSession session = TestSession.Closed();
        session.Dispose();
        session.Dispose();
    }

    [Fact]
    public unsafe void ADisposedLeaseHandsOutNoFrameAndDisposesAgainHarmlessly()
    {
        BwrFrameLease lease = new(null);
        lease.Dispose();
        lease.Dispose();
        Assert.Throws<ObjectDisposedException>(() => lease.Frame.Size);
    }
}

public class MatchConfigEncodingTests
{
    // A closed session refuses with ObjectDisposed, so a name of any length reached the native call, which judges it against the game's data.
    [Fact]
    public void AMatchNameAndAPlayerNameOfAnyLengthArePassedOnWhole()
    {
        BwrMatchSeat[] seats = [new(BwrSlotKind.Human, 0, 0, BwrRace.Terran, new string('a', 600))];
        Assert.Throws<ObjectDisposedException>(() => TestSession.Closed().MatchStart("maps/a.scm", seats, 0, game: new string('g', 600)));
    }
}

public class LobbyConfigEncodingTests
{
    private static void Create(string? map = null, string? game = null, string? password = null) =>
        TestSession.Closed().LobbyCreate(BwrLobbyMode.SinglePlayer, map, game: game, password: password);

    // The binding passes text of any length on; the game's limits are the native call's to tell.
    [Theory]
    [InlineData("map")]
    [InlineData("game")]
    [InlineData("password")]
    public void ALongTextIsPassedOnWhole(string field)
    {
        string text = string.Concat(Enumerable.Repeat("가", 600));
        Action create = field switch
        {
            "map" => () => Create(map: text),
            "game" => () => Create(game: text),
            _ => () => Create(password: text),
        };
        Assert.Throws<ObjectDisposedException>(create);
    }
}

public class ConfigurationTests
{
    [Fact]
    public void ALongValueOfAnEnvironmentVariableIsReadWholeAsUtf8()
    {
        string value = string.Concat(Enumerable.Repeat("저그", 300));
        Environment.SetEnvironmentVariable("BWAPI_CONFIG_BINDINGTEST__LONG", value);
        try
        {
            Assert.Equal(value, BwrSession.ConfigString("bindingtest", "long"));
        }
        finally
        {
            Environment.SetEnvironmentVariable("BWAPI_CONFIG_BINDINGTEST__LONG", null);
        }
    }

    [Fact]
    public void AnIntegerComesFromTheVariableAndAMissingOneIsTheDefault()
    {
        Environment.SetEnvironmentVariable("BWAPI_CONFIG_BINDINGTEST__NUMBER", "42");
        try
        {
            Assert.Equal(42, BwrSession.ConfigInt("bindingtest", "number", 7));
        }
        finally
        {
            Environment.SetEnvironmentVariable("BWAPI_CONFIG_BINDINGTEST__NUMBER", null);
        }
        Assert.Equal(7, BwrSession.ConfigInt("bindingtest", "number", 7));
        Assert.Equal("", BwrSession.ConfigString("bindingtest", "number"));
    }

    [Fact]
    public void InjectingIntoAProcessThatDoesNotExistIsGone()
    {
        Assert.Equal(BwrStatus.Gone, Assert.Throws<BwrException>(() => BwrSession.Inject(uint.MaxValue, @"C:\bwrapi-no-such-folder\module.dll", "hook")).Status);
    }
}

public class RunningGamesTests
{
    [Fact]
    public void ListingTheRunningGamesNeedsNoSessionAndMayBeEmpty()
    {
        BwrRunningGame[] games = BwrSession.Games();
        Assert.All(games, game => Assert.NotEqual(0u, game.Pid));
    }
}

public unsafe class TextColumnTests
{
    [Fact]
    public void EachRowReadsItsWholeTextFromTheTablesText()
    {
        string longText = new StringBuilder().Insert(0, "저그", 200).ToString();
        byte[] longBytes = Encoding.UTF8.GetBytes(longText);
        byte[] text = [0, .. "Zerg"u8, 0, .. longBytes, 0];
        uint[] cells = [1, 4, 6, (uint)longBytes.Length, 0, 0];
        fixed (byte* first = text)
        fixed (uint* cell = cells)
        {
            BwrTextColumn column = new(first, (BwrText*)cell, 3);
            Assert.Equal(3, column.Length);
            Assert.Equal("Zerg", column[0]);
            Assert.Equal(longText, column[1]);
            Assert.Equal("", column[2]);
            Assert.True(column.Utf8(1).SequenceEqual(longBytes));
        }
    }
}

public class SubmitTests
{
    [Fact]
    public void TheIdsOfABatchMustHoldOnePerCommand()
    {
        BwrSession session = TestSession.Closed();
        BwrCommandBatch batch = new BwrCommandBatch().Pause().Resume();
        Assert.Throws<ArgumentException>(() => session.Submit(batch, new ulong[1]));
        Assert.Throws<ObjectDisposedException>(() => session.Submit(batch));
    }

    [Theory]
    [InlineData(0, null)]
    [InlineData(3, null)]
    [InlineData(0, "hello")]
    [InlineData(2, "저그")]
    [InlineData(0, "long")]
    public void ABatchWithUnitsAndTextReachesNativeWhichRefusesTheMissingSession(int units, string? text)
    {
        ulong[] ids = Enumerable.Range(1, units).Select(i => (ulong)i).ToArray();
        BwrCommandBatch batch = new BwrCommandBatch().Stop(ids);
        if (text == "long")
            text = new string('a', 1000);
        if (text is not null)
            batch.PrintText(text);
        ulong[] result = new ulong[batch.Count];
        Assert.Equal(BwrStatus.Invalid, batch.Submit(0, result));
        Assert.All(result, id => Assert.Equal(0ul, id));
    }
}
public class LibraryLoadTests
{
    [Fact]
    public void ALibraryOfTheBindingsMajorVersionPassesAnyMinorVersion()
    {
        BwrLibrary.CheckAbiMajor(BwrNative.AbiMajor << 16, "x");
        BwrLibrary.CheckAbiMajor(BwrNative.AbiMajor << 16 | 0xFFFF, "x");
    }

    [Fact]
    public void AnotherMajorVersionIsNamedWithBothVersionsAndTheFile()
    {
        BwrLibraryException error = Assert.Throws<BwrLibraryException>(() => BwrLibrary.CheckAbiMajor(2u << 16 | 5, @"C:\old\bwrapi.dll"));
        Assert.Contains("C ABI 2.5", error.Message);
        Assert.Contains($"C ABI {BwrNative.AbiMajor}.x", error.Message);
        Assert.Contains(@"C:\old\bwrapi.dll", error.Message);
    }

    [Fact]
    public void AFileThatIsNotFoundIsRefusedAndTheLoadedLibraryKeepsWorking()
    {
        string missing = Path.Combine(Path.GetTempPath(), "bwrapi-no-such-folder", "bwrapi.dll");
        Assert.Throws<BwrLibraryException>(() => BwrLibrary.Load(missing));
        BwrLibrary.Load();
    }

    [Fact]
    public void ALibraryWithoutTheVersionFunctionIsNotABwrapiDll()
    {
        nint kernel = NativeLibrary.Load(Path.Combine(Environment.SystemDirectory, "kernel32.dll"));
        Assert.Contains("bwr_abi_version", Assert.Throws<BwrLibraryException>(() => BwrLibrary.ReadAbiVersion(kernel, "kernel32")).Message);
    }
}

public class RequestTimeoutTests
{
    [Fact]
    public void NoLimitIsTheLargestWaitAndZeroDoesNotWait()
    {
        Assert.Equal(uint.MaxValue, BwrRequest.Milliseconds(Timeout.InfiniteTimeSpan));
        Assert.Equal(0u, BwrRequest.Milliseconds(TimeSpan.Zero));
        Assert.Equal(1500u, BwrRequest.Milliseconds(TimeSpan.FromSeconds(1.5)));
    }

    [Fact]
    public void AWaitLongerThanTheNativeCallTakesIsCutAtItsLargestValue()
    {
        Assert.Equal(uint.MaxValue, BwrRequest.Milliseconds(TimeSpan.FromDays(60)));
    }

    [Fact]
    public void ANegativeWaitIsRefused()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => BwrRequest.Milliseconds(TimeSpan.FromMilliseconds(-2)));
    }
}

public class LibraryDiagnosisTests
{
    private static readonly string OtherWidthLibrary = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows), "SysWOW64", "kernel32.dll");

    [Fact]
    public void ALibraryOfTheOtherPointerWidthIsNamedAsSuchWithTheFileToUse()
    {
        if (!Environment.Is64BitProcess || !File.Exists(OtherWidthLibrary))
            return;
        BwrLibraryException error = Assert.Throws<BwrLibraryException>(() => BwrLibrary.OpenFile(OtherWidthLibrary, OtherWidthLibrary));
        Assert.Contains("not a x64 DLL", error.Message);
        Assert.Contains("runtimes/win-x64/native", error.Message);
    }

    [Fact]
    public void AMissingLibraryIsReportedAsNotFoundWithWhereToPutIt()
    {
        string missing = Path.Combine(Path.GetTempPath(), "bwrapi-no-such-folder", "bwrapi.dll");
        BwrLibraryException error = Assert.Throws<BwrLibraryException>(() => BwrLibrary.OpenFile(missing, missing));
        Assert.Contains("not found", error.Message);
        Assert.Contains("BwrLibrary.Load(path)", error.Message);
    }

    [Fact]
    public void TheWidthOfAGameExecutableIsReadFromItsHeader()
    {
        string windows = Environment.GetFolderPath(Environment.SpecialFolder.Windows);
        Assert.Equal("x64", BwrLibrary.GameWidth(Path.Combine(windows, "System32", "kernel32.dll")));
        if (File.Exists(OtherWidthLibrary))
            Assert.Equal("x86", BwrLibrary.GameWidth(OtherWidthLibrary));
        Assert.Null(BwrLibrary.GameWidth(Path.Combine(windows, "no-such-game.exe")));
        Assert.Null(BwrLibrary.GameWidth(Path.Combine(windows, "win.ini")));
    }

    [Fact]
    public void AGameOfTheOtherWidthWithoutThePackagedLibraryNamesTheFileItNeeds()
    {
        string game = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows), "SysWOW64", "notepad.exe");
        if (!Environment.Is64BitProcess || !File.Exists(game) || File.Exists(Path.Combine(AppContext.BaseDirectory, "runtimes", "win-x86", "native", "bwrapi.dll")))
            return;
        BwrLibraryException error = Assert.Throws<BwrLibraryException>(() => BwrLibrary.LibraryForGame(game));
        Assert.Contains("x86 bwrapi.dll", error.Message);
        Assert.Contains("bwrapi argument", error.Message);
    }
}

public class InGameCallTests
{
    [Fact]
    public void ACallOnAClosedSessionThrowsBeforeReachingNative()
    {
        BwrSession session = TestSession.Closed();
        Assert.Throws<ObjectDisposedException>(() => session.Draw(default));
        Assert.Throws<ObjectDisposedException>(() => session.Draw(default, resolution: BwrDrawResolution.Render));
        Assert.Throws<ObjectDisposedException>(() => session.ImageSet(1, 2, 2, new byte[16]));
        Assert.Throws<ObjectDisposedException>(() => session.ImageSet(1, 0, 0, default));
        Assert.Throws<ObjectDisposedException>(() => session.ImageSet(1, 2, 2, new byte[16], BwrImageFlags.Premultiplied | BwrImageFlags.Nearest));
        Assert.Throws<ObjectDisposedException>(() => session.ImageShare(1, 1));
        Assert.Throws<ObjectDisposedException>(() => session.ImageState(1));
        Assert.Throws<ObjectDisposedException>(() => session.FontSet(1, BwrFontSource.System, "Segoe UI", 16));
        Assert.Throws<ObjectDisposedException>(() => session.FontSet(1, null));
        Assert.Throws<ObjectDisposedException>(() => session.GameFontRead(0));
        Assert.Throws<ObjectDisposedException>(() => session.TextSize("badge", new BwrShape { Font = 1 }, BwrDrawResolution.Render));
        Assert.Throws<ObjectDisposedException>(() => session.TextSize("badge"));
        Assert.Throws<ObjectDisposedException>(() => session.RenderWait(TimeSpan.Zero));
        Assert.Throws<ObjectDisposedException>(() => session.TintSet([new BwrTint { Target = BwrShapeTarget.Unit, TargetId = 1 }]));
        Assert.Throws<ObjectDisposedException>(() => session.CursorScale(2));
        Assert.Throws<ObjectDisposedException>(() => session.CursorRead());
        Assert.Throws<ObjectDisposedException>(() => session.WorldHeight(1));
        Assert.Throws<ObjectDisposedException>(() => session.UnexploredShade(0.5f));
        Assert.Throws<ObjectDisposedException>(() => session.InputCapture(BwrCaptureFlags.Mouse, [0, 0, 10, 10]));
        Assert.Throws<ObjectDisposedException>(() => session.InputPoll(new BwrInput[4], out _));
        Assert.Throws<ObjectDisposedException>(() => session.InputText());
        Assert.Throws<ObjectDisposedException>(() => session.ChatCapture(true));
        Assert.Throws<ObjectDisposedException>(() => session.ChatNext());
        unsafe
        {
            Assert.Throws<ObjectDisposedException>(() => session.FrameCallbackSet(null));
            Assert.Throws<ObjectDisposedException>(() => session.LoopCallbackSet(null));
            Assert.Throws<ObjectDisposedException>(() => session.InputCallbackSet(null));
            Assert.Throws<ObjectDisposedException>(() => session.RenderCallbackSet(null));
        }
    }

    [Fact]
    public void ADrawListHoldsAtMost32TextColors()
    {
        BwrSession session = TestSession.Closed();
        Assert.Throws<ObjectDisposedException>(() => session.Draw(default, textColors: new uint[32]));
        Assert.Throws<ArgumentException>(() => session.Draw(default, textColors: new uint[33]));
    }

    [Fact]
    public void CaptureRectanglesComeInWholeSets()
    {
        BwrSession session = TestSession.Closed();
        Assert.Throws<ArgumentException>(() => session.InputCapture(BwrCaptureFlags.Mouse, [0, 0, 10]));
        Assert.Throws<ObjectDisposedException>(() => session.InputCapture(BwrCaptureFlags.None));
    }

    [Fact]
    public unsafe void ATintsFactorsAndPlayerColorAreSetInTheirOrder()
    {
        BwrTint tint = new() { Target = BwrShapeTarget.Unit, TargetId = 1 };
        tint.SetMultiply(1, 0.5f, 0.25f);
        tint.SetPlayerColor(0, 0, 1, 0.5f);
        Assert.Equal([1f, 0.5f, 0.25f, 1f], new ReadOnlySpan<float>(tint.Multiply, 4).ToArray());
        Assert.Equal([0f, 0f, 1f, 0.5f], new ReadOnlySpan<float>(tint.PlayerColor, 4).ToArray());
    }

    [Fact]
    public void AnImageHoldsWidthTimesHeightTimes4Bytes()
    {
        BwrSession session = TestSession.Closed();
        Assert.Throws<ArgumentException>(() => session.ImageSet(1, 2, 2, new byte[15]));
        Assert.Throws<ArgumentException>(() => session.ImageSet(1, uint.MaxValue, uint.MaxValue, new byte[16]));
    }
}

public class EventMaskTests
{
    [Fact]
    public void EachKindSetsItsOwnBitAndNoKindsIsZero()
    {
        Assert.Equal(0ul, BwrSession.EventMask([]));
        Assert.Equal(1ul << 13 | 1ul << 30, BwrSession.EventMask([BwrEventKind.UnitDestroy, BwrEventKind.UnderAttack]));
        Assert.Equal(1ul << 32, BwrSession.EventMask([BwrEventKind.GameSound]));
    }
}

public class OpenWithCommandsTests
{
    // Process 4 is Windows' own: it exists and no program may read it, so every try fails the same way.
    private const uint ProcessThatCannotBeOpened = 4;

    [Fact]
    public void AGameThatDoesNotExistIsGoneAtOnce()
    {
        BwrException error = Assert.Throws<BwrException>(() => BwrSession.OpenWithCommands(uint.MaxValue, TimeSpan.FromSeconds(30)));
        Assert.Equal(BwrStatus.Gone, error.Status);
    }
    [Fact]
    public void AGameThatNeverAppearsEndsInATimeoutThatNamesTheLastFailureAndRunsBetweenTries()
    {
        int tries = 0;
        TimeoutException error = Assert.Throws<TimeoutException>(() =>
            BwrSession.OpenWithCommands(ProcessThatCannotBeOpened, TimeSpan.FromMilliseconds(300), TimeSpan.FromMilliseconds(20), () => tries++));
        Assert.True(tries > 1);
        Assert.Contains($"process {ProcessThatCannotBeOpened}", error.Message);
        Assert.DoesNotContain(": ,", error.Message);
        Assert.Matches(@" ms: .+", error.Message);
    }

    [Fact]
    public void TheCallbackBetweenTriesMayStopTheWait()
    {
        Assert.Throws<InvalidOperationException>(() =>
            BwrSession.OpenWithCommands(ProcessThatCannotBeOpened, TimeSpan.FromSeconds(30), null, () => throw new InvalidOperationException()));
    }
}

public unsafe class StructReadTests
{
    private static BwrSlotKind Kind(BwrLobby lobby, int slot) => lobby.SlotKind(slot);

    private static BwrRace? Race(BwrLobby lobby, int slot) => lobby.SlotRace(slot);

    [Fact]
    public void MenuRowTextIsTheBytesItsRowNames()
    {
        byte[] held = Encoding.UTF8.GetBytes("MainMenu\0싱글\0");
        fixed (byte* first = held)
        {
            BwrMenuControl[] rows = [new() { Text = first, TextBytes = 8 }, new() { Text = first + 9, TextBytes = 6 }, default];
            Assert.Equal("MainMenu", rows.ScreenName(1));
            Assert.Equal("싱글", rows[1].ControlText());
            Assert.Equal("", rows[2].ControlText());
            BwrGameFace face = new() { Family = first + 9, FamilyBytes = 6 };
            Assert.Equal("싱글", face.FamilyName());
        }
    }

    [Fact]
    public void ALobbySlotReadsItsKindAndRaceAndRefusesASlotThatDoesNotExist()
    {
        BwrLobby lobby = default;
        lobby.Kind[1] = (byte)BwrSlotKind.Computer;
        lobby.Kind[11] = (byte)BwrSlotKind.ObserverOpen;
        lobby.Race[1] = (byte)BwrRace.Random;
        lobby.Race[2] = byte.MaxValue;
        Assert.Equal(BwrSlotKind.Computer, lobby.SlotKind(1));
        Assert.Equal(BwrSlotKind.ObserverOpen, lobby.SlotKind(11));
        Assert.Equal(BwrRace.Random, lobby.SlotRace(1));
        Assert.Null(lobby.SlotRace(2));
        Assert.Null(lobby.SlotRace(11));
    }

    [Fact]
    public void ASlotThatDoesNotExistIsRefused()
    {
        BwrLobby lobby = default;
        Assert.Throws<ArgumentOutOfRangeException>(() => Kind(lobby, 12));
        Assert.Throws<ArgumentOutOfRangeException>(() => Kind(lobby, -1));
        Assert.Throws<ArgumentOutOfRangeException>(() => Race(lobby, 12));
    }
}
