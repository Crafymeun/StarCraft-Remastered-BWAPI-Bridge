// bwrapi_bwapi.dll: the BWAPI 4.4 server inside the game.
// The game thread fills GameData at every frame boundary and waits for the client (a client of async rounds is not waited for).
// The server thread keeps the connection: it accepts a client, runs the client's first round and drops one that is gone.
// Both threads drive one BwapiServer under one lock, so a frame waits while the server thread runs that first round.

#include "common.h"
#include "draw.h"
#include "server.h"
#include "session.h"
#include "../loader/common/bwapi_object_names.h"
#include "../loader/common/module_channel.h"

#include <windows.h>
#include <shlobj.h>

#include <algorithm>
#include <cctype>
#include <cstdint>
#include <cstdio>
#include <exception>
#include <filesystem>
#include <fstream>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <type_traits>

namespace BWRAPI::Bwapi44 {

namespace {

constexpr DWORD kServeMs = 10;
constexpr ULONGLONG kStandingMs = 250;
constexpr ULONGLONG kOpenRetryMs = 1000;
constexpr ULONGLONG kSweepMs = 1000;
constexpr ULONGLONG kKeepFolderDays = 7;

// Linking bwrapi.dll would let the loader map a second copy with its own frame hook.
bool resolve_abi(AbiFunctions& api) {
  const HMODULE bwrapi = GetModuleHandleW(L"bwrapi.dll");
  if (bwrapi == nullptr) return false;
  bool found = true;
  const auto entry = [&](auto& slot, const char* name) {
    slot = reinterpret_cast<std::remove_reference_t<decltype(slot)>>(GetProcAddress(bwrapi, name));
    found = found && slot != nullptr;
  };
  entry(api.open_self, "bwr_open_self");
  entry(api.close, "bwr_close");
  entry(api.subscribe, "bwr_subscribe");
  entry(api.acquire, "bwr_acquire");
  entry(api.release, "bwr_release");
  entry(api.last_error, "bwr_last_error");
  entry(api.frame_callback_set, "bwr_frame_callback_set");
  entry(api.loop_callback_set, "bwr_loop_callback_set");
  entry(api.submit, "bwr_submit");
  entry(api.capture_chat, "bwr_chat_capture");
  entry(api.next_chat, "bwr_chat_next");
  entry(api.draw, "bwr_draw");
  entry(api.apply_ini, "bwr_config_apply");
  return found;
}

bool process_id(const std::wstring& name, DWORD& id) {
  if (name.empty() || name.size() > 10) return false;
  std::uint64_t value = 0;
  for (const wchar_t c : name) {
    if (c < L'0' || c > L'9') return false;
    value = value * 10 + static_cast<std::uint64_t>(c - L'0');
  }
  if (value > MAXDWORD) return false;
  id = static_cast<DWORD>(value);
  return true;
}

bool older_than(const std::filesystem::path& path, const FILETIME& time) {
  WIN32_FILE_ATTRIBUTE_DATA info{};
  if (!GetFileAttributesExW(path.c_str(), GetFileExInfoStandard, &info)) return false;
  return CompareFileTime(&info.ftLastWriteTime, &time) < 0;
}

bool all_older_than(const std::filesystem::path& folder, const FILETIME& time) {
  std::error_code error;
  const std::filesystem::directory_iterator none;
  for (std::filesystem::directory_iterator it(folder, error); !error && it != none; it.increment(error))
    if (!older_than(it->path(), time)) return false;
  return true;
}

// Folders of games that no longer run go once nothing in them is kKeepFolderDays old, so the log of a game that ended badly can still be
// read after the next one starts; so do the files an earlier game left in the folder of a process id this game reuses.
// A folder that cannot be listed or removed stays; the cleanup never throws.
void remove_old_game_files(const std::filesystem::path& root, const std::filesystem::path& own) {
  std::error_code listing, inner, ignored;
  FILETIME started{}, unused{}, cutoff{};
  GetProcessTimes(GetCurrentProcess(), &started, &unused, &unused, &unused);
  GetSystemTimeAsFileTime(&cutoff);
  ULARGE_INTEGER cutoff_ticks{{cutoff.dwLowDateTime, cutoff.dwHighDateTime}};
  cutoff_ticks.QuadPart -= kKeepFolderDays * 24 * 60 * 60 * 10'000'000ULL;
  cutoff = {cutoff_ticks.LowPart, cutoff_ticks.HighPart};
  const std::filesystem::directory_iterator none;
  for (std::filesystem::directory_iterator it(root, listing); !listing && it != none; it.increment(listing)) {
    const auto& entry = *it;
    DWORD id = 0;
    if (!process_id(entry.path().filename().wstring(), id) || !entry.is_directory(ignored)) continue;
    if (entry.path() == own) {
      for (std::filesystem::directory_iterator file(own, inner); !inner && file != none; file.increment(inner))
        if (file->is_regular_file(ignored) && older_than(file->path(), started)) std::filesystem::remove(file->path(), ignored);
      continue;
    }
    const HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, id);
    if (process == nullptr && GetLastError() == ERROR_INVALID_PARAMETER && all_older_than(entry.path(), cutoff))
      std::filesystem::remove_all(entry.path(), ignored);
    if (process != nullptr) CloseHandle(process);
  }
}

std::filesystem::path in_directory(const std::filesystem::path& directory, const wchar_t* name) {
  return directory.empty() ? directory : directory / name;
}

// The log, status and mode files live under the user's local application data, as the game has no console and the install folder may not be writable.
std::filesystem::path game_directory() {
  PWSTR local = nullptr;
  const HRESULT found = SHGetKnownFolderPath(FOLDERID_LocalAppData, 0, nullptr, &local);
  const std::filesystem::path local_folder = SUCCEEDED(found) ? std::filesystem::path(local) : std::filesystem::path();
  CoTaskMemFree(local);
  if (local_folder.empty()) return {};
  const auto root = local_folder / L"BWRAPI";
  const auto directory = root / std::to_wstring(GetCurrentProcessId());
  std::error_code ignored;
  std::filesystem::create_directories(directory, ignored);
  remove_old_game_files(root, directory);
  return directory;
}

bool config_true(const char* key) {
  std::string value = config_string("config", key);
  std::transform(value.begin(), value.end(), value.begin(), [](unsigned char c) { return static_cast<char>(std::toupper(c)); });
  return value == "TRUE";
}

// BWAPI::openConsole: the standard streams go to the console. A bot built with /MD writes through the game's shared C runtime, so its streams are reopened too.
void open_console() {
  const bool attach = config_true("console_attach_on_startup");
  const bool alloc = config_true("console_alloc_on_startup");
  if (!((attach && AttachConsole(ATTACH_PARENT_PROCESS)) || (alloc && AllocConsole()))) return;
  using IobFunction = FILE*(__cdecl*)(unsigned);
  using ReopenFunction = FILE*(__cdecl*)(const char*, const char*, FILE*);
  const HMODULE shared = GetModuleHandleW(L"ucrtbase.dll");
  const auto iob = reinterpret_cast<IobFunction>(shared != nullptr ? GetProcAddress(shared, "__acrt_iob_func") : nullptr);
  const auto reopen = reinterpret_cast<ReopenFunction>(shared != nullptr ? GetProcAddress(shared, "freopen") : nullptr);
  const struct {
    const char* device;
    const char* mode;
    unsigned index;
  } streams[] = {{"CONIN$", "r", 0}, {"CONOUT$", "w", 1}, {"CONOUT$", "w", 2}};
  for (const auto& stream : streams) {
    FILE* own = stream.index == 0 ? stdin : stream.index == 1 ? stdout : stderr;
    FILE* ignored = nullptr;
    freopen_s(&ignored, stream.device, stream.mode, own);
    if (iob != nullptr && reopen != nullptr) reopen(stream.device, stream.mode, iob(stream.index));
  }
  std::ios::sync_with_stdio(true);
}

constexpr std::uint64_t kPresenceSources = BWR_SOURCE_GAME | BWR_SOURCE_PLAYERS;
constexpr std::uint64_t kSlotSources = BWR_SOURCE_SLOT_PLAYERS | BWR_SOURCE_SLOT_UPGRADES | BWR_SOURCE_SLOT_TECHS |
                                       BWR_SOURCE_SLOT_UNIT_AVAILABILITY | BWR_SOURCE_SLOT_UNIT_COUNTS;

class GameServer {
 public:
  explicit GameServer(const std::filesystem::path& directory)
      : directory_(directory),
        log_(in_directory(directory, L"bwrapi_bwapi.log"), std::ios::app),
        status_(in_directory(directory, L"bwrapi_bwapi.status.jsonl")) {
    if (log_) std::cerr.rdbuf(log_.rdbuf());
  }

