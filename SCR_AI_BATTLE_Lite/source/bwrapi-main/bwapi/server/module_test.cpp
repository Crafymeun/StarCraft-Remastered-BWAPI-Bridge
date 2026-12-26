// BwapiServer: the modules the launcher's file names load into this process, run on the calling thread, and go with the match;
// a TournamentModule also runs beside a client.
// argv: the AI module, a DLL without exports, the tournament module.

#include "server.h"
#include "bwapi44_test_support.h"
#include "../loader/common/bwapi_object_names.h"
#include "../loader/common/module_channel.h"
#include "../loader/common/module_check.h"

#include <BWAPI/Client/Client.h>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cstdio>
#include <functional>
#include <filesystem>
#include <fstream>
#include <memory>
#include <sstream>
#include <string>
#include <tuple>
#include <thread>
#include <vector>

using namespace BWRAPI::Bwapi44;
using namespace BWRAPI::Bwapi44::Test;
namespace UT = BWAPI::UnitTypes::Enum;
namespace fs = std::filesystem;

namespace {

struct RecordingSink : CommandSink {
  struct Entry {
    std::uint32_t kind;
    std::string text;
  };
  std::vector<Entry> commands;
  std::uint64_t next = 1;

  BwrStatus submit(const BwrCommand* batch, std::uint32_t count, std::uint64_t* ids) override {
    for (std::uint32_t index = 0; index < count; ++index) {
      commands.push_back({batch[index].kind, batch[index].text != nullptr ? batch[index].text : ""});
      ids[index] = next++;
    }
    return BWR_OK;
  }
  bool has(std::uint32_t kind, const std::string& text) const {
    for (const Entry& entry : commands)
      if (entry.kind == kind && entry.text == text) return true;
    return false;
  }
  bool mentions(const std::string& part) const {
    for (const Entry& entry : commands)
      if (entry.text.find(part) != std::string::npos) return true;
    return false;
  }
};

struct Log {
  fs::path path;
  std::vector<std::pair<DWORD, std::string>> lines() const {
    std::vector<std::pair<DWORD, std::string>> result;
    std::ifstream in(path);
    DWORD thread = 0;
    while (in >> thread) {
      std::string rest;
      std::getline(in, rest);
      result.push_back({thread, rest.empty() ? rest : rest.substr(1)});
    }
    return result;
  }
  int index_of(const std::string& text, int from = 0) const {
    const auto all = lines();
    for (int index = from; index < static_cast<int>(all.size()); ++index)
      if (all[index].second == text) return index;
    return -1;
  }
  int count(const std::string& text) const {
    int found = 0;
    for (const auto& line : lines()) found += line.second == text;
    return found;
  }
  bool on_thread(DWORD thread) const {
    for (const auto& line : lines())
      if (line.first != thread) return false;
    return true;
  }
  void clear() const { std::ofstream(path, std::ios::trunc); }
};

// The lines that start with `prefix`, as their index in the log and the number after the prefix's line.
std::vector<std::pair<int, std::string>> starting(const Log& log, const std::string& prefix) {
  std::vector<std::pair<int, std::string>> found;
  const auto lines = log.lines();
  for (int index = 0; index < static_cast<int>(lines.size()); ++index)
    if (lines[index].second.rfind(prefix, 0) == 0) found.push_back({index, lines[index].second.substr(prefix.size())});
  return found;
}

struct Scene {
  fs::path directory;
  fs::path override_file;
  Log log;
  std::string ai;
  std::string no_exports;
  std::string tournament;
  RecordingSink sink;
  Env env;
  std::string error;

  void configure(const std::string& text) const {
    std::ofstream(override_file, std::ios::binary | std::ios::trunc) << text;
  }
  void set_scene(std::uint32_t match, std::uint32_t frame) {
    env.fx.local_player = 0;
    env.fx.match_id = match;
    env.fx.game_frame = frame;
    env.fx.sequence = frame;
    auto self = player_row(0, 1);
    self.force = 1;
    auto teamless = player_row(1, 1);
    teamless.force = 0;
    env.fx.players.rows = {self, teamless};
    env.fx.forces.rows.clear();
    for (int team = 1; team <= 4; ++team) {
      Fixture::ForcesRows::Row force;
      force.id = static_cast<std::uint8_t>(team);
      set_text(force.name, ("Force " + std::to_string(team)).c_str());
      env.fx.forces.rows.push_back(force);
    }
    env.fx.units.rows = {unit_row(1, UT::Terran_Marine, 0, 10, 10), unit_row(2, UT::Terran_Marine, 1, 20, 20)};
    env.fx.render.rows = {{unit_id(1), 10, 10, 0b01}, {unit_id(2), 20, 20, 0b01}};
    Fixture::ViewportRows::Row viewport;
    viewport.x = 320;
    viewport.y = 640;
    viewport.screen_max_x = 3456;
    viewport.screen_max_y = 3713;
    viewport.mouse_x = 12;
    viewport.mouse_y = 34;
    env.fx.viewport.rows = {viewport};
  }
};

bool loaded(const std::string& path) { return GetModuleHandleA(fs::path(path).filename().string().c_str()) != nullptr; }

void entries_of_the_module_list() {
  const std::string list = "a.dll, \"b c.dll\" ,";
  CHECK(ai_module_entry(list, 1) == "a.dll");
  CHECK(ai_module_entry(list, 2) == "b c.dll");
  CHECK(ai_module_entry(list, 3).empty());
  CHECK(ai_module_entry(list, 4).empty());
  CHECK(ai_module_entry("only.dll", 2) == "only.dll");
  CHECK(ai_module_entry("", 1).empty());
}

void a_module_runs_on_the_calling_thread_and_goes_with_its_match(Scene& f, BwapiServer& server) {
  const DWORD thread = GetCurrentThreadId();
  f.configure("ai=" + f.ai + "\n");
  f.log.clear();
  std::vector<int> text_sizes;
  server.set_draw([&](const BWAPI::GameData* data) {
    if (data == nullptr) return;
    for (int index = 0; index < data->shapeCount; ++index)
      if (data->shapes[index].type == BWAPIC::ShapeType::Text && std::string(data->strings[data->shapes[index].extra1]) == "size")
        text_sizes.push_back(data->shapes[index].extra2);
  });
  f.set_scene(1, 100);
  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  CHECK(f.error.empty());
  CHECK(server.attached() && !server.connected());
  CHECK(loaded(f.ai));
  CHECK(f.log.index_of("create game") >= 0);
  const int start = f.log.index_of("start");
  const int created = f.log.index_of("unit_create");
  const int frame = f.log.index_of("frame 100");
  CHECK(start > f.log.index_of("create game") && created > start && frame > created);
  CHECK(f.log.on_thread(thread));
  CHECK(f.log.index_of("owner ok") > frame && f.log.index_of("owner wrong") < 0);
  // GameImpl::update runs the interface events after server.update, so an event registered in onStart runs on that frame.
  CHECK(f.log.index_of("registered event") > frame);
  CHECK(f.log.index_of("enableFlag off off Access_Denied") >= 0 && f.log.index_of("enableFlag invalid Access_Denied") >= 0);
  CHECK(f.log.index_of("setScreenPosition None") >= 0);
  CHECK(f.log.index_of("screen 100,205 at unknown") >= 0);
  CHECK(BWAPI::BroodwarPtr == nullptr && BWAPI::BWAPIClient.data == nullptr);
  CHECK(f.sink.has(BWR_COMMAND_PRINT_TEXT, "\x07" "Loaded the AI Module: " + f.ai));
  CHECK(f.sink.mentions("is now live using \"" + fs::path(f.ai).filename().string() + "\""));
  CHECK(!f.sink.mentions("Enabled Flag") && !f.sink.mentions("ERROR"));
  CHECK(f.sink.has(BWR_COMMAND_SEND_TEXT, "bot says hello"));
  // With no TournamentModule the calls stand at once: the lat com setting changed, and the errors are the official ones.
  CHECK(f.log.index_of("latcom changed") >= 0 && f.log.index_of("restart None") >= 0);
  CHECK(f.log.index_of("ping None") >= 0 && f.log.index_of("leave None") >= 0);
  CHECK(f.sink.has(BWR_COMMAND_RESTART, "") && f.sink.has(BWR_COMMAND_LEAVE, ""));

  f.set_scene(1, 101);
  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  CHECK(f.log.index_of("frame 101") > frame);
  CHECK(f.log.count("registered event") == 1);
  CHECK(f.log.count("start") == 1 && f.log.count("create game") == 1);

  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  CHECK(f.log.count("frame 101") == 2);
  // GameImpl::update sets the default text size after every frame's events.
  CHECK(text_sizes == std::vector<int>(3, BWAPI::Text::Size::Default));
  server.set_draw(nullptr);

  f.log.clear();
  bool idle = false;
  CHECK(server.menu(&f.sink, idle, f.error));
  const int ended = f.log.index_of("end lose");
  const int destroyed = f.log.index_of("destroy");
  CHECK(ended >= 0 && destroyed > ended);
  CHECK(!server.attached());
  CHECK(!loaded(f.ai));
  CHECK(BWAPI::BroodwarPtr == nullptr && BWAPI::BWAPIClient.data == nullptr);
  CHECK(f.log.on_thread(thread));

  f.log.clear();
  f.set_scene(2, 100);
  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  CHECK(server.attached() && !server.connected() && loaded(f.ai));
  CHECK(f.log.count("create game") == 1 && f.log.count("start") == 1 && f.log.count("destroy") == 0);
  CHECK(server.menu(&f.sink, idle, f.error));
  CHECK(!loaded(f.ai) && f.log.count("destroy") == 1);
}

// The server's GameData as a client maps it.
struct SharedData {
  HANDLE mapping = OpenFileMappingA(FILE_MAP_READ, FALSE, (BWRAPI_GAME_DATA_NAME_PREFIX +std::to_string(GetCurrentProcessId())).c_str());
  const BWAPI::GameData* data = static_cast<const BWAPI::GameData*>(MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, sizeof(BWAPI::GameData)));
  SharedData() = default;
  SharedData(const SharedData&) = delete;
  ~SharedData() {
    UnmapViewOfFile(data);
    CloseHandle(mapping);
  }
};

