#pragma once

#include "ntfs-fixture-record.h"
#include <filesystem>
#include <functional>
#include <memory>
#include <string_view>

namespace fixture {
enum class Checkpoint { Staged, Published };

class Store {
public:
    // The only path is a direct child of the system-resolved LocalAppData folder.
    static Store Initialize(std::wstring_view token);
    static Store Open(std::wstring_view token);
    // App labels select a separate namespace and bind its initial record.
    static Store OpenApplication(std::wstring_view label, bool initialize);
    Store(Store&&) noexcept;
    ~Store();

    std::optional<Commit> Load();
    std::optional<Commit> LoadApplication();
    void WithLease(const std::function<void()>& action);
    Commit Publish(const std::optional<Commit>& expected, const Bytes& snapshot,
                   const std::function<bool()>& cancelled,
                   const std::function<void(Checkpoint)>& checkpoint);
    const std::filesystem::path& Path() const;

private:
    struct Impl;
    explicit Store(std::wstring_view token, bool initialize, const Digest* origin = nullptr);
    std::unique_ptr<Impl> state;
};
}