  bool start(std::string& error) {
    if (!resolve_abi(api_)) {
      error = "bwrapi.dll is not loaded in the game or lacks the ABI 1.0 exports";
      return false;
    }
    if (!session_.open_self(kHostSources, error)) return false;
    if (!presence_.open_self(kPresenceSources, error)) return false;
    server_ = std::make_unique<BwapiServer>(pid_, status_);
    server_->set_input(&read_input);
    server_->set_draw([this](const BWAPI::GameData* data) { session_.draw(draw_.build(data)); });
    server_->set_mode_source([this] { return client_mode(); });
    server_->set_module_override(in_directory(directory_, L"bwrapi_bwapi.ai"));
    if (session_.frame_callback_set(&GameServer::frame_callback, this) != BWR_OK) {
      error = "bwr_frame_callback_set failed: " + session_.last_error();
      return false;
    }
    if (session_.loop_callback_set(&GameServer::loop_callback, this) != BWR_OK) {
      error = "bwr_loop_callback_set failed: " + session_.last_error();
      return false;
    }
    if (session_.apply_config() != BWR_OK) {
      std::cerr << "[bwapi44] bwapi.ini not applied: " << session_.last_error() << '\n';
    }
    std::thread([this] { serve(); }).detach();
    return true;
  }

 private:
  static void frame_callback(void* user) { static_cast<GameServer*>(user)->on_frame(); }
  static void loop_callback(void* user) { static_cast<GameServer*>(user)->on_loop(); }