// BWAPI.dll keeps a shape only where it reaches the game screen buffer, judged on the screen and mouse the game has when the call is made, and
// counts the remaining latency time from the game's last sent turn when it is asked.
void a_module_keeps_the_shapes_that_reach_the_screen_and_counts_latency_when_asked(Scene& f, BwapiServer& server) {
  namespace ST = BWAPIC::ShapeType;
  namespace CT = BWAPI::CoordinateType;
  f.configure("ai=" + f.ai + "\n");
  f.log.clear();
  using Kept = std::tuple<int, int, int, int>;
  std::vector<Kept> kept;
  server.set_draw([&](const BWAPI::GameData* data) {
    if (data == nullptr) return;
    for (int index = 0; index < data->shapeCount; ++index) {
      const BWAPIC::Shape& shape = data->shapes[index];
      kept.emplace_back(shape.type, shape.ctype, shape.x1, shape.y1);
    }
  });
  f.set_scene(82, 100);
  f.env.fx.map_width = f.env.fx.map_height = 128;
  const auto show = [&](int width, int height, int screen_width, float zoom) {
    Fixture::ViewportRows::Row& row = f.env.fx.viewport.rows[0];
    row.width = width;
    row.height = height;
    row.screen_width = screen_width;
    row.screen_height = 480;
    row.zoom = zoom;
  };
  show(640, 383, 640, 1.0f);
  Fixture::GameRows::Row game;
  game.turn_frames_milli = 1000;
  game.frame_ms = 42;
  game.turns_sent = 1;
  LARGE_INTEGER now;
  QueryPerformanceCounter(&now);
  game.last_turn_qpc = static_cast<std::uint64_t>(now.QuadPart);
  f.env.fx.game.rows = {game};
  f.env.fx.net.rows = {own_depth(99)};
  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  const std::vector<Kept> expected{
      {ST::Dot, CT::Map, 330, 650}, {ST::Dot, CT::Map, 330, 1120}, {ST::Dot, CT::Screen, 640, 480},
      {ST::Dot, CT::Screen, 5, 400}, {ST::Dot, CT::Mouse, -12, -34},
      {ST::Box, CT::Map, 0, 0},     {ST::Circle, CT::Screen, -3, 100}, {ST::Ellipse, CT::Map, 330, 650},
      {ST::Triangle, CT::Screen, 0, -5}, {ST::Line, CT::Screen, -5, 10}, {ST::Text, CT::Map, 10, 10},
      {ST::Dot, CT::Map, 10, 10},   {ST::Text, CT::Screen, 0, 0}};
  CHECK(kept == expected);

  kept.clear();
  f.set_scene(82, 150);
  f.env.fx.map_width = f.env.fx.map_height = 128;
  show(641, 288, 853, 1.331f);
  f.env.fx.game.rows = {game};
  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  server.set_draw(nullptr);
  const std::vector<Kept> wide{{ST::Text, CT::Screen, 0, 0}, {ST::Dot, CT::Screen, 700, 400}, {ST::Dot, CT::Map, 960, 1000}};
  CHECK(kept == wide);

  const auto latency = starting(f.log, "latency time ");
  CHECK(latency.size() == 1);
  if (!latency.empty()) {
    int before = 0, after = 0, total = 0;
    std::string of;
    std::istringstream numbers(latency[0].second);
    CHECK(static_cast<bool>(numbers >> before >> after >> of >> total) && of == "of");
    CHECK(total == 4200 && before <= total && before > 0 && before - after >= 25 && before - after < total);
  }
  f.env.fx.game.rows.clear();
  f.env.fx.map_width = f.env.fx.map_height = 0;
  bool idle = false;
  CHECK(server.menu(&f.sink, idle, f.error));
}

void a_destroyed_unit_reads_as_the_official_server_leaves_it(Scene& f, BwapiServer& server) {
  f.configure("ai=" + f.ai + "\n");
  f.log.clear();
  f.set_scene(40, 100);
  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  const auto without_enemy = [&](std::uint32_t frame) {
    f.set_scene(40, frame);
    f.env.fx.units.rows.pop_back();
    f.env.fx.render.rows.pop_back();
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  };
  const auto lines_from = [&](const std::string& prefix) {
    std::vector<std::string> found;
    for (const auto& line : f.log.lines())
      if (line.second.rfind(prefix, 0) == 0) found.push_back(line.second);
    return found;
  };

  without_enemy(101);
  const auto destroyed = lines_from("destroyed 1 ");
  CHECK(destroyed.size() == 1);
  const std::string last = destroyed.empty() ? "" : destroyed[0].substr(std::string("destroyed ").size());
  CHECK(last.rfind("1 gone Terran_Marine hp 40 player 20,20 order ", 0) == 0 && last.size() > 5 &&
        last.compare(last.size() - 5, 5, " info") == 0);
  for (const std::string& read : lines_from("destroyed read 101 "))
    CHECK(read == "destroyed read 101 " + last);

  without_enemy(102);
  const auto next = lines_from("destroyed read 102 ");
  CHECK(next.size() == 1 && next[0] == "destroyed read 102 1 gone Unknown hp 0 neutral unknown order Unknown noinfo");
  const SharedData shared;
  const BWAPI::UnitData& row = shared.data->units[1];
  CHECK(!row.exists && row.type == UT::Terran_Marine && row.hitPoints == 40 && row.positionX == 20 && row.positionY == 20);

  bool idle = false;
  CHECK(server.menu(&f.sink, idle, f.error));
}

