#pragma once

#include "transport.h"
#include "../loader/common/module_channel.h"
#include "../loader/common/module_host.h"

#include <string>

namespace BWRAPI::Bwapi44 {

// False: the referee is gone.
class Referee {
 public:
  virtual ~Referee() = default;
  virtual bool events() = 0;
  virtual bool judge() = 0;
  virtual bool first_advertisement() = 0;
  virtual void close() = 0;
};

class LocalReferee final : public Referee {
 public:
  explicit LocalReferee(Bwapi44Module::ModuleMatch& match) : match_(match) {}
  bool events() override;
  bool judge() override;
  bool first_advertisement() override;
  void close() override { match_.close(); }

 private:
  Bwapi44Module::ModuleMatch& match_;
};

class RemoteReferee final : public Referee {
 public:
  bool open(std::string& error);
  bool accept();
  bool connected() const { return pipe_.connected(); }
  Bwapi44Module::LoadResult load(BWAPI::GameData& data, const std::string& path);
  bool events() override { return call(Bwapi44Module::kRefereeEvents); }
  bool judge() override { return call(Bwapi44Module::kRefereeJudge); }
  bool first_advertisement() override { return call(Bwapi44Module::kRefereeAdvertise); }
  void close() override { call(Bwapi44Module::kRefereeRelease); }

 private:
  bool call(std::int32_t code);

  MessagePipe pipe_;
};

}  // namespace BWRAPI::Bwapi44
