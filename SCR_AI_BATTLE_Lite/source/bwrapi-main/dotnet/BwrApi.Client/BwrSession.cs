using System.Diagnostics.CodeAnalysis;
using System.Runtime.InteropServices;
using BwrApi.Native;

namespace BwrApi.Client;

/// <summary>Failure of a bwrapi call, with the native status and message. The message is the native library's own text of the call and says what failed and what to do.</summary>
/// <remarks>
/// <see cref="BwrStatus.Gone"/> means only that the game process exited; nothing on that session works again. <see cref="BwrStatus.Failed"/> means the call was tried and failed for a
/// reason outside the caller that the message names (a window or panel that is not there yet, a menu screen that closed, a system error); calling again may work once that changes.
/// <see cref="BwrStatus.Unsupported"/> means this session, game or system cannot do it and calling again does not change that, for example a callback on a session from
/// <see cref="BwrSession.Open"/>. <see cref="BwrStatus.NoDll"/> means the game runs no in-game DLL of this build yet: wait for <see cref="BwrCapabilities.Commands"/> or load it with
/// <see cref="BwrSession.Attach"/>.
/// </remarks>
/// <param name="status">The status the native call returned.</param>
/// <param name="message">The native message of the call.</param>
public sealed class BwrException(BwrStatus status, string message) : Exception(message)
{
    /// <summary>The status the native call returned.</summary>
    public BwrStatus Status { get; } = status;
}

/// <summary>One line of the in-game chat, from <see cref="BwrSession.ChatNext"/>.</summary>
/// <param name="Kind"><see cref="BwrChatKind.Sent"/> for a line the local player typed, <see cref="BwrChatKind.Received"/> for a line the game recorded as received.</param>
/// <param name="Player">The game player number a received line came from; <see cref="uint.MaxValue"/> for a sent line.</param>
/// <param name="Text">The line.</param>
public readonly record struct BwrChatLine(BwrChatKind Kind, uint Player, string Text);

/// <summary>How a command or a request stands, from <see cref="BwrSession.ResultPoll"/> and <see cref="BwrSession.ResultWait"/>.</summary>
/// <param name="State">The state; <see cref="BwrResultState.Pending"/> until it ended, <see cref="BwrResultState.Ok"/> when its effect shows in the game.</param>
/// <param name="FrameHint">The game frame the id was submitted against, 0 when it was set before it reached the game thread.</param>
/// <param name="Message">Why it did not end <see cref="BwrResultState.Ok"/>: for a command a sentence of the library, for a request the text the game put up or the library's own. Empty while pending, when ok and once expired.</param>
public readonly record struct BwrOutcome(BwrResultState State, uint FrameHint, string Message);

/// <summary>A picture of <see cref="BwrSession.PictureRead"/>.</summary>
/// <param name="Id">The id asked for.</param>
/// <param name="Status"><see cref="BwrStatus.Ok"/>; <see cref="BwrStatus.Invalid"/> when the game's data holds no picture of the id, <see cref="BwrStatus.Failed"/> when it could not give it.</param>
/// <param name="Width">Width in pixels; 0 unless ok.</param>
/// <param name="Height">Height in pixels; 0 unless ok.</param>
/// <param name="Rgba"><c>Width * Height</c> pixels of R, G, B, A bytes, the top row first, straight alpha; empty unless ok.</param>
public readonly record struct BwrGamePicture(uint Id, BwrStatus Status, uint Width, uint Height, byte[] Rgba);

/// <summary>A player of <see cref="BwrSession.MatchStart"/>.</summary>
/// <param name="Kind"><see cref="BwrSlotKind.Human"/>, <see cref="BwrSlotKind.Computer"/> or <see cref="BwrSlotKind.Observer"/>.</param>
/// <param name="Slot">The player slot, 0 to 7; an observer's observer slot, 0 to 3.</param>
/// <param name="NetworkId">A person's network id, its relay slot: 0 to 7 for a player, 8 plus the observer slot for an observer; different for every person.</param>
/// <param name="Race">The race.</param>
/// <param name="Name">A person's name, 1 to 24 UTF-8 bytes; null lets the game name a computer.</param>
public readonly record struct BwrMatchSeat(BwrSlotKind Kind, uint Slot, uint NetworkId = 0, BwrRace Race = BwrRace.Random, string? Name = null);

/// <summary>What <see cref="BwrSession.StartGame"/> starts.</summary>
/// <param name="Executable">The game's executable.</param>
public sealed record BwrGameStartOptions(string Executable)
{
    /// <summary>The command line after the executable. Null gives the game <c>-launch</c>, which a game that Battle.net did not start needs (it ends within seconds without); a string, the empty one among them, is used as it is.</summary>
    public string? Arguments { get; init; }

    /// <summary>The working directory; null takes the executable's folder.</summary>
    public string? Directory { get; init; }

    /// <summary>The bwrapi.dll of the game's pointer width. Null takes this process's own library for a game of this process's pointer width, and the other width's file of the package's <c>runtimes</c> folder for a game of the other width.</summary>
    public string? Bwrapi { get; init; }

    /// <summary>Variables added to this process's environment for the game; a name already set is replaced, whatever its case. Per-instance BWAPI settings go in as <c>BWAPI_CONFIG_&lt;SECTION&gt;__&lt;KEY&gt;</c>.</summary>
    public IReadOnlyDictionary<string, string>? Environment { get; init; }

    /// <summary><see cref="BwrStartFlags.OtherInstances"/> closes the single-instance events of the games already running from the same executable, so one more can start.</summary>
    public BwrStartFlags Flags { get; init; }
}

/// <summary>
/// A connection to one running game, used from one thread at a time. Without the in-game DLL, reads go straight to the game's memory.
/// </summary>
/// <remarks>
/// Calls are of four groups. Reading (<see cref="Subscribe"/>, <see cref="TryAcquire"/>, <see cref="Stage"/>, the menus and panels) works from any process on any game. Commands and requests
/// (<see cref="Submit(BwrCommandBatch)"/>, the lobby, <see cref="MenuPress"/>, <see cref="ConfigApply"/>, ...) need the in-game DLL of this build in the game
/// (<see cref="BwrCapabilities.Commands"/>), else they throw <see cref="BwrStatus.NoDll"/>. The screen calls (<see cref="Draw"/>, <see cref="ImageSet"/>, <see cref="FontSet"/>, <see cref="TextSize"/>, <see cref="UiHide"/>, <see cref="MenuHide"/>,
/// <see cref="TintSet"/>, <see cref="CursorScale"/>, <see cref="FilterSet"/>, <see cref="InputCapture"/>, <see cref="InputPoll"/>, <see cref="RenderWait"/>, ...) and the chat calls (<see cref="ChatCapture"/>, <see cref="ChatNext"/>, <see cref="BwrCapabilities.Chat"/>) work from <see cref="Open"/> as from <see cref="OpenSelf"/> when the game
/// runs the in-game DLL (<see cref="BwrCapabilities.Screen"/>; <see cref="BwrCapabilities.ScreenParts"/> for <see cref="TintSet"/>, <see cref="CursorScale"/>, <see cref="CursorRead"/>, <see cref="WorldHeight"/>, <see cref="UnexploredShade"/> and the
/// <see cref="UiHide"/> parts past <see cref="BwrPart.Hud"/>). The in-game calls (<see cref="FrameCallbackSet"/>, <see cref="LoopCallbackSet"/>, <see cref="InputCallbackSet"/>, <see cref="RenderCallbackSet"/>,
/// and <see cref="TextSize"/> of the game's own font) work only on a session from <see cref="OpenSelf"/> in a module that runs inside the game
/// (<see cref="BwrCapabilities.Callbacks"/> says the session has them); on a session from <see cref="Open"/> they throw <see cref="BwrStatus.Unsupported"/>.
/// </remarks>
public sealed class BwrSession : IDisposable
{
    private readonly BwrSessionHandle handle;

    internal BwrSession(BwrSessionHandle handle) => this.handle = handle;

    /// <summary>Opens a session on the running game with process id <paramref name="processId"/>.</summary>
    /// <exception cref="BwrException">No process has the id (<see cref="BwrStatus.Gone"/>), the process cannot be opened (<see cref="BwrStatus.Failed"/>, the message says why), it is not a supported game build (<see cref="BwrStatus.UnsupportedBuild"/>), or it is a 64-bit game and this process is 32-bit (<see cref="BwrStatus.Unsupported"/>).</exception>
    /// <exception cref="BwrLibraryException"><c>bwrapi.dll</c> is not found or is not this binding's ABI major version (see <see cref="BwrLibrary.Load"/>).</exception>
    public static BwrSession Open(uint processId)
    {
        BwrLibrary.EnsureLoaded();
        BwrStatus status = BwrNative.Open(processId, out nint session);
        if (status != BwrStatus.Ok)
            throw Fail(status, 0);
        return new BwrSession(new BwrSessionHandle(session));
    }

    /// <summary>Opens a session on this process, which must be a game running an in-game module: reads happen on the game thread at the frame boundary, and the callbacks and the measuring of the game's own font work only on such a session.</summary>
    /// <exception cref="BwrException">This process is not a supported game build.</exception>
    /// <exception cref="BwrLibraryException"><c>bwrapi.dll</c> is not found or is not this binding's ABI major version (see <see cref="BwrLibrary.Load"/>).</exception>
    public static BwrSession OpenSelf()
    {
        BwrLibrary.EnsureLoaded();
        BwrStatus status = BwrNative.OpenSelf(out nint session);
        if (status != BwrStatus.Ok)
            throw Fail(status, 0);
        return new BwrSession(new BwrSessionHandle(session));
    }

