#pragma once

#include <BWAPI/Client/GameData.h>

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <initializer_list>
#include <memory>
#include <string>
#include <type_traits>

namespace BWRAPI::Bwapi44Module {

struct SplitTile {
  std::uint16_t mini_tile_mask;
  std::uint16_t region1;
  std::uint16_t region2;
};

// A region grid entry with any of its top three bits set names a split tile, by its low 13 bits plus its top two shifted right by one.
constexpr std::uint16_t kSplitEntryFlags = 0xe000;
constexpr std::size_t kSplitTileIndexes = 0x8000;

inline bool is_split_entry(std::uint16_t entry) { return (entry & kSplitEntryFlags) != 0; }
inline std::size_t split_tile_index(std::uint16_t entry) { return (entry & 0x1fffu) + ((entry & 0xc000u) >> 1); }

// What a connected client is: a bot on the official client, a module host that runs an AIModule, or one that runs a TournamentModule too.
enum class ModuleHostKind : std::int32_t { Bot, Module, TournamentModule };

// A neutral unit of the match's first frame and the values saveInitialState keeps of it.
struct StaticUnit {
  std::int32_t id;
  std::int32_t type;
  std::int32_t x;
  std::int32_t y;
  std::int32_t hit_points;
  std::int32_t resources;
};

constexpr std::size_t kMaxStaticUnits = 3400;

// The UTF-8 of the longest path Windows takes, 32767 UTF-16 units of at most 3 bytes each, and its NUL.
constexpr std::size_t kPathBytes = 32768 * 3;

// The server's mapping goes on past the GameData with this: a 32-bit loader and a 32- or 64-bit server read it through this one
// header, so it holds only fixed-width integers, bytes and arrays of them, each at its natural alignment, and the asserts below the
// struct fix where its members are. A client of the official library maps only the GameData.
struct ModuleChannel {
  // kChannelLayout of the server; a loader that finds another one is of another release.
  std::uint32_t layout;
  // A module host sets it once connected; the server takes it at each connection.
  ModuleHostKind module_host;
  // BwrViewport.screen_max_x and screen_max_y of the frame the GameData holds.
  std::int32_t screen_max_x;
  std::int32_t screen_max_y;
  // The game screen buffer in game screen pixels, which a Screen or Mouse shape is kept to.
  std::int32_t screen_width;
  std::int32_t screen_height;
  // The map the buffer shows in map pixels from the screen corner (the buffer divided by the zoom), which a Map shape is kept to.
  std::int32_t view_width;
  std::int32_t view_height;
  // The game's tick count (GetTickCount) at its last sent turn, which getRemainingLatencyTime counts from; last_turn_known is 0 until a turn was seen.
  std::int32_t last_turn_known;
  std::uint32_t last_turn_tick;
  // The screen corner and mouse of the frame, which the GameData holds only with UserInput.
  std::int32_t screen_x;
  std::int32_t screen_y;
  std::int32_t mouse_x;
  std::int32_t mouse_y;
  std::uint8_t key_state[BWAPI::K_MAX];
  std::uint8_t mouse_state[BWAPI::M_MAX];
  // How many unit IDs the server has given in the match, the units BWAPI.dll's getUnit knows.
  std::int32_t unit_ids;
  // The round's first commands, written by the server, and whether it is in game.
  std::int32_t server_commands;
  std::int32_t in_game;
  // For the tournament loader's referee.
  std::int32_t last_event_time;
  std::int32_t client_attached;
  // The /grid and /fps overlays, whose text sizes the official update asks the TournamentModule about.
  std::int32_t grid;
  std::int32_t show_fps;
  // UTF-8.
  char tournament_path[kPathBytes];
  std::int32_t load_status;
  std::uint32_t load_error;
  char load_missing[64];
  // UTF-8; a relative setMap name is the game's.
  char game_folder[kPathBytes];
  // The game's split tile table at every index a grid entry can name; GameData holds the first 5000.
  SplitTile split_tiles[kSplitTileIndexes];
  // For each unit command of the round that a unit of Game::issueCommand(Unitset) gave as one of a group, the unit command
  // count when that call returned, where its groups of 12 go out; 0 for any other. The server clears what it read.
  std::int32_t unit_group_end[BWAPI::GameData::MAX_UNIT_COMMANDS];
  // For each game command of the round a module gave, the unit command count when it gave it: BWAPI.dll runs each call at
  // once, so the server runs it before that unit command. 0 for any other. The server clears what it read.
  std::int32_t game_command_units[BWAPI::GameData::MAX_COMMANDS];
  // BWAPI.dll keeps a player for each of the game's 12 slots: 1 for a slot outside the GameData players, whose values
  // are in slot_players. A module names such a player to the server by kSlotPlayerIds plus its slot.
  std::int32_t slot_listed[12];
  BWAPI::PlayerData slot_players[12];
  // For a module, when the server knows the match's first frame: its neutral units, BWAPI.dll's static units, which a
  // module that attaches later takes with their initial values instead of the units alive then.
  std::int32_t static_units_known;
  std::int32_t static_unit_count;
  StaticUnit static_units[kMaxStaticUnits];
};

constexpr int kSlotPlayerIds = 12;

template <std::size_t Size>
void store_text(char (&field)[Size], const std::string& text) {
  std::memset(field, 0, Size);
  std::memcpy(field, text.data(), (std::min)(text.size(), Size - 1));
}

static_assert(std::is_standard_layout_v<ModuleChannel> && alignof(ModuleChannel) == 4);
static_assert(sizeof(BWAPI::GameData) % alignof(ModuleChannel) == 0 && alignof(BWAPI::GameData) >= alignof(ModuleChannel));
static_assert(offsetof(ModuleChannel, key_state) == 56);
static_assert(offsetof(ModuleChannel, unit_ids) == 316);
static_assert(offsetof(ModuleChannel, tournament_path) == 344);
static_assert(offsetof(ModuleChannel, game_folder) == 98720);
static_assert(offsetof(ModuleChannel, split_tiles) == 197024);
static_assert(offsetof(ModuleChannel, unit_group_end) == 393632);
static_assert(offsetof(ModuleChannel, game_command_units) == 473632);
static_assert(offsetof(ModuleChannel, slot_listed) == 553632);
static_assert(offsetof(ModuleChannel, slot_players) == 553680);
static_assert(offsetof(ModuleChannel, static_units_known) == 553680 + 12 * sizeof(BWAPI::PlayerData));
static_assert(sizeof(ModuleChannel) == offsetof(ModuleChannel, static_units) + kMaxStaticUnits * sizeof(StaticUnit));

constexpr std::uint32_t layout_hash(std::initializer_list<std::size_t> numbers) {
  std::uint32_t hash = 0x811c9dc5u;
  for (const std::size_t number : numbers) hash = (hash ^ static_cast<std::uint32_t>(number)) * 0x01000193u;
  return hash;
}

#define BWRAPI_CHANNEL_MEMBER(name) offsetof(ModuleChannel, name), sizeof(ModuleChannel::name)
constexpr std::uint32_t kChannelLayout = layout_hash({
    sizeof(BWAPI::GameData), sizeof(ModuleChannel), BWRAPI_CHANNEL_MEMBER(layout), BWRAPI_CHANNEL_MEMBER(module_host),
    BWRAPI_CHANNEL_MEMBER(screen_max_x), BWRAPI_CHANNEL_MEMBER(screen_max_y), BWRAPI_CHANNEL_MEMBER(screen_width),
    BWRAPI_CHANNEL_MEMBER(screen_height), BWRAPI_CHANNEL_MEMBER(view_width), BWRAPI_CHANNEL_MEMBER(view_height),
    BWRAPI_CHANNEL_MEMBER(last_turn_known), BWRAPI_CHANNEL_MEMBER(last_turn_tick), BWRAPI_CHANNEL_MEMBER(screen_x),
    BWRAPI_CHANNEL_MEMBER(screen_y), BWRAPI_CHANNEL_MEMBER(mouse_x), BWRAPI_CHANNEL_MEMBER(mouse_y),
    BWRAPI_CHANNEL_MEMBER(key_state), BWRAPI_CHANNEL_MEMBER(mouse_state), BWRAPI_CHANNEL_MEMBER(unit_ids),
    BWRAPI_CHANNEL_MEMBER(server_commands), BWRAPI_CHANNEL_MEMBER(in_game), BWRAPI_CHANNEL_MEMBER(last_event_time),
    BWRAPI_CHANNEL_MEMBER(client_attached), BWRAPI_CHANNEL_MEMBER(grid), BWRAPI_CHANNEL_MEMBER(show_fps),
    BWRAPI_CHANNEL_MEMBER(tournament_path), BWRAPI_CHANNEL_MEMBER(load_status), BWRAPI_CHANNEL_MEMBER(load_error),
    BWRAPI_CHANNEL_MEMBER(load_missing), BWRAPI_CHANNEL_MEMBER(game_folder), BWRAPI_CHANNEL_MEMBER(split_tiles),
    BWRAPI_CHANNEL_MEMBER(unit_group_end), BWRAPI_CHANNEL_MEMBER(game_command_units), BWRAPI_CHANNEL_MEMBER(slot_listed),
    BWRAPI_CHANNEL_MEMBER(slot_players), BWRAPI_CHANNEL_MEMBER(static_units_known), BWRAPI_CHANNEL_MEMBER(static_unit_count),
    BWRAPI_CHANNEL_MEMBER(static_units)});
#undef BWRAPI_CHANNEL_MEMBER

// What the server asks of the tournament loader's referee over its pipe; the referee answers each with 1.
enum RefereeCode : std::int32_t {
  kRefereeLoad = 1,
  kRefereeEvents = 2,
  kRefereeJudge = 3,
  kRefereeAdvertise = 4,
  kRefereeRelease = 5,
};

// The frame skip SetGui(false) sets.
constexpr int kNoGuiFrameSkip = 9999999;

// The client version of BWAPI 4.4's GameData.
constexpr std::uint32_t kClientVersion = 10003;

// The game's map file name field holds 260 bytes.
constexpr std::size_t kMapNameBytes = 260;

constexpr std::size_t kGameDataMappingSize = sizeof(BWAPI::GameData) + sizeof(ModuleChannel);

inline ModuleChannel& module_channel(BWAPI::GameData& data) { return *reinterpret_cast<ModuleChannel*>(&data + 1); }

struct GameDataFree {
  void operator()(BWAPI::GameData* data) const { std::free(data); }
};

// A GameData outside a mapping owns its channel past it all the same: the module host reads and writes it through module_channel.
using GameDataBlock = std::unique_ptr<BWAPI::GameData, GameDataFree>;

inline GameDataBlock new_game_data() { return GameDataBlock(static_cast<BWAPI::GameData*>(std::calloc(1, kGameDataMappingSize))); }

// GameImpl::addCommand and the module host's own writes give it the command at data.commandCount.
inline void note_game_command(BWAPI::GameData& data) {
  module_channel(data).game_command_units[data.commandCount] = data.unitCommandCount;
}

inline void show_input(BWAPI::GameData& data) {
  const ModuleChannel& channel = module_channel(data);
  data.screenX = channel.screen_x;
  data.screenY = channel.screen_y;
  data.mouseX = channel.mouse_x;
  data.mouseY = channel.mouse_y;
  std::copy(std::begin(channel.key_state), std::end(channel.key_state), data.keyState);
  std::copy(std::begin(channel.mouse_state), std::end(channel.mouse_state), data.mouseState);
}

}  // namespace BWRAPI::Bwapi44Module
