//! What the game's process sets up outside its memory.

/// The game ends at once, with exit code 0, when this event already exists: another game made it. A game whose handle
/// to it is closed no longer keeps the next one from starting.
pub const INSTANCE_EVENT: &str = "Starcraft Check For Other Instances";

/// The process the game starts for its web panels; the panel URLs are in its memory.
pub const BROWSER_EXECUTABLE: &str = "scenecefbrowser.exe";

/// The command line the game needs when something other than the Battle.net client starts it; without it the game ends within seconds.
pub const DIRECT_LAUNCH_ARGUMENTS: &str = "-launch";