// GameImpl::onGameStart: four teams, and a player without a team belongs to the neutral player's force.
void a_module_sees_the_forces_bwapi_dll_makes(Scene& f, BwapiServer& server) {
  f.configure("ai=" + f.ai + "\n");
  f.log.clear();
  f.set_scene(30, 100);
  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  CHECK(f.log.index_of("forces 4") >= 0);
  for (int team = 1; team <= 4; ++team)
    CHECK(f.log.index_of("force -1 'Force " + std::to_string(team) + "' players " + (team == 1 ? "1" : "0")) >= 0);
  CHECK(f.log.index_of("neutral force -1 '' players 1 unlisted") >= 0);
  CHECK(f.log.index_of("self force listed") >= 0);
  CHECK(f.log.index_of("getForce found 0") >= 0);
  CHECK(f.log.index_of("teamless 1") >= 0 && f.log.count("teamless 0") == 0);
  CHECK(f.log.index_of("self info none") >= 0);
  CHECK(f.log.index_of("force event 100") > f.log.index_of("frame 100"));
  f.set_scene(30, 101);
  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  CHECK(f.log.count("force event 100") == 1 && f.log.count("force event 101") == 0);
  bool idle = false;
  CHECK(server.menu(&f.sink, idle, f.error));
  f.log.clear();
  f.set_scene(31, 100);
  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  CHECK(f.log.index_of("self info none") >= 0);
  CHECK(server.menu(&f.sink, idle, f.error));

  // A match from frame 0: the flag is on as soon as enableFlag returns, and with it the input of the frame.
  f.log.clear();
  f.set_scene(32, 0);
  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  CHECK(f.log.index_of("enableFlag off on None") >= 0 && f.log.index_of("enableFlag invalid Invalid_Parameter") >= 0);
  CHECK(f.log.index_of("input screen 320,640 mouse 12,34") >= 0);
  const int inside = f.log.index_of("screen 100,205 at 96,200");
  const int beyond = f.log.index_of("screen 5000,9999 at 3456,3712", inside + 1);
  const int below = f.log.index_of("screen -50,-1 at 0,0", beyond + 1);
  CHECK(inside >= 0 && beyond > inside && below > beyond && f.log.index_of("screen 200,200 at 0,0", below + 1) > below);
  CHECK(server.menu(&f.sink, idle, f.error));
}

void a_module_that_does_not_start_leaves_the_match_to_the_game(Scene& f, BwapiServer& server) {
  const auto round = [&](std::uint32_t match, const std::string& config) {
    f.configure(config);
    f.sink.commands.clear();
    f.set_scene(match, 100);
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
    CHECK(!server.attached() && server.match_begun(match));
    CHECK(f.sink.mentions("Enabled Flag CompleteMapInformation") && f.sink.mentions("Enabled Flag UserInput"));
    CHECK(f.sink.mentions("is now live using \"<Nothing>\""));
    CHECK(BWAPI::BroodwarPtr == nullptr && BWAPI::BWAPIClient.data == nullptr);
  };
  const std::string missing = (f.directory / "not there.dll").string();
  round(10, "ai=" + missing + "\n");
  CHECK(f.sink.has(BWR_COMMAND_PRINT_TEXT, "\x06" "ERROR: Failed to load the AI Module \"" + missing + "\"."));
  round(11, "ai=\n");
  CHECK(f.sink.has(BWR_COMMAND_PRINT_TEXT, "\x06" "ERROR: Failed to load the AI Module \"\"."));
  round(12, "ai=" + f.no_exports + "\n");
  CHECK(f.sink.has(BWR_COMMAND_PRINT_TEXT,
                   "\x06" "ERROR: Failed to find the gameInit and newAIModule function in " + f.no_exports));
  CHECK(!loaded(f.no_exports));
  f.set_scene(12, 101);
  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  CHECK(!server.attached());
}

// Takes the server's ready and sends the update, as BWAPIClient's connect and first update do; a module host marks the channel between the two.
void connect_client(BwapiServer& server, RecordingSink& sink, bool module_host) {
  const std::string id = std::to_string(GetCurrentProcessId());
  HANDLE pipe = INVALID_HANDLE_VALUE;
  std::thread client([&] {
    const std::string name = BWRAPI_PIPE_NAME_PREFIX + id;
    wait_until([&] { return (pipe = CreateFileA(name.c_str(), GENERIC_READ | GENERIC_WRITE, 0, nullptr, OPEN_EXISTING, 0, nullptr)) != INVALID_HANDLE_VALUE; });
    const HANDLE mapping =
        OpenFileMappingA(FILE_MAP_READ | FILE_MAP_WRITE, FALSE, (BWRAPI_GAME_DATA_NAME_PREFIX +id).c_str());
    auto* data = static_cast<BWAPI::GameData*>(MapViewOfFile(
        mapping, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, BWRAPI::Bwapi44Module::kGameDataMappingSize));
    int code = 0;
    DWORD moved = 0;
    ReadFile(pipe, &code, sizeof(code), &moved, nullptr);
    if (module_host) BWRAPI::Bwapi44Module::module_channel(*data).module_host = BWRAPI::Bwapi44Module::ModuleHostKind::Module;
    code = 1;
    WriteFile(pipe, &code, sizeof(code), &moved, nullptr);
    UnmapViewOfFile(data);
    CloseHandle(mapping);
  });
  std::string error;
  wait_until([&] { return server.accept(&sink, error) == AcceptResult::Connected; });
  client.join();
  CHECK(server.module_client() == module_host);
  CloseHandle(pipe);
  wait_until([&] { return server.client_gone(); });
  server.drop_client();
}

// The module host's mark holds for its connection: a client that connects after it gets a client's GameData.
void a_client_is_a_module_host_by_its_own_mark(Scene& f, BwapiServer& server) {
  connect_client(server, f.sink, true);
  connect_client(server, f.sink, false);
  CHECK(!server.module_client());
}

