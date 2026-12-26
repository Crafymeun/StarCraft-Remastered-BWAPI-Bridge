// Starts one or more games and runs a single player match in each through the lobby: dotnet run -- <StarCraft.exe> <map path> [number of games]
using BwrApi.Client;
using BwrApi.Native;

if (args.Length is < 2 or > 3 || !int.TryParse(args.ElementAtOrDefault(2) ?? "1", out int instances) || instances < 1)
{
    Console.Error.WriteLine("usage: LobbyAutomation <StarCraft.exe> <map path as bwapi.ini writes it> [number of games]");
    return 2;
}

try
{
    for (int number = 1; number <= instances; number++)
    {
        // OtherInstances lets one more game start while the games already running keep running.
        // Settings of one game go in as BWAPI_CONFIG_<SECTION>__<KEY> variables of its Environment.
        uint processId = BwrSession.StartGame(new BwrGameStartOptions(args[0])
        {
            Flags = instances > 1 ? BwrStartFlags.OtherInstances : BwrStartFlags.None,
        });
        using BwrSession session = BwrSession.OpenWithCommands(processId, TimeSpan.FromSeconds(60));

        // MenuRead lists the screens open at the moment of the call: none while the game starts up. The requests below wait for the menus themselves.
        while (session.Stage() is not { Stage: BwrStageKind.Menu, Flags: var flags } || (flags & BwrStageFlags.ImagesReady) == 0)
            Thread.Sleep(200);
        foreach (BwrMenuControl row in session.MenuRead())
        {
            if ((row.Flags & BwrMenuFlags.Screen) != 0)
                Console.WriteLine($"game {processId}, open screen: {row.ControlText()}");
        }

        if (!Succeeded(session.LobbyCreate(BwrLobbyMode.SinglePlayer, args[1], race: BwrRace.Terran), "create the lobby")
            || !Succeeded(session.LobbySetSlot(1, BwrSlotKind.Computer, BwrRace.Zerg), "put a computer in slot 1")
            || !Succeeded(session.LobbyStart(), "start the game"))
            return 1;

        Console.WriteLine($"game {processId} is in stage {session.Stage().Stage}");
    }
    return 0;
}
catch (Exception error) when (error is BwrException or BwrLibraryException or TimeoutException)
{
    Console.Error.WriteLine($"stopped: {error.Message}");
    return 1;
}

static bool Succeeded(BwrRequest request, string what)
{
    BwrOutcome outcome = request.Wait(TimeSpan.FromMinutes(2));
    if (outcome.State == BwrResultState.Ok)
        return true;
    Console.Error.WriteLine($"could not {what}: {outcome.State} {outcome.Message}");
    return false;
}
