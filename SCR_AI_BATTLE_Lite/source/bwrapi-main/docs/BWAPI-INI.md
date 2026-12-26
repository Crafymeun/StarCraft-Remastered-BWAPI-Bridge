# bwapi.ini

[한국어](BWAPI-INI.ko.md)

The in-game DLL reads the official configuration file of BWAPI 4.4 when a session asks for it ([`bwr_config_apply`](C-ABI.md#bwr_config_apply)), which the BWAPI server does when it starts in the game.

- **Where**: `bwapi-data\bwapi.ini` in the folder of the game's executable, or the file named by `BWAPI_CONFIG_INI`. The x64 and x86 games have their own folders (`StarCraft\x86_64`, `StarCraft\x86`); point `BWAPI_CONFIG_INI` at one file to share it.
- **Variables**: each key can also be set by the variable `BWAPI_CONFIG_<SECTION>__<KEY>` (for example `BWAPI_CONFIG_AUTO_MENU__MAP`), which wins over the file. A missing file is BWAPI's defaults.
- **How it is read**: as BWAPI reads it (the Windows profile functions, comma lists by instance number).
- **When**: the `auto_menu` keys and the seed, drop and replay keys are read again at the start and the end of every match.
- **Defaults**: where a default below differs from the sample `bwapi.ini` that ships with BWAPI, the default is the one BWAPI's code uses.
- **Other keys**: the keys that only the BWAPI server and the launcher read, and the keys that nobody reads, are in [BWAPI compatibility](../bwapi/docs/BWAPI-COMPATIBILITY.md#bwapiini).

Support: **yes** = works as in BWAPI 4.4; **differs** = works, with the difference given; **added** = a key BWAPI 4.4 does not have.

## [auto_menu]

| key | default | support | BWRAPI |
|---|---|---|---|
| `auto_menu` | `OFF` | differs | `SINGLE_PLAYER`, `LAN` (any other value except `OFF`) and `BATTLE_NET` drive the menus up to a running match, through the dialogs' own controls, in both bit widths ([how](#how-auto_menu-drives-the-menus)) |
| `character_name` | `FIRST` | differs | The character: `FIRST`, `WAIT` or a name. A named character is waited for until the character list is filled; a name the list lacks, and an empty name (`empty`), is created by typing it in the new-ID popup, which is typed into on the login screen only. A name is typed once: when the game does not create it (the popup stays open, or the login screen comes back without it), the menu stops there and writes the reason to `bwrapi.log`. The new-ID popup keeps ASCII letters, digits and ``` _ . ! # $ % ' ( ) , @ [ ] ` { } ~ ```, drops `-` `&` `+` `^` and garbles every other character, so a name with such a character is refused at the login screen with that reason, and so is a name of more than 24 bytes, which the game's player name does not hold |
| `lan_mode` | `Local Area Network (UDP)` | differs | Read as BWAPI's name of a connection: `Battle.net` takes Battle.net, and every other name (the local networks, a direct cable, a modem) the local network, the only other connection the game lists. The entry is found by its provider in the connection screen's own list, not by its text, so the game's language does not matter |
| `auto_restart` | `OFF` | yes | Presses the score screen (`End`) and goes on to the next match; `OFF` leaves the score screen standing. It does not stop `auto_menu` from creating a game again once the game is back in the main menu, as after `leaveGame`. The end-of-match dialog (`WMission`/`LMission`) is pressed whenever the server runs in the game, with or without `auto_menu` |
| `map` | empty | differs | A path (with `*` and `?` in the file name) whose files are the pool, in the order the file system lists them, looked for beside the executable, in the folder above it and in `Documents\StarCraft`; the game's map list is walked to the folder and the file picked in it, as a player would. A file is a map when it is an archive that holds `staredit\scenario.chk`, and a replay when its content says so (any extension); a replay gets no game type or race settings. BWAPI's pool leaves out a replay StarCraft: Remastered recorded and a file whose name the system code page cannot write, so a folder that holds one draws other maps for the same seed. A file outside the folders the game lists is copied into `Documents\StarCraft\Maps\BWRAPI` and picked there; a copy that fails is written to `bwrapi.log`, counts as a failed map and draws the next one. An empty `map` does not make the menu join a game: it joins only when `game` is set, as in BWAPI |
| `game` | empty | yes | The game to join (`JOIN_FIRST` or its name) |
| `mapiteration` | `RANDOM` | yes | `RANDOM` or `SEQUENCE` draws the next map after every match |
| `race` | `RANDOM` | yes | The own race, a list per instance; `RANDOMTP` and the other sets work. In a lobby it is asked for with the lobby's race request, and not in the last second of the start countdown. A name that is no race leaves the lobby's race as it is, as in BWAPI; a network lobby shows a player who just joined or created it without a race and does not start while a player in a player slot has none, so such a game does not start |
| `enemy_count` | `1` | yes | How many computer slots stay open (0 to 7, single player) |
| `enemy_race` | `RANDOM` | yes | The computers' race |
| `enemy_race_1` to `enemy_race_7` | `DEFAULT` | yes | The race of one computer; `DEFAULT` takes `enemy_race` |
| `game_type` | `MELEE` | differs | The game's create dialog offers Melee, Free For All and Use Map Settings in single player and twelve types in a network game (Top vs Bottom, Melee, Free For All, One on One, Use Map Settings, Capture the Flag, Greed, Slaughter, Sudden Death, Team Melee, Team Free For All, Team Capture the Flag); only those can be chosen, and a type outside the list leaves the create screen as it is. The type is found by its position in the dialog's list, which must have that many entries |
| `game_type_extra` | empty | yes | Applies when the game shows its extra list; as in BWAPI the entry is the one with this text, which is in the game's language |
| `save_replay` | empty | yes | The game writes the replay of a match straight to the path, whose `%BOTNAME%`, `%BOTNAME6%`, `%BOTRACE%`, `%MAP%`, `%ALLYNAMES%`, `%ALLYRACES%`, `%ENEMYNAMES%`, `%ENEMYRACES%`, `%GAMERESULT%` and `$` fields (every `strftime` conversion of the C runtime, with `$` for `%`) are filled as in BWAPI (variable names do not depend on case; the names are taken when the match starts, and `%GAMERESULT%` is `win` when the bot's player is victorious before the match ends). The names and races of several allies or enemies follow one another in slot order, where the official version walks an unordered set, whose order can differ between runs. A match the bot leaves counts as lost, and a replay watched keeps the path of the match before ([Replay files](../bwapi/docs/BWAPI-COMPATIBILITY.md#replay-files)) |
| `wait_for_min_players` | `2` | differs | The host does not start before this many players, the bot's own included, are in the lobby, unless no slot is open. The players in the player slots count, and the observers in the observer slots too, which BWAPI did not have: an open observer slot is an open slot here, so a host waits for its observers when this key counts them. The game's per-slot download state is not read; the start button stands for it, as the game keeps it disabled while it adds a joined player. The host presses it once it has stood enabled, and the lobby's slots unchanged, for 3 seconds, so that a joined player's own first requests (its race, a move to an observer slot) are in before the start. Only the host's lobby shows the button, so a joined player whose `bwapi.ini` also names a `map` does not start the match, as in BWAPI |
| `wait_for_max_players` | `8` | yes | The match starts at once when the lobby has this many players, observers counted as for `wait_for_min_players`, or once `wait_for_min_players` is reached and no player slot is open |
| `wait_for_time` | `30000` | yes | Milliseconds from entering the lobby after which the host starts |
| `observer` | `OFF` | added | `ON` seats the player in an observer slot of a network lobby instead of choosing a race ([observers](#observers)) |

### How `auto_menu` drives the menus

- `SINGLE_PLAYER`, `LAN` (any other value except `OFF`) and `BATTLE_NET` drive the menus up to a running match, through the dialogs' own controls, in both bit widths. `BATTLE_NET` takes the Battle.net entry of the connection list.
- Error popups (`gluPOk`, `gluPOkSplit`, `BattlenetPopup` with a visible OK, `dlgFatal`) are pressed away: a map that fails in the create screen draws the next one, and after an error in the lobby the start is tried again after 2 seconds.
- The login screen's delete confirmation (`gluPOkCancel`), which only that screen's delete button opens, is cancelled, so no character is deleted.
- The screens the game leaves by itself are waited for: the title screens, `BattlenetPopup` while it hides its OK (connecting, signing in, creating a game), Battle.net's web sign-in (`WebAuthenticationPopup`) and a joined game's password screen. A Battle.net sign-in that ends back on the connection screen is started again.

### Observers

- With `observer = ON`, a host opens the first observer slot if none is open and moves there.
- A joining game waits on the game list until the players have taken every open player slot of the game (the list shows its players as `players/slots`), then joins, and the game seats it in an open observer slot. A joined player that sits in a player slot all the same moves to an open observer slot and asks again until one is open; without a race it keeps the match from starting until it has moved.
- A host that `auto_menu` drives opens all of its lobby's observer slots, which the game starts closed, so that players can join to watch. The game seats a player who joins while every player slot is taken in an observer slot, with or without this key.
- The observers start whenever they like: the host waits for them when `wait_for_min_players` counts them, for example 3 for two players and one observer.
- **Mixed bit widths**: the game gives a joining game the lowest free network id below the map's player count, and as the match starts it moves an observer that holds such an id above them. Games of different bit widths take that move at different times, lose each other, and the match stays at frame 0. An observer that joins after as many players as the map has player slots gets an id above them and is not moved, so with a map of as many player slots as players the games may be of any bit width.
- A lobby request (`bwr_lobby_create` and `bwr_lobby_move`) joins when it is asked: there the caller has an observer of another bit width join after the players.

## [window]

| key | default | support | BWRAPI |
|---|---|---|---|
| `windowed` | `OFF` | differs | `ON` puts the game window at `left`, `top` with a client area of `width` by `height`, kept on the screen and shifted by 32 pixels when several games run. A game the launcher starts also starts in the game's windowed mode, whatever the user's setting was, which the launcher puts back when the game exits. `/wmode` writes `windowed` as `ON` or `OFF` (a line written back reads `windowed =OFF`), switching between a window and a borderless full screen |
| `left`, `top` | `0` | yes | The window position |
| `width`, `height` | `0` | differs | The client area, at least 640 by 480 (BWAPI: 200 by 150) |

## [starcraft]

| key | default | support | BWRAPI |
|---|---|---|---|
| `seed_override` | unset | yes | The game's C runtime `time()` answers this value, so a single-player or hosted match starts from this seed and matches with the same seed and input play out the same. A player who joins takes the host's seed and a replay keeps its own. A server that attaches to a running game applies it from the next match on. When the server starts, the value also seeds the `mapiteration` `RANDOM` draw as in BWAPI, so a seed draws the same maps; the random races are drawn from the tick count as in BWAPI, not from it |
| `drop_players` | `ON` | yes | The lag dialog's drop button is pressed whenever the dialog shows, with or without `auto_menu` |

## [relay]

BWAPI 4.4 has no such section. BWRAPI runs no relay server: whoever uses `[relay]` runs a relay that speaks the frames below. [relay_server.py](../examples/python/relay_server.py) is one in a single Python file, to start from.

- With `server` set, every network match's turns go through the relay instead of the game's own network: the local turn goes out to the relay, and the turns of each frame come back from it, so games that share a relay play in lockstep.
- The first turns of a match were sent before it began and come through the game's own pipeline. Lobbies, menus and matches without network players always use the game's own network.
- `server` and `depth` take effect only in a game with code patches, one BWRAPI started (`bwr_start`, or the launcher's `--game`; [Started or attached](BUILDING-TOOLS.md#started-or-attached)). In any other game they do nothing, and the log says so.
- `room` turns on the [LAN tunnel](#lan-tunnel) in any game, with `server` as its relay and `timeout` as its silence limit; the tunnel hooks nothing in the game.

| key | default | support | BWRAPI |
|---|---|---|---|
| `server` | empty | added | `host:port` of a TCP relay; empty turns the relay off |
| `timeout` | `5` | added | Seconds the connection may bring nothing from the relay before the game takes it as ended and reconnects, 1 or more; the relay sends something at least once a second, so 1 may take a slow second for an end. Another value leaves the relay and the tunnel off, and `bwrapi.log` says why |
| `depth` | `0` | added | How many turns ahead this game keeps its own turns in a match, 1 to 15; 0 leaves it to the relay and the game ([Depth](#depth)) |
| `room` | empty | added | A room key, up to 255 bytes, that the relay is given as it is; set, the game joins that room of `server` as a [LAN tunnel](#lan-tunnel). Empty: no tunnel |

### Slots of a match

A match's slots are the game's to say: no key names them. When a network match begins, each game reads the network players its own table seats and joins the relay with the set of them and its own slot in it, and the table is the same in every game of the match.

- A person's slot is its network id, 0 to 7: the order the people joined a lobby in, or the ids the program gave in a match started without the lobby. The ids need not follow the lobby's slot order and need not be consecutive, so a relay must not assume 0 to n - 1.
- An observer's slot is the row of its observer slot: 8 to 11. It takes a turn in every step as a person does.
- A computer player has no slot.

The set is carried as a bit set of 12 bits, bit `n` for slot `n`. A step is played once the relay has the turn of every slot of the set that is still in the match, so a relay waits for exactly those slots, whatever their numbers: a match of two people and an observer is the set {0, 1, 8}, and a match whose people sit at ids 0 and 5 is {0, 5}. An observer that leaves or drops is a departure like a person's: the relay sends its `D`, and every game applies it on the same step.

### Frames

The relay speaks length-prefixed frames: a 4-byte little-endian length, then the payload. Numbers are little-endian. Turn `n` is a game's `n`-th turn sent to the relay in the match, from 0, and step `n` holds every slot's turn `n`; each game plays the relay's steps in order, so the numbers stay the same in every game whatever depth and turn rate each one runs at.

| from | frame | payload after the kind byte | meaning |
|---|---|---|---|
| game | `H` | slot u8, slots u16 | Joins: sent at the start of each match. `slots` is the set of the match's slots, bit `n` for slot `n`; it is the same in every game of the match, and `slot` is one of its bits |
| game | `R` | slot u8, slots u16, last u32 | Reconnects: the game ran the steps up to `last` (`0xFFFFFFFF`: none yet) and wants those after it. `slots` is the set the game joined with |
| game | `T` | turn u32, slot u8, length u16, bytes | A local turn |
| game | `L` | slot u8, last u32 | The match ended for this game; `last` is its last turn sent. The connection stays open |
| relay | `A` | — | Accepts an `R`; the frames after it come before any new one |
| relay | `S` | turn u32, count u8, then per slot: slot u8, length u16, bytes | A step, once every slot of the set still in the match sent its turn of that number |
| relay | `D` | slot u8, reason u8, apply u32 | The slot is out of the match from step `apply` on: reason 1 it left, 2 it was dropped |
| relay | `E` | code u8 | Refuses an `R` or `H` and closes: 1 the slot left this match, 2 the relay holds no session of these `slots`, 3 the steps after `last` are no longer kept. The game ends the connection, drops the running match (it waits and can only be left; `link` 3 of `BWR_SOURCE_NET`), and connects again for the next match |
| relay | `K` | version u8 | The relay is alive: sent on every connection at least once a second, between any other frames. `version` is the relay protocol version, 1: the frames and rules of this section. A game that gets a `K` of another version, or one without it, logs it and ends the connection and drops the running match as on an `E` |
| game | `P` | id u32, time u64 | Sent on a `K`, once a second at the most. The relay answers with a `Q` |
| relay | `Q` | id u32, time u64 | The answer to a `P`, with the same values ([Measurements](#measurements)) |
| game | `M` | rtt_us u32 | Sent after each `Q`: the round trip the game measured to the relay |
| relay | `N` | count u8, then per slot: slot u8, late_us u32, rtt_us u32, state u8 | What the relay measures of each slot, once a second to a game that sent `P`: `late_us` how late the slot's turn is at the relay, `rtt_us` the round trip the slot's game reported with `M`, `state` 0 absent, 1 in, 2 left, 3 dropped; an unknown value is `0xFFFFFFFF` |
| relay | `B` | slot u8 (`0xFF`: every slot), from u32, depth u8 | The slot's depth from the step after `from`, 1 to 15; 0 gives it back to the game ([Depth](#depth)). A depth past 15 makes the game end the connection and drop the running match as on an `E` |

A relay sends `D` before any `S` that lacks the slot, and answers an `R` with `A` and then, in the order it sent them first, every `S` past `last`, every `D` whose `apply` is past `last` and every `B` whose `from` is `last` or later. A game takes the `B` it got a second time as it took the first: it ends at the same depth. A relay steps only turns a game sent, and a game has no more than 32 turns in flight, so a game ends the connection and drops the running match, as on an `E`, when the relay sent more than 32 steps past the last one it ran, or more than 32 depths not yet in force. The relay plays no step of a match before every slot of its set has joined with an `H`. The set of a match is the one its first `H` carries; an `H` or an `R` that carries another set is refused with `E` 2, and a `T`, `L` or `H` from a slot outside the set closes the connection. An `H` begins the next match, with the set it carries, when its slot already sent turns in the match or left it, when its slot joined with another set, or when no slot is in the match any more: the relay forgets the steps and waits for every slot of the new set again.

### Leaves and reconnection

- Every game applies a `D` on the first step it plays at or after `apply`, the way the game applies a network player's departure of its own (the player shows as left or dropped, and `onPlayerLeft` follows), so all the games that share the relay go on in lockstep. A departure the game's own network notices is not applied until the relay sends its `D`, so every game applies it on the same step. A `D` for the game's own slot is ignored.
- A game whose match ends sends `L` within a tenth of a second. A game that leaves without it (its process ended, its connection closed) is out once the relay gives up waiting for it, after as long as the relay chooses.
- A connection that brings no frame for `timeout` seconds counts as dropped, as one the relay closed: a relay that went silent with its connection open (a process that stopped, a network split the system does not report) is found that way.
- A game whose connection drops tries again every half second for as long as it runs: it sends `R`, sends its turns past the last step it ran again, and goes on with the steps the relay sends. Whether the match can go on is the relay's to say: it answers `R` with `E` once it dropped the slot (after its grace) or no longer holds the match, and the match then waits for good. A match begun after the last frame the relay sent, which a connection that had already died may have taken without the relay hearing of it, joins with `H` instead. While it tries, and once the relay refused it, the match waits for the relay: the game shows its own waiting dialog and plays no step. A waiting match can still be left: `leaveGame()` (a `LEAVE` command), while the relay is not reached, has refused the match or has not sent its first step, plays the rest of the match on the local turns alone, with every other player out, so the match ends. The connection stays for the next match.
- A thread of the DLL makes the connection, so the game does not wait for it: each try waits five seconds at most for the relay to take the connection, the resolution of a host name in the address included, and the thread tries again every half second until the relay takes it. A frame the relay does not take within five seconds closes the connection, which starts the rejoin. Every network match takes its turns from the relay only (`BWR_CAP_RELAY`): one begun before the game reached the relay waits for it, keeping its turns (at most 32 past the last step run; the game sends no more than its depth while it waits), and joins with `H` and those turns once the game reaches it. A match that already ran when the game hooked its turn functions keeps the game's own network to its end.
- The in-game DLL's log (`%LOCALAPPDATA%\BWRAPI\<game PID>\bwrapi.log`) has a line for a relay that cannot be reached, a connection that ends, each reconnection and refusal, a relay of another protocol version or one that broke the protocol (a line repeated by the next try is not written again), the first `D` of each slot, a match played on the local turns alone, and the slot each match joins as and the set of slots it joins with. A `[relay]` set in a game that takes no code patches, or in one whose match has no network players, is logged there as well.

### Depth

- A game keeps its own turns a number of turns ahead of the step it plays, its depth: a command given now runs that many turns later. In a match whose turns go through the relay, the depth is, from first to last that is set: the one set for this game (`[relay] depth` from the match start, the game command `SET_NET_DEPTH` from then on, 0 for neither), the relay's latest `B` in force, and the game's own, which its latency setting gives (2 to 4 turns on a LAN; the game's own network never goes below 2). BWRAPI sets no depth of its own.
- 1 runs a command on the next turn. The depth is at most 15: a turn carries the game's check of a state record, and the game keeps the records of its last 16 steps only.
- Each game's depth is its own, and the games need not share one: every game plays step `n` from every slot's turn `n`, so a deeper game's commands only run later. A change holds from the next turn the game sends: a deeper game sends the extra turns at once, and a shallower one sends none until its turns in flight are down to the new depth. A turn rate or latency setting the match changes (`SET_TURN_RATE`, `SET_LATENCY`, the game's own options) leaves the steps in order, and changes the game's own depth with the latency setting.
- Each step sends one turn, as the game's own network does; a step that changes the depth sends more or none, and a list of commands longer than a turn holds sends a turn ahead, which runs on the next step and leaves one fewer to send.

### Measurements

- A game sends a `P` carrying its own clock in microseconds, at most once a second (at the first `K` that comes a second after the last `P`), takes the round trip from the time the `Q` with those values takes to come back, and tells the relay the value in an `M`.
- The game counts, in its own memory and without a lock, how many times it asked for a step the relay had not yet given (`stalls`), how long those waits lasted (`stall_us`) and, for each step, how long before the game asked for it the step was whole at the game (`slack_us`; negative: the game waited). The wait for the match's first step is not counted: it waits for every slot to join.
- `BWR_SOURCE_NET` (the `Net` table of [C-ABI.md](C-ABI.md#bwr_source_net)) carries these with the depth in force and, one row per slot, the relay's `N`. A frame outside a match carried by the relay has the game's own turn rate, latency setting and depth, and every relay value unknown. A match left and begun again counts from nothing.

Limits: a slot that leaves without telling the relay, an observer's as well as a person's, is waited for as long as the relay chooses. The waiting game shows nothing of the relay beyond the game's own waiting dialog; the log says what happened.

### LAN tunnel

With `room` and `server` set, the DLL opens a second connection to the relay, apart from the one that carries the match's turns, and joins the room the key names. The key is only a name to BWRAPI, which checks nothing about who joins; the relay hands each connection that joins a member number. The members of a room trust one another: each can send LAN packets to the game of every other. Games whose DLLs joined the same room list one another's LAN rooms and join them on the game's own LAN screens (`LAN_HOST` and `LAN_JOIN` of the lobby requests, or `auto_menu = LAN`): slots, teams, observers, computer players and chat are the game's own. Nothing in the game or in Winsock is hooked. The tunnel uses the relay of `server`, which also takes the turns of the match in a game with code patches, so its games take their turns as the rest of this section describes.

- The game lists LAN rooms from DNS-SD records that the Bonjour service multicasts to 224.0.0.251:5353, and it joins a room at the address of the room's host name and the session port the room's records name. The host's DLL takes the records of the room its own game hosts (the room that this PC's Bonjour service multicasts and whose `lobby_info` names a UDP port of the game's process) off that multicast and sends them to the room, again every two seconds, and sends the ending records (TTL 0) when the game closes the room.
- The DLL of every other member takes the records of the rooms a member sent `PNM:` records of, at most 64 of one member at once, and multicasts them again for its own PC alone (a multicast TTL of 0, which the PC's Bonjour service hears through multicast loopback and no other PC receives), with the room's host name changed to `bwr-<member>.local` and one A record for that name, `127.77.<member>` (member 0 is `127.77.0.0`, member 258 is `127.77.1.2`). The game lists the room on its LAN screen. The room is withdrawn when the host's room ends, and when its records stop coming for 15 seconds. A room whose `PNM:` records the PC's own network already multicasts (the host is on the same LAN, or on this PC) is not multicast again: two sources for one room name conflict, and the host's Bonjour service answers by dropping the room.
- The DLL binds a UDP socket at `127.77.<member>:<port>` for each port a member's game listens on (the members tell one another their ports as a datagram to port 0; a port of 0 is no port, and no more than 255 members, the most a join names, are bound at once, each at the four ports it used last). The sockets of the members a later join does not name are closed. What the game sends to that address goes to the room as a datagram to that member; what a member sends arrives at the game's own port on 127.0.0.1 from that socket, and what it sends to a port that is not the game's goes nowhere. So the game sees every member at the address `127.77.<member>` and the port the member's game really uses, the same on every PC, and the addresses a host tells its players of one another hold on every PC.
- The tunnel connection uses these frames of the relay's protocol ([Frames](#frames)); `K` frames are read and ignored:

| from | frame | payload after the kind byte | meaning |
|---|---|---|---|
| game | `J` | length u8, room key bytes | Joins a room: the first frame of the connection |
| relay | `W` | member u16, count u8, then count x member u16 | Takes the join: this game's member number and the members already there |
| game, relay | `U` | to (game) or from (relay) u16, from port u16, to port u16, length u16, bytes | A datagram. A game's `to` is a member, or `0xFFFF` for every other member. To port 0 with no bytes: only tells the sender's port. From and to port 5353: a DNS message of room records, without name compression |
| relay | `E` | code u8 | `4`: no such room, or it is full. The relay closes the connection |

- The tunnel is off for good when the relay answers `E`. A connection that ends, or brings nothing for `timeout` seconds, is joined again every two seconds with a new member number, so the address the others know this game by changes: a lobby joined through the old number does not go on. A match already begun does, because its turns come over the other connection. `BWR_CAP_LAN_TUNNEL` of `bwr_capabilities` is set while the DLL is in the room.
- Only the lobby and the join go through the tunnel. The match's turns go through the relay's turn connection (the other keys of this section), not through the tunnel: turns carried as datagrams would make the match run slower the longer the round trip. The game gives up a join whose round trip is longer than about 5 seconds.
- The in-game DLL's log (`bwrapi.log`) has a line when the relay cannot be reached, when the game is in the room, when the connection ends, when the relay refuses the room, for an address that could not be bound (another program holds it), and for an interface of the PC whose multicast group could not be joined (tried again every ten seconds) or when no interface is up.

Limits:

- The game finds rooms through the Bonjour service that comes with it (`mDNSResponder`, answering on 127.0.0.1:5354). On a PC where it does not run the game lists no LAN rooms with or without the tunnel, and the log says the service does not answer.
- Only IPv4 is carried: the DLL joins the multicast group on each connected IPv4 address of the PC (read from the system's address table every ten seconds), and the host name's A record is an IPv4 address.
- The address of a member can be bound by one program on a PC. Two games of one PC in one room see each other, and any number of PCs join; a third game on the same PC cannot bind the addresses the first two hold and logs that.
- Games that name the same room key are one room, and their rooms need different names.

## Several games

- `bwrapi-launcher run ... --game <StarCraft.exe> --multi-instance` closes the single-instance event of the games already running, so the new one starts beside them; a C ABI program does the same with `BWR_START_FLAG_OTHER_INSTANCES` in `BwrStartOptions.flags`.
- `Game::getInstanceNumber()` is the number of StarCraft processes when the server opened, this one counted. The launcher picks the bot of `[ai] ai` by the same number.
- From the second game on, the window title gets ` Instance N` after the game's own title, as in BWAPI.
- From the second game on, the game's replay is `LastReplay[N].rep`, and a `save_replay` path takes the same `[N]` ([Replay files](../bwapi/docs/BWAPI-COMPATIBILITY.md#replay-files)).
