// Moves the local player's units 256 pixels east and prints the command's result: dotnet run -- <game process id>
// It puts the in-game DLL into the game itself (BwrSession.Attach).
using BwrApi.Client;
using BwrApi.Native;

if (args.Length != 1 || !uint.TryParse(args[0], out uint processId))
{
    Console.Error.WriteLine("usage: CommandQuickstart <game process id>");
    return 2;
}

try
{
    // Commands run through the in-game DLL, which Attach puts into the game when it is not there yet.
    using BwrSession session = BwrSession.Attach(processId, TimeSpan.FromSeconds(30));
    session.Subscribe(BwrSource.Units);

    List<ulong> own = [];
    int x = 0, y = 0;
    while (own.Count == 0)
    {
        if (!session.Step(TimeSpan.FromSeconds(1)) || !session.TryAcquire(out BwrFrameLease? lease))
        {
            Thread.Sleep(100); // no match running yet
            continue;
        }
        using (lease)
        {
            ref readonly BwrFrame frame = ref lease.Frame;
            if (frame.Units is not { } units)
            {
                Console.Error.WriteLine($"frame {frame.GameFrame} carries no units");
                return 1;
            }
            for (int row = 0; row < (int)units.Rows && own.Count < 12; row++)
            {
                if (units.Owner[row] != frame.LocalPlayer)
                    continue;
                if (own.Count == 0)
                    (x, y) = (units.X[row], units.Y[row]);
                own.Add(units.Id[row]);
            }
        }
    }

    BwrCommandBatch batch = new BwrCommandBatch().Move(own.ToArray(), x + 256, y);
    ulong id = session.Submit(batch)[0];
    BwrOutcome result = session.ResultPoll(id);
    for (int tries = 0; result.State == BwrResultState.Pending && tries < 100; tries++)
    {
        Thread.Sleep(50); // the command runs at the next frame boundary; a paused game has none
        result = session.ResultPoll(id);
    }
    Console.WriteLine($"Move of {own.Count} units: {result.State} {result.Message}");
    return result.State == BwrResultState.Ok ? 0 : 1;
}
catch (Exception error) when (error is BwrException or BwrLibraryException or TimeoutException)
{
    Console.Error.WriteLine($"stopped: {error.Message}");
    return 1;
}
