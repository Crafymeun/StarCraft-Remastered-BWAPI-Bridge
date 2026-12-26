using BwrApi.Native;

namespace BwrApi.Client;

/// <summary>Managed reads of the text of <see cref="BwrMenuControl"/> and <see cref="BwrGameFace"/>, which the session holds until its next call that reads such rows, and reads and writes of the fixed buffers of <see cref="BwrLobby"/> and <see cref="BwrTint"/>, which are raw inline arrays in the native layout.</summary>
public static unsafe class BwrStructExtensions
{
    /// <summary>The name of the screen row <paramref name="index"/> of <paramref name="rows"/> (from <see cref="BwrSession.MenuRead"/>) belongs to, such as <c>MainMenu</c>.</summary>
    public static string ScreenName(this BwrMenuControl[] rows, int index) => rows[(int)rows[index].ScreenRow].ControlText();

    /// <summary>The text of the control as the game holds it (the screen's own name for a screen row); read while the session holds it, until its next <see cref="BwrSession.MenuRead"/>.</summary>
    public static string ControlText(this in BwrMenuControl row) => row.Text == null ? "" : System.Text.Encoding.UTF8.GetString(row.Text, checked((int)row.TextBytes));

    /// <summary>Sets the factors the tint multiplies by, each 0 or more.</summary>
    public static void SetMultiply(ref this BwrTint tint, float red, float green, float blue, float alpha = 1)
    {
        fixed (float* multiply = tint.Multiply)
            new Span<float>(multiply, 4).SetValues(red, green, blue, alpha);
    }

    /// <summary>Sets the color a unit's owner's parts are drawn in, each channel 0 or more and 1 the full channel; all 0 leaves the game's.</summary>
    public static void SetPlayerColor(ref this BwrTint tint, float red, float green, float blue, float alpha = 1)
    {
        fixed (float* color = tint.PlayerColor)
            new Span<float>(color, 4).SetValues(red, green, blue, alpha);
    }

    private static void SetValues(this Span<float> four, float red, float green, float blue, float alpha)
    {
        four[0] = red;
        four[1] = green;
        four[2] = blue;
        four[3] = alpha;
    }

    /// <summary>The family name of the game font's face, from its font file; empty when the file names none. Read while the session holds it, until its next <see cref="BwrSession.GameFontRead"/>.</summary>
    public static string FamilyName(this in BwrGameFace face) => face.Family == null ? "" : System.Text.Encoding.UTF8.GetString(face.Family, checked((int)face.FamilyBytes));

    /// <summary>The kind of lobby slot <paramref name="slot"/>: 0 to 7 the player slots, 8 to 11 the observer slots.</summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="slot"/> is not 0 to 11.</exception>
    public static BwrSlotKind SlotKind(this in BwrLobby lobby, int slot)
    {
        ArgumentOutOfRangeException.ThrowIfGreaterThan((uint)slot, 11u);
        fixed (byte* kinds = lobby.Kind)
            return (BwrSlotKind)kinds[slot];
    }

    /// <summary>The race of slot <paramref name="slot"/> as the lobby shows it; null for a slot that has none, as every observer slot.</summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="slot"/> is not 0 to 11.</exception>
    public static BwrRace? SlotRace(this in BwrLobby lobby, int slot)
    {
        ArgumentOutOfRangeException.ThrowIfGreaterThan((uint)slot, 11u);
        fixed (byte* races = lobby.Race)
            return slot >= 8 || races[slot] == byte.MaxValue ? null : (BwrRace)races[slot];
    }
}
