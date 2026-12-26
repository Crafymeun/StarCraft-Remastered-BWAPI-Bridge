// The loaders tell a bot developer why a module cannot run by an exit code and a message: check_module and explain_load_failure
// give them for a module file, parse_options for the command line.

#include "bwapi44_check.h"
#include "../loader/common/loader_options.h"

#include <algorithm>
#include <chrono>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <string>
#include <vector>

using namespace Bwapi44Loader;
namespace fs = std::filesystem;

namespace {

// A PE file which exports and imports the names given; the machine and the DLL flag as asked. The names are in the last of
// `sections` sections; the others hold no file bytes.
struct Pe {
  WORD machine = IMAGE_FILE_MACHINE_I386;
  bool dll = true;
  std::vector<std::string> exports;
  std::vector<std::string> imports;
  WORD sections = 1;
};

std::vector<BYTE> build(const Pe& pe) {
  constexpr DWORD kSectionRva = 0x1000;
  constexpr DWORD kNtHeaders = 0x80;
  constexpr DWORD kTable = kNtHeaders + sizeof(IMAGE_NT_HEADERS32);
  const DWORD kSectionFile = (kTable + pe.sections * sizeof(IMAGE_SECTION_HEADER) + 0x1ff) & ~0x1ffu;
  std::vector<BYTE> section;
  const auto reserve = [&](std::size_t bytes) {
    const DWORD at = static_cast<DWORD>(section.size());
    section.resize(section.size() + bytes);
    return at;
  };
  const auto put_text = [&](const std::string& text) {
    const DWORD at = static_cast<DWORD>(section.size());
    section.insert(section.end(), text.begin(), text.end());
    section.push_back(0);
    return kSectionRva + at;
  };
  IMAGE_DATA_DIRECTORY exports{};
  IMAGE_DATA_DIRECTORY imports{};
  if (!pe.exports.empty()) {
    const DWORD directory = reserve(sizeof(IMAGE_EXPORT_DIRECTORY));
    const DWORD table = reserve(pe.exports.size() * sizeof(DWORD));
    for (std::size_t index = 0; index < pe.exports.size(); ++index) {
      const DWORD name = put_text(pe.exports[index]);
      std::memcpy(&section[table + index * sizeof(DWORD)], &name, sizeof(name));
    }
    IMAGE_EXPORT_DIRECTORY header{};
    header.NumberOfNames = static_cast<DWORD>(pe.exports.size());
    header.AddressOfNames = kSectionRva + table;
    std::memcpy(&section[directory], &header, sizeof(header));
    exports = {kSectionRva + directory, sizeof(header)};
  }
  if (!pe.imports.empty()) {
    const DWORD descriptors = reserve((pe.imports.size() + 1) * sizeof(IMAGE_IMPORT_DESCRIPTOR));
    for (std::size_t index = 0; index < pe.imports.size(); ++index) {
      IMAGE_IMPORT_DESCRIPTOR descriptor{};
      descriptor.Name = put_text(pe.imports[index]);
      std::memcpy(&section[descriptors + index * sizeof(descriptor)], &descriptor, sizeof(descriptor));
    }
    imports = {kSectionRva + descriptors, static_cast<DWORD>((pe.imports.size() + 1) * sizeof(IMAGE_IMPORT_DESCRIPTOR))};
  }

  std::vector<BYTE> file(kSectionFile + section.size(), 0);
  IMAGE_DOS_HEADER dos{};
  dos.e_magic = IMAGE_DOS_SIGNATURE;
  dos.e_lfanew = kNtHeaders;
  std::memcpy(file.data(), &dos, sizeof(dos));
  IMAGE_NT_HEADERS32 nt{};
  nt.Signature = IMAGE_NT_SIGNATURE;
  nt.FileHeader.Machine = pe.machine;
  nt.FileHeader.NumberOfSections = pe.sections;
  nt.FileHeader.SizeOfOptionalHeader = sizeof(IMAGE_OPTIONAL_HEADER32);
  nt.FileHeader.Characteristics = pe.dll ? IMAGE_FILE_DLL : 0;
  nt.OptionalHeader.Magic = IMAGE_NT_OPTIONAL_HDR32_MAGIC;
  nt.OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT] = exports;
  nt.OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT] = imports;
  std::memcpy(&file[kNtHeaders], &nt, sizeof(nt));
  for (WORD index = 0; index + 1 < pe.sections; ++index) {
    IMAGE_SECTION_HEADER empty{};
    empty.VirtualAddress = 0x100000 + index * 0x1000u;
    empty.Misc.VirtualSize = 0x1000;
    std::memcpy(&file[kTable + index * sizeof(empty)], &empty, sizeof(empty));
  }
  IMAGE_SECTION_HEADER header{};
  header.VirtualAddress = kSectionRva;
  header.Misc.VirtualSize = static_cast<DWORD>(section.size());
  header.SizeOfRawData = static_cast<DWORD>(section.size());
  header.PointerToRawData = kSectionFile;
  std::memcpy(&file[kTable + (pe.sections - 1) * sizeof(header)], &header, sizeof(header));
  std::copy(section.begin(), section.end(), file.begin() + kSectionFile);
  return file;
}