  void on_frame() {
    std::lock_guard<std::mutex> lock(mutex_);
    guarded("frame callback", [&] {
      if (!opened_) return;
      if (server_->client_busy()) return;
      if (!server_->attached() && unattended_frame()) return;
      if (!follow_sources(match_sources())) return;
      AbiFrame frame;
      if (session_.acquire(frame) != BWR_OK) return;
      take_chat();
      std::string error;
      if (!server_->frame(*frame, session_.sink(), error)) fail(error);
      standing_since_ = GetTickCount64();
    });
  }

  void on_loop() {
    std::lock_guard<std::mutex> lock(mutex_);
    guarded("loop callback", [&] {
      if (!opened_) return;
      if (!server_->attached()) {
        run_unattended_chat();
        return;
      }
      const ULONGLONG now = GetTickCount64();
      std::string error;
      AbiFrame frame;
      if (presence_.acquire(frame) == BWR_NOT_IN_GAME) {
        bool idle = false;
        if (!server_->menu(presence_.sink(), idle, error)) fail(error);
        return;
      }
      // A paused game or an ended replay has no frame callback: this pass reads the standing frame in full, as every update of the official server does.
      if (frame.empty() || !standing(*frame, now)) return;
      if (!server_->match_ended((*frame).match_id)) {
        const std::uint32_t standing_frame = (*frame).game_frame;
        frame.reset();
        if (!subscribe(presence_, match_sources())) return;
        const PresenceOnly restore{*this};
        if (presence_.acquire(frame) == BWR_OK && (paused(*frame) || (*frame).game_frame == standing_frame)) {
          take_chat();
          if (!server_->frame(*frame, presence_.sink(), error)) fail(error);
        }
        frame.reset();
      }
    });
  }

  template <typename Call>
  void guarded(const char* what, Call&& call) {
    try {
      call();
    } catch (const std::exception& exception) {
      fail(std::string(what) + " failed: " + exception.what());
    } catch (...) {
      fail(std::string(what) + " failed");
    }
  }

  // False for the first frame of a match, which the server takes in full to try the configured modules.
  bool unattended_frame() {
    if (!follow_sources(server_->overlays_active() ? BWR_SOURCE_VIEWPORT : 0)) return true;
    AbiFrame frame;
    if (session_.acquire(frame) == BWR_OK) {
      if (!server_->match_begun((*frame).match_id)) return false;
      server_->unattended_frame(*frame, session_.sink());
    }
    frame.reset();
    run_unattended_chat();
    return true;
  }

  std::uint64_t match_sources() const {
    return kHostSources | (server_->reads_slot_players() ? kSlotSources : 0) | (server_->starts_match() ? BWR_SOURCE_INITIAL_UNITS : 0);
  }