    /// <summary>Selects the sources <see cref="TryAcquire"/> and <see cref="TryAcquireLast"/> read.</summary>
    public void Subscribe(BwrSource sources)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.Subscribe(h.Value, sources));
    }

    /// <summary>Waits for a game frame newer than the last acquired one; false on timeout or when no match runs, throws when the game process is gone.</summary>
    /// <param name="timeout">How long to wait at most (<see cref="Timeout.InfiniteTimeSpan"/> for no limit, <see cref="TimeSpan.Zero"/> to only look).</param>
    /// <exception cref="BwrException">The game process is gone (<see cref="BwrStatus.Gone"/>).</exception>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="timeout"/> is negative.</exception>
    public bool Step(TimeSpan timeout)
    {
        using HandleLease h = Lease();
        BwrStatus status = BwrNative.Step(h.Value, BwrRequest.Milliseconds(timeout));
        if (status is BwrStatus.Timeout or BwrStatus.NotInGame)
            return false;
        if (status != BwrStatus.Ok)
            throw h.Fail(status);
        return true;
    }

    /// <summary>Reads the subscribed sources of the current frame; false when no match runs.</summary>
    /// <exception cref="BwrException">The game process is gone (<see cref="BwrStatus.Gone"/>), its memory cannot be read (<see cref="BwrStatus.Failed"/>), or the frame could not be read just now (<see cref="BwrStatus.Timeout"/>; call again).</exception>
    public unsafe bool TryAcquire([NotNullWhen(true)] out BwrFrameLease? lease)
    {
        using HandleLease h = Lease();
        lease = null;
        BwrStatus status = BwrNative.Acquire(h.Value, out BwrFrame* frame);
        if (status == BwrStatus.NotInGame)
            return false;
        if (status != BwrStatus.Ok)
            throw h.Fail(status);
        lease = new BwrFrameLease(frame);
        return true;
    }

    /// <summary>Reads the last frame the game published of the match that ended last, so that the match's result (<see cref="BwrPlayers.Victory"/>, the scores, <see cref="BwrGame.LocalResult"/>) stays readable after the match. The lease lives as one from <see cref="TryAcquire"/> does. The frame carries the sources that were subscribed before the match ended, not the tables read once per match (terrain to trigger actions); a program that wants the result subscribes to <see cref="BwrSource.Players"/> and <see cref="BwrSource.Game"/> before the match ends. Needs a session from <see cref="Open"/> on a game that runs the in-game DLL.</summary>
    /// <returns>False when no match has ended yet.</returns>
    /// <exception cref="BwrException">The game runs no in-game DLL (<see cref="BwrStatus.NoDll"/>), the session is a self-open (<see cref="BwrStatus.Unsupported"/>, which sees every frame in its frame callback), the frame was being written the whole wait (<see cref="BwrStatus.Timeout"/>; call again), or the game process is gone (<see cref="BwrStatus.Gone"/>).</exception>
    public unsafe bool TryAcquireLast([NotNullWhen(true)] out BwrFrameLease? lease)
    {
        using HandleLease h = Lease();
        lease = null;
        BwrStatus status = BwrNative.AcquireLast(h.Value, out BwrFrame* frame);
        if (status == BwrStatus.NotInGame)
            return false;
        if (status != BwrStatus.Ok)
            throw h.Fail(status);
        lease = new BwrFrameLease(frame);
        return true;
    }

    /// <summary>Opens a session on game <paramref name="processId"/> once its in-game DLL takes commands, trying every <paramref name="interval"/> for up to <paramref name="timeout"/>. Use it after <see cref="StartGame"/>, which returns before the DLL has installed; for a game already running use <see cref="Attach"/>.</summary>
    /// <param name="processId">The game's process id.</param>
    /// <param name="timeout">How long to wait at most.</param>
    /// <param name="interval">The pause between tries; null takes 100 ms.</param>
    /// <param name="between">Runs after each try that did not succeed; it may throw to stop the wait.</param>
    /// <exception cref="TimeoutException">The in-game DLL took no commands within <paramref name="timeout"/>; the message gives the last open failure.</exception>
    /// <exception cref="BwrException">At once, whatever the failure but <see cref="BwrStatus.Failed"/> of the open (which is tried again): the game exited (<see cref="BwrStatus.Gone"/>), the process is not a supported game build (<see cref="BwrStatus.UnsupportedBuild"/>) or cannot be read from this process (<see cref="BwrStatus.Unsupported"/>), the in-game DLL could not install its frame hook (<see cref="BwrStatus.InstallFailed"/>), or it is of another build than this library (<see cref="BwrStatus.NoDll"/>); the message says why.</exception>
    /// <exception cref="BwrLibraryException"><c>bwrapi.dll</c> is not found or is not this binding's ABI major version (see <see cref="BwrLibrary.Load"/>).</exception>
    public static BwrSession OpenWithCommands(uint processId, TimeSpan timeout, TimeSpan? interval = null, Action? between = null)
    {
        TimeSpan pause = interval ?? TimeSpan.FromMilliseconds(100);
        long deadline = Environment.TickCount64 + BwrRequest.Milliseconds(timeout);
        string lastError = "";
        while (true)
        {
            BwrSession? session = null;
            try
            {
                session = Open(processId);
            }
            catch (BwrException error) when (error.Status == BwrStatus.Failed)
            {
                lastError = error.Message;
            }
            if (session is not null)
            {
                bool ready = false;
                try
                {
                    ready = (session.Capabilities() & BwrCapabilities.Commands) != 0;
                }
                finally
                {
                    if (!ready)
                        session.Dispose();
                }
                if (ready)
                    return session;
            }
            between?.Invoke();
            if (Environment.TickCount64 >= deadline)
                throw new TimeoutException($"the in-game DLL took no commands in StarCraft process {processId} within {BwrRequest.Milliseconds(timeout)} ms{(lastError.Length == 0 ? "" : $": {lastError}")}");
            Thread.Sleep(pause);
        }
    }

    /// <summary>Opens a session on the running game <paramref name="processId"/> that takes commands: puts the in-game DLL into the game when it is not there (the package's <c>bwrapi.dll</c> of the game's pointer width) and waits for it to install. The game window must exist, so the injection is tried again until it does.</summary>
    /// <param name="processId">The game's process id.</param>
    /// <param name="timeout">How long to wait at most for the injection and the install together; null takes 30 seconds, as Python's <c>Session.attach</c> does.</param>
    /// <param name="interval">The pause between tries; null takes 100 ms.</param>
    /// <exception cref="BwrException">The injection kept failing until <paramref name="timeout"/> (<see cref="BwrStatus.Failed"/>, the message says why), or one of the failures of <see cref="OpenWithCommands"/>.</exception>
    /// <exception cref="TimeoutException">The in-game DLL took no commands in time.</exception>
    /// <exception cref="BwrLibraryException"><c>bwrapi.dll</c> is not found or is not this binding's ABI major version, or the game has the other pointer width and the package's file of that width is not found.</exception>
    public static BwrSession Attach(uint processId, TimeSpan? timeout = null, TimeSpan? interval = null)
    {
        TimeSpan pause = interval ?? TimeSpan.FromMilliseconds(100);
        long deadline = Environment.TickCount64 + BwrRequest.Milliseconds(timeout ?? TimeSpan.FromSeconds(30));
        BwrLibrary.EnsureLoaded();
        string? library = BwrLibrary.LibraryForProcess(processId);
        while (true)
        {
            try
            {
                InjectDll(processId, library);
                break;
            }
            catch (BwrException error) when (error.Status == BwrStatus.Failed && Environment.TickCount64 < deadline)
            {
                Thread.Sleep(pause);
            }
        }
        return OpenWithCommands(processId, TimeSpan.FromMilliseconds(Math.Max(0, deadline - Environment.TickCount64)), pause);
    }

    /// <summary>Starts the game <paramref name="options"/> names with the in-game DLL loaded before the game's code runs; returns the process id. The DLL installs after the call returns: wait for it with <see cref="OpenWithCommands"/>.</summary>
    /// <exception cref="BwrException">Another StarCraft is running and <see cref="BwrGameStartOptions.Flags"/> lacks <see cref="BwrStartFlags.OtherInstances"/> (<see cref="BwrStatus.OtherGame"/>; nothing was started), the game cannot be started (<see cref="BwrStatus.Failed"/>, with the Windows error as the message), or an environment entry is malformed (<see cref="BwrStatus.Invalid"/>).</exception>
    /// <exception cref="BwrLibraryException"><c>bwrapi.dll</c> is not found or is not this binding's ABI major version (see <see cref="BwrLibrary.Load"/>), the game has the other pointer width and the package's file of that width is not found, or the game is an x64 game and this process is 32-bit (start it from a 64-bit process).</exception>
    public static unsafe uint StartGame(BwrGameStartOptions options)
    {
        BwrLibrary.EnsureLoaded();
        if (!Environment.Is64BitProcess && BwrLibrary.GameWidth(options.Executable) == "x64")
            throw new BwrLibraryException($"{options.Executable} is an x64 game, and a 32-bit process cannot start one: it cannot list the game's modules to see bwrapi.dll load. Start it from a 64-bit process.");
        string? bwrapi = options.Bwrapi ?? BwrLibrary.LibraryForGame(options.Executable);
        string? environment = null;
        if (options.Environment is { Count: > 0 })
            environment = string.Concat(options.Environment.Select(pair => $"{pair.Key}={pair.Value}\0"));
        BwrStartOptions native = new() { Size = (uint)sizeof(BwrStartOptions), Flags = options.Flags };
        try
        {
            native.Executable = Utf8(options.Executable);
            native.Arguments = Utf8(options.Arguments);
            native.Directory = Utf8(options.Directory);
            native.Bwrapi = Utf8(bwrapi);
            native.Environment = Utf8(environment);
            BwrStatus status = BwrNative.Start(in native, out uint processId);
            if (status == BwrStatus.OtherGame)
                throw new BwrException(status, $"{Fail(status, 0).Message} (BwrStartFlags.OtherInstances)");
            if (status != BwrStatus.Ok)
                throw Fail(status, 0);
            return processId;
        }
        finally
        {
            Free(native.Executable);
            Free(native.Arguments);
            Free(native.Directory);
            Free(native.Bwrapi);
            Free(native.Environment);
        }
    }

    /// <summary>The stage the game is in (starting up, in its menus, loading, in a match).</summary>
    /// <exception cref="BwrException">The game process is gone (<see cref="BwrStatus.Gone"/>) or its memory cannot be read (<see cref="BwrStatus.Failed"/>).</exception>
    public unsafe BwrStage Stage()
    {
        using HandleLease h = Lease();
        BwrStage stage = new() { Size = (uint)sizeof(BwrStage) };
        h.Check(BwrNative.Stage(h.Value, ref stage));
        return stage;
    }

    /// <summary>What the game of this session can do now; a game still loading its in-game DLL gains bits later.</summary>
    /// <exception cref="BwrException">The in-game DLL could not install its frame hook (<see cref="BwrStatus.InstallFailed"/>), or is of another build than this library (<see cref="BwrStatus.NoDll"/>).</exception>
    public BwrCapabilities Capabilities()
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.Capabilities(h.Value, out BwrCapabilities capabilities));
        return capabilities;
    }

    /// <summary>Opens a lobby and waits there.</summary>
    /// <param name="mode">Single player, or which kind of game to host or join.</param>
    /// <param name="map">The path as bwapi.ini writes it; null when joining.</param>
    /// <param name="gameType">The game type a host opens.</param>
    /// <param name="game">The game to join (null: first listed), or the name a Battle.net host gives its game (null: the screen's).</param>
    /// <param name="race">The local player's race.</param>
    /// <param name="password">A Battle.net host's, or the one a Battle.net joiner answers a private game with.</param>
    /// <param name="visibility">A Battle.net host's.</param>
    /// <param name="turnRate">A Battle.net host's; 0 takes the screen's.</param>
    /// <param name="gameSubtype">The game type's setting, the game's number of an entry of the list the create screen shows below the game type (1, 2 and 3 are 2, 3 and 4 teams of a team type; the players of the first team in Top vs Bottom); 0 keeps the screen's.</param>
    /// <exception cref="BwrException">The request was refused, for example <see cref="BwrStatus.Invalid"/> for a malformed argument or <see cref="BwrStatus.NoDll"/> without the in-game DLL.</exception>
    public unsafe BwrRequest LobbyCreate(BwrLobbyMode mode, string? map, BwrGameType gameType = BwrGameType.Melee, BwrRace race = BwrRace.Random, string? game = null,
        string? password = null, BwrVisibility visibility = BwrVisibility.Public, uint turnRate = 0, uint gameSubtype = 0)
    {
        BwrLobbyConfig config = default;
        config.Size = (uint)sizeof(BwrLobbyConfig);
        config.Mode = mode;
        config.GameType = gameType;
        config.Race = race;
        config.Visibility = visibility;
        config.TurnRate = turnRate;
        config.GameSubtype = gameSubtype;
        using HandleLease h = Lease();
        try
        {
            config.Map = Utf8(map);
            config.Game = Utf8(game);
            config.Password = Utf8(password);
            h.Check(BwrNative.LobbyCreate(h.Value, &config, out ulong id));
            return new BwrRequest(this, id);
        }
        finally
        {
            Free(config.Map);
            Free(config.Game);
            Free(config.Password);
        }
    }

    /// <summary>Starts a network match from the menus without the lobby; the request ends once the match runs. Every game of the match
    /// takes the same arguments but its own <paramref name="localNetworkId"/>; a match of more than one person needs <see cref="BwrCapabilities.Relay"/>.</summary>
    /// <param name="map">The path as bwapi.ini writes it.</param>
    /// <param name="players">The players, computers and observers, 1 to 12.</param>
    /// <param name="localNetworkId">The network id of this game's own person.</param>
    /// <param name="gameType">The game type.</param>
    /// <param name="gameSubtype">The game type's setting as the game keeps it: 1 for melee.</param>
    /// <param name="seed">The match's random seed.</param>
    /// <param name="turnRate">Turns a second, 1 to 24; 0 takes 24.</param>
    /// <param name="latency">0 low, 1 high, 2 extra high.</param>
    /// <param name="game">The game's name, less than 24 UTF-8 bytes.</param>
    /// <exception cref="BwrException">The request was refused: <see cref="BwrStatus.Invalid"/> for players the game cannot seat or a name too long for the game's data, <see cref="BwrStatus.NoDll"/>
    /// without the in-game DLL.</exception>
    public unsafe BwrRequest MatchStart(string map, ReadOnlySpan<BwrMatchSeat> players, uint localNetworkId, BwrGameType gameType = BwrGameType.Melee,
        uint gameSubtype = 1, uint seed = 0, uint turnRate = 0, uint latency = 0, string? game = null)
    {
        BwrMatchPlayer[] rows = new BwrMatchPlayer[players.Length];
        BwrMatchConfig config = default;
        config.Size = (uint)sizeof(BwrMatchConfig);
        config.GameType = gameType;
        config.GameSubtype = gameSubtype;
        config.Seed = seed;
        config.TurnRate = turnRate;
        config.Latency = latency;
        config.LocalNetworkId = localNetworkId;
        config.PlayerCount = (uint)players.Length;
        config.PlayerSize = (uint)sizeof(BwrMatchPlayer);
        using HandleLease h = Lease();
        try
        {
            for (int index = 0; index < players.Length; index++)
            {
                BwrMatchSeat seat = players[index];
                rows[index] = new BwrMatchPlayer
                {
                    Kind = seat.Kind, Slot = seat.Slot, NetworkId = seat.NetworkId, Race = seat.Race, Name = Utf8(seat.Name),
                };
            }
            config.Map = Utf8(map);
            config.Game = Utf8(game);
            fixed (BwrMatchPlayer* first = rows)
            {
                config.Players = first;
                h.Check(BwrNative.MatchStart(h.Value, &config, out ulong id));
                return new BwrRequest(this, id);
            }
        }
        finally
        {
            foreach (BwrMatchPlayer row in rows)
                Free(row.Name);
            Free(config.Map);
            Free(config.Game);
        }
    }

    /// <summary>Changes slot <paramref name="slot"/> of the open lobby (0 to 7 the player slots, 8 to 11 the observer slots): who sits in
    /// it and with which race. The local player's slot (<see cref="BwrLobby.LocalSlot"/>, slot 0 in a single player game) takes
    /// <see cref="BwrSlotKind"/> Human; the other player slots take Computer,
    /// Closed, or for a network lobby's host Open; an observer slot takes Open (or ObserverOpen, the same there) or Closed from a network lobby's host. A player who sits
    /// in a slot the host changes leaves the lobby.</summary>
    public unsafe BwrRequest LobbySetSlot(uint slot, BwrSlotKind kind, BwrRace race)
    {
        using HandleLease h = Lease();
        BwrLobbySlot config = new() { Size = (uint)sizeof(BwrLobbySlot), Kind = kind, Race = race };
        h.Check(BwrNative.LobbySetSlot(h.Value, slot, &config, out ulong id));
        return new BwrRequest(this, id);
    }

    /// <summary>Moves the player in slot <paramref name="from"/> to slot <paramref name="to"/> of the open network lobby: the host swaps
    /// any two slots; a joined player moves itself between a player slot and an observer slot, to the slot the host gives it.</summary>
    public BwrRequest LobbyMove(uint from, uint to)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.LobbyMove(h.Value, from, to, out ulong id));
        return new BwrRequest(this, id);
    }

    /// <summary>Starts the game of the open lobby.</summary>
    public BwrRequest LobbyStart()
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.LobbyStart(h.Value, out ulong id));
        return new BwrRequest(this, id);
    }

    /// <summary>Backs out of the open lobby; it does not wait for the requests that drive the menus and ends them.</summary>
    public BwrRequest LobbyCancel()
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.LobbyCancel(h.Value, out ulong id));
        return new BwrRequest(this, id);
    }

    /// <summary>The state of the open lobby, the kind of each of its 12 slots (8 player, then 4 observer slots), the race of each player
    /// slot and the local player's slot.</summary>
    public unsafe BwrLobby LobbyRead()
    {
        using HandleLease h = Lease();
        BwrLobby lobby = new() { Size = (uint)sizeof(BwrLobby) };
        h.Check(BwrNative.LobbyRead(h.Value, ref lobby));
        return lobby;
    }

    /// <summary>The game's open menu screens, each screen's row (<see cref="BwrMenuFlags.Screen"/>) followed by its controls; read from the game's memory, so it needs no in-game DLL.</summary>
    public unsafe BwrMenuControl[] MenuRead()
    {
        using HandleLease h = Lease();
        uint rowSize = (uint)sizeof(BwrMenuControl);
        while (true)
        {
            h.Check(BwrNative.MenuRead(h.Value, null, 0, rowSize, out uint count));
            BwrMenuControl[] rows = new BwrMenuControl[count];
            uint total;
            fixed (BwrMenuControl* first = rows)
                h.Check(BwrNative.MenuRead(h.Value, first, count, rowSize, out total));
            if (total <= count)
                return total == count ? rows : rows[..(int)total];
        }
    }

    /// <summary>The text of entry <paramref name="index"/> of the list or combo box <paramref name="id"/> of the open screen <paramref name="screen"/>.</summary>
    /// <exception cref="BwrException">The screen is closed, has no such control, the control is no list or combo box, or it has no such entry (<see cref="BwrStatus.Failed"/>: the screens may change at any time).</exception>
    public unsafe string MenuEntry(string screen, int id, uint index)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.MenuEntry(h.Value, screen, id, index, null, 0, out uint length));
        byte[] text = new byte[length + 1];
        fixed (byte* buffer = text)
        {
            h.Check(BwrNative.MenuEntry(h.Value, screen, id, index, buffer, (uint)text.Length, out length));
            return Marshal.PtrToStringUTF8((nint)buffer) ?? "";
        }
    }

    /// <summary>Presses control <paramref name="id"/> of the open screen <paramref name="screen"/>; the request ends <see cref="BwrResultState.Ok"/> once the press was sent.</summary>
    /// <exception cref="BwrException"><paramref name="screen"/> is empty, or <paramref name="id"/> is not -32768 to 32767 (<see cref="BwrStatus.Invalid"/>).</exception>
    public BwrRequest MenuPress(string screen, int id)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.MenuPress(h.Value, screen, id, out ulong requestId));
        return new BwrRequest(this, requestId);
    }

    /// <summary>Picks entry <paramref name="index"/> of the list or combo box <paramref name="id"/> of the open screen <paramref name="screen"/>; the request ends <see cref="BwrResultState.Ok"/> once the choice was sent.</summary>
    /// <exception cref="BwrException"><paramref name="screen"/> is empty, or <paramref name="id"/> is not -32768 to 32767 (<see cref="BwrStatus.Invalid"/>).</exception>
    public BwrRequest MenuSelect(string screen, int id, uint index)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.MenuSelect(h.Value, screen, id, index, out ulong requestId));
        return new BwrRequest(this, requestId);
    }

    /// <summary>Hides control <paramref name="id"/> of the menu screen <paramref name="screen"/> (a name from <see cref="MenuRead"/>, any case; <paramref name="id"/> 0 is the screen itself) on every open screen of that name, also on one that opens later, by clearing the visible flag the game shows and hides its controls by; <paramref name="hidden"/> false shows it again. A screen that is not open is no error: the call names what to hide whenever it is open. Several sessions can hide one control; it shows again once none hides it, and closing the session shows what it hid. The console parts <see cref="BwrPart.Minimap"/> to <see cref="BwrPart.Resources"/> of <see cref="UiHide"/> are hidden the same way. Same sessions as <see cref="UiHide"/> (<see cref="BwrCapabilities.Screen"/>).</summary>
    /// <exception cref="BwrException"><paramref name="screen"/> is empty, or <paramref name="id"/> is not -32768 to 32767 (<see cref="BwrStatus.Invalid"/>); the game runs no in-game DLL (<see cref="BwrStatus.NoDll"/>).</exception>
    public void MenuHide(string screen, int id, bool hidden = true)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.MenuHide(h.Value, screen, id, hidden ? 1u : 0u));
    }

    /// <summary>Connects to the game's web panel <paramref name="panel"/>, such as <c>GameCreatePanel</c>; a change sent holds only while the connection stays open. The game answers only the newest connection to a panel, so this takes the panel from the screen's own page until the game loads the panel again.</summary>
    /// <exception cref="BwrException">The game shows no such panel or it cannot be reached (<see cref="BwrStatus.Failed"/>).</exception>
    public void PanelOpen(string panel)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.PanelOpen(h.Value, panel));
    }

    /// <summary>Sends <paramref name="endpoint"/> with the JSON <paramref name="dataJson"/> (null for <c>{}</c>) to the panel, as its own page does.</summary>
    /// <exception cref="BwrException">The session has no connection to the panel (<see cref="PanelOpen"/> it first) or the connection closed (<see cref="BwrStatus.Failed"/>), or <paramref name="dataJson"/> is no JSON (<see cref="BwrStatus.Invalid"/>).</exception>
    public void PanelSend(string panel, string endpoint, string? dataJson = null)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.PanelSend(h.Value, panel, endpoint, dataJson));
    }

    /// <summary>The next message the game sent to the panel as JSON <c>{"endpoint":...,"data":...}</c>, or null when none came within <paramref name="timeout"/>.</summary>
    /// <exception cref="BwrException">As <see cref="PanelSend"/>, for the connection.</exception>
    public unsafe string? PanelNext(string panel, TimeSpan timeout)
    {
        using HandleLease h = Lease();
        uint wait = BwrRequest.Milliseconds(timeout);
        uint capacity = 4096;
        while (true)
        {
            byte[] buffer = new byte[capacity];
            uint length;
            BwrStatus status;
            fixed (byte* text = buffer)
                status = BwrNative.PanelNext(h.Value, panel, text, capacity, out length, wait);
            if (status == BwrStatus.Timeout)
                return null;
            h.Check(status);
            if (length < capacity)
                return System.Text.Encoding.UTF8.GetString(buffer, 0, (int)length);
            capacity = length + 1;
            wait = 0;
        }
    }

    /// <summary>Closes the connection to the panel.</summary>
    public void PanelClose(string panel)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.PanelClose(h.Value, panel));
    }

    /// <summary>Puts <paramref name="html"/> just before <c>&lt;/head&gt;</c> of the page of the game's web panel <paramref name="panel"/> (such as <c>OptionsPanel</c>, the settings screen) each time the game serves it while this session is open; null or empty takes it off. A page already showing keeps what it had: the HTML goes in the next time the game loads the panel. Several sessions' HTML for one panel goes in the order each first set it. Needs <see cref="BwrCapabilities.PanelHtml"/>.</summary>
    /// <exception cref="BwrException"><see cref="BwrCapabilities.PanelHtml"/> is 0 (<see cref="BwrStatus.Unsupported"/>), the game runs no in-game DLL (<see cref="BwrStatus.NoDll"/>), or the panel name is malformed (<see cref="BwrStatus.Invalid"/>).</exception>
    public void PanelHtmlSet(string panel, string? html)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.PanelHtmlSet(h.Value, panel, html));
    }

    /// <summary>Queues the commands of <paramref name="batch"/> in order for the next frame boundary and returns their ids for <see cref="ResultPoll"/>; the batch keeps its units and text alive for the call and stays as it is, so <see cref="BwrCommandBatch.Clear"/> it before the next round. Needs the in-game DLL in the game. It allocates the returned array; <see cref="Submit(BwrCommandBatch, Span{ulong})"/> allocates nothing.</summary>
    /// <exception cref="BwrException">The call is refused and none is queued, for example <see cref="BwrStatus.Invalid"/> for no commands, <see cref="BwrStatus.Gone"/> when the game process exited, <see cref="BwrStatus.NoDll"/> when the game runs no in-game DLL of this build or <see cref="BwrStatus.InstallFailed"/> when that DLL could not install its frame hook.</exception>
    public ulong[] Submit(BwrCommandBatch batch)
    {
        ulong[] ids = new ulong[batch.Count];
        Submit(batch, ids);
        return ids;
    }

    /// <summary>Queues the commands of <paramref name="batch"/> in order and writes their ids to <paramref name="ids"/>.</summary>
    /// <param name="batch">The commands, built with <see cref="BwrCommandBatch"/>'s methods, one per kind.</param>
    /// <param name="ids">Receives one id per command, in order; it must hold at least as many as the batch has commands.</param>
    /// <exception cref="ArgumentException"><paramref name="ids"/> is shorter than the batch.</exception>
    /// <exception cref="BwrException">As <see cref="Submit(BwrCommandBatch)"/>.</exception>
    public void Submit(BwrCommandBatch batch, Span<ulong> ids)
    {
        if (ids.Length < batch.Count)
            throw new ArgumentException($"ids holds {ids.Length} entries for {batch.Count} commands", nameof(ids));
        using HandleLease h = Lease();
        h.Check(batch.Submit(h.Value, ids));
    }

    /// <summary>How command or request <paramref name="id"/> stands now, without waiting: <see cref="BwrResultState.Pending"/> until the frame boundary runs a command or the game thread ends a request, <see cref="BwrResultState.Expired"/> once the game dropped it from its history (the newest 1024 commands; every request that has not ended; an ended request while the session that posted it is open and no session read it, then until more than 64 read ones or ones of closed sessions are kept). A state other than Pending, Ok and Expired comes with the reason in <see cref="BwrOutcome.Message"/>.</summary>
    /// <exception cref="BwrException">The game never issued the id (<see cref="BwrStatus.Invalid"/>), the game process exited (<see cref="BwrStatus.Gone"/>), or the game runs no in-game DLL of this build (<see cref="BwrStatus.NoDll"/>) or that DLL could not install (<see cref="BwrStatus.InstallFailed"/>), or, for a request id, this process has no room to map the game's request results (<see cref="BwrStatus.Failed"/>).</exception>
    public unsafe BwrOutcome ResultPoll(ulong id)
    {
        using HandleLease h = Lease();
        BwrResult result = new() { Size = (uint)sizeof(BwrResult) };
        h.Check(BwrNative.ResultPoll(h.Value, id, ref result));
        return Outcome(h, result);
    }

    /// <summary>Waits up to <paramref name="timeout"/> for command or request <paramref name="id"/> to end; the outcome stays <see cref="BwrResultState.Pending"/> if it has not. A timeout does not stop it. The wait is one native call that cannot be cancelled: for a long wait use <see cref="BwrRequest.WaitAsync"/>, which can.</summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="timeout"/> is negative.</exception>
    /// <exception cref="BwrException">As <see cref="ResultPoll"/>, and <see cref="BwrStatus.Invalid"/> when called on the game thread (a frame callback), which would wait for itself.</exception>
    public unsafe BwrOutcome ResultWait(ulong id, TimeSpan timeout)
    {
        using HandleLease h = Lease();
        BwrResult result = new() { Size = (uint)sizeof(BwrResult) };
        BwrStatus status = BwrNative.ResultWait(h.Value, id, BwrRequest.Milliseconds(timeout), ref result);
        if (status is not (BwrStatus.Ok or BwrStatus.Timeout))
            h.Check(status);
        return Outcome(h, result);
    }

    /// <summary>Posts a keyboard message to the game's window as the player's keyboard would; works from any process on any game. With the in-game DLL the game sees exactly the modifiers <paramref name="action"/> names; without it the modifiers the player holds count for the key.</summary>
    /// <param name="key">A Windows virtual-key code (the UTF-16 code unit for <see cref="BwrKeyAction.Char"/>).</param>
    /// <param name="action">A <see cref="BwrKeyAction"/>; <see cref="BwrKeyAction.Shift"/>, <see cref="BwrKeyAction.Control"/> and <see cref="BwrKeyAction.Alt"/> are or-ed in and need the in-game DLL.</param>
    /// <exception cref="BwrException">The action is unknown (<see cref="BwrStatus.Invalid"/>), a modifier is set and the game runs no in-game DLL (<see cref="BwrStatus.NoDll"/>), the game has no window yet (<see cref="BwrStatus.Failed"/>), or the game exited (<see cref="BwrStatus.Gone"/>).</exception>
    public void Key(uint key, BwrKeyAction action)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.Key(h.Value, key, action));
    }

    /// <summary>Puts a mouse event of the player at game screen pixel (<paramref name="x"/>, <paramref name="y"/>) into the game, without moving the player's own mouse. Needs the in-game DLL.</summary>
    /// <param name="x">Pixels from the left of the game screen (the screen is 480 pixels tall; a point outside is taken at its nearest edge).</param>
    /// <param name="y">Pixels from the top of the game screen.</param>
    /// <param name="action">A <see cref="BwrMouseAction"/>; <see cref="BwrMouseAction.Shift"/>, <see cref="BwrMouseAction.Control"/> and <see cref="BwrMouseAction.Alt"/> are or-ed in; the game sees exactly those, and the modifiers the player holds besides are up for the event.</param>
    /// <exception cref="BwrException">The action is unknown (<see cref="BwrStatus.Invalid"/>), the game runs no in-game DLL (<see cref="BwrStatus.NoDll"/>), the game has no window yet (<see cref="BwrStatus.Failed"/>), or the game exited (<see cref="BwrStatus.Gone"/>).</exception>
    public void Mouse(int x, int y, BwrMouseAction action)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.Mouse(h.Value, x, y, action));
    }

    /// <summary>Hides the game's own interface <paramref name="parts"/> on the screen of the session's game, by dropping the game's own draw commands for them before the game draws them. The <see cref="Draw"/> overlay stays; a hidden world shows black. Several sessions can hide parts; a part shows again once none hides it, which closing the session also does. A hidden control's place still takes the player's clicks in the game: take them with <see cref="InputCapture"/>. Needs <see cref="BwrCapabilities.Screen"/>.</summary>
    /// <param name="parts">The <see cref="BwrPart"/> bits to hide, or <see cref="BwrPart.None"/> to show all. Hiding the HUD takes the console, minimap, command card, portrait and resource bar; the place of the console stays dark unless <see cref="WorldHeight"/> draws the world behind it. A bit past <see cref="BwrPart.Hud"/> needs <see cref="BwrCapabilities.ScreenParts"/>.</param>
    /// <exception cref="BwrException"><paramref name="parts"/> has an unknown bit (<see cref="BwrStatus.Invalid"/>), or the session cannot draw or the game cannot tell that part (<see cref="BwrStatus.Unsupported"/>).</exception>
    public void UiHide(BwrPart parts)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.UiHide(h.Value, (uint)parts));
    }

    /// <summary>Replaces all of this session's tints of the game's own screen with <paramref name="tints"/>, from the next screen update on; none (or <c>default</c>) takes them all off, which disposing the session also does. A tint names its target as a shape does and multiplies by <see cref="BwrTint.Multiply"/> (<see cref="BwrStructExtensions.SetMultiply"/>): a unit in its own pictures, with <see cref="BwrTint.PlayerColor"/> (<see cref="BwrStructExtensions.SetPlayerColor"/>) replacing its owner's color, any other target in the rectangle <see cref="BwrTint.TargetX"/>, <see cref="BwrTint.TargetY"/>, <see cref="BwrTint.SpanX"/>, <see cref="BwrTint.SpanY"/> of its own (0, 0, 1, 1 all of it), where the game's draw commands of the <see cref="BwrTint.Parts"/> bits (none: every command) are multiplied. The tints of several sessions multiply. A tint follows its target in the same screen update. Needs <see cref="BwrCapabilities.ScreenParts"/>.</summary>
    /// <param name="tints">The tints; a list with a value the DLL does not take is refused whole and the earlier tints stay.</param>
    /// <param name="text">The UTF-8 bytes the tints of a <see cref="BwrShapeTarget.Control"/> name their screen in with <see cref="BwrTint.TargetNameOffset"/> and <see cref="BwrTint.TargetNameLen"/>.</param>
    /// <exception cref="BwrException">A tint holds a value that is not accepted (<see cref="BwrStatus.Invalid"/>; the message names the tint and column), or <see cref="BwrCapabilities.ScreenParts"/> is 0 (<see cref="BwrStatus.Unsupported"/>).</exception>
    public unsafe void TintSet(ReadOnlySpan<BwrTint> tints, ReadOnlySpan<byte> text = default)
    {
        using HandleLease h = Lease();
        fixed (BwrTint* first = tints)
        fixed (byte* textFirst = text)
            h.Check(BwrNative.TintSet(h.Value, first, (uint)tints.Length, (uint)sizeof(BwrTint), textFirst, (uint)text.Length));
    }

    /// <summary>Draws the game's cursor <paramref name="scale"/> times its size on the screen of the session's game, keeping the point (<paramref name="anchorX"/>, <paramref name="anchorY"/>) of its quad where it is. A scale of 1 gives the cursor its size back; of several sessions the one that set last counts. Needs <see cref="BwrCapabilities.ScreenParts"/>.</summary>
    /// <param name="scale">Above 0.</param>
    /// <param name="anchorX">0 to 1 from the left of the cursor's quad: the game's arrow clicks at 0, its other cursors at 0.5.</param>
    /// <param name="anchorY">0 to 1 from the top of the cursor's quad.</param>
    /// <exception cref="BwrException">A value is not accepted (<see cref="BwrStatus.Invalid"/>), or <see cref="BwrCapabilities.ScreenParts"/> is 0 (<see cref="BwrStatus.Unsupported"/>).</exception>
    public void CursorScale(float scale, float anchorX = 0, float anchorY = 0)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.CursorScale(h.Value, scale, anchorX, anchorY));
    }

    /// <summary>Reads the game cursor of the last screen update (its quad in render and in game screen pixels), also while <see cref="BwrPart.Cursor"/> hides it. The first call starts the session's watch and fails until the game draws its next screen. Needs <see cref="BwrCapabilities.ScreenParts"/>.</summary>
    /// <exception cref="BwrException">The watch has no screen update yet (<see cref="BwrStatus.Failed"/>; call again), or <see cref="BwrCapabilities.ScreenParts"/> is 0 (<see cref="BwrStatus.Unsupported"/>).</exception>
    public unsafe BwrCursor CursorRead()
    {
        using HandleLease h = Lease();
        BwrCursor cursor = new() { Size = (uint)sizeof(BwrCursor) };
        h.Check(BwrNative.CursorRead(h.Value, &cursor));
        return cursor;
    }

    /// <summary>Asks the game to draw its world on the top <paramref name="share"/> of the screen's height: 1 draws it to the screen's bottom, behind the console. Of several sessions the one that set last counts; once none sets one, the game gets back the share it had. Needs <see cref="BwrCapabilities.ScreenParts"/>; <c>docs/C-ABI.md</c> has the rest, among it that the console's place takes no click of the world.</summary>
    /// <param name="share">0.5 to 1, or 0 to take this session's request off.</param>
    /// <exception cref="BwrException"><paramref name="share"/> is neither 0 nor 0.5 to 1 (<see cref="BwrStatus.Invalid"/>), or <see cref="BwrCapabilities.ScreenParts"/> is 0 (<see cref="BwrStatus.Unsupported"/>).</exception>
    public void WorldHeight(float share)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.WorldHeight(h.Value, share));
    }

    /// <summary>Sets how dark the game draws the parts of the map its player has not explored, on the game screen and the minimap: 1 is the game's own black, 0 is as dark as explored parts out of sight, a value between lies between. Below 1 the ground the game draws under that black shows through; what the game knows and what it does not draw there stay as they are. Of several sessions the one that set last counts. Takes effect while the game draws with Direct3D 11 (<see cref="BwrCapabilities.Composer"/>). Needs <see cref="BwrCapabilities.ScreenParts"/>.</summary>
    /// <param name="shade">0 to 1; 1 gives the game back its black.</param>
    /// <exception cref="BwrException"><paramref name="shade"/> is not a finite number from 0 to 1 (<see cref="BwrStatus.Invalid"/>), or <see cref="BwrCapabilities.ScreenParts"/> is 0 (<see cref="BwrStatus.Unsupported"/>).</exception>
    public void UnexploredShade(float shade)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.UnexploredShade(h.Value, shade));
    }

    /// <summary>Reads the rectangle of a target at the last screen update, as a shape placed on it finds it, in render pixels and in game screen pixels: a program that lays out its own interface around a unit, a part of the console, a menu control or the minimap reads it here. The first call for a target starts its watch and fails until the game draws its next screen; a session watches every target it asked for until <see cref="TargetUnwatch"/> ends the watch or the session closes. Needs <see cref="BwrCapabilities.ScreenParts"/>.</summary>
    /// <param name="target">What the rectangle is of; not <see cref="BwrShapeTarget.None"/>.</param>
    /// <param name="id">The unit's <see cref="BwrUnits.Id"/> for <see cref="BwrShapeTarget.Unit"/>; the one <see cref="BwrPart"/> bit of a <see cref="BwrShapeTarget.Part"/>; the control id of a <see cref="BwrShapeTarget.Control"/>, a negative one as <c>unchecked((ulong)id)</c>. Unused for the other targets.</param>
    /// <param name="screen">The name of the menu screen of a <see cref="BwrShapeTarget.Control"/>; null for the other targets.</param>
    /// <param name="box">The rectangle of a unit.</param>
    /// <returns>The rectangle; <see cref="BwrTargetRect.Shown"/> is 0 when the target did not show in that update.</returns>
    /// <exception cref="BwrException">An argument is not accepted (<see cref="BwrStatus.Invalid"/>), the watch has no screen update yet (<see cref="BwrStatus.Failed"/>; call again), or <see cref="BwrCapabilities.ScreenParts"/> is 0 (<see cref="BwrStatus.Unsupported"/>).</exception>
    public unsafe BwrTargetRect TargetRead(BwrShapeTarget target, ulong id = 0, string? screen = null, BwrTargetBox box = BwrTargetBox.Collision)
    {
        using HandleLease h = Lease();
        BwrTargetRect rect = new() { Size = (uint)sizeof(BwrTargetRect) };
        h.Check(BwrNative.TargetRead(h.Value, target, box, id, screen, &rect));
        return rect;
    }

    /// <summary>Ends the watch <see cref="TargetRead"/> started for the same arguments; nothing happens when the session does not watch that target. Needs <see cref="BwrCapabilities.ScreenParts"/>.</summary>
    /// <param name="target">What the rectangle is of; not <see cref="BwrShapeTarget.None"/>.</param>
    /// <param name="id">As <see cref="TargetRead"/> takes it.</param>
    /// <param name="screen">As <see cref="TargetRead"/> takes it.</param>
    /// <param name="box">As <see cref="TargetRead"/> takes it.</param>
    /// <exception cref="BwrException">An argument is not accepted (<see cref="BwrStatus.Invalid"/>), or <see cref="BwrCapabilities.ScreenParts"/> is 0 (<see cref="BwrStatus.Unsupported"/>).</exception>
    public void TargetUnwatch(BwrShapeTarget target, ulong id = 0, string? screen = null, BwrTargetBox box = BwrTargetBox.Collision)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.TargetUnwatch(h.Value, target, box, id, screen));
    }

    /// <summary>Shows a filter over the whole screen of the session's game, until the next call, <see cref="BwrFilterKind.None"/>, strength 0 or disposing the session: a translucent layer above everything the game and <see cref="Draw"/> drew. It adds light or shade over the finished screen and cannot blur or bend it. Same sessions as <see cref="Draw"/>.</summary>
    /// <param name="kind">The filter kind.</param>
    /// <param name="strength">0 to 1 of the filter's darkness or opacity.</param>
    /// <param name="parameters">The values the kind reads: <see cref="BwrFilterKind.Tint"/> takes up to 4, red, green, blue and alpha, each 0 to 1; the other kinds take none.</param>
    /// <exception cref="BwrException"><paramref name="kind"/> is unknown or <paramref name="strength"/> is not a number (<see cref="BwrStatus.Invalid"/>), or the session cannot draw (<see cref="BwrStatus.Unsupported"/>).</exception>
    public unsafe void FilterSet(BwrFilterKind kind, float strength, ReadOnlySpan<float> parameters = default)
    {
        using HandleLease h = Lease();
        fixed (float* first = parameters)
            h.Check(BwrNative.FilterSet(h.Value, (uint)kind, strength, first, (uint)parameters.Length));
    }

    /// <summary>Draws the shapes into the game screen from the next screen update on, above the game screen and its console and below the cursor, until the next call of this session; the list is copied before the call returns. No shapes (or <c>default</c>) removes the session's drawing. A session from <see cref="Open"/> hands the list to the in-game DLL, which draws it with the lists of the game's own sessions; the list ends when the session is disposed or its process ends. Needs <see cref="BwrCapabilities.Screen"/>.</summary>
    /// <param name="shapes">The shapes, in drawing order. A list with a kind, coordinates or column value the DLL does not accept is refused whole.</param>
    /// <param name="text">The UTF-8 bytes the text shapes point into with <see cref="BwrShape.DataOffset"/> and <see cref="BwrShape.DataLen"/>; they need no terminating NUL.</param>
    /// <param name="colors">What <see cref="BwrShape.Color"/> holds.</param>
    /// <param name="textColors">With <see cref="BwrDrawColors.Rgba"/> colors: the RGBA of each text color code (a text starts in code 2), at most 32; missing entries are 0.</param>
    /// <param name="pixels">The RGBA bytes the image shapes point into, whatever <paramref name="colors"/> is.</param>
    /// <param name="resolution">The pixels the list's coordinates and lengths count: <see cref="BwrDrawResolution.Game"/> is the 480-row game screen, drawn as BWAPI draws it; <see cref="BwrDrawResolution.Render"/> is the resolution the game renders in, drawn by the game's renderer, where the <see cref="BwrShape"/> columns beyond BWAPI's apply.</param>
    /// <exception cref="ArgumentException"><paramref name="textColors"/> holds more than 32 colors.</exception>
    /// <exception cref="BwrException">A shape holds a value that is not accepted, names bytes outside <paramref name="text"/> or <paramref name="pixels"/> or is a malformed image (<see cref="BwrStatus.Invalid"/>; the message names the shape and column), the game runs no in-game DLL (<see cref="BwrStatus.NoDll"/>), or the session cannot draw (<see cref="BwrStatus.Unsupported"/>).</exception>
    public unsafe void Draw(ReadOnlySpan<BwrShape> shapes, ReadOnlySpan<byte> text = default, BwrDrawColors colors = BwrDrawColors.Rgba,
        ReadOnlySpan<uint> textColors = default, ReadOnlySpan<byte> pixels = default, BwrDrawResolution resolution = BwrDrawResolution.Game)
    {
        BwrDrawList list = default;
        if (textColors.Length > 32)
            throw new ArgumentException($"{textColors.Length} text colors do not fit the 32 of a draw list", nameof(textColors));
        textColors.CopyTo(new Span<uint>(list.TextColors, 32));
        list.Size = (uint)sizeof(BwrDrawList);
        list.Count = (uint)shapes.Length;
        list.ShapeSize = (uint)sizeof(BwrShape);
        list.TextBytes = (uint)text.Length;
        list.Colors = colors;
        list.Resolution = resolution;
        list.PixelBytes = (uint)pixels.Length;
        using HandleLease h = Lease();
        fixed (BwrShape* shapesFirst = shapes)
        fixed (byte* textFirst = text)
        fixed (byte* pixelsFirst = pixels)
        {
            list.Shapes = shapesFirst;
            list.Text = textFirst;
            list.Pixels = pixelsFirst;
            h.Check(BwrNative.Draw(h.Value, &list));
        }
    }

    /// <summary>Waits up to <paramref name="timeout"/> for the game to draw a screen update this call has not returned for, and returns the game's count of screen updates; null when none came. A session from <see cref="Open"/>, which no render callback reaches, draws in step with the screen by calling it and then <see cref="Draw"/>. The first call waits for the next update.</summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="timeout"/> is negative.</exception>
    /// <exception cref="BwrException">The game's own thread called it (<see cref="BwrStatus.Invalid"/>), or the game cannot be reached as for <see cref="Draw"/>.</exception>
    public ulong? RenderWait(TimeSpan timeout)
    {
        using HandleLease h = Lease();
        BwrStatus status = BwrNative.RenderWait(h.Value, BwrRequest.Milliseconds(timeout), out ulong count);
        if (status == BwrStatus.Timeout)
            return null;
        h.Check(status);
        return count;
    }

    /// <summary>Sets image <paramref name="image"/> of this session to the pixels, for the <see cref="BwrShapeKind.Sprite"/> shapes of its lists. The sprites draw it once it is ready (<see cref="ImageState"/>), a few milliseconds after the call as a rule. The pixels are copied before the call returns. Setting a number again replaces the image; empty <paramref name="pixels"/> removes it, and disposing the session removes all of its images. Same sessions as <see cref="Draw"/>.</summary>
    /// <param name="image">The image number a sprite names in <see cref="BwrShape.Image"/>.</param>
    /// <param name="width">Width in pixels, 1 to 16384.</param>
    /// <param name="height">Height in pixels, 1 to 16384.</param>
    /// <param name="pixels">R, G, B, A bytes of each pixel, top row first, the alpha not multiplied into the colors unless <paramref name="flags"/> has <see cref="BwrImageFlags.Premultiplied"/>: <paramref name="width"/> times <paramref name="height"/> times 4 bytes.</param>
    /// <param name="flags">The <see cref="BwrImageFlags"/> bits.</param>
    /// <exception cref="ArgumentException"><paramref name="pixels"/> is not empty and is not <paramref name="width"/> times <paramref name="height"/> times 4 bytes.</exception>
    /// <exception cref="BwrException">The size is out of range (<see cref="BwrStatus.Invalid"/>), the memory cannot hold a copy of the pixels (<see cref="BwrStatus.Failed"/>; the number keeps its image), or the session cannot draw (<see cref="BwrStatus.Unsupported"/>).</exception>
    public unsafe void ImageSet(uint image, uint width, uint height, ReadOnlySpan<byte> pixels, BwrImageFlags flags = BwrImageFlags.None)
    {
        if (!pixels.IsEmpty && (ulong)pixels.Length != (ulong)width * height * 4)
            throw new ArgumentException($"{pixels.Length} bytes are not the {width} by {height} pixels of 4 bytes that were named", nameof(pixels));
        using HandleLease h = Lease();
        fixed (byte* first = pixels)
            h.Check(BwrNative.ImageSet(h.Value, image, width, height, first, flags));
    }

    /// <summary>Makes image <paramref name="image"/> of this session the Direct3D 11 texture another process shares by <paramref name="handle"/>, in place of what <see cref="ImageSet"/> gave that number. Sprites draw what the texture holds at each screen update, with no copy; nothing waits for the other process. The handle is an NT handle of <c>IDXGIResource1::CreateSharedHandle</c> valid in this process; a handle of <c>IDXGIResource::GetSharedHandle</c> is not taken. The session keeps the texture until it sets the number again, removes it with <see cref="ImageSet"/> and empty pixels, or is disposed, or until the game makes its renderer anew. The game's Direct3D 11 device is taken at the game's next screen update after the first call that needs it (this call, <see cref="ImageSet"/> with pixels, or <see cref="Draw"/> with a sprite or a <see cref="BwrDrawResolution.Render"/> list); a call from an <see cref="OpenSelf"/> session before that update fails. A session from <see cref="Open"/> hands the handle over and returns: <see cref="ImageState"/> tells whether the game could open it. Same sessions as <see cref="Draw"/>.</summary>
    /// <param name="image">The image number a sprite names in <see cref="BwrShape.Image"/>.</param>
    /// <param name="handle">The shared texture's handle.</param>
    /// <param name="flags">The <see cref="BwrImageFlags"/> bits.</param>
    /// <exception cref="BwrException"><paramref name="image"/> is 0 or <paramref name="handle"/> is zero or no handle of this process (<see cref="BwrStatus.Invalid"/>), the game's device is not known yet or cannot open a texture by it (<see cref="BwrStatus.Failed"/>; the message tells these apart), or the session cannot draw, the game renders without Direct3D 11 or its device cannot draw the texture (<see cref="BwrStatus.Unsupported"/>).</exception>
    public void ImageShare(uint image, nint handle, BwrImageFlags flags = BwrImageFlags.None)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.ImageShare(h.Value, image, handle, flags));
    }

    /// <summary>Tells how image <paramref name="image"/> of this session stands: not set, its texture being made, ready, or failed.</summary>
    /// <param name="image">The image number.</param>
    /// <exception cref="BwrException">The game cannot be reached as for <see cref="Draw"/>.</exception>
    public BwrImageState ImageState(uint image)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.ImageState(h.Value, image, out BwrImageState state));
        return state;
    }

    /// <summary>Sets image <paramref name="image"/> of this session to the game's own picture <paramref name="id"/> of <paramref name="kind"/>, for the <see cref="BwrShapeKind.Sprite"/> shapes of its lists, as <see cref="ImageSet"/> sets pixels. The game's data is decoded after the call returns: <see cref="ImageState"/> is <see cref="BwrImageState.Pending"/> until the picture shows, then <see cref="BwrImageState.Ready"/>, or <see cref="BwrImageState.Failed"/> when the data has no such picture. The icons and wireframes are gray masks the game colors as it draws them: color them with <see cref="BwrShape.Color"/>. Same sessions as <see cref="Draw"/>.</summary>
    /// <param name="image">The image number a sprite names in <see cref="BwrShape.Image"/>.</param>
    /// <param name="kind">Which of the game's pictures.</param>
    /// <param name="id">The picture: a unit type id for an icon or a wireframe, for <see cref="BwrGameImage.Unit"/> the images.dat number shifted 16 bits up plus the frame.</param>
    /// <param name="flags">The <see cref="BwrImageFlags"/> bits.</param>
    /// <exception cref="BwrException"><paramref name="kind"/> or <paramref name="flags"/> is not accepted (<see cref="BwrStatus.Invalid"/>), or the game cannot be reached as for <see cref="Draw"/>.</exception>
    public void ImageGame(uint image, BwrGameImage kind, uint id, BwrImageFlags flags = BwrImageFlags.None)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.ImageGame(h.Value, image, kind, id, flags));
    }

    /// <summary>Sets font <paramref name="font"/> of this session to a font of <paramref name="source"/>, for the text shapes whose <see cref="BwrShape.Font"/> is the number; they draw in it from the next screen update on, at any size, outline, shadow and alignment. Setting a number again replaces its font in the shapes already drawn too; a null <paramref name="source"/> removes it, and disposing the session removes all of its fonts. A character the font's faces lack is drawn in the installed font Windows takes for it. Same sessions as <see cref="Draw"/>.</summary>
    /// <param name="font">1 or more: font 0 is the game's own and is not set.</param>
    /// <param name="source"><see cref="BwrFontSource.System"/>: the family <paramref name="name"/> installed in Windows, such as <c>Segoe UI</c>, in any of the languages it is named in. <see cref="BwrFontSource.Game"/>: the faces of the game's font <paramref name="gameFont"/> as the game holds them in its memory now (<see cref="GameFontRead"/> lists them), each character in the face the game draws it in. <see cref="BwrFontSource.GameData"/>: the font file of the game's data at the path <paramref name="name"/>, such as <c>font/&lt;file&gt;.ttf</c>. Null removes the font.</param>
    /// <param name="name">The family or the path; null for <see cref="BwrFontSource.Game"/>.</param>
    /// <param name="pixelSize">The font's em in pixels of the list that draws it, above 0 and at most 2048.</param>
    /// <param name="weight">1 to 999 (400 regular, 700 bold); 0 is 400. A weight the family has no face of is simulated.</param>
    /// <param name="italic">Italic; a slant the family has no face of is simulated.</param>
    /// <param name="gameFont">The game's font for <see cref="BwrFontSource.Game"/>, 0 to 3 as <see cref="BwrShape.TextSize"/> numbers them; 0 for the other sources.</param>
    /// <exception cref="BwrException">An argument is not accepted (<see cref="BwrStatus.Invalid"/>), no installed family has the name, the game's data has no such file, or the game has not loaded the game font (<see cref="BwrStatus.Failed"/>; no other font is taken, the number keeps its font), or the session cannot draw or DirectWrite 2 cannot be loaded (<see cref="BwrStatus.Unsupported"/>).</exception>
    public unsafe void FontSet(uint font, BwrFontSource? source, string? name = null, float pixelSize = 0, uint weight = 0, bool italic = false, uint gameFont = 0)
    {
        using HandleLease h = Lease();
        if (source is not { } kind)
        {
            h.Check(BwrNative.FontSet(h.Value, font, null));
            return;
        }
        BwrFont spec = new() { Size = (uint)sizeof(BwrFont), Source = kind, GameFont = gameFont, PixelSize = pixelSize, Weight = weight, Italic = italic ? 1u : 0u };
        try
        {
            spec.Name = Utf8(name);
            h.Check(BwrNative.FontSet(h.Value, font, &spec));
        }
        finally
        {
            Free(spec.Name);
        }
    }

    /// <summary>The faces of the game's font <paramref name="gameFont"/>: the faces in the order the game tries them for a character, then those the order leaves out (<see cref="BwrGameFace.Rank"/> <see cref="uint.MaxValue"/>); <see cref="BwrStructExtensions.FamilyName"/> reads each face's family. Read from the game's memory, so it needs no in-game DLL; empty while the game has not loaded the font.</summary>
    /// <param name="gameFont">0 to 3, as <see cref="BwrShape.TextSize"/> numbers the game's fonts.</param>
    /// <exception cref="BwrException"><paramref name="gameFont"/> is above 3 (<see cref="BwrStatus.Invalid"/>), or the game process is gone (<see cref="BwrStatus.Gone"/>).</exception>
    public unsafe BwrGameFace[] GameFontRead(uint gameFont)
    {
        using HandleLease h = Lease();
        uint rowSize = (uint)sizeof(BwrGameFace);
        while (true)
        {
            h.Check(BwrNative.GameFontRead(h.Value, gameFont, null, 0, rowSize, out uint count));
            BwrGameFace[] rows = new BwrGameFace[count];
            uint total;
            fixed (BwrGameFace* first = rows)
                h.Check(BwrNative.GameFontRead(h.Value, gameFont, first, count, rowSize, out total));
            if (total <= count)
                return total == count ? rows : rows[..(int)total];
        }
    }

    /// <summary>Measures <paramref name="text"/> as the text shape <paramref name="shape"/> draws it in a list of <paramref name="resolution"/>, in that resolution's pixels. Only the shape's text columns count (<see cref="BwrShape.TextSize"/>, <see cref="BwrShape.Font"/>, <see cref="BwrShape.WrapWidth"/>, <see cref="BwrShape.MaxLines"/>, the gaps); its place, kind and color are not read. A shape in a font of <see cref="FontSet"/> is measured on any thread, from an <see cref="Open"/> session too. A shape in the game's own fonts (<see cref="BwrShape.Font"/> 0) is measured by the game's functions, so on the game's thread only: from a callback of an <see cref="OpenSelf"/> session.</summary>
    /// <param name="text">The text, with the color and alignment codes a text shape takes; they take no width.</param>
    /// <param name="shape">The shape that will draw the text; <c>default</c> is the game's smallest font.</param>
    /// <param name="resolution">The resolution of the list the text will be drawn in.</param>
    /// <exception cref="BwrException">A column of the shape is not accepted, the session has no font of the shape's <see cref="BwrShape.Font"/>, or the game's font is measured off the game's thread (<see cref="BwrStatus.Invalid"/>); for <see cref="BwrDrawResolution.Render"/> in the game's fonts the game has not updated its screen yet (<see cref="BwrStatus.Failed"/>); or the session cannot measure it (<see cref="BwrStatus.Unsupported"/>).</exception>
    public unsafe (int Width, int Height) TextSize(string text, BwrShape shape = default, BwrDrawResolution resolution = BwrDrawResolution.Game)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.TextSize(h.Value, &shape, (uint)sizeof(BwrShape), text, (uint)System.Text.Encoding.UTF8.GetByteCount(text), (uint)resolution, out int width, out int height));
        return (width, height);
    }

    /// <summary>Takes the player's input into this session's queue (<see cref="InputPoll"/>) and keeps it from the game: the mouse events inside <paramref name="rects"/>, the keyboard with <see cref="BwrCaptureFlags.Keyboard"/>, the whole mouse with <see cref="BwrCaptureFlags.Mouse"/>. While it takes the pointer's moves the game sees the pointer where it saw it last, so the game's own pointer stays and the screen does not scroll at its edge: hide <see cref="BwrPart.Cursor"/> and draw a pointer for one that moves. With <see cref="BwrCaptureFlags.Watch"/> the events it does not take are queued too, and go on to the game. A mouse button or key that went down in what it takes stays its own until it comes up, and one that went down to the game comes up in the game. A call replaces the session's capture; no flags and no rectangles end it, and so does disposing the session. The place of a hidden part of the game's screen still takes clicks in the game, so a rectangle over it takes them instead. Needs <see cref="BwrCapabilities.Screen"/>.</summary>
    /// <param name="flags">The <see cref="BwrCaptureFlags"/> bits.</param>
    /// <param name="rects">Rectangles of four values each: left, top, right and bottom, the right and bottom edges not inside.</param>
    /// <param name="resolution">The pixels of <paramref name="rects"/>: <see cref="BwrDrawResolution.Game"/> as <see cref="BwrInput.X"/> counts them, <see cref="BwrDrawResolution.Render"/> as <see cref="BwrInput.RenderX"/> does.</param>
    /// <exception cref="ArgumentException"><paramref name="rects"/> is not a multiple of four values.</exception>
    /// <exception cref="BwrException">A flag or the resolution is not accepted (<see cref="BwrStatus.Invalid"/>), the game runs no in-game DLL (<see cref="BwrStatus.NoDll"/>), or an <see cref="OpenSelf"/> session runs without the frame hook (<see cref="BwrStatus.Unsupported"/>).</exception>
    public unsafe void InputCapture(BwrCaptureFlags flags, ReadOnlySpan<int> rects = default, BwrDrawResolution resolution = BwrDrawResolution.Game)
    {
        if (rects.Length % 4 != 0)
            throw new ArgumentException($"{rects.Length} values are not whole rectangles of 4", nameof(rects));
        using HandleLease h = Lease();
        fixed (int* first = rects)
            h.Check(BwrNative.InputCapture(h.Value, flags, resolution, first, (uint)(rects.Length / 4)));
    }

    /// <summary>Takes the events queued for this session since its last poll (see <see cref="InputCapture"/>), oldest first, into <paramref name="events"/>, and returns their count. The queue holds the last 512 events. An event with text (<see cref="BwrInputKind.ImeUpdate"/>, <see cref="BwrInputKind.ImeResult"/>) is the last of a call: <see cref="InputText"/> right after reads its text.</summary>
    /// <param name="events">Room for the events; at most its length are taken.</param>
    /// <param name="lost">The count of events lost before these, because the session did not poll in time.</param>
    /// <exception cref="BwrException">The game cannot be reached as for <see cref="InputCapture"/>.</exception>
    public unsafe int InputPoll(Span<BwrInput> events, out ulong lost)
    {
        using HandleLease h = Lease();
        uint count;
        fixed (BwrInput* first = events)
            h.Check(BwrNative.InputPoll(h.Value, first, (uint)sizeof(BwrInput), (uint)events.Length, out count, out lost));
        return (int)count;
    }

    /// <summary>Reads the text of the last event <see cref="InputPoll"/> handed out: the string being composed for <see cref="BwrInputKind.ImeUpdate"/>, the committed one for <see cref="BwrInputKind.ImeResult"/>, empty for any other event.</summary>
    /// <exception cref="BwrException">The session has not polled yet (<see cref="BwrStatus.Invalid"/>).</exception>
    public unsafe string InputText()
    {
        using HandleLease h = Lease();
        uint capacity = 256;
        while (true)
        {
            byte[] buffer = new byte[capacity];
            uint length;
            fixed (byte* text = buffer)
                h.Check(BwrNative.InputText(h.Value, text, capacity, out length));
            if (length < capacity)
                return System.Text.Encoding.UTF8.GetString(buffer, 0, (int)length);
            capacity = length + 1;
        }
    }

    internal static ulong EventMask(ReadOnlySpan<BwrEventKind> kinds)
    {
        ulong mask = 0;
        foreach (BwrEventKind kind in kinds)
            mask |= 1ul << (int)kind;
        return mask;
    }

    /// <summary>Follows the game events of <paramref name="kinds"/>; none stops. <see cref="EventsPoll"/> takes them, in the order the game frames show them, from the next frame the game steps; <see cref="BwrEventKind.GameSound"/> comes when the game plays the sound, before the other events of the frame boundary that follows it. A change of kinds keeps the events already queued. Works on an <see cref="OpenSelf"/> session in a game running the frame hook and on an <see cref="Open"/> session of a game running the in-game DLL (<see cref="BwrCapabilities.Events"/>).</summary>
    /// <param name="kinds">The kinds to follow, replacing the earlier ones.</param>
    /// <exception cref="BwrException"><see cref="BwrEventKind.GameSound"/> without <see cref="BwrCapabilities.GameSounds"/> (<see cref="BwrStatus.Unsupported"/>), or the game cannot be reached as for <see cref="Draw"/>.</exception>
    public void EventsSubscribe(ReadOnlySpan<BwrEventKind> kinds)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.EventsSubscribe(h.Value, EventMask(kinds)));
    }

    /// <summary>Takes the events queued for this session since its last poll (see <see cref="EventsSubscribe"/>), oldest first, into <paramref name="events"/>, and returns their count. The queue holds the last 1024 events.</summary>
    /// <param name="events">Room for the events; at most its length are taken.</param>
    /// <param name="lost">The count of events lost before these, because the session did not poll in time.</param>
    /// <exception cref="BwrException">The game cannot be reached as for <see cref="EventsSubscribe"/>.</exception>
    public unsafe int EventsPoll(Span<BwrEvent> events, out ulong lost)
    {
        using HandleLease h = Lease();
        uint count;
        fixed (BwrEvent* first = events)
            h.Check(BwrNative.EventsPoll(h.Value, first, (uint)sizeof(BwrEvent), (uint)events.Length, out count, out lost));
        return (int)count;
    }

    /// <summary>Sets this session's sound <paramref name="sound"/> to a WAV file (integer PCM of 8 to 32 bits or 32-bit float samples, any rate), which the call copies; an empty <paramref name="wav"/> drops it, and voices that play it play on. Needs <see cref="BwrCapabilities.Sound"/>.</summary>
    /// <param name="sound">The sound number, 1 or more.</param>
    /// <param name="wav">The bytes of the file.</param>
    /// <exception cref="BwrException">The number is 0 or the bytes are no such WAV file (<see cref="BwrStatus.Invalid"/>; the message says why), there is no memory for its copy (<see cref="BwrStatus.Failed"/>), or the game cannot be reached as for <see cref="EventsSubscribe"/>.</exception>
    public unsafe void SoundSet(uint sound, ReadOnlySpan<byte> wav)
    {
        using HandleLease h = Lease();
        fixed (byte* first = wav)
            h.Check(BwrNative.SoundSet(h.Value, sound, first, (uint)wav.Length));
    }

    /// <summary>Plays this session's sound <paramref name="sound"/> as a new voice and returns the voice's number. The call returns at once; the voices of every session mix into the in-game DLL's output beside the game's own sounds, at the game's effect volume, and 64 play at once. Needs <see cref="BwrCapabilities.Sound"/>.</summary>
    /// <param name="sound">A sound number of <see cref="SoundSet"/>.</param>
    /// <param name="volume">0 or more, 1 the file's own level.</param>
    /// <param name="pan">-1 (left) to 1 (right).</param>
    /// <param name="flags">The <see cref="BwrSoundFlags"/> bits.</param>
    /// <exception cref="BwrException">The sound was not set or an argument is not accepted (<see cref="BwrStatus.Invalid"/>), the DLL's sound thread could not start (<see cref="BwrStatus.Failed"/>), or the game cannot be reached as for <see cref="EventsSubscribe"/>.</exception>
    public uint SoundPlay(uint sound, float volume = 1, float pan = 0, BwrSoundFlags flags = BwrSoundFlags.None)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.SoundPlay(h.Value, sound, volume, pan, flags, out uint voice));
        return voice;
    }

    /// <summary>Stops this session's voice <paramref name="voice"/>, or every voice of the session for <see cref="uint.MaxValue"/>; a voice that ended already is no error. Disposing the session stops its voices.</summary>
    /// <param name="voice">The number <see cref="SoundPlay"/> returned, or <see cref="uint.MaxValue"/>.</param>
    /// <exception cref="BwrException">The game cannot be reached as for <see cref="EventsSubscribe"/>.</exception>
    public void SoundStop(uint voice = uint.MaxValue)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.SoundStop(h.Value, voice));
    }

    /// <summary>Sets this session's rule on the game's own sound effect <paramref name="gameSound"/>: the game's every call to play it follows the rule, and the rule set last on a sound, of any session, wins. Disposing the session takes its rules out. Needs <see cref="BwrCapabilities.GameSounds"/>, which a game started with <see cref="StartGame"/> has and a game this process attached to later does not.</summary>
    /// <param name="gameSound">A row of <see cref="BwrSource.SoundEffects"/>: an alert, a unit voice.</param>
    /// <param name="action">What to do with the sound.</param>
    /// <param name="value">The volume factor of <see cref="BwrSoundRule.Volume"/> and <see cref="BwrSoundRule.Replace"/>, 0 or more.</param>
    /// <param name="sound">The session's sound that <see cref="BwrSoundRule.Replace"/> plays instead.</param>
    /// <exception cref="BwrException">An argument is not accepted or the replacing sound was not set (<see cref="BwrStatus.Invalid"/>), or <see cref="BwrCapabilities.GameSounds"/> is 0 (<see cref="BwrStatus.Unsupported"/>).</exception>
    public void SoundRule(uint gameSound, BwrSoundRule action, float value = 1, uint sound = 0)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.SoundRule(h.Value, gameSound, action, value, sound));
    }

    /// <summary>Turns the capture of the in-game chat on or off for this session. While some session captures, a line the local player types is kept instead of sent, and the lines the game records as received are kept too; <see cref="ChatNext"/> takes them. Turning it off drops the lines not taken. Every typed line is kept, a window command such as <c>/wmode</c> among them. Needs <see cref="BwrCapabilities.Chat"/>; the game keeps the lines of a session from <see cref="Open"/> until it takes them.</summary>
    /// <exception cref="BwrException">The session cannot capture chat: <see cref="BwrStatus.NoDll"/> from <see cref="Open"/> without the in-game DLL, <see cref="BwrStatus.Unsupported"/> from <see cref="OpenSelf"/> without the frame hook.</exception>
    public void ChatCapture(bool enable)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.ChatCapture(h.Value, enable ? 1u : 0u));
    }

    /// <summary>Takes the oldest chat line this session kept; null when none waits, and always null when the session does not capture.</summary>
    public unsafe BwrChatLine? ChatNext()
    {
        using HandleLease h = Lease();
        uint capacity = 256;
        while (true)
        {
            byte[] buffer = new byte[capacity];
            BwrChat chat = new() { Size = (uint)sizeof(BwrChat) };
            uint length;
            fixed (byte* text = buffer)
                h.Check(BwrNative.ChatNext(h.Value, ref chat, text, capacity, out length));
            if (chat.Kind == BwrChatKind.None)
                return null;
            if (length < capacity)
                return new BwrChatLine(chat.Kind, chat.Player, System.Text.Encoding.UTF8.GetString(buffer, 0, (int)length));
            capacity = length + 1;
        }
    }

    /// <summary>Registers a function the game calls once per game frame on the game thread, which waits until it returns; null removes it. Inside it the session may use <see cref="TryAcquire"/>, <see cref="Submit(BwrCommandBatch)"/> and <see cref="ResultPoll"/>, and what it submits runs right after it returns. It replaces this session's earlier one and ends when the session is disposed. In-game only: a session from <see cref="OpenSelf"/> with <see cref="BwrCapabilities.Callbacks"/>. The function must be a managed method marked <c>UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])</c>, which a NativeAOT module can take the address of with <c>&amp;Method</c>; it and <paramref name="user"/> must stay valid until the session replaces or removes it.</summary>
    /// <param name="callback">Receives <paramref name="user"/>.</param>
    /// <param name="user">Passed to the function as it is.</param>
    /// <exception cref="BwrException">The session cannot take callbacks (<see cref="BwrStatus.Unsupported"/>).</exception>
    public unsafe void FrameCallbackSet(delegate* unmanaged[Cdecl]<nint, void> callback, nint user = 0)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.FrameCallbackSet(h.Value, (nint)callback, user));
    }

    /// <summary>Registers a function the game calls on every pass that does not advance a game frame (a menu, a paused game, a game waiting for a player's turn, a finished replay, or a second pass at the same frame): every 10 ms in a menu, and once per frame time of the game's speed in a paused match, a paused replay and a finished replay. The rules are those of <see cref="FrameCallbackSet"/>. In-game only (<see cref="BwrCapabilities.Callbacks"/>).</summary>
    /// <param name="callback">Receives <paramref name="user"/>.</param>
    /// <param name="user">Passed to the function as it is.</param>
    /// <exception cref="BwrException">The session cannot take callbacks (<see cref="BwrStatus.Unsupported"/>).</exception>
    public unsafe void LoopCallbackSet(delegate* unmanaged[Cdecl]<nint, void> callback, nint user = 0)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.LoopCallbackSet(h.Value, (nint)callback, user));
    }

    /// <summary>Registers a function that gets every mouse, key, focus and IME message the game window receives from the player, on the game thread before the game handles it, as a <see cref="BwrInput"/> (its <c>Size</c> is set) valid only during the call. A function that returns nonzero keeps the message from the game and from the sessions registered after it; focus and leave events cannot be kept. The rules are those of <see cref="FrameCallbackSet"/>. In-game only (<see cref="BwrCapabilities.Callbacks"/>).</summary>
    /// <param name="callback">Receives the event and <paramref name="user"/>; returns nonzero to keep the event from the game.</param>
    /// <param name="user">Passed to the function as it is.</param>
    /// <exception cref="BwrException">The session cannot take callbacks (<see cref="BwrStatus.Unsupported"/>).</exception>
    public unsafe void InputCallbackSet(delegate* unmanaged[Cdecl]<BwrInput*, nint, int> callback, nint user = 0)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.InputCallbackSet(h.Value, (nint)callback, user));
    }

    /// <summary>Registers a function the game calls on the game thread once per screen update it draws, right before it draws the update's draw lists, so what it draws with <see cref="Draw"/> shows in that same update; the game waits until it returns. The rules are those of <see cref="FrameCallbackSet"/>. In-game only (<see cref="BwrCapabilities.Callbacks"/>); a session from <see cref="Open"/> waits for the updates with <see cref="RenderWait"/>.</summary>
    /// <param name="callback">Receives <paramref name="user"/>.</param>
    /// <param name="user">Passed to the function as it is.</param>
    /// <exception cref="BwrException">The session cannot take callbacks (<see cref="BwrStatus.Unsupported"/>).</exception>
    public unsafe void RenderCallbackSet(delegate* unmanaged[Cdecl]<nint, void> callback, nint user = 0)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.RenderCallbackSet(h.Value, (nint)callback, user));
    }

    /// <summary>Has the in-game DLL read the BWAPI configuration (<c>bwapi-data/bwapi.ini</c> beside the game's executable, or the file <c>BWAPI_CONFIG_INI</c> names, each key overridden by the variable <c>BWAPI_CONFIG_&lt;SECTION&gt;__&lt;KEY&gt;</c> of the game's environment) and apply it to the game: the <c>[auto_menu]</c> menu automation and its replay save, the <c>[starcraft]</c> seed override and lag drop, and the <c>[window]</c> placement. The DLL applies nothing on its own. A request: it ends <see cref="BwrResultState.Ok"/> once the game thread applied the configuration. Works from <see cref="Open"/> as from <see cref="OpenSelf"/>; needs the in-game DLL.</summary>
    /// <exception cref="BwrException">The request was refused, for example <see cref="BwrStatus.Invalid"/> for a malformed argument or <see cref="BwrStatus.NoDll"/> without the in-game DLL.</exception>
    public BwrRequest ConfigApply()
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.ConfigApply(h.Value, out ulong id));
        return new BwrRequest(this, id);
    }

    /// <summary>Copies the commands of the match's replay stream from <paramref name="fromOffset"/> on into <paramref name="buffer"/> (at least 1024 bytes) and returns the bytes written; continue from <paramref name="nextOffset"/> (0 before the first call). Each entry is a little-endian packed <c>u32</c> game frame, <c>u8</c> slot of the player that gave the command, <c>u8</c> length and then that many bytes of the command; only finished game frames are copied. No new frame writes nothing and returns the same offset. An offset past the end means a new match began: the call returns 0 bytes with <paramref name="nextOffset"/> 0, and the next call from 0 reads the new match.</summary>
    /// <exception cref="BwrException">The buffer is too small (<see cref="BwrStatus.Invalid"/>); no match runs (<see cref="BwrStatus.NotInGame"/>); the buffer could not be read just now, call again (<see cref="BwrStatus.Timeout"/>); or the game is gone.</exception>
    public unsafe int ReplayCommands(ulong fromOffset, Span<byte> buffer, out ulong nextOffset)
    {
        using HandleLease h = Lease();
        uint written;
        fixed (byte* first = buffer)
            h.Check(BwrNative.ReplayCommands(h.Value, fromOffset, first, (uint)buffer.Length, out written, out nextOffset));
        return (int)written;
    }

    /// <summary>Saves the running match under <paramref name="name"/> (1 to 27 UTF-8 bytes, no control character and none of <c>\ / : * ? " | &lt; &gt;</c>) by the game's own save command; the request ends <see cref="BwrResultState.Ok"/> once the file is written. Needs the in-game DLL.</summary>
    /// <exception cref="BwrException">The request was refused, for example <see cref="BwrStatus.Invalid"/> for a malformed name or <see cref="BwrStatus.NoDll"/> without the in-game DLL.</exception>
    public BwrRequest GameSave(string name)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.GameSave(h.Value, name, out ulong id));
        return new BwrRequest(this, id);
    }

    /// <summary>Copies the file <paramref name="name"/> of the game's archives (the running map's, then the ones the game opened, then its data storage, where a name is its full path such as <c>arr/units.dat</c>) to the file <paramref name="path"/> (a relative path is taken from the game's working directory); the request ends <see cref="BwrResultState.Ok"/> once it is written and <see cref="BwrResultState.Failed"/> when the game has no such file or <paramref name="path"/> cannot be written. Needs the in-game DLL.</summary>
    /// <exception cref="BwrException">The request was refused, for example <see cref="BwrStatus.Invalid"/> for an empty or 512-byte name or path, or <see cref="BwrStatus.NoDll"/> without the in-game DLL.</exception>
    public BwrRequest FileCopy(string name, string path)
    {
        using HandleLease h = Lease();
        h.Check(BwrNative.FileCopy(h.Value, name, path, out ulong id));
        return new BwrRequest(this, id);
    }

    /// <summary>The value of <paramref name="key"/> in <paramref name="section"/> of the BWAPI configuration of this process: the variable <c>BWAPI_CONFIG_&lt;SECTION&gt;__&lt;KEY&gt;</c> when set, else the file; the empty string when it is not set.</summary>
    /// <exception cref="BwrLibraryException"><c>bwrapi.dll</c> is not found or is not this binding's ABI major version (see <see cref="BwrLibrary.Load"/>).</exception>
    public static unsafe string ConfigString(string section, string key)
    {
        BwrLibrary.EnsureLoaded();
        uint capacity = 256;
        while (true)
        {
            byte[] buffer = new byte[capacity];
            uint length;
            BwrStatus status;
            fixed (byte* text = buffer)
                status = BwrNative.ConfigString(section, key, text, capacity, out length);
            if (status != BwrStatus.Ok)
                throw Fail(status, 0);
            if (length < capacity)
                return System.Text.Encoding.UTF8.GetString(buffer, 0, (int)length);
            capacity = length + 1;
        }
    }

    /// <summary>The integer <paramref name="key"/> in <paramref name="section"/> of the BWAPI configuration of this process, as <see cref="ConfigString"/> finds it; <paramref name="defaultValue"/> when it is not set.</summary>
    /// <exception cref="BwrLibraryException"><c>bwrapi.dll</c> is not found or is not this binding's ABI major version (see <see cref="BwrLibrary.Load"/>).</exception>
    public static int ConfigInt(string section, string key, int defaultValue = 0)
    {
        BwrLibrary.EnsureLoaded();
        BwrStatus status = BwrNative.ConfigInt(section, key, defaultValue, out int value);
        if (status != BwrStatus.Ok)
            throw Fail(status, 0);
        return value;
    }

    /// <summary>BWAPI's instance number of this process: the running processes of its executable, itself included, so the first game is 1.</summary>
    /// <exception cref="BwrLibraryException"><c>bwrapi.dll</c> is not found or is not this binding's ABI major version (see <see cref="BwrLibrary.Load"/>).</exception>
    public static uint InstanceNumber()
    {
        BwrLibrary.EnsureLoaded();
        BwrStatus status = BwrNative.InstanceNumber(out uint value);
        if (status != BwrStatus.Ok)
            throw Fail(status, 0);
        return value;
    }

    /// <summary>The running StarCraft processes (<c>StarCraft.exe</c>, either pointer width), a game <see cref="Open"/> refuses included: each row's <see cref="BwrRunningGame.Pid"/> is the process id, <see cref="BwrRunningGame.Bits"/> its pointer width (0 when the system does not let this process query it), <see cref="BwrRunningGame.InGameDll"/> 1 when the in-game DLL of this build runs in it, and <see cref="BwrRunningGame.Window"/> its window handle (0 while it has none). It needs no session; the list is empty when no game runs. A program done with a game ends the process by its id with the system's own call.</summary>
    /// <exception cref="BwrLibraryException"><c>bwrapi.dll</c> is not found or is not this binding's ABI major version (see <see cref="BwrLibrary.Load"/>).</exception>
    public static unsafe BwrRunningGame[] Games()
    {
        BwrLibrary.EnsureLoaded();
        uint capacity = 8;
        while (true)
        {
            BwrRunningGame[] rows = new BwrRunningGame[capacity];
            BwrStatus status;
            uint count;
            fixed (BwrRunningGame* first = rows)
                status = BwrNative.Games(first, capacity, (uint)sizeof(BwrRunningGame), out count);
            if (status != BwrStatus.Ok)
                throw Fail(status, 0);
            if (count <= capacity)
                return rows[..(int)count];
            capacity = count;
        }
    }

    /// <summary>Loads the module DLL at <paramref name="module"/> into the running game <paramref name="processId"/> through a window hook. <paramref name="exportName"/> is the module's <c>WH_CALLWNDPROC</c> hook procedure, which runs on the game thread and installs the module there; the hook is removed after its first message, so a module that stays pins itself. The <c>bwrapi.dll</c> beside the module is loaded first when the game does not run one yet. The module must have the game's pointer width.</summary>
    /// <exception cref="BwrException">No such process (<see cref="BwrStatus.Gone"/>), or the module cannot be loaded (<see cref="BwrStatus.Failed"/>: no game window yet, a DLL that does not load or install; the message says which).</exception>
    /// <exception cref="BwrLibraryException"><c>bwrapi.dll</c> is not found or is not this binding's ABI major version (see <see cref="BwrLibrary.Load"/>).</exception>
    public static void Inject(uint processId, string module, string exportName)
    {
        BwrLibrary.EnsureLoaded();
        BwrStatus status = BwrNative.Inject(processId, module, exportName);
        if (status != BwrStatus.Ok)
            throw Fail(status, 0);
    }

    /// <summary>Loads only the in-game DLL into the running game <paramref name="processId"/> and returns once it installed its frame hook (at once when the game runs it already). <see cref="Attach"/> does this and opens the session.</summary>
    /// <param name="processId">The game's process id.</param>
    /// <param name="bwrapi">The bwrapi.dll of the game's pointer width; null takes the DLL of this process.</param>
    /// <exception cref="BwrException">No such process (<see cref="BwrStatus.Gone"/>), or the load fails (<see cref="BwrStatus.Failed"/>: no game window yet, a DLL that does not load or install).</exception>
    /// <exception cref="BwrLibraryException"><c>bwrapi.dll</c> is not found or is not this binding's ABI major version (see <see cref="BwrLibrary.Load"/>).</exception>
    public static void InjectDll(uint processId, string? bwrapi = null)
    {
        BwrLibrary.EnsureLoaded();
        BwrStatus status = BwrNative.Inject(processId, bwrapi, null);
        if (status != BwrStatus.Ok)
            throw Fail(status, 0);
    }

    /// <summary>Reads the DAT tables of <paramref name="sources"/> (<see cref="BwrSource.DatUnits"/> to <see cref="BwrSource.DatOrders"/>) from the data files of the game install <paramref name="game"/>, so unit, weapon, upgrade and tech values and icon numbers are readable without a match or a running game. The values are the data files' own (<c>BwrDatUnits.Requirements</c> is 0xFFFF in the files; the game fills it with offsets into a table of its executable): the game's start-of-match change of each unit type's target acquisition range and the <c>SetDat</c> changes are not in them, while <see cref="TryAcquire"/> in a match has both. It needs no session and no in-game DLL, and reads the data on this thread. The lease lives as one from <see cref="TryAcquire"/> does; it holds the requested tables only and its match id and game frame are 0. A table whose file is missing or not laid out as the DAT format is missing from its sources.</summary>
    /// <param name="game">The game's executable or its install folder; null is the executable of this process, for a module inside the game.</param>
    /// <param name="sources">The DAT sources to read.</param>
    /// <exception cref="BwrException">A source is no DAT table (<see cref="BwrStatus.Invalid"/>), or no install holds <paramref name="game"/> or its data cannot be opened (<see cref="BwrStatus.Failed"/>).</exception>
    /// <exception cref="BwrLibraryException"><c>bwrapi.dll</c> is not found or is not this binding's ABI major version (see <see cref="BwrLibrary.Load"/>).</exception>
    public static unsafe BwrFrameLease DatRead(string? game, BwrSource sources)
    {
        BwrLibrary.EnsureLoaded();
        BwrStatus status = BwrNative.DatRead(game, sources, out BwrFrame* frame);
        if (status != BwrStatus.Ok)
            throw Fail(status, 0);
        return new BwrFrameLease(frame);
    }

    /// <summary>Reads the game's own pictures <paramref name="ids"/> of <paramref name="kind"/> from the data of the game install <paramref name="game"/> and copies their pixels out: the HD art <see cref="ImageGame"/> draws, at least <paramref name="maxSide"/> pixels on the longer side where the data has it, or with <see cref="BwrImageFlags.Sd"/> the SD art, scaled down to <paramref name="maxSide"/>. It needs no session, no running game and no in-game DLL, and reads the data on this thread: some milliseconds for the command icons, tens for unit pictures, so read many of one kind in one call and keep it off a frame callback.</summary>
    /// <param name="game">The game's executable (as <see cref="BwrGameStartOptions"/> names it, or the image path of a running game's process) or its install folder; null is the executable of this process, for a module inside the game.</param>
    /// <param name="kind">Which of the game's pictures.</param>
    /// <param name="ids">The pictures, as <see cref="ImageGame"/> takes an id.</param>
    /// <param name="maxSide">The longer side in pixels; 0 gives the pictures as the data holds them.</param>
    /// <param name="flags"><see cref="BwrImageFlags.Tint"/>, <see cref="BwrImageFlags.Sd"/> or none.</param>
    /// <returns>One picture per id, in their order; a picture the data cannot give has its own <see cref="BwrGamePicture.Status"/>.</returns>
    /// <exception cref="BwrException">An argument is not accepted (<see cref="BwrStatus.Invalid"/>), or no install holds <paramref name="game"/> or its data cannot be opened (<see cref="BwrStatus.Failed"/>).</exception>
    /// <exception cref="BwrLibraryException"><c>bwrapi.dll</c> is not found or is not this binding's ABI major version (see <see cref="BwrLibrary.Load"/>).</exception>
    public static unsafe BwrGamePicture[] PictureRead(string? game, BwrGameImage kind, ReadOnlySpan<uint> ids, uint maxSide = 0, BwrImageFlags flags = BwrImageFlags.None)
    {
        BwrLibrary.EnsureLoaded();
        BwrStatus status;
        BwrPictures* read;
        fixed (uint* first = ids)
            status = BwrNative.PictureRead(game, kind, first, (uint)ids.Length, maxSide, flags, out read);
        if (status != BwrStatus.Ok)
            throw Fail(status, 0);
        try
        {
            BwrGamePicture[] pictures = new BwrGamePicture[read->Count];
            for (int index = 0; index < pictures.Length; index++)
            {
                BwrPicture* picture = (BwrPicture*)((byte*)read->Pictures + (nint)index * read->PictureSize);
                byte[] rgba = picture->Rgba == null ? [] : new ReadOnlySpan<byte>(picture->Rgba, checked((int)(picture->Width * picture->Height * 4))).ToArray();
                pictures[index] = new BwrGamePicture(picture->Id, picture->Status, picture->Width, picture->Height, rgba);
            }
            return pictures;
        }
        finally
        {
            BwrNative.PictureRelease(read);
        }
    }

    internal static BwrException Fail(BwrStatus status, nint session) =>
        new(status, Marshal.PtrToStringUTF8(BwrNative.LastError(session)) ?? status.ToString());

    internal HandleLease Lease() => new(handle);

    private static unsafe byte* Utf8(string? text) => (byte*)Marshal.StringToCoTaskMemUTF8(text);

    private static unsafe void Free(byte* text) => Marshal.FreeCoTaskMem((nint)text);

    private static unsafe BwrOutcome Outcome(in HandleLease h, BwrResult result)
    {
        string message = "";
        if (result.State is not (BwrResultState.Pending or BwrResultState.Ok or BwrResultState.Expired))
        {
            uint capacity = 256;
            while (true)
            {
                byte[] buffer = new byte[capacity];
                uint length;
                fixed (byte* text = buffer)
                    h.Check(BwrNative.ResultMessage(h.Value, result.Id, text, capacity, out length));
                if (length < capacity)
                {
                    message = System.Text.Encoding.UTF8.GetString(buffer, 0, (int)length);
                    break;
                }
                capacity = length + 1;
            }
        }
        return new BwrOutcome(result.State, result.FrameHint, message);
    }

    /// <summary>The native session handle, for <see cref="BwrNative"/> calls this class does not wrap. It stays valid only until <see cref="Dispose"/>; take <see cref="SafeHandle"/>'s <c>DangerousAddRef</c> around a call that may run while another thread disposes the session.</summary>
    /// <exception cref="ObjectDisposedException">The session is closed.</exception>
    public nint Handle
    {
        get
        {
            using HandleLease h = Lease();
            return h.Value;
        }
    }

    /// <summary>The handle that owns the native session; <see cref="Dispose"/> closes it once no call holds a reference.</summary>
    public SafeHandle SafeHandle => handle;

    /// <summary>Closes the session once the calls running on other threads have returned; later calls throw <see cref="ObjectDisposedException"/>.</summary>
    public void Dispose() => handle.Dispose();
}