// A DLL of this process's width that Windows loads: no entry point, exporting ordinal 1 or importing ordinal 1 of `import`.
std::vector<BYTE> build_loadable(ULONG_PTR base, const std::string& import) {
  constexpr DWORD kSectionRva = 0x1000;
  constexpr DWORD kSectionFile = 0x200;
  constexpr DWORD kNtHeaders = 0x40;
  std::vector<BYTE> section(0x200, 0);
  IMAGE_DATA_DIRECTORY exports{};
  IMAGE_DATA_DIRECTORY imports{};
  if (import.empty()) {
    IMAGE_EXPORT_DIRECTORY directory{};
    directory.Base = 1;
    directory.NumberOfFunctions = 1;
    directory.AddressOfFunctions = kSectionRva + 0x100;
    std::memcpy(&section[0], &directory, sizeof(directory));
    const DWORD function = kSectionRva + 0x180;
    std::memcpy(&section[0x100], &function, sizeof(function));
    exports = {kSectionRva, sizeof(directory)};
  } else {
    IMAGE_IMPORT_DESCRIPTOR descriptor{};
    descriptor.OriginalFirstThunk = kSectionRva + 0x100;
    descriptor.FirstThunk = kSectionRva + 0x140;
    descriptor.Name = kSectionRva + 0x180;
    std::memcpy(&section[0], &descriptor, sizeof(descriptor));
    const ULONG_PTR thunk = IMAGE_ORDINAL_FLAG | 1;
    std::memcpy(&section[0x100], &thunk, sizeof(thunk));
    std::memcpy(&section[0x140], &thunk, sizeof(thunk));
    std::memcpy(&section[0x180], import.c_str(), import.size() + 1);
    imports = {kSectionRva, 2 * sizeof(descriptor)};
  }

  std::vector<BYTE> file(kSectionFile + section.size(), 0);
  IMAGE_DOS_HEADER dos{};
  dos.e_magic = IMAGE_DOS_SIGNATURE;
  dos.e_lfanew = kNtHeaders;
  std::memcpy(file.data(), &dos, sizeof(dos));
  IMAGE_NT_HEADERS nt{};
  nt.Signature = IMAGE_NT_SIGNATURE;
  nt.FileHeader.Machine = sizeof(void*) == 8 ? IMAGE_FILE_MACHINE_AMD64 : IMAGE_FILE_MACHINE_I386;
  nt.FileHeader.NumberOfSections = 1;
  nt.FileHeader.SizeOfOptionalHeader = sizeof(nt.OptionalHeader);
  nt.FileHeader.Characteristics = IMAGE_FILE_EXECUTABLE_IMAGE | IMAGE_FILE_DLL;
  nt.OptionalHeader.Magic = IMAGE_NT_OPTIONAL_HDR_MAGIC;
  nt.OptionalHeader.ImageBase = base;
  nt.OptionalHeader.SectionAlignment = 0x1000;
  nt.OptionalHeader.FileAlignment = 0x200;
  nt.OptionalHeader.MajorOperatingSystemVersion = 6;
  nt.OptionalHeader.MajorSubsystemVersion = 6;
  nt.OptionalHeader.SizeOfImage = 0x2000;
  nt.OptionalHeader.SizeOfHeaders = kSectionFile;
  nt.OptionalHeader.Subsystem = IMAGE_SUBSYSTEM_WINDOWS_GUI;
  nt.OptionalHeader.SizeOfStackReserve = 0x100000;
  nt.OptionalHeader.SizeOfStackCommit = 0x1000;
  nt.OptionalHeader.SizeOfHeapReserve = 0x100000;
  nt.OptionalHeader.SizeOfHeapCommit = 0x1000;
  nt.OptionalHeader.NumberOfRvaAndSizes = IMAGE_NUMBEROF_DIRECTORY_ENTRIES;
  nt.OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT] = exports;
  nt.OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT] = imports;
  std::memcpy(&file[kNtHeaders], &nt, sizeof(nt));
  IMAGE_SECTION_HEADER header{};
  std::memcpy(header.Name, ".data", 5);
  header.VirtualAddress = kSectionRva;
  header.Misc.VirtualSize = static_cast<DWORD>(section.size());
  header.SizeOfRawData = static_cast<DWORD>(section.size());
  header.PointerToRawData = kSectionFile;
  header.Characteristics = IMAGE_SCN_CNT_INITIALIZED_DATA | IMAGE_SCN_MEM_READ | IMAGE_SCN_MEM_WRITE;
  std::memcpy(&file[kNtHeaders + sizeof(nt)], &header, sizeof(header));
  std::copy(section.begin(), section.end(), file.begin() + kSectionFile);
  return file;
}