  // A subscription the ABI refuses leaves the session on its former sources, so the frame is not read without the tables it needs; the
  // reason is reported once and the subscription tried again with the next frame.
  bool subscribe(AbiSession& session, std::uint64_t sources) {
    if (session.subscribe(sources) == BWR_OK) {
      subscribe_error_.clear();
      return true;
    }
    const std::string reason = "bwr_subscribe failed: " + session.last_error();
    if (reason != subscribe_error_) {
      subscribe_error_ = reason;
      fail(reason);
    }
    return false;
  }

  bool follow_sources(std::uint64_t sources) {
    if (sources == sources_) return true;
    if (!subscribe(session_, sources)) return false;
    sources_ = sources;
    return true;
  }

  // Puts the presence session back on the sources that read whether a game is running.
  struct PresenceOnly {
    GameServer& server;
    ~PresenceOnly() { server.presence_.subscribe(kPresenceSources); }
  };

  void serve() {
    for (;;) {
      {
        std::lock_guard<std::mutex> lock(mutex_);
        guarded("server thread", [&] { serve_step(); });
      }
      Sleep(kServeMs);
    }
  }

  void serve_step() {
    std::string error;
    const ULONGLONG now = GetTickCount64();
    // The official server intercepts the local player's chat: a typed line goes to the client; without one a command runs, other lines are chat only if user input is enabled.
    if (opened_ && !capturing_ && presence_.capture_chat(true) == BWR_OK) capturing_ = true;
    if (!opened_) {
      if (now < next_open_) return;
      if (!server_->open(error)) {
        if (error != open_error_) {
          status_.write("Failed", false, error, 0, pid_);
          std::cerr << "[bwapi44] BWAPI server open failed: " << error << '\n';
          open_error_ = error;
        }
        next_open_ = now + kOpenRetryMs;
        return;
      }
      opened_ = true;
      status_.write("AwaitingClient", false, "in-game BWAPI server open; waiting for a BWAPI client",
                    0, pid_);
    }
    // Also while waiting: a dead row would block a client's connect to other games.
    if (now >= next_sweep_) {
      server_->free_dead_rows();
      next_sweep_ = now + kSweepMs;
    }
    if (server_->accept_referee()) std::cerr << "[bwapi44] tournament referee connected\n";
    if (!server_->attached()) {
      const AcceptResult accepted = server_->accept(nullptr, error);
      if (accepted == AcceptResult::Failed) fail(error);
      if (accepted == AcceptResult::Connected)
        std::cerr << "[bwapi44] client connected mode=" << (server_->async() ? "async" : "sync")
                  << (server_->module_client() ? " module" : "") << '\n';
      return;
    }
    server_->keep_alive();
    if (server_->client_gone()) {
      std::cerr << "[bwapi44] client disconnected\n";
      server_->drop_client();
      return;
    }
  }

  void run_unattended_chat() {
    take_chat();
    if (!server_->has_chat_commands()) return;
    AbiFrame frame;
    if (presence_.acquire(frame) == BWR_NOT_IN_GAME) server_->forget_held_chat();
    server_->run_chat_commands(presence_.sink());
  }

  static void read_input(BWAPI::GameData& data) {
    BYTE state[256] = {};
    GetKeyboardState(state);
    Bwapi44Module::ModuleChannel& channel = Bwapi44Module::module_channel(data);
    for (int key = 0; key < BWAPI::K_MAX; ++key) channel.key_state[key] = (state[key] & 0x80) != 0;
    const int buttons[BWAPI::M_MAX] = {VK_LBUTTON, VK_RBUTTON, VK_MBUTTON};
    for (int button = 0; button < BWAPI::M_MAX; ++button) channel.mouse_state[button] = (state[buttons[button]] & 0x80) != 0;
    const bool enabled = data.flags[BWAPI::Flag::UserInput];
    for (int key = 0; key < BWAPI::K_MAX; ++key) data.keyState[key] = enabled && channel.key_state[key];
    for (int button = 0; button < BWAPI::M_MAX; ++button) data.mouseState[button] = enabled && channel.mouse_state[button];
  }

  // Chat capture is on for the presence session only, so the lines wait in its queue.
  void take_chat() {
    BwrChat line{};
    std::string text;
    while (presence_.next_chat(line, text) == BWR_OK && line.kind != 0)
      server_->queue_chat(line.kind == BWR_CHAT_SENT, line.player, text);
  }