/// <summary>A command or request the game runs, by its id; one request runs at a time per game.</summary>
public sealed class BwrRequest
{
    private readonly BwrSession session;

    internal BwrRequest(BwrSession session, ulong id)
    {
        this.session = session;
        Id = id;
    }

    /// <summary>The request's id, which <see cref="BwrSession.ResultPoll"/> and <see cref="BwrSession.ResultWait"/> take too.</summary>
    public ulong Id { get; }

    /// <summary>The request's outcome now, without waiting.</summary>
    public BwrOutcome Poll() => session.ResultPoll(Id);

    /// <summary>Waits up to <paramref name="timeout"/> (<see cref="Timeout.InfiniteTimeSpan"/> for no limit); the outcome stays Pending if the request has not ended.</summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="timeout"/> is negative.</exception>
    public BwrOutcome Wait(TimeSpan timeout) => session.ResultWait(Id, timeout);

    /// <summary>Waits as <see cref="Wait"/> does without holding a thread; the continuation may run on another thread; the session is still used from one thread at a time.</summary>
    public async Task<BwrOutcome> WaitAsync(TimeSpan timeout, CancellationToken cancellation = default)
    {
        long deadline = Environment.TickCount64 + Milliseconds(timeout);
        while (true)
        {
            cancellation.ThrowIfCancellationRequested();
            BwrOutcome outcome = Poll();
            long left = deadline - Environment.TickCount64;
            if (outcome.State != BwrResultState.Pending || left <= 0)
                return outcome;
            await Task.Delay((int)Math.Min(left, 20), cancellation).ConfigureAwait(false);
        }
    }