void a_tournament_module_decides_what_the_module_may_do(Scene& f, BwapiServer& server) {
  f.configure("ai=" + f.ai + "\ntournament=" + f.tournament + "\n");
  f.log.clear();
  f.sink.commands.clear();
  f.set_scene(20, 100);
  const DWORD frame_began = GetTickCount();
  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  const DWORD frame_span = GetTickCount() - frame_began;
  CHECK(server.attached() && !server.connected());
  const int tournament_init = f.log.index_of("tournament gameInit");
  CHECK(tournament_init >= 0 && f.log.index_of("create game") > tournament_init);
  CHECK(f.log.index_of("tournament start") > f.log.index_of("start") && f.log.index_of("start") > 0);
  const auto tournament_frame = starting(f.log, "tournament frame 100 last ");
  CHECK(tournament_frame.size() == 1 && tournament_frame[0].first > f.log.index_of("frame 100"));
  CHECK(!tournament_frame.empty() && std::stoi(tournament_frame[0].second) <= static_cast<int>(frame_span));
  CHECK(f.log.index_of("tournament refuses SendText") >= 0);
  CHECK(!f.sink.has(BWR_COMMAND_SEND_TEXT, "bot says hello"));
  CHECK(!f.sink.mentions("Loaded the AI Module") && !f.sink.mentions("is now live"));
  CHECK(f.log.index_of("first advertisement") >= 0);
  CHECK(f.sink.mentions("Tournament Mode Engaged!"));
  bool idle = false;
  CHECK(server.menu(&f.sink, idle, f.error));
  CHECK(!loaded(f.ai) && !loaded(f.tournament));

  f.sink.commands.clear();
  f.configure("ai=" + f.ai + "\ntournament=" + f.no_exports + "\n");
  f.set_scene(21, 100);
  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  CHECK(server.attached() && !server.connected());
  CHECK(f.sink.has(BWR_COMMAND_PRINT_TEXT,
                   "\x06" "ERROR: Failed to find the newTournamentAI and newTournamentModule function in tournament module."));
  CHECK(f.sink.mentions("Loaded the AI Module") && f.sink.mentions("is now live"));
  CHECK(server.menu(&f.sink, idle, f.error));
}

// A BWAPIClient that answers every ready of the server on its own thread, as the official library's update does; `act` writes
// its commands of the round into GameData.
class FakeClient {
 public:
  using Act = std::function<void(BWAPI::GameData&)>;

  FakeClient(BwapiServer& server, RecordingSink& sink, Act act) : act_(std::move(act)) {
    const std::string id = std::to_string(GetCurrentProcessId());
    thread_ = std::thread([this, id] {
      const std::string name = BWRAPI_PIPE_NAME_PREFIX + id;
      HANDLE pipe = INVALID_HANDLE_VALUE;
      wait_until([&] { return (pipe = CreateFileA(name.c_str(), GENERIC_READ | GENERIC_WRITE, 0, nullptr, OPEN_EXISTING, 0, nullptr)) != INVALID_HANDLE_VALUE; });
      const HANDLE mapping =
          OpenFileMappingA(FILE_MAP_READ | FILE_MAP_WRITE, FALSE, (BWRAPI_GAME_DATA_NAME_PREFIX +id).c_str());
      auto* data = static_cast<BWAPI::GameData*>(MapViewOfFile(
          mapping, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, BWRAPI::Bwapi44Module::kGameDataMappingSize));
      int code = 0;
      DWORD moved = 0;
      while (ReadFile(pipe, &code, sizeof(code), &moved, nullptr)) {
        act_(*data);
        code = 1;
        if (!WriteFile(pipe, &code, sizeof(code), &moved, nullptr)) break;
      }
      UnmapViewOfFile(data);
      CloseHandle(mapping);
      CloseHandle(pipe);
    });
    std::string error;
    wait_until([&] { return server.accept(&sink, error) == AcceptResult::Connected; });
  }
  ~FakeClient() { thread_.join(); }

 private:
  Act act_;
  std::thread thread_;
};

int add_string(BWAPI::GameData& data, const std::string& text) {
  std::snprintf(data.strings[data.stringCount], sizeof(data.strings[0]), "%s", text.c_str());
  return data.stringCount++;
}

void add_command(BWAPI::GameData& data, BWAPIC::CommandType::Enum type, int value1 = 0, int value2 = 0) {
  data.commands[data.commandCount++] = BWAPIC::Command(type, value1, value2);
}

void client_line(const Log& log, const std::string& text) {
  std::ofstream(log.path, std::ios::app) << GetCurrentThreadId() << ' ' << text << '\n';
}

int first(const Log& log, const std::string& prefix) {
  const auto found = starting(log, prefix);
  return found.empty() ? -1 : found.front().first;
}

// The game's server thread takes the connection; what the client asks before its first update reaches the game with the next
// round, and Server::callOnFrame reads past any code that is not an update.
void a_clients_commands_before_its_first_update_run(Scene& f, BwapiServer& server) {
  f.sink.commands.clear();
  const std::string id = std::to_string(GetCurrentProcessId());
  std::thread client([&] {
    const std::string name = BWRAPI_PIPE_NAME_PREFIX + id;
    HANDLE pipe = INVALID_HANDLE_VALUE;
    wait_until([&] { return (pipe = CreateFileA(name.c_str(), GENERIC_READ | GENERIC_WRITE, 0, nullptr, OPEN_EXISTING, 0, nullptr)) != INVALID_HANDLE_VALUE; });
    const HANDLE mapping =
        OpenFileMappingA(FILE_MAP_READ | FILE_MAP_WRITE, FALSE, (BWRAPI_GAME_DATA_NAME_PREFIX + id).c_str());
    auto* data = static_cast<BWAPI::GameData*>(MapViewOfFile(
        mapping, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, BWRAPI::Bwapi44Module::kGameDataMappingSize));
    int code = 0;
    DWORD moved = 0;
    ReadFile(pipe, &code, sizeof(code), &moved, nullptr);
    add_command(*data, BWAPIC::CommandType::SetMap, add_string(*data, "maps\\next.scx"));
    for (const int sent : {3, 1}) WriteFile(pipe, &sent, sizeof(sent), &moved, nullptr);
    ReadFile(pipe, &code, sizeof(code), &moved, nullptr);
    UnmapViewOfFile(data);
    CloseHandle(mapping);
    CloseHandle(pipe);
  });
  std::string error;
  wait_until([&] { return server.accept(nullptr, error) == AcceptResult::Connected; });
  CHECK(f.sink.commands.empty());
  bool idle = false;
  CHECK(server.menu(&f.sink, idle, error));
  client.join();
  CHECK(f.sink.has(BWR_COMMAND_SET_MAP, "maps\\next.scx"));
  if (server.attached()) {
    wait_until([&] { return server.client_gone(); });
    server.drop_client();
  }
}

int last_event_time(const std::string& rest) {
  const std::size_t at = rest.rfind("last ");
  return at == std::string::npos ? -1 : std::stoi(rest.substr(at + 5));
}