  static bool paused(const BwrFrame& frame) {
    return frame.game != nullptr && frame.game->rows > 0 && frame.game->paused[0] == 1;
  }

  // Paused, or a frame that has not advanced for kStandingMs: an ended replay, or a match that waits for a player's turn.
  bool standing(const BwrFrame& frame, ULONGLONG now) {
    if (frame.match_id != standing_match_ || frame.game_frame != standing_frame_) {
      standing_match_ = frame.match_id;
      standing_frame_ = frame.game_frame;
      standing_since_ = now;
    }
    return paused(frame) || now - standing_since_ >= kStandingMs;
  }

  ClientMode client_mode() const {
    std::ifstream file(in_directory(directory_, L"bwrapi_bwapi.mode"));
    std::string rounds;
    file >> rounds;
    if (!rounds.empty() && rounds != "sync" && rounds != "async")
      std::cerr << "[bwapi44] bwrapi_bwapi.mode holds \"" << rounds << "\", not sync or async; the client runs sync rounds\n";
    return {rounds == "async"};
  }

  void fail(const std::string& reason) {
    status_.write("Failed", false, reason, 0, pid_);
    std::cerr << "[bwapi44] " << reason << "; client disconnected\n";
    if (server_ != nullptr && server_->connected()) server_->drop_client();
  }

  std::filesystem::path directory_;
  std::ofstream log_;
  StatusWriter status_;
  AbiFunctions api_;
  AbiSession session_{api_};
  AbiSession presence_{api_};
  const DWORD pid_ = GetCurrentProcessId();
  DrawList draw_;
  std::unique_ptr<BwapiServer> server_;
  std::mutex mutex_;
  bool opened_ = false;
  bool capturing_ = false;
  std::uint64_t sources_ = kHostSources;
  ULONGLONG next_open_ = 0;
  ULONGLONG next_sweep_ = 0;
  std::uint32_t standing_match_ = 0;
  std::uint32_t standing_frame_ = UINT32_MAX;
  ULONGLONG standing_since_ = 0;
  std::string open_error_;
  std::string subscribe_error_;
};

// Before the log exists the only place to leave the reason is the debugger output.
void note_install_failure(const char* reason) {
  const std::string text = std::string("[bwapi44] in-game BWAPI server did not start: ") + reason + "\n";
  OutputDebugStringA(text.c_str());
}

void install() {
  // A copy of this DLL at another path has its own once flag, but a game has one server: a second one would take the same GameTable row, GameData and pipe from the first. The handle stays open for the life of the game.
  const std::string guard_name = BWRAPI_SERVER_MUTEX_NAME_PREFIX + std::to_string(GetCurrentProcessId());
  const HANDLE guard = CreateMutexA(nullptr, FALSE, guard_name.c_str());
  if (guard == nullptr) return;
  if (GetLastError() == ERROR_ALREADY_EXISTS) {
    CloseHandle(guard);
    return;
  }
  // The injector removes its window hook right after this message, but the
  // frame callback keeps calling into this DLL, so it must never unload.
  HMODULE module = nullptr;
  if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
                          reinterpret_cast<LPCWSTR>(&install), &module))
    return;
  open_console();
  auto* server = new GameServer(game_directory());
  std::string error;
  if (!server->start(error)) {
    std::cerr << "[bwapi44] in-game BWAPI server did not start: " << error << '\n';
    note_install_failure(error.c_str());
    // A registered callback would still point at it, so it is never freed.
  }
}

}  // namespace

}  // namespace BWRAPI::Bwapi44

// WH_CALLWNDPROC entry the injector loads this DLL through; the first message
// installs the server from the game thread.
extern "C" LRESULT CALLBACK bwrapi_bwapi_callwndproc(int code, WPARAM wparam, LPARAM lparam) {
  static std::once_flag installed;
  if (code >= 0 && lparam != 0) {
    std::call_once(installed, [] {
      try {
        BWRAPI::Bwapi44::install();
      } catch (const std::exception& exception) {
        BWRAPI::Bwapi44::note_install_failure(exception.what());
      } catch (...) {
        BWRAPI::Bwapi44::note_install_failure("an exception that is not a std::exception");
      }
    });
  }
  return CallNextHookEx(nullptr, code, wparam, lparam);
}
