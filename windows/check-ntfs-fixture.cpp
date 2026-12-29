#include "ntfs-fixture-store.h"
#include <windows.h>
#include <iostream>
#include <stdexcept>
#include <string>
#include <string_view>

namespace {
using namespace fixture;
constexpr std::string_view password = "Disposable NTFS fixture 42";

using Draft = std::unique_ptr<CommonsafeDraftEditor, decltype(&commonsafe_draft_close)>;
using Snapshot = std::unique_ptr<CommonsafeDraftSnapshot, decltype(&commonsafe_draft_snapshot_close)>;

void Require(bool condition, const char* message)
{
    if (!condition) throw std::runtime_error(message);
}

const uint8_t* Key()
{
    return reinterpret_cast<const uint8_t*>(password.data());
}

Bytes SnapshotWithTitle(std::string_view title)
{
    Draft editor(commonsafe_draft_create(Key(), password.size()), commonsafe_draft_close);
    Require(editor != nullptr, "Create synthetic editor");
    Require(!commonsafe_draft_add(editor.get(), reinterpret_cast<const uint8_t*>(title.data()), title.size()),
            "Add synthetic entry");
    Snapshot saved(commonsafe_draft_save(editor.get(), nullptr, nullptr), commonsafe_draft_snapshot_close);
    Require(saved != nullptr, "Create verified encrypted test snapshot");
    Bytes result;
    const auto status = commonsafe_ntfs_fixture_snapshot(saved.get(), &result,
        [](void* context, const uint8_t* data, size_t length) noexcept {
            try {
                auto& bytes = *static_cast<Bytes*>(context);
                bytes.assign(data, data + length);
            } catch (...) {
                // An empty vector is treated as failure.
            }
        });
    Require(status == 0 && !result.empty(), "Read encrypted test snapshot");
    return result;
}

struct Session {
    uint64_t handle = 0;
    ~Session() { commonsafe_lock(handle); }
};

void CheckSnapshot(const Commit& commit, uint32_t expected, std::string_view title)
{
    Require(commit.generation == expected, "Unexpected recovered generation");
    Session session;
    Require(commonsafe_open(commit.snapshot.data(), commit.snapshot.size(), Key(), password.size(),
                            &session.handle) == 0, "Reopen last verified encrypted snapshot");
    Require(commonsafe_can_edit(session.handle) == 0, "Reopened fixture unexpectedly writable");
    size_t count = 0;
    Require(commonsafe_visit_entries(session.handle, reinterpret_cast<const uint8_t*>(title.data()), title.size(),
        &count, [](void* context, const uint8_t*, const uint8_t*, size_t, const uint8_t*, size_t) noexcept {
            ++*static_cast<size_t*>(context);
        }) == 0 && count == 1, "Recovered snapshot has the wrong test entry");
}
}

int wmain(int argc, wchar_t** argv)
{
    try {
        Require(argc == 3, "Expected operation and a synthetic workspace token");
        const std::wstring_view action(argv[1]), token(argv[2]);
        if (action == L"init") {
            const auto store = Store::Initialize(token);
            std::wcout << store.Path().native() << L'\n';
            return 0;
        }
        auto store = Store::Open(token);
        if (action == L"hold-lease") {
            store.WithLease([] {
                std::cout << "READY\n" << std::flush;
                Sleep(5000);
            });
            return 0;
        }
        const auto current = store.Load();
        if (action == L"verify-first" || action == L"verify-second") {
            Require(current.has_value(), "Missing committed test snapshot");
            if (action == L"verify-first") CheckSnapshot(*current, 1, "First synthetic entry");
            else CheckSnapshot(*current, 2, "Second synthetic entry");
            std::cout << "PASS reopened expected generation read-only\n";
            return 0;
        }
        if (action == L"first") {
            Require(!current, "Fresh fixture already has a commit");
            const auto first = store.Publish({}, SnapshotWithTitle("First synthetic entry"),
                                             [] { return false; }, [](Checkpoint) {});
            CheckSnapshot(first, 1, "First synthetic entry");
            std::cout << "PASS acknowledged generation 1\n";
            return 0;
        }
        Require(current && current->generation == 1, "Expected a generation-one fixture");
        Require(action == L"cancel" || action == L"stale" || action == L"second" ||
                action == L"interrupt-before" || action == L"interrupt-after" || action == L"collision",
                "Unknown fixture operation");
        bool cancelled = false;
        const auto next = store.Publish(action == L"stale" ? std::optional<Commit>{} : current,
            SnapshotWithTitle("Second synthetic entry"), [&] { return cancelled; }, [&](Checkpoint step) {
                if (step == Checkpoint::Staged) {
                    if (action == L"interrupt-before") ExitProcess(71);
                    if (action == L"cancel") cancelled = true;
                    if (action == L"collision") {
                        const auto target = store.Path() / L"commit-2.record";
                        const auto file = CreateFileW(target.c_str(), GENERIC_WRITE, 0, nullptr,
                            CREATE_NEW, FILE_FLAG_OPEN_REPARSE_POINT, nullptr);
                        Require(file != INVALID_HANDLE_VALUE, "Create isolated collision marker");
                        constexpr char marker[] = "synthetic collision marker";
                        DWORD sent{};
                        const BOOL written = WriteFile(file, marker, sizeof(marker) - 1, &sent, nullptr);
                        CloseHandle(file);
                        Require(written && sent == sizeof(marker) - 1, "Write isolated collision marker");
                    }
                }
                if (step == Checkpoint::Published && action == L"interrupt-after") ExitProcess(72);
            });
        Require(action == L"second", "Unexpected successful commit");
        CheckSnapshot(next, 2, "Second synthetic entry");
        std::cout << "PASS acknowledged generation 2\n";
        return 0;
    } catch (const std::exception& error) {
        std::cerr << error.what() << '\n';
        return 1;
    }
}
