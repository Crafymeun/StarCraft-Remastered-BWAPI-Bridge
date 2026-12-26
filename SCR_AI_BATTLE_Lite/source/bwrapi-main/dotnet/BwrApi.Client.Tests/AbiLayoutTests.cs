using System.Reflection;
using System.Runtime.InteropServices;
using BwrApi.Native;
using Xunit;

namespace BwrApi.Client.Tests;

// The numbers are the C ABI layout the Rust side asserts at compile time, written out for both pointer widths.
public class AbiLayoutTests
{
    private static readonly int P = IntPtr.Size;
    private const BindingFlags Fields = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic;

    private static int Align8(int value) => (value + 7) / 8 * 8;

    private static void AssertLayout<T>(int size, params (string Field, int Offset)[] offsets) where T : unmanaged
    {
        Assert.Equal(size, Marshal.SizeOf<T>());
        foreach ((string field, int offset) in offsets)
            Assert.Equal(offset, (int)Marshal.OffsetOf<T>(field));
    }

    [Fact]
    public void FrameHeaderThenOneTablePointerPerSource()
    {
        int tables = Enum.GetValues<BwrSource>().Count(source => source != BwrSource.None);
        AssertLayout<BwrFrame>(Align8(40 + tables * P),
            (nameof(BwrFrame.Size), 0), (nameof(BwrFrame.Flags), 4), (nameof(BwrFrame.Sequence), 8), (nameof(BwrFrame.Sources), 16),
            (nameof(BwrFrame.MatchId), 24), (nameof(BwrFrame.GameFrame), 28), (nameof(BwrFrame.MapWidth), 32), (nameof(BwrFrame.MapHeight), 34),
            (nameof(BwrFrame.LocalPlayer), 36), ("_players", 40));
    }

    [Fact]
    public void FrameTablesFollowTheSourceBitsInOrder()
    {
        string[] sources = Enum.GetValues<BwrSource>().Where(source => source != BwrSource.None).Select(source => source.ToString()).ToArray();
        FieldInfo[] tables = typeof(BwrFrame).GetFields(Fields).Where(field => field.FieldType.IsPointer).ToArray();
        Assert.Equal(sources.Length, tables.Length);
        for (int bit = 0; bit < sources.Length; bit++)
        {
            Assert.Equal(1UL << bit, (ulong)Enum.Parse<BwrSource>(sources[bit]));
            Assert.Equal(40 + bit * P, (int)Marshal.OffsetOf<BwrFrame>(tables[bit].Name));
            Assert.Equal(sources[bit], Pascal(tables[bit].Name));
            // A Slot source holds the rows of the table of the same name without the prefix, keyed by slot.
            Assert.Equal("Bwr" + (sources[bit].StartsWith("Slot") ? sources[bit][4..] : sources[bit]), tables[bit].FieldType.GetElementType()!.Name);
        }
    }

    [Fact]
    public void EveryTableIsTheRowCountThenOneColumnPointerEach()
    {
        FieldInfo[] pointers = typeof(BwrFrame).GetFields(Fields).Where(field => field.FieldType.IsPointer).ToArray();
        foreach (Type table in pointers.Select(field => field.FieldType.GetElementType()!))
        {
            FieldInfo[] columns = table.GetFields(Fields);
            Assert.Equal("Rows", columns[0].Name);
            Assert.Equal(typeof(nuint), columns[0].FieldType);
            Assert.Equal(columns.Length * P, Marshal.SizeOf(table));
            for (int index = 0; index < columns.Length; index++)
            {
                Assert.Equal(index * P, (int)Marshal.OffsetOf(table, columns[index].Name));
                Assert.True(index == 0 || columns[index].FieldType.IsPointer, $"{table.Name}.{columns[index].Name}");
            }
        }
    }

    [Fact]
    public void Command() => AssertLayout<BwrCommand>(56 + 2 * P,
        (nameof(BwrCommand.Kind), 0), (nameof(BwrCommand.Flags), 4), (nameof(BwrCommand.TypeId), 8), (nameof(BwrCommand.Slot), 12),
        (nameof(BwrCommand.X), 16), (nameof(BwrCommand.Y), 20), (nameof(BwrCommand.Target), 24), (nameof(BwrCommand.Units), 32),
        (nameof(BwrCommand.Text), 32 + P), (nameof(BwrCommand.UnitCount), 32 + 2 * P), (nameof(BwrCommand.Width), 36 + 2 * P),
        (nameof(BwrCommand.Height), 40 + 2 * P), (nameof(BwrCommand.Reserved), 44 + 2 * P), (nameof(BwrCommand.Shades), 48 + 2 * P));