// Server::updateSharedMemory hands each event to the TournamentModule's AI before the client's frame, and
// Server::processCommands passes what the client asked through onAction after it.
void a_tournament_module_runs_beside_a_client(Scene& f, BwapiServer& server) {
  const fs::path map_file = f.directory / "a map.scm";
  const fs::path no_map = f.directory / "no map.scm";
  std::ofstream(map_file) << "map";
  f.configure("tournament=" + f.tournament + "\n");
  f.log.clear();
  f.sink.commands.clear();
  const std::string long_text(100, 'x');
  {
    FakeClient fake(server, f.sink, [&](BWAPI::GameData& data) {
      if (!data.isInGame) return;
      int queue = -1;
      for (int id = 0; id < 3; ++id)
        if (data.units[id].type == UT::Terran_Barracks) queue = data.units[id].trainingQueueCount;
      client_line(f.log, "client frame " + std::to_string(data.frameCount) + " queue " + std::to_string(queue));
      if (data.frameCount != 100) return;
      add_command(data, BWAPIC::CommandType::SendText, add_string(data, "client says hello"));
      add_command(data, BWAPIC::CommandType::SendText, add_string(data, long_text));
      add_command(data, BWAPIC::CommandType::Printf, add_string(data, "client prints"));
      add_command(data, BWAPIC::CommandType::SetMap, add_string(data, no_map.string()));
      add_command(data, BWAPIC::CommandType::SetMap, add_string(data, map_file.string()));
      add_command(data, BWAPIC::CommandType::SetGui, 1);
      std::this_thread::sleep_for(std::chrono::milliseconds(100));
    });
    const auto scene = [&](std::uint32_t frame) {
      f.set_scene(50, frame);
      auto& self = f.env.fx.players.rows[0];
      self.minerals = 500;
      self.supply_used_terran = 0;
      self.supply_provided_terran = 20;
      self.supply_max_terran = 400;
      auto barracks = unit_row(3, UT::Terran_Barracks, 0, 30, 30);
      barracks.interruptible = 1;
      f.env.fx.units.rows.push_back(barracks);
      f.env.fx.render.rows.push_back({unit_id(3), 30, 30, 0b01});
      f.env.fx.unit_availability.rows = {{0, UT::Terran_Marine, 1}};
    };
    scene(100);
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
    CHECK(f.error.empty());
    const int init = f.log.index_of("tournament gameInit");
    const int start = f.log.index_of("tournament start");
    const int frame = f.log.index_of("tournament frame 100 last 0");
    CHECK(init >= 0 && start > init && frame > start);
    // The TournamentModule sees its own command at once; the client is handed the frame without it.
    CHECK(f.log.index_of("tournament trained, queue 0 to 1") > frame);
    const int client = f.log.index_of("client frame 100 queue 0");
    CHECK(client > frame);
    const auto hello = starting(f.log, "action SendText client says hello last ");
    CHECK(hello.size() == 1 && !hello.empty() && hello[0].first > client && std::stoi(hello[0].second) >= 50);
    CHECK(starting(f.log, "action SendText " + long_text.substr(0, 78) + " last ").size() == 1);
    CHECK(f.log.count("tournament refuses SendText") == 2);
    CHECK(starting(f.log, "action SetMap " + no_map.string() + " last ").empty());
    CHECK(starting(f.log, "action SetMap " + map_file.string() + " last ").size() == 1);
    CHECK(starting(f.log, "action SetGUI on last ").size() == 1);
    CHECK(starting(f.log, "action SetFrameSkip -1 last ").size() == 1);
    CHECK(f.sink.has(BWR_COMMAND_SEND_TEXT, "tournament says hello"));
    CHECK(!f.sink.mentions("client says hello") && f.sink.has(BWR_COMMAND_PRINT_TEXT, "client prints"));
    CHECK(!f.sink.mentions("Connected to AI Client") && !f.sink.mentions("is now live"));

    // parseText's Broodwar calls go before the frame's events; the typed /speed sets the speed without asking.
    server.queue_chat(true, 0, "/fs 3");
    server.queue_chat(true, 0, "/speed 5");
    scene(101);
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
    const auto frame_101 = starting(f.log, "tournament frame 101 last ");
    CHECK(frame_101.size() == 1 && !frame_101.empty() && std::stoi(frame_101[0].second) >= 50);
    const int skip = first(f.log, "action SetFrameSkip 3 ");
    const int skip_text = first(f.log, "action Printf Altered frame skip ");
    const int speed_text = first(f.log, "action Printf Changed game speed ");
    CHECK(skip >= 0 && skip_text > skip && speed_text > skip_text);
    CHECK(!frame_101.empty() && frame_101[0].first > speed_text);
    CHECK(first(f.log, "action SetLocalSpeed ") < 0);
    CHECK(f.sink.has(BWR_COMMAND_PRINT_TEXT, "Altered frame skip"));

    // The client leaves: the dummy module goes on with the TournamentModule, and no client takes the match.
    server.drop_client();
  }
  f.set_scene(50, 102);
  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  CHECK(f.log.index_of("tournament frame 102 last 0") >= 0);
  CHECK(server.attached() && !server.connected());
  bool idle = false;
  CHECK(server.menu(&f.sink, idle, f.error));
  CHECK(!server.attached() && !loaded(f.tournament));
  fs::remove(map_file);
}

// GameImpl::initializeAIModule with a TournamentModule and no module that starts: the dummy module's flags and lines pass onAction.
void a_tournament_module_runs_beside_the_dummy_module(Scene& f, BwapiServer& server) {
  const std::string missing = (f.directory / "not there.dll").string();
  f.configure("ai=" + missing + "\ntournament=" + f.tournament + "\n");
  f.log.clear();
  f.sink.commands.clear();
  f.set_scene(51, 0);
  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  CHECK(server.attached() && !server.connected());
  const int flag = f.log.index_of("action EnableFlag 0 last 0");
  CHECK(flag >= 0 && f.log.index_of("action EnableFlag 1 last 0") > flag);
  CHECK(f.log.index_of("action Printf \x06" "ERROR: Failed to load the AI Module \"" + missing + "\". last 0") > flag);
  CHECK(f.log.index_of("tournament start") > flag);
  CHECK(!f.sink.mentions("Enabled Flag") && !f.sink.mentions("is now live"));
  CHECK(f.sink.has(BWR_COMMAND_PRINT_TEXT, "\x06" "ERROR: Failed to load the AI Module \"" + missing + "\"."));
  CHECK(SharedData().data->flags[BWAPI::Flag::UserInput]);
  f.set_scene(51, 1);
  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  CHECK(f.log.index_of("tournament frame 1 last 0") >= 0);
  bool idle = false;
  CHECK(server.menu(&f.sink, idle, f.error));
  CHECK(!server.attached() && !loaded(f.tournament));
}

std::string read_file(const fs::path& path) {
  std::ifstream in(path);
  std::stringstream text;
  text << in.rdbuf();
  return text.str();
}

// The types of the events GameData holds, each with a space before and after.
std::string event_types(const BWAPI::GameData& data) {
  std::string types = " ";
  for (int index = 0; index < data.eventCount; ++index) types += std::to_string(static_cast<int>(data.events[index].type)) + " ";
  return types;
}

bool has_event(const std::string& types, BWAPI::EventType::Enum type) {
  return types.find(" " + std::to_string(static_cast<int>(type)) + " ") != std::string::npos;
}

// The tournament loader's referee as the server sees it: it answers every call, takes the TournamentModule the server names,
// and writes what it is asked, what GameData shows it and the events it loads the module with to the log.
class FakeReferee {
 public:
  explicit FakeReferee(const Log& log, std::string name) : log_(log), name_(std::move(name)) {
    const std::string id = std::to_string(GetCurrentProcessId());
    thread_ = std::thread([this, id] {
      const std::string pipe_name = Bwapi44Loader::referee_pipe_name(GetCurrentProcessId());
      HANDLE pipe = INVALID_HANDLE_VALUE;
      wait_until([&] { return (pipe = CreateFileA(pipe_name.c_str(), GENERIC_READ | GENERIC_WRITE, 0, nullptr, OPEN_EXISTING, 0, nullptr)) != INVALID_HANDLE_VALUE; });
      const HANDLE mapping =
          OpenFileMappingA(FILE_MAP_READ | FILE_MAP_WRITE, FALSE, (BWRAPI_GAME_DATA_NAME_PREFIX +id).c_str());
      auto* data = static_cast<BWAPI::GameData*>(MapViewOfFile(
          mapping, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, BWRAPI::Bwapi44Module::kGameDataMappingSize));
      int code = 0;
      DWORD moved = 0;
      while (ReadFile(pipe, &code, sizeof(code), &moved, nullptr)) {
        if (code == BWRAPI::Bwapi44Module::kRefereeLoad) {
          BWRAPI::Bwapi44Module::module_channel(*data).load_status = static_cast<int>(BWRAPI::Bwapi44Module::LoadStatus::Loaded);
          client_line(log_, name_ + " events" + event_types(*data));
        }
        client_line(log_, name_ + " " + std::to_string(code) + " frame " + std::to_string(data->frameCount) + " ally " +
                              std::to_string(data->players[0].isAlly[1]));
        code = 1;
        if (!WriteFile(pipe, &code, sizeof(code), &moved, nullptr)) break;
      }
      UnmapViewOfFile(data);
      CloseHandle(mapping);
      CloseHandle(pipe);
    });
  }
  // Leaves as a process that ends does.
  ~FakeReferee() {
    wait_until([&] { return !thread_.joinable() || CancelSynchronousIo(thread_.native_handle()) || GetLastError() != ERROR_NOT_FOUND; });
    thread_.join();
  }

