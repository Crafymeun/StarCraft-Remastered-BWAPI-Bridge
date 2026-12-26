// Waits for the running match to end and prints its result: dotnet run -- <game process id>
// It puts the in-game DLL into the game itself (BwrSession.Attach).
using BwrApi.Client;
using BwrApi.Native;

if (args.Length != 1 || !uint.TryParse(args[0], out uint processId))
{
    Console.Error.WriteLine("usage: MatchResult <game process id>");
    return 2;
}

try
{
    // Attach puts the in-game DLL into the game when it is not there yet; the last frame of a match is kept by that DLL.
    using BwrSession session = BwrSession.Attach(processId, TimeSpan.FromSeconds(30));

    // The sources are subscribed before the match ends: the last frame carries what its readers had subscribed to.
    session.Subscribe(BwrSource.Players | BwrSource.Game);
    session.Step(TimeSpan.FromSeconds(1)); // the frame that carries them

    bool sawMatch = false;
    while (true)
    {
        if (session.TryAcquire(out BwrFrameLease? current))
        {
            sawMatch = true;
            current.Dispose(); // reading a frame is what lets Step wait for the next one
            session.Step(TimeSpan.FromSeconds(1));
            continue;
        }
        if (!sawMatch || !session.TryAcquireLast(out BwrFrameLease? last))
        {
            Thread.Sleep(100); // no match has ended yet
            continue;
        }
        using (last)
        {
            ref readonly BwrFrame frame = ref last.Frame;
            BwrPlayers players = frame.Players!.Value;
            string result = frame.Game!.Value.LocalResult[0] switch
            {
                1 => "victory",
                2 => "defeat",
                _ => "no result: the match was left or restarted before it was decided",
            };
            Console.WriteLine($"match {frame.MatchId} ended at game frame {frame.GameFrame}; the local player's result: {result}");
            for (int row = 0; row < (int)players.Rows; row++)
                Console.WriteLine($"{players.Name[row]}: victory byte {players.Victory[row]}, kill score {players.KillScore[row]}");
        }
        return 0;
    }
}
catch (Exception error) when (error is BwrException or BwrLibraryException or TimeoutException)
{
    Console.Error.WriteLine($"stopped: {error.Message}");
    return 1;
}