void write_file(const fs::path& path, const std::vector<BYTE>& bytes) {
  std::ofstream(path, std::ios::binary).write(reinterpret_cast<const char*>(bytes.data()), static_cast<std::streamsize>(bytes.size()));
}

class Files {
 public:
  Files() : directory_(fs::temp_directory_path() / ("bwrapi_module_check_" + std::to_string(GetCurrentProcessId()))) {
    fs::create_directory(directory_);
  }
  ~Files() {
    std::error_code ignored;
    for (const fs::path& file : files_) fs::remove(file, ignored);
    fs::remove(directory_, ignored);
  }
  Files(const Files&) = delete;
  Files& operator=(const Files&) = delete;

  const fs::path& directory() const { return directory_; }

  std::string write(const std::string& name, const std::vector<BYTE>& bytes) {
    const fs::path path = directory_ / name;
    std::ofstream(path, std::ios::binary).write(reinterpret_cast<const char*>(bytes.data()), static_cast<std::streamsize>(bytes.size()));
    files_.push_back(path);
    return path.string();
  }

 private:
  fs::path directory_;
  std::vector<fs::path> files_;
};

bool mentions(const Problem& problem, const std::string& text) { return problem.message.find(text) != std::string::npos; }

const std::vector<std::string> kAiExports = {"gameInit", "newAIModule"};

void a_module_that_is_not_there_or_is_a_folder_is_not_found(Files& files) {
  CHECK(check_module("AIModule", (files.directory() / "none.dll").string(), kAiExports).code == kExitModuleNotFound);
  CHECK(check_module("AIModule", files.directory().string(), kAiExports).code == kExitModuleNotFound);
}

void a_file_that_is_not_an_x86_dll_says_what_it_is(Files& files) {
  const Problem garbage = check_module("AIModule", files.write("garbage.dll", {'n', 'o', 'p', 'e'}), kAiExports);
  CHECK(garbage.code == kExitModuleNotX86Dll && mentions(garbage, "not a Windows DLL"));
  const Problem x64 = check_module("AIModule", files.write("x64.dll", build({IMAGE_FILE_MACHINE_AMD64, true, kAiExports, {}})), kAiExports);
  CHECK(x64.code == kExitModuleNotX86Dll && mentions(x64, "64-bit"));
  const Problem program = check_module("AIModule", files.write("program.dll", build({IMAGE_FILE_MACHINE_I386, false, kAiExports, {}})), kAiExports);
  CHECK(program.code == kExitModuleNotX86Dll && mentions(program, "EXE"));
}