 private:
  const Log& log_;
  std::string name_;
  std::thread thread_;
};

void accept_referee(BwapiServer& server) {
  wait_until([&] { return server.accept_referee(); });
}

// BWAPI.dll hands each event to the AI module and the TournamentModule in turn, so both load in the game whatever waits.
void an_ai_module_in_the_game_keeps_its_tournament_module_there(Scene& f, BwapiServer& server) {
  f.log.clear();
  {
    FakeReferee referee(f.log, "referee");
    accept_referee(server);
    f.configure("ai=" + f.ai + "\ntournament=" + f.tournament + "\n");
    f.set_scene(60, 100);
    const DWORD frame_began = GetTickCount();
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
    const DWORD frame_span = GetTickCount() - frame_began;
    const auto tournament_frame = starting(f.log, "tournament frame 100 last ");
    CHECK(f.log.index_of("tournament gameInit") >= 0 && tournament_frame.size() == 1);
    CHECK(!tournament_frame.empty() && std::stoi(tournament_frame[0].second) <= static_cast<int>(frame_span));
    CHECK(f.log.index_of("tournament refuses SendText") >= 0);
    bool idle = false;
    CHECK(server.menu(&f.sink, idle, f.error));
  }
  CHECK(starting(f.log, "referee ").empty());
}

// A TournamentModule the game cannot load goes to the referee: its events before the client's frame, its judgement after,
// each with the player values a module reads. Another referee that connects takes nothing of the match.
void a_referee_runs_beside_a_client(Scene& f, BwapiServer& server, const fs::path& status) {
  f.configure("tournament=" + (f.directory / "only the referee loads this.dll").string() + "\n");
  f.log.clear();
  const auto scene = [&](std::uint32_t frame, int allies) {
    f.set_scene(61, frame);
    auto self = player_row(0, 1);
    self.player_type = BWAPI::PlayerTypes::Enum::Player;
    self.participating = 1;
    self.allies = static_cast<std::uint16_t>(allies == 0 ? 0b01 : 0b11);
    self.force = 1;
    auto foe = player_row(1, 2);
    foe.player_type = BWAPI::PlayerTypes::Enum::Computer;
    foe.participating = 1;
    foe.allies = static_cast<std::uint16_t>(allies == 0 ? 0b10 : 0b11);
    foe.force = 2;
    f.env.fx.players.rows = {self, foe};
  };
  auto first = std::make_unique<FakeReferee>(f.log, "referee");
  accept_referee(server);
  {
    FakeClient fake(server, f.sink, [&](BWAPI::GameData& data) {
      if (data.isInGame)
        client_line(f.log, "client frame " + std::to_string(data.frameCount) + " ally " + std::to_string(data.players[0].isAlly[1]));
    });
    scene(0, 0);
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
    const int load = f.log.index_of("referee 1 frame 0 ally 0");
    const int events = f.log.index_of("referee 2 frame 0 ally 0");
    const int client = f.log.index_of("client frame 0 ally 0");
    const int judge = f.log.index_of("referee 3 frame 0 ally 0");
    CHECK(load >= 0 && events > load && client > events && judge > client);
    CHECK(f.sink.mentions("Tournament Mode Engaged!") && !f.sink.mentions("is now live"));
    // The alliance change: the referee reads it live as a module, the client keeps the match start.
    scene(1, 1);
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
    CHECK(f.log.index_of("referee 4 frame 1 ally 1") >= 0);
    CHECK(f.log.index_of("referee 2 frame 1 ally 1") >= 0 && f.log.index_of("referee 3 frame 1 ally 1") >= 0);
    CHECK(f.log.index_of("client frame 1 ally 0") >= 0);

    first.reset();
    FakeReferee second(f.log, "second");
    accept_referee(server);
    CHECK(read_file(status).find("TournamentLost") != std::string::npos);
    scene(2, 1);
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
    CHECK(f.log.index_of("client frame 2 ally 0") >= 0);
    CHECK(starting(f.log, "second ").empty());
    server.drop_client();
  }
  bool idle = false;
  CHECK(server.menu(&f.sink, idle, f.error));
  CHECK(!server.attached());
}

// A referee that connects while the match waits for it starts the match as a client that connects late does: its
// TournamentModule loads with the events of a match start, which discover the units there are, while the client's frame
// keeps its own events.
void a_late_referee_starts_from_the_match_as_it_stands(Scene& f, BwapiServer& server) {
  // The system DLLs of the other width: the 32-bit ones under SysWOW64, the 64-bit ones that a 32-bit process sees under Sysnative.
  wchar_t folder[MAX_PATH]{};
  if (sizeof(void*) == 8)
    CHECK(GetSystemWow64DirectoryW(folder, MAX_PATH) > 0);
  else
    CHECK(GetWindowsDirectoryW(folder, MAX_PATH) > 0);
  const fs::path system = sizeof(void*) == 8 ? fs::path(folder) : fs::path(folder) / "Sysnative";
  const fs::path other_width = f.directory / "other width.dll";
  fs::copy_file(system / "version.dll", other_width, fs::copy_options::overwrite_existing);
  f.configure("tournament=" + other_width.string() + "\n");
  f.log.clear();
  {
    FakeClient fake(server, f.sink, [&](BWAPI::GameData& data) {
      if (data.isInGame) client_line(f.log, "client frame " + std::to_string(data.frameCount) + " events" + event_types(data));
    });
    f.set_scene(64, 0);
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
    f.set_scene(64, 1);
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
    {
      FakeReferee late(f.log, "late");
      accept_referee(server);
      f.set_scene(64, 2);
      CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
      const auto start = starting(f.log, "client frame 0 events");
      const auto loaded = starting(f.log, "late events");
      const auto frame = starting(f.log, "client frame 2 events");
      CHECK(start.size() == 1 && loaded.size() == 1 && frame.size() == 1);
      if (start.size() == 1 && loaded.size() == 1 && frame.size() == 1) {
        CHECK(loaded[0].second == start[0].second);
        CHECK(has_event(loaded[0].second, BWAPI::EventType::MatchStart) && has_event(loaded[0].second, BWAPI::EventType::UnitDiscover));
        CHECK(!has_event(frame[0].second, BWAPI::EventType::MatchStart) && !has_event(frame[0].second, BWAPI::EventType::UnitDiscover));
        CHECK(loaded[0].first < frame[0].first);
      }
      server.drop_client();
    }
  }
  bool idle = false;
  CHECK(server.menu(&f.sink, idle, f.error));
  CHECK(!server.attached());
  fs::remove(other_width);
}

