#pragma once

#include <windows.h>

#include <algorithm>
#include <cstddef>
#include <string>
#include <string_view>

// Text a BWAPI client sees is in the system code page, as the official server writes it. Everything else here is UTF-8 (the
// C ABI) or UTF-16 (Windows).
namespace BWRAPI::Bwapi44Text {

// vSendTextEx formats into 80 bytes; the game takes 78 of them.
constexpr std::size_t kSendTextLimit = 78;

// Game::printf formats into 512 bytes, which keep 510.
constexpr std::size_t kPrintTextLimit = 510;

// Text in `page` as UTF-16. False when `flags` (MB_ERR_INVALID_CHARS) reject it or it is empty.
inline bool to_wide(UINT page, DWORD flags, const char* text, std::size_t length, std::wstring& wide) {
  const int size = MultiByteToWideChar(page, flags, text, static_cast<int>(length), nullptr, 0);
  wide.assign(static_cast<std::size_t>(size > 0 ? size : 0), L'\0');
  if (size > 0) MultiByteToWideChar(page, flags, text, static_cast<int>(length), wide.data(), size);
  return size > 0;
}

// What a Windows call writes to a buffer of any length. `fill(buffer, size)` returns the length it wrote, the size it needs
// when the buffer is short, or 0 on failure; a call that cuts instead (GetModuleFileNameW) returns the whole size, which grows it too.
template <typename Fill>
std::wstring windows_string(Fill fill) {
  std::wstring buffer(MAX_PATH, L'\0');
  for (;;) {
    const DWORD length = fill(buffer.data(), static_cast<DWORD>(buffer.size()));
    if (length == 0) return {};
    if (length < buffer.size()) {
      buffer.resize(length);
      return buffer;
    }
    buffer.resize((std::max<std::size_t>)(length, buffer.size() * 2));
  }
}

// UTF-8 as it is; an invalid byte becomes U+FFFD.
inline std::wstring wide_from_utf8(const std::string& text) {
  std::wstring wide;
  to_wide(CP_UTF8, 0, text.data(), text.size(), wide);
  return wide;
}

inline std::wstring wide_from_ansi(const char* text, std::size_t length) {
  std::wstring wide;
  to_wide(CP_ACP, 0, text, length, wide);
  return wide;
}

inline std::string utf8_from_wide(const std::wstring& wide) {
  const int size = WideCharToMultiByte(CP_UTF8, 0, wide.data(), static_cast<int>(wide.size()), nullptr, 0, nullptr, nullptr);
  std::string text(static_cast<std::size_t>(size > 0 ? size : 0), '\0');
  if (size > 0) WideCharToMultiByte(CP_UTF8, 0, wide.data(), static_cast<int>(wide.size()), text.data(), size, nullptr, nullptr);
  return text;
}

inline std::string ansi_from_wide_run(const std::wstring& wide) {
  const DWORD flags = GetACP() == CP_UTF8 ? 0 : WC_NO_BEST_FIT_CHARS;
  const int size = WideCharToMultiByte(CP_ACP, flags, wide.data(), static_cast<int>(wide.size()), nullptr, 0, nullptr, nullptr);
  std::string text(static_cast<std::size_t>(size > 0 ? size : 0), '\0');
  if (size > 0) WideCharToMultiByte(CP_ACP, flags, wide.data(), static_cast<int>(wide.size()), text.data(), size, nullptr, nullptr);
  return text;
}

// A character the system code page lacks becomes one '?'; no look-alike takes its place. A character outside the BMP is
// a pair of UTF-16 units that Windows would mark twice.
inline std::string ansi_from_wide(const std::wstring& wide) {
  std::string text;
  std::size_t start = 0;
  for (std::size_t at = 0; at + 1 < wide.size(); ++at) {
    if ((wide[at] & 0xFC00) != 0xD800 || (wide[at + 1] & 0xFC00) != 0xDC00) continue;
    text += ansi_from_wide_run(wide.substr(start, at - start));
    const std::string pair = ansi_from_wide_run(wide.substr(at, 2));
    text += pair == "??" ? "?" : pair;
    start = ++at + 1;
  }
  return text + ansi_from_wide_run(wide.substr(start));
}

inline std::string ansi_from_utf8(const std::string& text) { return ansi_from_wide(wide_from_utf8(text)); }

inline std::string utf8_from_ansi(const char* text, std::size_t length) {
  return utf8_from_wide(wide_from_ansi(text, length));
}

// The longest prefix of `length` bytes of text in `page` that fits `capacity` bytes without splitting a character.
inline std::size_t prefix_length(UINT page, const char* text, std::size_t length, std::size_t capacity) {
  if (length <= capacity) return length;
  // A character of any code page is at most 4 bytes, so a cut that splits one is found within 3 bytes back.
  std::wstring wide;
  for (std::size_t cut = capacity; cut > 0 && cut + 4 > capacity; --cut)
    if (to_wide(page, MB_ERR_INVALID_CHARS, text, cut, wide)) return cut;
  return capacity;
}

inline std::size_t ansi_prefix_length(const char* text, std::size_t length, std::size_t capacity) {
  return prefix_length(CP_ACP, text, length, capacity);
}

// The code page the game reads the bytes of its text in: valid UTF-8 as it is, otherwise code page 949 when it fits,
// otherwise Windows-1252.
inline UINT game_text_page(const char* text, std::size_t length) {
  std::wstring wide;
  if (length == 0 || to_wide(CP_UTF8, MB_ERR_INVALID_CHARS, text, length, wide)) return CP_UTF8;
  return to_wide(949, MB_ERR_INVALID_CHARS, text, length, wide) ? 949 : 1252;
}

// Bytes a bot hands the game to show, as UTF-8 read the way the game reads them, cut at a character to `capacity` bytes.
inline std::string utf8_from_game_text(const char* text, std::size_t length, std::size_t capacity) {
  const UINT page = game_text_page(text, length);
  const std::size_t cut = prefix_length(page, text, length, capacity);
  if (page == CP_UTF8) return std::string(text, cut);
  std::wstring wide;
  to_wide(page, 0, text, cut, wide);
  return utf8_from_wide(wide);
}

// UTF-8 `text` as system code page text in `destination` of `size` bytes, cut at a character, always ended by a NUL. ASCII
// is the same byte in every code page, so only text with a byte of 0x80 or more is converted.
inline void copy_ansi(char* destination, std::size_t size, std::string_view text) {
  const bool ascii = std::all_of(text.begin(), text.end(), [](char byte) { return static_cast<unsigned char>(byte) < 0x80; });
  std::size_t length;
  if (ascii) {
    length = std::min(text.size(), size - 1);
    std::copy_n(text.data(), length, destination);
  } else {
    const std::string ansi = ansi_from_utf8(std::string(text));
    length = ansi_prefix_length(ansi.data(), ansi.size(), size - 1);
    std::copy_n(ansi.data(), length, destination);
  }
  destination[length] = '\0';
}

}  // namespace BWRAPI::Bwapi44Text
