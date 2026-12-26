#pragma once

#include "bwapi_object_names.h"
#include "text.h"

#include <windows.h>

#include <algorithm>
#include <cctype>
#include <cstddef>
#include <cstdio>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <iterator>
#include <iostream>
#include <set>
#include <string>
#include <vector>

namespace Bwapi44Loader {

// Paths and messages are UTF-8 here whatever the system code page; the Windows calls take UTF-16.
using BWRAPI::Bwapi44Text::utf8_from_wide;
using BWRAPI::Bwapi44Text::wide_from_utf8;
using BWRAPI::Bwapi44Text::windows_string;

enum ExitCode : int {
  kExitUsage = 2,
  kExitModuleNotFound = 11,
  kExitModuleNotX86Dll = 12,
  kExitModuleExportsMissing = 13,
  kExitModuleDependencyMissing = 14,
  kExitModuleLoadFailed = 15,
  kExitServerNotFound = 16,
  kExitServerIncompatible = 17,
};

struct Problem {
  int code = 0;
  std::string message;
  explicit operator bool() const { return code != 0; }
};

[[noreturn]] inline void fail(const Problem& problem) {
  std::cerr << "bwrapi-loader error " << problem.code << ": " << problem.message << std::endl;
  ExitProcess(static_cast<UINT>(problem.code));
}

inline std::string full_path(const std::string& path) {
  const std::wstring wide = wide_from_utf8(path);
  const std::wstring full =
      windows_string([&](wchar_t* buffer, DWORD size) { return GetFullPathNameW(wide.c_str(), size, buffer, nullptr); });
  return full.empty() ? path : utf8_from_wide(full);
}

inline std::string folder_of(const std::string& path) {
  const size_t slash = path.find_last_of("\\/");
  return slash == std::string::npos ? std::string() : path.substr(0, slash);
}

inline std::string lower(std::string text) {
  std::transform(text.begin(), text.end(), text.begin(),
                 [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
  return text;
}

inline std::string windows_message(DWORD error) {
  wchar_t* buffer = nullptr;
  const DWORD length =
      FormatMessageW(FORMAT_MESSAGE_ALLOCATE_BUFFER | FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS, nullptr, error,
                     0, reinterpret_cast<wchar_t*>(&buffer), 0, nullptr);
  std::string text = length > 0 ? utf8_from_wide(std::wstring(buffer, length)) : std::string();
  LocalFree(buffer);
  while (!text.empty() && (text.back() == '\r' || text.back() == '\n' || text.back() == ' ')) text.pop_back();
  return text.empty() ? "error " + std::to_string(error) : text + " (error " + std::to_string(error) + ")";
}

inline std::string working_folder() {
  return utf8_from_wide(windows_string([](wchar_t* buffer, DWORD size) { return GetCurrentDirectoryW(size, buffer); }));
}

inline std::string module_file(HMODULE module) {
  return utf8_from_wide(
      windows_string([&](wchar_t* buffer, DWORD size) { return GetModuleFileNameW(module, buffer, size); }));
}

inline std::string program_folder() { return folder_of(module_file(nullptr)); }

inline std::string system_folder() {
  return utf8_from_wide(windows_string([](wchar_t* buffer, DWORD size) { return GetSystemDirectoryW(buffer, size); }));
}

inline std::string windows_folder() {
  return utf8_from_wide(windows_string([](wchar_t* buffer, DWORD size) { return GetWindowsDirectoryW(buffer, size); }));
}

inline bool is_rooted(const std::string& path) {
  return path.size() >= 2 && (path[1] == ':' || path[0] == '\\' || path[0] == '/');
}

// The file LoadLibrary takes for `path`: a relative one, ".dll" added when its name has no extension, from the program's
// folder, the system folders, the working folder and PATH in turn. When none holds it, the path from the working folder.
inline std::string located_module(const std::string& path) {
  if (is_rooted(path)) return full_path(path);
  std::string name = path;
  if (name.find('.', name.find_last_of("\\/") + 1) == std::string::npos) name += ".dll";
  std::vector<std::string> folders = {program_folder(), system_folder(), windows_folder() + "\\System", windows_folder(),
                                      working_folder()};
  const std::string search =
      utf8_from_wide(windows_string([](wchar_t* buffer, DWORD size) { return GetEnvironmentVariableW(L"PATH", buffer, size); }));
  for (std::size_t start = 0; start <= search.size();) {
    const std::size_t end = (std::min)(search.find(';', start), search.size());
    if (end > start) folders.push_back(search.substr(start, end - start));
    start = end + 1;
  }
  for (const std::string& folder : folders) {
    const std::string candidate = full_path(folder + "\\" + name);
    const DWORD attributes = GetFileAttributesW(wide_from_utf8(candidate).c_str());
    if (attributes != INVALID_FILE_ATTRIBUTES && !(attributes & FILE_ATTRIBUTE_DIRECTORY)) return candidate;
  }
  return full_path(name);
}

// As the official LoadLibrary first, and only when a DLL it needs is not found there, once more from the module's folder on.
inline HMODULE load_module(const std::string& path, DWORD& error) {
  HMODULE handle = LoadLibraryW(wide_from_utf8(path).c_str());
  if (handle == nullptr && GetLastError() == ERROR_MOD_NOT_FOUND)
    handle = LoadLibraryExW(wide_from_utf8(located_module(path)).c_str(), nullptr, LOAD_WITH_ALTERED_SEARCH_PATH);
  error = handle == nullptr ? GetLastError() : 0;
  return handle;
}

// The event the server signals when it sends the advertisement of a match; the tournament loader opens the same name.
inline std::string advertisement_event_name(DWORD game_pid) {
  return BWRAPI_ADVERTISEMENT_EVENT_NAME_PREFIX + std::to_string(game_pid);
}

// The pipe of the game's server that the tournament loader's referee connects to.
inline std::string referee_pipe_name(DWORD game_pid) {
  return BWRAPI_REFEREE_PIPE_NAME_PREFIX + std::to_string(game_pid);
}

namespace detail {

class MappedFile {
 public:
  explicit MappedFile(const std::string& path) {
    file_ = CreateFileW(wide_from_utf8(path).c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr,
                        OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file_ == INVALID_HANDLE_VALUE) {
      error_ = GetLastError();
      return;
    }
    LARGE_INTEGER length = {};
    if (!GetFileSizeEx(file_, &length) || length.QuadPart <= 0) return;
    mapping_ = CreateFileMappingA(file_, nullptr, PAGE_READONLY, 0, 0, nullptr);
    if (mapping_ == nullptr) {
      error_ = GetLastError();
      return;
    }
    view_ = static_cast<const BYTE*>(MapViewOfFile(mapping_, FILE_MAP_READ, 0, 0, 0));
    if (view_ == nullptr) error_ = GetLastError();
    size_ = static_cast<size_t>(length.QuadPart);
  }
  ~MappedFile() {
    if (view_ != nullptr) UnmapViewOfFile(view_);
    if (mapping_ != nullptr) CloseHandle(mapping_);
    if (file_ != INVALID_HANDLE_VALUE) CloseHandle(file_);
  }
  MappedFile(const MappedFile&) = delete;
  MappedFile& operator=(const MappedFile&) = delete;

  bool opened() const { return file_ != INVALID_HANDLE_VALUE; }
  DWORD error() const { return error_; }
  const BYTE* data() const { return view_; }
  size_t size() const { return view_ == nullptr ? 0 : size_; }

 private:
  HANDLE file_ = INVALID_HANDLE_VALUE;
  HANDLE mapping_ = nullptr;
  const BYTE* view_ = nullptr;
  size_t size_ = 0;
  DWORD error_ = 0;
};

struct Image {
  const BYTE* data = nullptr;
  size_t size = 0;
  const IMAGE_NT_HEADERS32* nt = nullptr;
  WORD machine = 0;
  bool dll = false;
  bool pe32 = false;

  bool in_file(size_t offset, size_t length) const { return offset <= size && length <= size - offset; }

  const IMAGE_SECTION_HEADER* sections() const {
    return reinterpret_cast<const IMAGE_SECTION_HEADER*>(reinterpret_cast<const BYTE*>(&nt->OptionalHeader) +
                                                          nt->FileHeader.SizeOfOptionalHeader);
  }

  // The file offset of `rva` and how many bytes of its section follow it; SIZE_MAX when no section holds it.
  size_t offset_at_rva(DWORD rva, size_t& in_section) const {
    const IMAGE_SECTION_HEADER* table = sections();
    for (WORD index = 0; index < nt->FileHeader.NumberOfSections; ++index) {
      const IMAGE_SECTION_HEADER& section = table[index];
      const DWORD extent = (std::max)(section.Misc.VirtualSize, section.SizeOfRawData);
      if (rva >= section.VirtualAddress && rva - section.VirtualAddress < extent) {
        in_section = extent - (rva - section.VirtualAddress);
        return static_cast<size_t>(section.PointerToRawData) + (rva - section.VirtualAddress);
      }
    }
    return SIZE_MAX;
  }

  const BYTE* at_rva(DWORD rva, size_t length) const {
    size_t in_section = 0;
    const size_t offset = offset_at_rva(rva, in_section);
    return offset != SIZE_MAX && in_file(offset, length) ? data + offset : nullptr;
  }

  bool text_at_rva(DWORD rva, std::string& text) const {
    text.clear();
    size_t in_section = 0;
    const size_t offset = offset_at_rva(rva, in_section);
    if (offset == SIZE_MAX || offset >= size) return false;
    const BYTE* start = data + offset;
    const void* end = std::memchr(start, 0, (std::min)({in_section, size - offset, static_cast<size_t>(512)}));
    if (end == nullptr) return false;
    text.assign(reinterpret_cast<const char*>(start), static_cast<const BYTE*>(end) - start);
    return true;
  }
};

inline bool read_image(const MappedFile& file, Image& image) {
  image.data = file.data();
  image.size = file.size();
  if (!image.in_file(0, sizeof(IMAGE_DOS_HEADER))) return false;
  const auto* dos = reinterpret_cast<const IMAGE_DOS_HEADER*>(image.data);
  if (dos->e_magic != IMAGE_DOS_SIGNATURE || dos->e_lfanew <= 0) return false;
  const size_t offset = static_cast<size_t>(dos->e_lfanew);
  if (!image.in_file(offset, sizeof(DWORD) + sizeof(IMAGE_FILE_HEADER))) return false;
  const auto* nt = reinterpret_cast<const IMAGE_NT_HEADERS32*>(image.data + offset);
  if (nt->Signature != IMAGE_NT_SIGNATURE) return false;
  const size_t table = offset + offsetof(IMAGE_NT_HEADERS32, OptionalHeader) + nt->FileHeader.SizeOfOptionalHeader;
  if (!image.in_file(table, static_cast<size_t>(nt->FileHeader.NumberOfSections) * sizeof(IMAGE_SECTION_HEADER))) {
    return false;
  }
  image.nt = nt;
  image.machine = nt->FileHeader.Machine;
  image.dll = (nt->FileHeader.Characteristics & IMAGE_FILE_DLL) != 0;
  image.pe32 = image.machine == IMAGE_FILE_MACHINE_I386 && image.in_file(offset, sizeof(IMAGE_NT_HEADERS32)) &&
               nt->OptionalHeader.Magic == IMAGE_NT_OPTIONAL_HDR32_MAGIC;
  return true;
}

inline std::vector<std::string> exports_of(const Image& image) {
  std::vector<std::string> names;
  const IMAGE_DATA_DIRECTORY& directory = image.nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
  if (directory.VirtualAddress == 0) return names;
  const BYTE* base = image.at_rva(directory.VirtualAddress, sizeof(IMAGE_EXPORT_DIRECTORY));
  if (base == nullptr) return names;
  const auto* exports = reinterpret_cast<const IMAGE_EXPORT_DIRECTORY*>(base);
  const DWORD count = (std::min)(exports->NumberOfNames, static_cast<DWORD>(65536));
  const BYTE* table = image.at_rva(exports->AddressOfNames, static_cast<size_t>(count) * sizeof(DWORD));
  if (table == nullptr) return names;
  for (DWORD index = 0; index < count; ++index) {
    std::string name;
    if (image.text_at_rva(reinterpret_cast<const DWORD*>(table)[index], name)) names.push_back(name);
  }
  return names;
}

inline std::vector<std::string> imports_of(const Image& image) {
  std::vector<std::string> names;
  const IMAGE_DATA_DIRECTORY& directory = image.nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT];
  if (directory.VirtualAddress == 0) return names;
  for (DWORD index = 0; index < 4096; ++index) {
    const BYTE* entry = image.at_rva(directory.VirtualAddress + index * sizeof(IMAGE_IMPORT_DESCRIPTOR),
                                     sizeof(IMAGE_IMPORT_DESCRIPTOR));
    if (entry == nullptr) break;
    const auto* descriptor = reinterpret_cast<const IMAGE_IMPORT_DESCRIPTOR*>(entry);
    if (descriptor->Name == 0) break;
    std::string name;
    if (image.text_at_rva(descriptor->Name, name) && !name.empty()) names.push_back(name);
  }
  return names;
}

inline bool is_under_windows_folder(const std::string& path) {
  const std::string windows = windows_folder();
  if (windows.empty()) return false;
  const std::string prefix = lower(windows) + "\\";
  return lower(path).compare(0, prefix.size(), prefix) == 0;
}

// `wrong_width`: found but not a DLL this 32-bit process can load.
inline std::string find_dependency(const std::string& name, const std::string& module_folder, bool& wrong_width) {
  wrong_width = false;
  if (!module_folder.empty()) {
    const std::string beside = module_folder + "\\" + name;
    if (GetFileAttributesW(wide_from_utf8(beside).c_str()) != INVALID_FILE_ATTRIBUTES) return beside;
  }
  HMODULE module = LoadLibraryExW(wide_from_utf8(name).c_str(), nullptr, DONT_RESOLVE_DLL_REFERENCES);
  if (module == nullptr) {
    wrong_width = GetLastError() == ERROR_BAD_EXE_FORMAT;
    return std::string();
  }
  const std::string file = module_file(module);
  FreeLibrary(module);
  return file.empty() ? name : file;
}

struct Dependencies {
  std::vector<std::string> missing;
  std::vector<std::string> wrong_width;
};

inline bool collect_missing(const std::string& path, std::set<std::string>& seen, Dependencies& found, int depth) {
  MappedFile file(path);
  Image image;
  if (!file.opened() || !read_image(file, image)) return true;
  if (!image.pe32) return false;
  const std::string folder = folder_of(path);
  for (const std::string& name : imports_of(image)) {
    const std::string key = lower(name);
    if (key.compare(0, 7, "api-ms-") == 0 || key.compare(0, 7, "ext-ms-") == 0) continue;
    if (!seen.insert(key).second) continue;
    bool wrong_width = false;
    const std::string where = find_dependency(name, folder, wrong_width);
    if (wrong_width) {
      found.wrong_width.push_back(name);
    } else if (where.empty()) {
      found.missing.push_back(name);
    } else if (depth < 8 && !is_under_windows_folder(where) &&
               !collect_missing(where, seen, found, depth + 1)) {
      found.wrong_width.push_back(name);
    }
  }
  return true;
}

inline std::string join_and(const std::vector<std::string>& items) {
  std::string text;
  for (size_t index = 0; index < items.size(); ++index) {
    text += (index == 0 ? "" : index + 1 == items.size() ? " and " : ", ") + items[index];
  }
  return text;
}

inline std::string visual_cpp_year(const std::string& key) {
  struct Known {
    const char* stem;
    const char* label;
  };
  static const Known kKnown[] = {
      {"vcruntime140", "2015-2022"}, {"msvcp140", "2015-2022"}, {"concrt140", "2015-2022"},
      {"vcomp140", "2015-2022"},     {"vccorlib140", "2015-2022"}, {"mfc140", "2015-2022"},
      {"ucrtbase", "2015-2022"},     {"msvcr120", "2013"}, {"msvcp120", "2013"},
      {"mfc120", "2013"},            {"vcomp120", "2013"}, {"msvcr110", "2012"},
      {"msvcp110", "2012"},          {"mfc110", "2012"},   {"vcomp110", "2012"},
      {"msvcr100", "2010"},          {"msvcp100", "2010"}, {"mfc100", "2010"},
      {"vcomp100", "2010"},          {"msvcr90", "2008"},  {"msvcp90", "2008"},
      {"mfc90", "2008"},             {"msvcr80", "2005"},  {"msvcp80", "2005"},
  };
  for (const Known& known : kKnown) {
    if (key.compare(0, std::char_traits<char>::length(known.stem), known.stem) == 0) return known.label;
  }
  return std::string();
}

inline bool is_debug_runtime(const std::string& key) {
  const size_t dot = key.rfind(".dll");
  return dot != std::string::npos && dot > 0 && key[dot - 1] == 'd' && !visual_cpp_year(key).empty();
}

inline std::string dependency_message(const std::string& what, const std::string& path,
                                      const std::vector<std::string>& missing) {
  std::string text = "the " + what + " " + path + " needs " + join_and(missing) + ", which Windows cannot find.";
  bool runtime_hint = false;
  bool debug_hint = false;
  std::set<std::string> years;
  for (const std::string& name : missing) {
    const std::string key = lower(name);
    const std::string year = visual_cpp_year(key);
    if (year.empty()) continue;
    if (is_debug_runtime(key)) {
      debug_hint = true;
    } else {
      years.insert(year);
    }
  }
  for (const std::string& year : years) {
    runtime_hint = true;
    text += "\n  Install the Microsoft Visual C++ " + year + " Redistributable (x86), the 32-bit one even on 64-bit Windows";
    text += year == "2015-2022" ? ": https://aka.ms/vs/17/release/vc_redist.x86.exe" : " (search for its name at microsoft.com).";
  }
  if (debug_hint) {
    text += "\n  A name ending in d is the Debug runtime that only Visual Studio installs: build the bot in the Release configuration.";
  }
  if (!runtime_hint && !debug_hint) {
    text += "\n  Put the DLL in the folder of the " + what + ", in " + program_folder() + ", in the working folder (" +
            working_folder() + ") or in a folder of PATH.";
  }
  return text;
}

inline Problem dependency_problem(const std::string& what, const std::string& path, const Dependencies& found) {
  std::string text;
  if (!found.missing.empty()) text = dependency_message(what, path, found.missing);
  if (!found.wrong_width.empty()) {
    if (!text.empty()) text += "\n  ";
    text += "the " + what + " " + path + " needs " + join_and(found.wrong_width) +
            ", whose bitness differs from the game's: the game and this loader are 32-bit and that DLL is not."
            "\n  A program must be built for the same bitness as the game: build it for the Win32 (x86) platform.";
  }
  if (text.empty()) return {};
  return {found.missing.empty() ? kExitModuleNotX86Dll : kExitModuleDependencyMissing, text};
}

inline std::string join(const std::vector<std::string>& items, size_t limit) {
  std::string text;
  for (size_t index = 0; index < items.size() && index < limit; ++index) text += (index == 0 ? "" : ", ") + items[index];
  if (items.size() > limit) text += ", ... (" + std::to_string(items.size()) + " in all)";
  return text;
}

}  // namespace detail

inline Problem check_module(const std::string& what, const std::string& path, const std::vector<std::string>& required) {
  const std::string full = located_module(path);
  const DWORD attributes = GetFileAttributesW(wide_from_utf8(full).c_str());
  if (attributes == INVALID_FILE_ATTRIBUTES) {
    const DWORD error = GetLastError();
    if (error == ERROR_FILE_NOT_FOUND || error == ERROR_PATH_NOT_FOUND || error == ERROR_INVALID_NAME) {
      return {kExitModuleNotFound,
              "the " + what + " was not found: " + full +
                  (is_rooted(path) ? std::string()
                                   : "\n  A relative path is looked up as LoadLibrary does: in " + program_folder() +
                                         ", the system folders, the working folder (" + working_folder() + ") and PATH.")};
    }
    return {kExitModuleLoadFailed, "cannot read the " + what + " " + full + ": " + windows_message(error)};
  }
  if (attributes & FILE_ATTRIBUTE_DIRECTORY) {
    return {kExitModuleNotFound, "the " + what + " path is a folder, not a DLL file: " + full};
  }
  detail::MappedFile file(full);
  if (!file.opened()) {
    return {kExitModuleLoadFailed, "cannot read the " + what + " " + full + ": " + windows_message(file.error())};
  }
  detail::Image image;
  if (!detail::read_image(file, image)) {
    return {kExitModuleNotX86Dll, "the " + what + " " + full + " is not a Windows DLL (its PE header is missing or cut off)."};
  }
  if (image.machine == IMAGE_FILE_MACHINE_AMD64) {
    return {kExitModuleNotX86Dll,
            "the " + what + " " + full + " is a 64-bit (x64) DLL, but this loader is a 32-bit (x86) program and loads only "
            "32-bit DLLs, as BWAPI does inside the 32-bit game.\n  Build the bot for the Win32 (x86) platform."};
  }
  if (!image.pe32) {
    char machine[32] = {};
    std::snprintf(machine, sizeof(machine), "0x%04x", static_cast<unsigned>(image.machine));
    return {kExitModuleNotX86Dll, "the " + what + " " + full + " is not a 32-bit x86 DLL (machine type " + machine + ")."};
  }
  if (!image.dll) {
    return {kExitModuleNotX86Dll,
            "the " + what + " " + full + " is an EXE, not a DLL.\n  An AIModule is built as a DLL. A program that connects "
            "through BWAPIClient needs no loader: start it after the server is in the game."};
  }
  const std::vector<std::string> exported = detail::exports_of(image);
  std::vector<std::string> missing;
  for (const std::string& name : required) {
    if (std::find(exported.begin(), exported.end(), name) == exported.end()) missing.push_back(name);
  }
  if (!missing.empty()) {
    std::string text = "the " + what + " " + full + " does not export " + detail::join_and(missing) + ".";
    for (const std::string& name : missing) {
      for (const std::string& other : exported) {
        if (other != name && other.find(name) != std::string::npos) {
          text += "\n  It exports " + other + ", a decorated name; declare it extern \"C\" __declspec(dllexport) as the "
                  "ExampleAIModule does.";
          break;
        }
      }
    }
    if (std::find(exported.begin(), exported.end(), "newTournamentModule") != exported.end() &&
        std::find(missing.begin(), missing.end(), "newAIModule") != missing.end()) {
      text += "\n  It looks like a TournamentModule: pass it as the second module of the tournament loader.";
    } else if (exported.empty()) {
      text += "\n  It exports nothing. Is it a BWAPI AIModule? The ExampleAIModule exports gameInit and newAIModule.";
    } else {
      text += "\n  It exports: " + detail::join(exported, 8) + ".";
    }
    return {kExitModuleExportsMissing, text};
  }
  std::set<std::string> seen;
  detail::Dependencies dependencies;
  detail::collect_missing(full, seen, dependencies, 0);
  return detail::dependency_problem(what, full, dependencies);
}

inline Problem explain_load_failure(const std::string& what, const std::string& path, DWORD error) {
  const std::string full = located_module(path);
  if (error == ERROR_MOD_NOT_FOUND || error == ERROR_PROC_NOT_FOUND) {
    std::set<std::string> seen;
    detail::Dependencies dependencies;
    detail::collect_missing(full, seen, dependencies, 0);
    if (const Problem problem = detail::dependency_problem(what, full, dependencies)) return problem;
    if (error == ERROR_PROC_NOT_FOUND) {
      return {kExitModuleDependencyMissing,
              "the " + what + " " + full + " imports a function that a DLL it needs does not have: " + windows_message(error) +
                  "\n  Usually the Microsoft Visual C++ Redistributable (x86) is older than the one the bot was built with: "
                  "install the latest, https://aka.ms/vs/17/release/vc_redist.x86.exe"};
    }
  }
  if (error == ERROR_BAD_EXE_FORMAT) {
    return {kExitModuleNotX86Dll, "the " + what + " " + full + " is not a loadable " + (sizeof(void*) == 8 ? "64" : "32") + "-bit DLL: " + windows_message(error)};
  }
  if (error == ERROR_DLL_INIT_FAILED) {
    return {kExitModuleLoadFailed,
            "the " + what + " " + full + " was found, but its DllMain failed (returned FALSE or raised an error): " +
                windows_message(error)};
  }
  return {kExitModuleLoadFailed, "Windows could not load the " + what + " " + full + ": " + windows_message(error)};
}

}  // namespace Bwapi44Loader
