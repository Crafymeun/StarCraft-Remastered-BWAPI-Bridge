#include "referee.h"

#include "../loader/common/module_channel.h"
#include "../loader/common/module_check.h"

#include <cstring>

namespace BWRAPI::Bwapi44 {

bool LocalReferee::events() {
  match_.tournament_events();
  return true;
}

bool LocalReferee::judge() {
  match_.judge();
  return true;
}

bool LocalReferee::first_advertisement() {
  match_.first_advertisement();
  return true;
}

bool RemoteReferee::open(std::string& error) {
  return pipe_.open(Bwapi44Loader::referee_pipe_name(GetCurrentProcessId()), error);
}

bool RemoteReferee::accept() {
  if (pipe_.gone()) pipe_.disconnect();
  if (pipe_.connected()) return false;
  std::string ignored;
  return pipe_.accept(ignored) == AcceptResult::Connected;
}

Bwapi44Module::LoadResult RemoteReferee::load(BWAPI::GameData& data, const std::string& path) {
  Bwapi44Module::ModuleChannel& channel = Bwapi44Module::module_channel(data);
  Bwapi44Module::LoadResult result;
  result.status = Bwapi44Module::LoadStatus::LoadFailed;
  Bwapi44Module::store_text(channel.tournament_path, path);
  if (!call(Bwapi44Module::kRefereeLoad)) return result;
  result.status = static_cast<Bwapi44Module::LoadStatus>(channel.load_status);
  result.error = channel.load_error;
  result.missing.assign(channel.load_missing, strnlen(channel.load_missing, sizeof(channel.load_missing)));
  return result;
}

bool RemoteReferee::call(std::int32_t code) {
  std::string error;
  int answer = 0;
  if (pipe_.send(code, INFINITE, error) != ClientSendResult::Ready ||
      pipe_.receive(INFINITE, answer, error) != ClientReceiveResult::Update) {
    pipe_.disconnect();
    return false;
  }
  return true;
}

}  // namespace BWRAPI::Bwapi44
