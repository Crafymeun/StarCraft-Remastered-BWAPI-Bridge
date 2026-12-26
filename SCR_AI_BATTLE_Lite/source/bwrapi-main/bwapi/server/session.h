#pragma once

#include "common.h"

#include <bwrapi.h>

#include <cstdint>
#include <string>
#include <utility>
#include <vector>

namespace BWRAPI::Bwapi44 {

class CommandSink {
 public:
  virtual ~CommandSink() = default;
  virtual BwrStatus submit(const BwrCommand* commands, std::uint32_t count, std::uint64_t* ids) = 0;
};

// Sources the host maps into GameData; ORDERS are not read.
constexpr std::uint64_t kHostSources =
    BWR_SOURCE_PLAYERS | BWR_SOURCE_SLOT_PLAYERS | BWR_SOURCE_UNITS | BWR_SOURCE_UPGRADES | BWR_SOURCE_TECHS |
    BWR_SOURCE_UNIT_COUNTS | BWR_SOURCE_UNIT_FINDER | BWR_SOURCE_BULLETS | BWR_SOURCE_VISION | BWR_SOURCE_VIEWPORT |
    BWR_SOURCE_SELECTION | BWR_SOURCE_RENDER | BWR_SOURCE_GAME | BWR_SOURCE_NET | BWR_SOURCE_FORCES |
    BWR_SOURCE_START_LOCATIONS | BWR_SOURCE_UNIT_AVAILABILITY | BWR_SOURCE_TERRAIN |
    BWR_SOURCE_WALKABILITY | BWR_SOURCE_REGIONS | BWR_SOURCE_REGION_NEIGHBORS;

struct AbiFunctions {
  decltype(&bwr_open_self) open_self = nullptr;
  decltype(&bwr_close) close = nullptr;
  decltype(&bwr_subscribe) subscribe = nullptr;
  decltype(&bwr_acquire) acquire = nullptr;
  decltype(&bwr_release) release = nullptr;
  decltype(&bwr_last_error) last_error = nullptr;
  decltype(&bwr_frame_callback_set) frame_callback_set = nullptr;
  decltype(&bwr_loop_callback_set) loop_callback_set = nullptr;
  decltype(&bwr_submit) submit = nullptr;
  decltype(&bwr_chat_capture) capture_chat = nullptr;
  decltype(&bwr_chat_next) next_chat = nullptr;
  decltype(&bwr_draw) draw = nullptr;
  decltype(&bwr_config_apply) apply_ini = nullptr;
};

class AbiFrame {
 public:
  AbiFrame() = default;
  AbiFrame(const AbiFunctions* api, const BwrFrame* frame) : api_(api), frame_(frame) {}
  ~AbiFrame() { reset(); }
  AbiFrame(const AbiFrame&) = delete;
  AbiFrame& operator=(const AbiFrame&) = delete;
  AbiFrame(AbiFrame&& other) noexcept { swap(other); }
  AbiFrame& operator=(AbiFrame&& other) noexcept {
    if (this != &other) {
      reset();
      swap(other);
    }
    return *this;
  }

  const BwrFrame& operator*() const { return *frame_; }
  bool empty() const { return frame_ == nullptr; }
  void reset() {
    if (frame_ != nullptr) api_->release(frame_);
    frame_ = nullptr;
  }

 private:
  void swap(AbiFrame& other) noexcept {
    std::swap(api_, other.api_);
    std::swap(frame_, other.frame_);
  }
  const AbiFunctions* api_ = nullptr;
  const BwrFrame* frame_ = nullptr;
};

class AbiSession : public CommandSink {
 public:
  explicit AbiSession(const AbiFunctions& api) : api_(&api) {}
  ~AbiSession() override { close(); }
  AbiSession(const AbiSession&) = delete;
  AbiSession& operator=(const AbiSession&) = delete;

  bool open_self(std::uint64_t sources, std::string& error) {
    close();
    if (api_->open_self(&session_) != BWR_OK) {
      const char* message = api_->last_error(nullptr);
      error = std::string("bwr_open_self failed: ") + (message != nullptr ? message : "");
      session_ = nullptr;
      return false;
    }
    if (api_->subscribe(session_, sources) != BWR_OK) {
      const char* message = api_->last_error(nullptr);
      error = std::string("bwr_subscribe failed: ") + (message != nullptr ? message : "");
      close();
      return false;
    }
    return true;
  }
  BwrStatus subscribe(std::uint64_t sources) { return api_->subscribe(session_, sources); }
  void close() {
    if (session_ != nullptr) api_->close(session_);
    session_ = nullptr;
  }

  BwrStatus acquire(AbiFrame& frame) {
    const BwrFrame* raw = nullptr;
    const BwrStatus status = api_->acquire(session_, &raw);
    frame = status == BWR_OK ? AbiFrame(api_, raw) : AbiFrame();
    return status;
  }
  BwrStatus frame_callback_set(void (*callback)(void*), void* user) {
    return api_->frame_callback_set(session_, callback, user);
  }
  BwrStatus loop_callback_set(void (*callback)(void*), void* user) {
    return api_->loop_callback_set(session_, callback, user);
  }
  BwrStatus capture_chat(bool enable) { return api_->capture_chat(session_, enable ? 1 : 0); }
  // A line longer than the buffer stays the next line, so the buffer grows to its length and the call is made again.
  BwrStatus next_chat(BwrChat& line, std::string& text) {
    std::uint32_t length = 0;
    for (;;) {
      line.size = sizeof(BwrChat);
      const BwrStatus status = api_->next_chat(session_, &line, chat_text_.data(), static_cast<std::uint32_t>(chat_text_.size()), &length);
      if (status != BWR_OK || length < chat_text_.size()) {
        text.assign(chat_text_.data(), status == BWR_OK && line.kind != 0 ? length : 0);
        return status;
      }
      chat_text_.resize(length + 1);
    }
  }
  BwrStatus draw(const BwrDrawList* list) { return api_->draw(session_, list); }
  // The game thread applies the configuration at its next pass; the request's id is not needed after that.
  BwrStatus apply_config() {
    std::uint64_t id = 0;
    return api_->apply_ini(session_, &id);
  }
  std::string last_error() const {
    const char* message = api_->last_error(session_);
    return message != nullptr ? message : "";
  }

  CommandSink* sink() { return this; }
  BwrStatus submit(const BwrCommand* commands, std::uint32_t count, std::uint64_t* ids) override {
    return api_->submit(session_, commands, count, sizeof(BwrCommand), ids);
  }

 private:
  const AbiFunctions* api_;
  std::vector<char> chat_text_ = std::vector<char>(256);
  BwrSession* session_ = nullptr;
};

}
