#include <BWAPI.h>
#include <windows.h>

#include <fstream>
#include <string>

namespace {

void record(const std::string& line) {
  char path[MAX_PATH]{};
  if (GetEnvironmentVariableA("BWAPI_TEST_MODULE_LOG", path, MAX_PATH) == 0) return;
  std::ofstream out(path, std::ios::app);
  out << GetCurrentThreadId() << ' ' << line << '\n';
}

std::string asked(BWAPI::Tournament::ActionID action, void* parameter) {
  namespace T = BWAPI::Tournament;
  switch (action) {
    case T::EnableFlag: return "EnableFlag " + std::to_string(*static_cast<int*>(parameter));
    case T::SetLocalSpeed: return "SetLocalSpeed " + std::to_string(*static_cast<int*>(parameter));
    case T::SetFrameSkip: return "SetFrameSkip " + std::to_string(*static_cast<int*>(parameter));
    case T::SetTextSize: return "SetTextSize " + std::to_string(*static_cast<int*>(parameter));
    case T::SetGUI: return std::string("SetGUI ") + (*static_cast<bool*>(parameter) ? "on" : "off");
    case T::SetLatCom: return std::string("SetLatCom ") + (*static_cast<bool*>(parameter) ? "on" : "off");
    case T::Printf: return std::string("Printf ") + static_cast<const char*>(parameter);
    case T::SendText: return std::string("SendText ") + static_cast<const char*>(parameter);
    case T::SetMap: return std::string("SetMap ") + static_cast<const char*>(parameter);
    case T::LeaveGame: return "LeaveGame";
    case T::PauseGame: return "PauseGame";
    case T::ResumeGame: return "ResumeGame";
    default: return "other " + std::to_string(static_cast<int>(action));
  }
}

class TestTournamentModule : public BWAPI::TournamentModule {
 public:
  ~TestTournamentModule() override { record("tournament module deleted"); }
  bool onAction(BWAPI::Tournament::ActionID action, void* parameter = nullptr) override {
    record("action " + asked(action, parameter) + " last " + std::to_string(BWAPI::Broodwar->getLastEventTime()));
    if (action == BWAPI::Tournament::SendText) {
      record("tournament refuses SendText");
      return false;
    }
    if (action == BWAPI::Tournament::SetLatCom) {
      record("tournament refuses SetLatCom");
      return false;
    }
    return true;
  }
  void onFirstAdvertisement() override { record("first advertisement"); }
};

class TestTournamentAI : public BWAPI::AIModule {
 public:
  ~TestTournamentAI() override { record("tournament ai deleted"); }
  void onStart() override {
    record("tournament start");
    BWAPI::Broodwar->sendText("tournament says hello");
  }
  void onFrame() override {
    record("tournament frame " + std::to_string(BWAPI::Broodwar->getFrameCount()) + " last " +
           std::to_string(BWAPI::Broodwar->getLastEventTime()));
    if (trained_ || BWAPI::Broodwar->self() == nullptr) return;
    for (const BWAPI::Unit unit : BWAPI::Broodwar->self()->getUnits()) {
      if (!unit->getType().canProduce()) continue;
      const std::size_t before = unit->getTrainingQueue().size();
      trained_ = true;
      if (!unit->train(BWAPI::UnitTypes::Terran_Marine)) {
        record(std::string("tournament cannot train ") + BWAPI::Broodwar->getLastError().getName());
        return;
      }
      record("tournament trained, queue " + std::to_string(before) + " to " +
             std::to_string(unit->getTrainingQueue().size()));
      return;
    }
  }

 private:
  bool trained_ = false;
};

}  // namespace

BOOL WINAPI DllMain(HINSTANCE, DWORD reason, LPVOID reserved) {
  if (reason == DLL_PROCESS_DETACH && reserved == nullptr) record("tournament detach");
  return TRUE;
}

extern "C" __declspec(dllexport) void gameInit(BWAPI::Game* game) {
  BWAPI::BroodwarPtr = game;
  record("tournament gameInit");
}

extern "C" __declspec(dllexport) BWAPI::AIModule* newTournamentAI() { return new TestTournamentAI(); }

extern "C" __declspec(dllexport) BWAPI::TournamentModule* newTournamentModule() { return new TestTournamentModule(); }
