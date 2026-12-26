// Prints the local player's units on every new game frame, reading only: dotnet run -- <game process id>
using BwrApi.Client;
using BwrApi.Native;

if (args.Length != 1)
{
    Console.Error.WriteLine("usage: ObserverQuickstart <game process id>");
    return 2;
}
if (!uint.TryParse(args[0], out uint processId))
{
    Console.Error.WriteLine($"'{args[0]}' is not a process id; pass the number of the StarCraft process");
    return 2;
}

try
{
    using BwrSession session = BwrSession.Open(processId);
    session.Subscribe(BwrSource.Units | BwrSource.Players);
    while (true)
    {
        if (!session.Step(TimeSpan.FromSeconds(1)))
        {
            Thread.Sleep(100); // no match running, or no new frame yet
            continue;
        }
        if (!session.TryAcquire(out BwrFrameLease? lease))
            continue;
        using (lease)
        {
            ref readonly BwrFrame frame = ref lease.Frame;
            if (frame.Units is not { } units)
            {
                Console.Error.WriteLine($"frame {frame.GameFrame} carries no units");
                return 1;
            }
            for (int row = 0; row < (int)units.Rows; row++)
            {
                if (units.Owner[row] == frame.LocalPlayer)
                    Console.WriteLine($"{frame.GameFrame}: {units.Id[row]} type {units.UnitType[row]} at {units.X[row]},{units.Y[row]}");
            }
        }
    }
}
catch (BwrException error)
{
    Console.Error.WriteLine($"stopped: {error.Message}"); // the process cannot be opened, or the game process is gone
    return 1;
}
