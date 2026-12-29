#include "ntfs-fixture-record.h"
#include <algorithm>
#include <stdexcept>

namespace fixture {
namespace {
constexpr std::array<uint8_t, 8> magic{'C', 'S', 'N', 'T', 'F', 'S', '0', '1'};

template <typename Range>
void Append(Bytes& output, const Range& value)
{
    output.insert(output.end(), value.begin(), value.end());
}

Bytes Header(uint32_t generation, const Identity& directory, const Identity& file,
             const Digest& previous)
{
    Bytes bytes;
    bytes.reserve(recordOverhead);
    Append(bytes, magic);
    for (int shift = 0; shift < 32; shift += 8) {
        bytes.push_back(static_cast<uint8_t>(generation >> shift));
    }
    Append(bytes, directory);
    Append(bytes, file);
    Append(bytes, previous);
    return bytes;
}

Digest Hash(const uint8_t* bytes, size_t length)
{
    Digest result{};
    if (commonsafe_ntfs_fixture_digest(bytes, length, result.data()) != 0) {
        throw std::runtime_error("Fixture digest failed");
    }
    return result;
}
}

std::optional<AppName> SelectAppName(std::wstring_view label)
{
    if (label.empty() || label.size() > 64 || label.front() == L' ' || label.back() == L' ') {
        return std::nullopt;
    }

    Bytes bytes{'C', 'S', 'A', 'P', 'P', '0', '1', 0};
    for (const auto letter : label) {
        const bool valid = (letter >= L'a' && letter <= L'z') ||
            (letter >= L'A' && letter <= L'Z') || (letter >= L'0' && letter <= L'9') ||
            letter == L' ' || letter == L'-';
        if (!valid) return std::nullopt;
        bytes.push_back(static_cast<uint8_t>(letter));
    }

    AppName result{L"", Hash(bytes.data(), bytes.size())};
    constexpr wchar_t hex[] = L"0123456789abcdef";
    for (const auto byte : result.origin) {
        result.token.push_back(hex[byte >> 4]);
        result.token.push_back(hex[byte & 0xf]);
    }
    return result;
}

Bytes Encode(uint32_t generation, const Identity& directory, const Identity& file,
             const Digest& previous, const Bytes& snapshot)
{
    if (!generation || generation > maxGeneration || snapshot.empty() || snapshot.size() > maxSnapshot) {
        throw std::runtime_error("Fixture commit exceeds permitted bounds");
    }
    auto bytes = Header(generation, directory, file, previous);
    Append(bytes, snapshot);
    Append(bytes, Hash(bytes.data(), bytes.size()));
    return bytes;
}

std::optional<Commit> Decode(const Bytes& record, uint32_t generation,
                             const Identity& directory, const Identity& file,
                             const Digest& previous)
{
    if (!generation || generation > maxGeneration || record.size() <= recordOverhead ||
        record.size() > maxRecord) return std::nullopt;
    const auto header = Header(generation, directory, file, previous);
    if (!std::equal(header.begin(), header.end(), record.begin())) return std::nullopt;
    const auto digest = Hash(record.data(), record.size() - Digest{}.size());
    const auto end = record.end() - Digest{}.size();
    if (!std::equal(digest.begin(), digest.end(), end)) return std::nullopt;
    return Commit{generation, digest, Bytes(record.begin() + header.size(), end)};
}
}
