#pragma once

#include <array>
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>
#include <vector>
#include "../include/commonsafe_draft.h"

extern "C" {
// Internal experimental ABI. Only pass snapshots loaded from a verified app-owned store.
CommonsafeDraftEditor* commonsafe_ntfs_fixture_open_authored(const uint8_t*, size_t,
    const uint8_t*, size_t, void*, int32_t (*)(void*));
int32_t commonsafe_ntfs_fixture_snapshot(const CommonsafeDraftSnapshot*, void*,
                                        void (*)(void*, const uint8_t*, size_t));
int32_t commonsafe_ntfs_fixture_digest(const uint8_t*, size_t, uint8_t output[32]);
}

namespace fixture {
using Bytes = std::vector<uint8_t>;
using Identity = std::array<uint8_t, 24>;
using Digest = std::array<uint8_t, 32>;

constexpr size_t maxSnapshot = 1024 * 1024;
constexpr size_t recordOverhead = 8 + 4 + 24 + 24 + 32 + 32;
constexpr size_t maxRecord = maxSnapshot + recordOverhead;
constexpr uint32_t maxGeneration = 16;

struct AppName {
    std::wstring token;
    Digest origin;
};

std::optional<AppName> SelectAppName(std::wstring_view label);

struct Commit {
    uint32_t generation = 0;
    Digest digest{};
    Bytes snapshot;
};

Bytes Encode(uint32_t generation, const Identity& directory, const Identity& file,
             const Digest& previous, const Bytes& snapshot);
std::optional<Commit> Decode(const Bytes& record, uint32_t generation,
                             const Identity& directory, const Identity& file,
                             const Digest& previous);
}
