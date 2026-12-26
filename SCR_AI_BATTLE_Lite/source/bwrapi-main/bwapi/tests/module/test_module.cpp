#include <BWAPI.h>
#include <windows.h>

#include <algorithm>
#include <fstream>
#include <string>
#include <vector>

namespace {

void record(const std::string& line) {
  char path[MAX_PATH]{};
  if (GetEnvironmentVariableA("BWAPI_TEST_MODULE_LOG", path, MAX_PATH) == 0) return;
  std::ofstream out(path, std::ios::app);
  out << GetCurrentThreadId() << ' ' << line << '\n';
}

std::string describe(BWAPI::Force force) {
  return std::to_string(force->getID()) + " '" + force->getName() + "' players " + std::to_string(force->getPlayers().size());
}

// Expected: four team forces, the neutral player alone in a force of its own, no force by ID.
void record_forces() {
  BWAPI::Game& game = *BWAPI::BroodwarPtr;
  const BWAPI::Forceset& forces = game.getForces();
  record("forces " + std::to_string(forces.size()));
  std::vector<std::string> lines;
  for (const BWAPI::Force force : forces) lines.push_back("force " + describe(force));
  std::sort(lines.begin(), lines.end());
  for (const std::string& line : lines) record(line);
  const BWAPI::Force neutral = game.neutral()->getForce();
  record("neutral force " + describe(neutral) + (forces.count(neutral) != 0 ? " listed" : " unlisted"));
  int found = 0;
  for (int id = -1; id <= 5; ++id) found += game.getForce(id) != nullptr;
  record("getForce found " + std::to_string(found));
  for (const BWAPI::Player player : game.getPlayers())
    if (!player->isNeutral() && player->getForce() == neutral) record("teamless " + std::to_string(player->getID()));
  // A replay has no self.
  const BWAPI::Player self = game.self();
  if (self == nullptr) return;
  record(std::string("self force ") + (forces.count(self->getForce()) != 0 ? "listed" : "unlisted"));
  record(std::string("self info ") + (self->getClientInfo() == nullptr ? "none" : "kept"));
  self->setClientInfo(reinterpret_cast<void*>(1));
  self->getForce()->registerEvent(
      [](BWAPI::Force) { record("force event " + std::to_string(BWAPI::Broodwar->getFrameCount())); }, nullptr, 1);
}

std::string place(BWAPI::Position position) {
  return position == BWAPI::Positions::Unknown ? "unknown" : std::to_string(position.x) + "," + std::to_string(position.y);
}

// Expected: the flag on at once on frame 0, with the screen and mouse of the frame, and Access_Denied after it, Invalid_Parameter
// for no flag, no error after setScreenPosition.
void record_settings() {
  BWAPI::Game& game = *BWAPI::BroodwarPtr;
  const auto state = [&] { return game.isFlagEnabled(BWAPI::Flag::UserInput) ? std::string("on") : std::string("off"); };
  const std::string before = state();
  game.enableFlag(BWAPI::Flag::UserInput);
  record("enableFlag " + before + " " + state() + " " + game.getLastError().getName());
  const BWAPI::Position screen = game.getScreenPosition();
  record("input screen " + place(screen) + " mouse " + place(game.getMousePosition()));
  game.enableFlag(BWAPI::Flag::Max);
  record("enableFlag invalid " + game.getLastError().getName());
  game.setScreenPosition(screen == BWAPI::Positions::Unknown ? BWAPI::Positions::Origin : screen);
  record("setScreenPosition " + game.getLastError().getName());
}

// Expected with UserInput: the screen at once where the game puts it, held to 0 and the limits of the frame, down to a multiple of
// 8, and left where it is while the GUI is off. Unknown without UserInput.
void record_screen() {
  BWAPI::Game& game = *BWAPI::BroodwarPtr;
  const auto move = [&](int x, int y) {
    game.setScreenPosition(x, y);
    record("screen " + std::to_string(x) + "," + std::to_string(y) + " at " + place(game.getScreenPosition()));
  };
  move(100, 205);
  move(5000, 9999);
  move(-50, -1);
  game.setGUI(false);
  move(200, 200);
  game.setGUI(true);
}

// Expected on a 640x480 screen buffer showing 640x480 map pixels at 320,640 with the mouse at 12,34, over a map of 4096 pixels: of each
// pair the first shape reaches the screen buffer and stays, the second does not and is dropped (text stays wherever it is).
void record_drawing() {
  BWAPI::Game& game = *BWAPI::BroodwarPtr;
  const BWAPI::Color color = BWAPI::Colors::Red;
  game.drawDotMap(330, 650, color);
  game.drawDotMap(10, 10, color);
  game.drawDotMap(330, 1120, color);
  game.drawDotMap(330, 1121, color);
  game.drawDotScreen(640, 480, color);
  game.drawDotScreen(641, 5, color);
  game.drawDotScreen(5, 400, color);
  game.drawDotScreen(5, 481, color);
  game.drawDotMouse(-12, -34, color);
  game.drawDotMouse(-13, 0, color);
  game.drawBoxMap(0, 0, 400, 700, color);
  game.drawBoxMap(0, 0, 100, 100, color);
  game.drawBoxMap(5000, 0, 5100, 800, color);
  game.drawCircleScreen(-3, 100, 5, color);
  game.drawCircleScreen(-10, -10, 5, color);
  game.drawEllipseMap(330, 650, 4, 2, color);
  game.drawEllipseMap(0, 0, 4, 2, color);
  game.drawTriangleScreen(0, -5, 10, 6, 20, -1, color);
  game.drawTriangleScreen(0, -5, 10, -6, 20, -1, color);
  game.drawLineScreen(-5, 10, 5, 20, color);
  game.drawLineScreen(-5, 10, -1, 20, color);
  game.drawTextMap(10, 10, "far");
  // The game moves its screen at once: a dot that was off the screen is on it.
  game.setScreenPosition(0, 0);
  game.drawDotMap(10, 10, color);
  game.setScreenPosition(320, 640);
}

// Expected on an 853x480 screen buffer showing 641x361 map pixels at 320,640: a Screen shape is judged on the buffer, a Map shape on the
// map it shows.
void record_wide_drawing() {
  BWAPI::Game& game = *BWAPI::BroodwarPtr;
  const BWAPI::Color color = BWAPI::Colors::Red;
  game.drawDotScreen(700, 400, color);
  game.drawDotScreen(854, 5, color);
  game.drawDotMap(960, 1000, color);
  game.drawDotMap(962, 650, color);
  game.drawDotMap(330, 1002, color);
}

// Expected: the time counts from the game's last sent turn, so two calls apart differ by the time between them.
void record_latency() {
  BWAPI::Game& game = *BWAPI::BroodwarPtr;
  const int before = game.getRemainingLatencyTime();
  Sleep(40);
  record("latency time " + std::to_string(before) + " " + std::to_string(game.getRemainingLatencyTime()) + " of " +
         std::to_string(game.getLatencyTime()));
}

// Expected: a TournamentModule is asked at each call, and a call it refuses leaves no trace in the game's state; a
// network match refuses restartGame.
void record_actions() {
  BWAPI::Game& game = *BWAPI::BroodwarPtr;
  const bool latcom = game.isLatComEnabled();
  game.setLatCom(!latcom);
  const bool changed = game.isLatComEnabled() != latcom;
  record(std::string("latcom ") + (changed ? "changed" : "kept"));
  // The setting outlives the match in the server's GameData, and the next match's latency compensation reads it.
  if (changed) game.setLatCom(latcom);
  game.setLocalSpeed(5);
  game.pauseGame();
  game.resumeGame();
  game.printf("%s", std::string(600, 'y').c_str());
  game.restartGame();
  record("restart " + game.getLastError().getName());
  game.pingMinimap(1, 2);
  record("ping " + game.getLastError().getName());
  game.leaveGame();
  record("leave " + game.getLastError().getName());
  record("actions done");
}

std::string describe(BWAPI::Unit unit) {
  const BWAPI::Position position = unit->getPosition();
  const BWAPI::Player player = unit->getPlayer();
  return std::to_string(unit->getID()) + (unit->exists() ? " exists " : " gone ") + unit->getType().getName() + " hp " +
         std::to_string(unit->getHitPoints()) + (player == nullptr ? " noplayer " : player->isNeutral() ? " neutral " : " player ") +
         (position == BWAPI::Positions::Unknown ? "unknown" : std::to_string(position.x) + "," + std::to_string(position.y)) +
         " order " + unit->getOrder().getName() + (unit->getClientInfo() == nullptr ? " noinfo" : " info");
}

class TestModule : public BWAPI::AIModule {
 public:
  TestModule() { record("create " + std::string(BWAPI::BroodwarPtr != nullptr ? "game" : "nogame")); }
  ~TestModule() override { record("destroy"); }