void missing_exports_are_named_with_a_hint_for_what_the_dll_is(Files& files) {
  const Problem empty = check_module("AIModule", files.write("empty.dll", build({})), kAiExports);
  CHECK(empty.code == kExitModuleExportsMissing && mentions(empty, "gameInit and newAIModule") && mentions(empty, "exports nothing"));

  const Problem half = check_module("AIModule", files.write("half.dll", build({IMAGE_FILE_MACHINE_I386, true, {"gameInit"}, {}})), kAiExports);
  CHECK(half.code == kExitModuleExportsMissing && mentions(half, "does not export newAIModule.") && mentions(half, "It exports: gameInit"));

  const Problem decorated = check_module(
      "AIModule", files.write("decorated.dll", build({IMAGE_FILE_MACHINE_I386, true, {"?gameInit@@YAXPAVGame@BWAPI@@@Z", "newAIModule"}, {}})),
      kAiExports);
  CHECK(decorated.code == kExitModuleExportsMissing && mentions(decorated, "decorated name"));

  const Problem tournament = check_module(
      "AIModule", files.write("tournament.dll", build({IMAGE_FILE_MACHINE_I386, true, {"gameInit", "newTournamentModule"}, {}})), kAiExports);
  CHECK(tournament.code == kExitModuleExportsMissing && mentions(tournament, "TournamentModule"));
}

void a_dll_with_its_exports_and_no_missing_import_passes(Files& files) {
  CHECK(!check_module("AIModule", files.write("good.dll", build({IMAGE_FILE_MACHINE_I386, true, kAiExports, {}})), kAiExports));
}

// The check finds each name's section once: a file of 65535 sections that names every export it may is checked soon.
void a_dll_of_many_sections_is_checked_soon(Files& files) {
  CHECK(!check_module("AIModule", files.write("sections96.dll", build({IMAGE_FILE_MACHINE_I386, true, kAiExports, {}, 96})), kAiExports));
  const std::vector<std::string> names(65536, std::string(60, 'n'));
  const std::string many = files.write("sections65535.dll", build({IMAGE_FILE_MACHINE_I386, true, names, {}, 65535}));
  const auto started = std::chrono::steady_clock::now();
  CHECK(check_module("AIModule", many, kAiExports).code == kExitModuleExportsMissing);
  CHECK(std::chrono::steady_clock::now() - started < std::chrono::seconds(30));
}

void a_dll_it_needs_that_windows_cannot_find_is_named(Files& files) {
  const Problem problem = check_module(
      "AIModule", files.write("needs.dll", build({IMAGE_FILE_MACHINE_I386, true, kAiExports, {"bwrapi_no_such_library.dll"}})), kAiExports);
  CHECK(problem.code == kExitModuleDependencyMissing && mentions(problem, "bwrapi_no_such_library.dll"));
}

// A DLL the module needs is found where the official LoadLibrary finds it, here the program's folder, and in the module's
// folder; the check finds it too.
void a_dll_the_module_needs_is_found_beside_the_program_or_beside_the_module(Files& files) {
  constexpr ULONG_PTR kBase = sizeof(void*) == 8 ? 0x180000000 : 0x10000000;
  const std::string dependency = "bwrapi_test_dependency_" + std::to_string(GetCurrentProcessId()) + ".dll";
  const std::string module = files.write("needs_dependency.dll", build_loadable(kBase + 0x1000000, dependency));
  for (const fs::path& folder : {fs::path(program_folder()), files.directory()}) {
    const fs::path beside = folder / dependency;
    write_file(beside, build_loadable(kBase, {}));
    CHECK(sizeof(void*) == 8 || !check_module("AIModule", module, {}));
    DWORD error = 0;
    const HMODULE handle = load_module(module, error);
    CHECK(handle != nullptr && error == 0);
    if (handle != nullptr) FreeLibrary(handle);
    std::error_code ignored;
    fs::remove(beside, ignored);
  }
}

void a_load_error_of_windows_gives_the_exit_code_of_its_cause(Files& files) {
  const std::string path = (files.directory() / "never.dll").string();
  CHECK(explain_load_failure("AIModule", path, ERROR_DLL_INIT_FAILED).code == kExitModuleLoadFailed);
  CHECK(mentions(explain_load_failure("AIModule", path, ERROR_DLL_INIT_FAILED), "DllMain"));
  CHECK(explain_load_failure("AIModule", path, ERROR_BAD_EXE_FORMAT).code == kExitModuleNotX86Dll);
  CHECK(explain_load_failure("AIModule", path, ERROR_ACCESS_DENIED).code == kExitModuleLoadFailed);
  CHECK(explain_load_failure("AIModule", path, ERROR_PROC_NOT_FOUND).code == kExitModuleDependencyMissing);
}