    internal static uint Milliseconds(TimeSpan timeout)
    {
        if (timeout == Timeout.InfiniteTimeSpan)
            return uint.MaxValue;
        ArgumentOutOfRangeException.ThrowIfLessThan(timeout, TimeSpan.Zero);
        return (uint)Math.Min(timeout.TotalMilliseconds, uint.MaxValue);
    }
}

/// <summary>One frame; its tables and column spans stay valid until the lease is disposed, on any thread.</summary>
/// <remarks>Only <see cref="Dispose"/> releases the frame. The refs and spans the lease hands out point into the frame without keeping the lease reachable, so the collector never releases it: a lease that is not disposed keeps its frame until the process ends.</remarks>
public sealed unsafe class BwrFrameLease : IDisposable
{
    private nint held;

    private BwrFrame* frame => (BwrFrame*)held;

    internal BwrFrameLease(BwrFrame* frame) => held = (nint)frame;

    /// <summary>The frame header and its tables; a table is null when the frame does not carry its source.</summary>
    public ref readonly BwrFrame Frame
    {
        get
        {
            ObjectDisposedException.ThrowIf(frame == null, this);
            return ref *frame;
        }
    }

    /// <summary>Releases the frame; disposing again does nothing.</summary>
    public void Dispose()
    {
        BwrNative.Release((BwrFrame*)Interlocked.Exchange(ref held, 0));
    }
}
