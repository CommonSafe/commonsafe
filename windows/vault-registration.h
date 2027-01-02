#pragma once
#include <filesystem>
#include <optional>
#include <string>
#include <string_view>
#include <vector>
#include <utility>
#include <windows.h>

namespace registration {
enum class Kind { once, add, reopen, create };
struct Intent { Kind kind = Kind::once; std::wstring value; };
struct Row { std::wstring id; std::wstring name; };

class Catalog {
public:
    static constexpr size_t capacity = 256;
    static constexpr size_t maximumBytes = 1048576;
    static std::optional<std::wstring> normalized(std::wstring_view name);
    bool add(Row row);
    bool contains(std::wstring_view id) const;
    bool forget(std::wstring_view id);
    const std::vector<Row>& rows() const { return entries; }
    std::optional<std::string> encode() const;
    static std::optional<Catalog> decode(std::string_view bytes);
private:
    std::vector<Row> entries;
};

// Metadata only. No paths, bookmarks, permissions, or vault credentials in a row.
// The injected directory is used by the disposable test; ordinary UI uses appData().
class Store {
public:
    explicit Store(std::filesystem::path directory) : root(std::move(directory)) {}
    static std::optional<Store> appData();
    std::optional<Catalog> load() const;
    bool finish(const Intent& intent, bool readOnly) const;
    bool forget(std::wstring_view id) const;
private:
    bool ensureDirectory() const;
    bool publish(const Catalog& catalog) const;
    std::filesystem::path root;
};

// The manager collects intent only, then the existing native picker owns file choice.
std::optional<Intent> choose(HWND owner);
bool finish(const Intent& intent, bool readOnly);
}