// An async client's commands pass onAction when the server takes its update, at the next frame.
void an_async_clients_commands_are_judged_when_its_update_is_taken(Scene& f, BwapiServer& server) {
  f.configure("tournament=" + f.tournament + "\n");
  f.log.clear();
  server.set_mode_source([] { return ClientMode{true}; });
  {
    FakeClient fake(server, f.sink, [&](BWAPI::GameData& data) {
      if (!data.isInGame || data.frameCount != 100) return;
      add_command(data, BWAPIC::CommandType::SendText, add_string(data, "async client says hello"));
      client_line(f.log, "client frame 100");
    });
    f.set_scene(62, 100);
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
    wait_until([&] { return !server.client_busy(); });
    CHECK(starting(f.log, "action SendText async client says hello ").empty());
    f.set_scene(62, 101);
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
    const int asked = first(f.log, "action SendText async client says hello ");
    CHECK(asked > f.log.index_of("client frame 100") && asked < first(f.log, "tournament frame 101 "));
    CHECK(!f.sink.mentions("async client says hello"));
    server.drop_client();
  }
  server.set_mode_source(nullptr);
  bool idle = false;
  CHECK(server.menu(&f.sink, idle, f.error));
}

// GameImpl asks the TournamentModule when the module makes the call, not when its callback is over: a refused setLatCom
// leaves isLatComEnabled as it was, and each call is asked once. printf's buffer holds 510 characters, and the frame's
// text sizes are asked about after the events.
void a_module_call_passes_onAction_when_it_is_made(Scene& f, BwapiServer& server) {
  f.configure("ai=" + f.ai + "\ntournament=" + f.tournament + "\n");
  f.log.clear();
  f.sink.commands.clear();
  f.set_scene(70, 100);
  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  const int done = f.log.index_of("actions done");
  CHECK(done >= 0);
  const auto asked_once_before_done = [&](const std::string& action) {
    const auto asked = starting(f.log, "action " + action);
    return asked.size() == 1 && asked[0].first < done;
  };
  CHECK(asked_once_before_done("SetLatCom "));
  CHECK(f.log.index_of("tournament refuses SetLatCom") >= 0 && f.log.index_of("tournament refuses SetLatCom") < f.log.index_of("latcom kept"));
  CHECK(asked_once_before_done("SetLocalSpeed 5 last "));
  CHECK(asked_once_before_done("PauseGame last "));
  CHECK(asked_once_before_done("ResumeGame last "));
  CHECK(asked_once_before_done("LeaveGame last "));
  CHECK(asked_once_before_done("Printf " + std::string(510, 'y') + " last "));
  CHECK(f.sink.has(BWR_COMMAND_PRINT_TEXT, std::string(510, 'y')));
  CHECK(f.log.index_of("restart None") >= 0 && f.log.index_of("ping None") >= 0 && f.log.index_of("leave None") >= 0);

  CHECK(starting(f.log, "action SetTextSize 1 last ").size() == 1 && starting(f.log, "action SetTextSize 0 last ").empty());
  server.queue_chat(true, 0, "/grid");
  f.set_scene(70, 101);
  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  CHECK(starting(f.log, "action SetTextSize 0 last ").size() == 1 && starting(f.log, "action SetTextSize 1 last ").size() == 3);
  server.queue_chat(true, 0, "/grid");
  f.set_scene(70, 102);
  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  bool idle = false;
  CHECK(server.menu(&f.sink, idle, f.error));
}

// restartGame does not work in a network match, and the module is told so.
void a_module_cannot_restart_a_network_match(Scene& f, BwapiServer& server) {
  f.configure("ai=" + f.ai + "\n");
  f.log.clear();
  f.sink.commands.clear();
  f.set_scene(71, 100);
  Fixture::GameRows::Row game;
  game.multiplayer = 1;
  f.env.fx.game.rows = {game};
  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  CHECK(f.log.index_of("restart Invalid_Parameter") >= 0);
  CHECK(std::none_of(f.sink.commands.begin(), f.sink.commands.end(),
                     [](const RecordingSink::Entry& entry) { return entry.kind == BWR_COMMAND_RESTART; }));
  bool idle = false;
  CHECK(server.menu(&f.sink, idle, f.error));
  f.env.fx.game.rows.clear();
}

// What each client's updates held: whether it was in the game, the frame, and the event types in order.
std::string client_update_line(const char* who, const BWAPI::GameData& data) {
  std::string events;
  for (int index = 0; index < data.eventCount; ++index) events += std::to_string(static_cast<int>(data.events[index].type)) + ",";
  return std::string(who) + " in " + (data.isInGame ? "1" : "0") + " frame " + std::to_string(data.frameCount) + " events " + events;
}

// A client that connects stays in the menu until its first update gets the MatchStart; one that joins the match a first client
// left gets the match from its start, and frames nobody takes are skipped. A decided result ends the match for the client.
void a_client_follows_the_match_from_connect_to_reconnect_and_end(Scene& f, BwapiServer& server) {
  namespace ET = BWAPI::EventType;
  f.configure("");
  f.log.clear();
  f.sink.commands.clear();
  const auto type = [](ET::Enum event) { return std::to_string(static_cast<int>(event)); };
  const std::string start = type(ET::MatchStart) + ",";
  {
    FakeClient early(server, f.sink, [&](BWAPI::GameData& data) { client_line(f.log, client_update_line("first", data)); });
    CHECK(first(f.log, "first in 0 ") >= 0 && first(f.log, "first in 1 ") < 0);
    f.set_scene(90, 100);
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
    f.set_scene(90, 101);
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
    server.drop_client();
  }
  CHECK(first(f.log, "first in 1 frame 100 events " + start) >= 0);
  CHECK(first(f.log, "first in 1 frame 101 events " + type(ET::MatchFrame) + ",") >= 0);
  const auto before = starting(f.log, "first in ").size();
  f.set_scene(90, 102);
  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  CHECK(starting(f.log, "first in ").size() == before);
  {
    FakeClient late(server, f.sink, [&](BWAPI::GameData& data) { client_line(f.log, client_update_line("second", data)); });
    CHECK(first(f.log, "second in 0 ") >= 0 && first(f.log, "second in 1 ") < 0);
    f.set_scene(90, 103);
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
    CHECK(first(f.log, "second in 1 frame 103 events " + start) >= 0);
    f.set_scene(90, 104);
    f.env.fx.players.rows[0].victory = 2;
    f.env.fx.players.rows[1].victory = 3;
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
    CHECK(first(f.log, "second in 1 frame 104 events " + type(ET::MatchFrame) + "," + type(ET::MatchEnd) + ",") >= 0);
    bool idle = false;
    CHECK(server.menu(&f.sink, idle, f.error));
    CHECK(first(f.log, "second in 0 frame 104 events " + type(ET::MenuFrame) + ",") >= 0);
    server.drop_client();
  }
  bool idle = false;
  CHECK(server.menu(&f.sink, idle, f.error));
  CHECK(!server.attached());
}