void options_give_the_modules_the_pid_and_the_check_flag() {
  const char* both[] = {"loader", "ai.dll", "--pid", "1234", "tournament.dll", "--check"};
  const Options options = parse_options(6, both, {1, 2}, "<AIModule> [<TournamentModule>]");
  CHECK(options.modules == std::vector<std::string>({"ai.dll", "tournament.dll"}));
  CHECK(options.pid == 1234 && options.check_only);
  const char* one[] = {"loader", "ai.dll"};
  const Options plain = parse_options(2, one, {1}, "<AIModule>");
  CHECK(plain.modules.size() == 1 && plain.pid == 0 && !plain.check_only);
}

// parse_options ends the process on a command line it cannot take, so the test starts itself for each one.
int exit_code_of_options(const std::vector<std::string>& arguments) {
  char self[MAX_PATH] = {};
  GetModuleFileNameA(nullptr, self, MAX_PATH);
  std::string command = std::string("\"") + self + "\" --parse";
  for (const std::string& argument : arguments) command += " " + argument;
  STARTUPINFOA startup{};
  startup.cb = sizeof(startup);
  PROCESS_INFORMATION process{};
  if (!CreateProcessA(nullptr, command.data(), nullptr, nullptr, FALSE, CREATE_NO_WINDOW, nullptr, nullptr, &startup, &process)) return -1;
  WaitForSingleObject(process.hProcess, 30000);
  DWORD code = static_cast<DWORD>(-1);
  GetExitCodeProcess(process.hProcess, &code);
  CloseHandle(process.hProcess);
  CloseHandle(process.hThread);
  return static_cast<int>(code);
}

void a_command_line_it_cannot_take_ends_with_the_usage_code() {
  CHECK(exit_code_of_options({"ai.dll"}) == 0);
  CHECK(exit_code_of_options({"--help"}) == 0);
  for (const char* arguments : {"", "ai.dll other.dll", "ai.dll --pid", "ai.dll --pid 0", "ai.dll --pid abc", "ai.dll --pid 12x",
                                "ai.dll --nope"})
    CHECK(exit_code_of_options({arguments}) == kExitUsage);
}

// The loader reads its command line as UTF-16, so a path of any language reaches it whole.
constexpr char kHanGa[] = "\xed\x95\x9c\xea\xb0\x80";

void the_command_line_is_read_as_utf8() {
  wchar_t self[MAX_PATH] = {};
  GetModuleFileNameW(nullptr, self, MAX_PATH);
  std::wstring command = std::wstring(L"\"") + self + L"\" --arguments \uD55C\uAC00";
  STARTUPINFOW startup{};
  startup.cb = sizeof(startup);
  PROCESS_INFORMATION process{};
  CHECK(CreateProcessW(nullptr, command.data(), nullptr, nullptr, FALSE, CREATE_NO_WINDOW, nullptr, nullptr, &startup, &process));
  WaitForSingleObject(process.hProcess, 30000);
  DWORD code = static_cast<DWORD>(-1);
  GetExitCodeProcess(process.hProcess, &code);
  CloseHandle(process.hProcess);
  CloseHandle(process.hThread);
  CHECK(code == 0);
}

}  // namespace

int main(int argc, char** argv) {
  if (argc > 1 && std::string(argv[1]) == "--arguments") {
    const Arguments arguments;
    return arguments.count() == 3 && std::string(arguments.values()[2]) == kHanGa ? 0 : 1;
  }
  if (argc > 1 && std::string(argv[1]) == "--parse") {
    parse_options(argc - 1, argv + 1, {1}, "<AIModule>");
    return 0;
  }
  Files files;
  a_module_that_is_not_there_or_is_a_folder_is_not_found(files);
  a_file_that_is_not_an_x86_dll_says_what_it_is(files);
  missing_exports_are_named_with_a_hint_for_what_the_dll_is(files);
  a_dll_with_its_exports_and_no_missing_import_passes(files);
  a_dll_of_many_sections_is_checked_soon(files);
  a_dll_it_needs_that_windows_cannot_find_is_named(files);
  a_dll_the_module_needs_is_found_beside_the_program_or_beside_the_module(files);
  a_load_error_of_windows_gives_the_exit_code_of_its_cause(files);
  options_give_the_modules_the_pid_and_the_check_flag();
  a_command_line_it_cannot_take_ends_with_the_usage_code();
  the_command_line_is_read_as_utf8();
  return BWRAPI::Bwapi44::Test::finish();
}