    [Fact]
    public void CommandResult() => AssertLayout<BwrResult>(24,
        (nameof(BwrResult.Size), 0), (nameof(BwrResult.State), 4), (nameof(BwrResult.Id), 8), (nameof(BwrResult.FrameHint), 16), (nameof(BwrResult.Reserved), 20));

    [Fact]
    public void Chat() => AssertLayout<BwrChat>(12, (nameof(BwrChat.Size), 0), (nameof(BwrChat.Kind), 4), (nameof(BwrChat.Player), 8));

    [Fact]
    public void Cursor() => AssertLayout<BwrCursor>(44,
        (nameof(BwrCursor.Size), 0), (nameof(BwrCursor.Drawn), 4), (nameof(BwrCursor.Hidden), 8), (nameof(BwrCursor.RenderLeft), 12),
        (nameof(BwrCursor.RenderBottom), 24), (nameof(BwrCursor.GameLeft), 28), (nameof(BwrCursor.GameBottom), 40));

    [Fact]
    public void Event() => AssertLayout<BwrEvent>(56,
        (nameof(BwrEvent.Size), 0), (nameof(BwrEvent.Kind), 4), (nameof(BwrEvent.MatchId), 8), (nameof(BwrEvent.GameFrame), 12), (nameof(BwrEvent.Unit), 16),
        (nameof(BwrEvent.OtherUnit), 24), (nameof(BwrEvent.Player), 32), (nameof(BwrEvent.OtherPlayer), 36), (nameof(BwrEvent.TypeId), 40),
        (nameof(BwrEvent.Value), 44), (nameof(BwrEvent.X), 48), (nameof(BwrEvent.Y), 52));

    [Fact]
    public void Input() => AssertLayout<BwrInput>(36,
        (nameof(BwrInput.Size), 0), (nameof(BwrInput.Kind), 4), (nameof(BwrInput.Button), 5), (nameof(BwrInput.Repeat), 6), (nameof(BwrInput.Reserved), 7),
        (nameof(BwrInput.Modifiers), 8), (nameof(BwrInput.Key), 12), (nameof(BwrInput.X), 16), (nameof(BwrInput.Y), 20), (nameof(BwrInput.Wheel), 24),
        (nameof(BwrInput.RenderX), 28), (nameof(BwrInput.RenderY), 32));

