#include "common.h"

#include <bwrapi.h>

#include <cctype>
#include <cstdio>
#include <sstream>
#include <stdexcept>

namespace BWRAPI::Bwapi44 {

namespace {

std::string json_escape(const std::string& value) {
  std::string escaped;
  escaped.reserve(value.size() + 8);
  for (unsigned char c : value) {
    switch (c) {
      case '"': escaped += "\\\""; break;
      case '\\': escaped += "\\\\"; break;
      case '\b': escaped += "\\b"; break;
      case '\f': escaped += "\\f"; break;
      case '\n': escaped += "\\n"; break;
      case '\r': escaped += "\\r"; break;
      case '\t': escaped += "\\t"; break;
      default:
        if (c < 0x20) {
          char buffer[7]{};
          std::snprintf(buffer, sizeof(buffer), "\\u%04x", c);
          escaped += buffer;
        } else {
          escaped.push_back(static_cast<char>(c));
        }
        break;
    }
  }
  return escaped;
}

std::optional<std::uint64_t> process_start_ticks(HANDLE process) {
  if (process == nullptr) return std::nullopt;
  FILETIME creation{}, exit_time{}, kernel{}, user{};
  if (!GetProcessTimes(process, &creation, &exit_time, &kernel, &user)) {
    return std::nullopt;
  }
  return (static_cast<std::uint64_t>(creation.dwHighDateTime) << 32) |
         static_cast<std::uint64_t>(creation.dwLowDateTime);
}

}  // namespace

std::string win_error(const char* operation) {
  const DWORD error = GetLastError();
  std::ostringstream stream;
  stream << operation << " failed (" << error << ")";
  return stream.str();
}

std::string tournament_advertisement() {
  return "BWAPI " BWAPI_VER "." + std::to_string(SVN_REV) + " Tournament Mode Engaged!";
}

std::string config_string(const char* section, const char* key) {
  const HMODULE bwrapi = GetModuleHandleW(L"bwrapi.dll");
  const auto read = reinterpret_cast<decltype(&bwr_config_string)>(
      bwrapi == nullptr ? nullptr : GetProcAddress(bwrapi, "bwr_config_string"));
  if (read == nullptr) return {};
  std::string value(1024, '\0');
  std::uint32_t length = 0;
  while (read(section, key, value.data(), static_cast<std::uint32_t>(value.size()), &length) == BWR_OK &&
         length >= value.size())
    value.resize(length + 1);
  value.resize(length);
  return value;
}

std::optional<int> config_int(const char* section, const char* key, int unset) {
  const HMODULE bwrapi = GetModuleHandleW(L"bwrapi.dll");
  const auto read = reinterpret_cast<decltype(&bwr_config_int)>(
      bwrapi == nullptr ? nullptr : GetProcAddress(bwrapi, "bwr_config_int"));
  int value = unset;
  if (read == nullptr || read(section, key, unset, &value) != BWR_OK || value == unset) return std::nullopt;
  return value;
}

std::filesystem::path game_folder() {
  const std::wstring module =
      Bwapi44Text::windows_string([](wchar_t* buffer, DWORD size) { return GetModuleFileNameW(nullptr, buffer, size); });
  return module.empty() ? std::filesystem::path() : std::filesystem::path(module).parent_path();
}

int instance_number() {
  const HMODULE bwrapi = GetModuleHandleW(L"bwrapi.dll");
  const auto read = reinterpret_cast<decltype(&bwr_instance_number)>(
      bwrapi == nullptr ? nullptr : GetProcAddress(bwrapi, "bwr_instance_number"));
  std::uint32_t value = 1;
  if (read != nullptr) read(&value);
  return static_cast<int>(value);
}

StatusWriter::StatusWriter(const std::filesystem::path& path) {
  if (path.empty()) return;
  stream_.open(path, std::ios::out | std::ios::app);
  if (!stream_) return;
  pid_ = GetCurrentProcessId();
  start_ = process_start_ticks(GetCurrentProcess());
}

StatusWriter::~StatusWriter() = default;

void StatusWriter::write(const char* phase, bool connected, const std::string& reason,
                         std::uint32_t frame, DWORD target_pid) {
  if (!stream_) return;
  stream_ << "{\"phase\":\"" << json_escape(phase)
          << "\",\"pid\":" << pid_
          << ",\"process_start_time\":" << start_.value_or(0)
          << ",\"connected\":" << (connected ? "true" : "false")
          << ",\"target_pid\":" << target_pid
          << ",\"frame\":" << frame
          << ",\"reason\":\"" << json_escape(reason) << "\"}\n";
  stream_.flush();
}

}  // namespace BWRAPI::Bwapi44