// A frame that stands still (paused) is a round of its own, as every update of GameImpl is: the client gets each with the same frame
// and no event but the frame's own (a save the game made in the pause comes ahead of it), and what it writes in one reaches the game
// in that round.
void a_standing_frame_is_a_round_of_its_own(Scene& f, BwapiServer& server) {
  namespace ET = BWAPI::EventType;
  f.configure("");
  f.log.clear();
  f.sink.commands.clear();
  const auto type = [](ET::Enum event) { return std::to_string(static_cast<int>(event)); };
  const auto paused = [&](std::uint32_t save_tick) {
    f.set_scene(80, 100);
    Fixture::GameRows::Row game;
    game.paused = 1;
    game.save_tick = save_tick;
    set_text(game.save_name, "stand.sav");
    f.env.fx.game.rows = {game};
  };
  std::atomic<int> updates{0};
  {
    FakeClient fake(server, f.sink, [&](BWAPI::GameData& data) {
      if (!data.isInGame) return;
      client_line(f.log, client_update_line("stand", data));
      if (++updates == 3) add_command(data, BWAPIC::CommandType::Printf, add_string(data, "printed in the pause"));
    });
    paused(1);
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
    paused(1);
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
    CHECK(!f.sink.mentions("printed in the pause"));
    paused(2);
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
    CHECK(f.sink.has(BWR_COMMAND_PRINT_TEXT, "printed in the pause"));
    server.drop_client();
  }
  const auto rounds = starting(f.log, "stand in 1 frame 100 events ");
  CHECK(rounds.size() == 3);
  if (rounds.size() == 3) {
    CHECK(rounds[0].second.rfind(type(ET::MatchStart) + ",", 0) == 0);
    CHECK(rounds[1].second == type(ET::MatchFrame) + ",");
    CHECK(rounds[2].second == type(ET::SaveGame) + "," + type(ET::MatchFrame) + ",");
  }
  f.env.fx.game.rows.clear();
  bool idle = false;
  CHECK(server.menu(&f.sink, idle, f.error));
}

// A client that is still answering when the next frame comes is not handed it: the frame is skipped, and what the client wrote
// reaches the game, checked with canIssueCommand, when the server takes it, one frame later than in a synchronous round.
void a_late_async_answer_is_taken_with_the_next_frame_the_client_gets(Scene& f, BwapiServer& server) {
  f.configure("");
  f.log.clear();
  f.sink.commands.clear();
  server.set_mode_source([] { return ClientMode{true}; });
  std::atomic<bool> answer{false};
  {
    FakeClient fake(server, f.sink, [&](BWAPI::GameData& data) {
      if (!data.isInGame) return;
      client_line(f.log, "late frame " + std::to_string(data.frameCount));
      if (data.frameCount != 100) return;
      wait_until([&] { return answer.load(); });
      const auto move = [&](int unit) {
        data.unitCommands[data.unitCommandCount++] = BWAPIC::UnitCommand{BWAPI::UnitCommandTypes::Move, unit, -1, 50, 60, 0};
      };
      move(0);
      move(1);
    });
    const auto scene = [&](std::uint32_t frame) {
      f.set_scene(81, frame);
      for (auto& row : f.env.fx.units.rows) row.interruptible = 1;
    };
    const auto moves = [&] {
      return std::count_if(f.sink.commands.begin(), f.sink.commands.end(),
                           [](const RecordingSink::Entry& entry) { return entry.kind == BWR_COMMAND_MOVE; });
    };
    scene(100);
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
    scene(101);
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
    CHECK(server.client_busy() && first(f.log, "late frame 101") < 0 && moves() == 0);
    answer = true;
    wait_until([&] { return !server.client_busy(); });
    CHECK(moves() == 0);
    scene(102);
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
    CHECK(moves() == 1);
    wait_until([&] { return !server.client_busy(); });
    CHECK(first(f.log, "late frame 101") < 0 && first(f.log, "late frame 102") > first(f.log, "late frame 100"));
    server.drop_client();
  }
  server.set_mode_source(nullptr);
  bool idle = false;
  CHECK(server.menu(&f.sink, idle, f.error));
}

// GameImpl::externalModuleConnected stays set after the client leaves, so its typed lines are dropped by the dummy module
// until the next match starts without a client.
void a_client_that_left_keeps_the_match_from_chatting(Scene& f, BwapiServer& server) {
  f.configure("");
  f.sink.commands.clear();
  {
    FakeClient fake(server, f.sink, [](BWAPI::GameData&) {});
    f.set_scene(72, 100);
    CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
    server.drop_client();
  }
  CHECK(!server.attached());
  server.queue_chat(true, 0, "gg");
  CHECK(!server.has_chat_commands());
  server.queue_chat(true, 0, "/restart");
  CHECK(server.has_chat_commands());
  server.run_chat_commands(&f.sink);

  f.set_scene(73, 100);
  CHECK(server.frame(f.env.fx.build(), &f.sink, f.error));
  server.queue_chat(true, 0, "gg");
  CHECK(server.has_chat_commands());
  server.run_chat_commands(&f.sink);
}

}  // namespace

int main(int argc, char** argv) {
  if (argc != 4) {
    std::cerr << "usage: bwapi44_module_test <module.dll> <no exports.dll> <tournament.dll>\n";
    return 2;
  }
  entries_of_the_module_list();

  Scene f;
  f.ai = argv[1];
  f.no_exports = argv[2];
  f.tournament = argv[3];
  f.directory = fs::temp_directory_path() / ("bwrapi_module_test_" + std::to_string(GetCurrentProcessId()));
  fs::create_directories(f.directory);
  f.override_file = f.directory / "bwrapi_bwapi.ai";
  f.log.path = f.directory / "module.log";
  SetEnvironmentVariableA("BWAPI_TEST_MODULE_LOG", f.log.path.string().c_str());

  {
    StatusWriter status(f.directory / "status.jsonl");
    BwapiServer server(GetCurrentProcessId(), status);
    server.set_module_override(f.override_file);
    std::string error;
    CHECK(server.open(error));
    if (error.empty()) {
      a_clients_commands_before_its_first_update_run(f, server);
      a_module_runs_on_the_calling_thread_and_goes_with_its_match(f, server);
      a_module_keeps_the_shapes_that_reach_the_screen_and_counts_latency_when_asked(f, server);
      a_destroyed_unit_reads_as_the_official_server_leaves_it(f, server);
      a_module_sees_the_forces_bwapi_dll_makes(f, server);
      a_module_that_does_not_start_leaves_the_match_to_the_game(f, server);
      a_tournament_module_decides_what_the_module_may_do(f, server);
      a_tournament_module_runs_beside_a_client(f, server);
      a_tournament_module_runs_beside_the_dummy_module(f, server);
      a_client_is_a_module_host_by_its_own_mark(f, server);
      an_ai_module_in_the_game_keeps_its_tournament_module_there(f, server);
      a_referee_runs_beside_a_client(f, server, f.directory / "status.jsonl");
      a_late_referee_starts_from_the_match_as_it_stands(f, server);
      an_async_clients_commands_are_judged_when_its_update_is_taken(f, server);
      a_module_call_passes_onAction_when_it_is_made(f, server);
      a_module_cannot_restart_a_network_match(f, server);
      a_client_that_left_keeps_the_match_from_chatting(f, server);
      a_client_follows_the_match_from_connect_to_reconnect_and_end(f, server);
      a_standing_frame_is_a_round_of_its_own(f, server);
      a_late_async_answer_is_taken_with_the_next_frame_the_client_gets(f, server);
    }
  }

  std::error_code ignored;
  for (const char* name : {"bwrapi_bwapi.ai", "module.log", "status.jsonl"}) fs::remove(f.directory / name, ignored);
  fs::remove(f.directory, ignored);
  return finish();
}