    [Fact]
    public void Shape() => AssertLayout<BwrShape>(232,
        (nameof(BwrShape.Kind), 0), (nameof(BwrShape.Coordinates), 1), (nameof(BwrShape.Solid), 2), (nameof(BwrShape.TextSize), 3),
        (nameof(BwrShape.X1), 4), (nameof(BwrShape.Y1), 8), (nameof(BwrShape.X2), 12), (nameof(BwrShape.Y2), 16),
        (nameof(BwrShape.Extra1), 20), (nameof(BwrShape.Extra2), 24), (nameof(BwrShape.Color), 28), (nameof(BwrShape.DataOffset), 32), (nameof(BwrShape.DataLen), 36),
        (nameof(BwrShape.AnchorX), 40), (nameof(BwrShape.AnchorY), 44), (nameof(BwrShape.Image), 48), (nameof(BwrShape.SourceX), 52), (nameof(BwrShape.SourceHeight), 64),
        (nameof(BwrShape.Slice), 68), (nameof(BwrShape.Rotation), 72), (nameof(BwrShape.Stroke), 76), (nameof(BwrShape.Radius), 80), (nameof(BwrShape.Feather), 84),
        (nameof(BwrShape.Color2), 88), (nameof(BwrShape.Angle), 92), (nameof(BwrShape.Dash), 96), (nameof(BwrShape.Gap), 100), (nameof(BwrShape.ArcStart), 104),
        (nameof(BwrShape.ArcSweep), 108), (nameof(BwrShape.Font), 112), (nameof(BwrShape.Outline), 116), (nameof(BwrShape.OutlineColor), 120),
        (nameof(BwrShape.ShadowX), 124), (nameof(BwrShape.ShadowY), 128), (nameof(BwrShape.ShadowBlur), 132), (nameof(BwrShape.ShadowColor), 136),
        (nameof(BwrShape.WrapWidth), 140), (nameof(BwrShape.LineGap), 144), (nameof(BwrShape.LetterGap), 148), (nameof(BwrShape.Align), 152),
        (nameof(BwrShape.Valign), 153), (nameof(BwrShape.MaxLines), 154), (nameof(BwrShape.Target), 156), (nameof(BwrShape.TargetBox), 157),
        (nameof(BwrShape.Layer), 158), (nameof(BwrShape.TargetEdge), 159), (nameof(BwrShape.TargetId), 160), (nameof(BwrShape.TargetX), 168),
        (nameof(BwrShape.TargetY), 172), (nameof(BwrShape.SpanX), 176), (nameof(BwrShape.SpanY), 180), (nameof(BwrShape.TargetNameOffset), 184),
        (nameof(BwrShape.TargetNameLen), 188), (nameof(BwrShape.Key), 192), (nameof(BwrShape.Duration), 196),
        (nameof(BwrShape.Delay), 198), (nameof(BwrShape.Ease), 200), (nameof(BwrShape.EnterAlpha), 201), (nameof(BwrShape.EnterScale), 202),
        (nameof(BwrShape.Wave), 203), (nameof(BwrShape.EnterX), 204), (nameof(BwrShape.EnterY), 206), (nameof(BwrShape.PulsePeriod), 208),
        (nameof(BwrShape.PulsePhase), 210), (nameof(BwrShape.PulseCount), 212), (nameof(BwrShape.PulseX), 214), (nameof(BwrShape.PulseY), 216),
        (nameof(BwrShape.PulseScale), 218), (nameof(BwrShape.PulseFade), 219), (nameof(BwrShape.PulseColor), 220), (nameof(BwrShape.Spin), 224),
        (nameof(BwrShape.BackdropBlur), 228), (nameof(BwrShape.BackdropDarken), 230), (nameof(BwrShape.BackdropDesaturate), 231));

    [Fact]
    public void TargetRect() => AssertLayout<BwrTargetRect>(40,
        (nameof(BwrTargetRect.Size), 0), (nameof(BwrTargetRect.Shown), 4), (nameof(BwrTargetRect.RenderLeft), 8), (nameof(BwrTargetRect.GameLeft), 24),
        (nameof(BwrTargetRect.GameBottom), 36));

    [Fact]
    public void Picture() => AssertLayout<BwrPicture>(16 + P,
        (nameof(BwrPicture.Id), 0), (nameof(BwrPicture.Status), 4), (nameof(BwrPicture.Width), 8), (nameof(BwrPicture.Height), 12), (nameof(BwrPicture.Rgba), 16));

    [Fact]
    public void Pictures() => AssertLayout<BwrPictures>(16 + P,
        (nameof(BwrPictures.Size), 0), (nameof(BwrPictures.Count), 4), (nameof(BwrPictures.PictureSize), 8), (nameof(BwrPictures.Pictures), 16));

    [Fact]
    public void DrawList() => AssertLayout<BwrDrawList>(160 + 3 * P,
        (nameof(BwrDrawList.Size), 0), (nameof(BwrDrawList.Count), 4), (nameof(BwrDrawList.Shapes), 8), (nameof(BwrDrawList.Text), 8 + P),
        (nameof(BwrDrawList.Pixels), 8 + 2 * P), (nameof(BwrDrawList.ShapeSize), 8 + 3 * P), (nameof(BwrDrawList.TextBytes), 12 + 3 * P),
        (nameof(BwrDrawList.PixelBytes), 16 + 3 * P), (nameof(BwrDrawList.Colors), 20 + 3 * P), (nameof(BwrDrawList.TextColors), 24 + 3 * P),
        (nameof(BwrDrawList.Resolution), 152 + 3 * P), (nameof(BwrDrawList.Reserved), 156 + 3 * P));

    [Fact]
    public void StartOptions() => AssertLayout<BwrStartOptions>(8 + 5 * P,
        (nameof(BwrStartOptions.Flags), 4), (nameof(BwrStartOptions.Executable), 8), (nameof(BwrStartOptions.Environment), 8 + 4 * P));