  void onStart() override {
    record("start");
    record("map " + BWAPI::Broodwar->mapFileName());
    record("radius " + std::to_string(BWAPI::Broodwar->getUnitsInRadius(BWAPI::Position(10, 10), 500).size()));
    record("events " + std::to_string(BWAPI::Broodwar->getEvents().size()));
    BWAPI::Broodwar->registerEvent([](BWAPI::Game*) { record("registered event"); }, nullptr, 1);
    record_forces();
    record_drawing();
    record_latency();
    record_settings();
    record_screen();
  }

  void onEnd(bool winner) override { record(std::string("end ") + (winner ? "win" : "lose")); }

  // Expected: the text of every frame in the default size, a size set in a frame going with it. Not on frame 100, whose
  // callback time a TournamentModule reads.
  void onFrame() override {
    record("frame " + std::to_string(BWAPI::Broodwar->getFrameCount()));
    BWAPI::Broodwar->drawTextScreen(0, 0, "size");
    if (BWAPI::Broodwar->getFrameCount() == 150) record_wide_drawing();
    if (BWAPI::Broodwar->getFrameCount() > 100) BWAPI::Broodwar->setTextSize(BWAPI::Text::Size::Large);
    if (const BWAPI::Player self = BWAPI::Broodwar->self())
      for (const BWAPI::Unit unit : self->getUnits()) record(unit->getPlayer() == self ? "owner ok" : "owner wrong");
    if (destroyed_ != nullptr) record("destroyed read " + std::to_string(BWAPI::Broodwar->getFrameCount()) + " " + describe(destroyed_));
    if (!said_) {
      said_ = true;
      BWAPI::Broodwar->sendText("bot says hello");
      record_actions();
    }
  }

  void onSendText(std::string text) override { record("send_text " + text); }
  void onUnitCreate(BWAPI::Unit) override { record("unit_create"); }
  void onUnitDestroy(BWAPI::Unit unit) override {
    unit->setClientInfo(reinterpret_cast<void*>(1));
    record("destroyed " + describe(unit));
    destroyed_ = unit;
  }

 private:
  BWAPI::Unit destroyed_ = nullptr;
  bool said_ = false;
};

}  // namespace

BOOL WINAPI DllMain(HINSTANCE, DWORD reason, LPVOID reserved) {
  if (reason == DLL_PROCESS_DETACH && reserved == nullptr) record("module detach");
  return TRUE;
}

extern "C" __declspec(dllexport) void gameInit(BWAPI::Game* game) { BWAPI::BroodwarPtr = game; }

extern "C" __declspec(dllexport) BWAPI::AIModule* newAIModule() { return new TestModule(); }
