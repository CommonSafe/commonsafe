#pragma once
#include <atomic>
#include <cstdint>
#include <filesystem>
#include <string_view>
#include <vector>
#include <optional>
#include <windows.h>
#include "vault.h"

namespace creation {
enum class Result { created, invalid, cancelled, collision, unavailable, uncertain };
bool validName(std::wstring_view name);
// Explicit local NTFS directory only; authenticates fresh ciphertext before exclusive publication.
// The caller owns the password buffer and must clear it when the operation completes.
Result createNew(const std::filesystem::path& directory, std::wstring_view name,
                 const uint8_t* password, size_t length, std::atomic_bool* cancelled);
Result editCopy(const std::filesystem::path& directory, std::wstring_view name, const VaultCopySource& source,
                const EntryId& id, uint32_t field, const uint8_t* value, size_t valueLength,
                const uint8_t* password, size_t length, std::atomic_bool* cancelled);
std::optional<std::filesystem::path> chooseDirectory(HWND owner);
}