    [Fact]
    public void Stage() => AssertLayout<BwrStage>(20,
        (nameof(BwrStage.Size), 0), (nameof(BwrStage.Stage), 4), (nameof(BwrStage.Flags), 8), (nameof(BwrStage.MatchId), 12), (nameof(BwrStage.GameMode), 16));

    [Fact]
    public void LobbyConfig() => AssertLayout<BwrLobbyConfig>(24 + 4 * P,
        (nameof(BwrLobbyConfig.Size), 0), (nameof(BwrLobbyConfig.Mode), 4), (nameof(BwrLobbyConfig.GameType), 8), (nameof(BwrLobbyConfig.GameSubtype), 12),
        (nameof(BwrLobbyConfig.Race), 16), (nameof(BwrLobbyConfig.Map), 16 + P), (nameof(BwrLobbyConfig.Game), 16 + 2 * P),
        (nameof(BwrLobbyConfig.Password), 16 + 3 * P), (nameof(BwrLobbyConfig.Visibility), 16 + 4 * P), (nameof(BwrLobbyConfig.TurnRate), 20 + 4 * P));

    [Fact]
    public void MatchPlayer() => AssertLayout<BwrMatchPlayer>(16 + P,
        (nameof(BwrMatchPlayer.Kind), 0), (nameof(BwrMatchPlayer.Slot), 4), (nameof(BwrMatchPlayer.NetworkId), 8), (nameof(BwrMatchPlayer.Race), 12),
        (nameof(BwrMatchPlayer.Name), 16));

    [Fact]
    public void MatchConfig() => AssertLayout<BwrMatchConfig>(40 + 3 * P,
        (nameof(BwrMatchConfig.Size), 0), (nameof(BwrMatchConfig.GameType), 4), (nameof(BwrMatchConfig.GameSubtype), 8), (nameof(BwrMatchConfig.Seed), 12),
        (nameof(BwrMatchConfig.TurnRate), 16), (nameof(BwrMatchConfig.Latency), 20), (nameof(BwrMatchConfig.LocalNetworkId), 24),
        (nameof(BwrMatchConfig.PlayerCount), 28), (nameof(BwrMatchConfig.Map), 32), (nameof(BwrMatchConfig.Game), 32 + P),
        (nameof(BwrMatchConfig.Players), 32 + 2 * P), (nameof(BwrMatchConfig.PlayerSize), 32 + 3 * P), (nameof(BwrMatchConfig.Reserved), 36 + 3 * P));

    [Fact]
    public void LobbySlot() => AssertLayout<BwrLobbySlot>(12, (nameof(BwrLobbySlot.Kind), 4), (nameof(BwrLobbySlot.Race), 8));

    [Fact]
    public void Lobby() => AssertLayout<BwrLobby>(32, (nameof(BwrLobby.State), 4), (nameof(BwrLobby.Kind), 8), (nameof(BwrLobby.Race), 20),
        (nameof(BwrLobby.LocalSlot), 28), (nameof(BwrLobby.Reserved), 29));

    [Fact]
    public void MenuControl() => AssertLayout<BwrMenuControl>(48 + P,
        (nameof(BwrMenuControl.Flags), 0), (nameof(BwrMenuControl.Id), 4), (nameof(BwrMenuControl.Entries), 8), (nameof(BwrMenuControl.Selected), 12),
        (nameof(BwrMenuControl.ScreenRow), 16), (nameof(BwrMenuControl.TextBytes), 20), (nameof(BwrMenuControl.Text), 24),
        (nameof(BwrMenuControl.Left), 24 + P), (nameof(BwrMenuControl.Top), 28 + P), (nameof(BwrMenuControl.Right), 32 + P),
        (nameof(BwrMenuControl.Bottom), 36 + P), (nameof(BwrMenuControl.Kind), 40 + P), (nameof(BwrMenuControl.Reserved), 44 + P));

    [Fact]
    public void GameFace() => AssertLayout<BwrGameFace>(16 + P,
        (nameof(BwrGameFace.Face), 0), (nameof(BwrGameFace.Rank), 4), (nameof(BwrGameFace.Bytes), 8), (nameof(BwrGameFace.FamilyBytes), 12),
        (nameof(BwrGameFace.Family), 16));

    private static string Pascal(string field) =>
        string.Concat(field.TrimStart('_').Split('_').Select(word => char.ToUpperInvariant(word[0]) + word[1..]));
}
