#include "ntfs-fixture-store.h"

#include <windows.h>
#include <aclapi.h>
#include <sddl.h>
#include <shlobj.h>
#include <algorithm>
#include <cstddef>
#include <cstdlib>
#include <cstring>
#include <new>
#include <stdexcept>
#include <string>
#include <system_error>
#include <utility>

namespace fixture {
namespace {
namespace fs = std::filesystem;

void Require(bool value, const char* message)
{
    if (!value) throw std::runtime_error(message);
}

void Check(BOOL result, const char* message)
{
    if (!result) throw std::system_error(static_cast<int>(GetLastError()), std::system_category(), message);
}

struct Handle {
    explicit Handle(HANDLE handle) : value(handle) {}
    Handle(Handle&& other) noexcept : value(std::exchange(other.value, INVALID_HANDLE_VALUE)) {}
    ~Handle() { if (value != INVALID_HANDLE_VALUE) CloseHandle(value); }
    Handle(const Handle&) = delete;
    Handle& operator=(const Handle&) = delete;
    HANDLE value;
};

struct LocalDelete {
    void operator()(void* pointer) const { LocalFree(pointer); }
};

struct TaskDelete {
    void operator()(wchar_t* pointer) const { CoTaskMemFree(pointer); }
};

struct Search {
    HANDLE value;
    ~Search() { if (value != INVALID_HANDLE_VALUE) FindClose(value); }
};

bool Hex(wchar_t value)
{
    return (value >= L'0' && value <= L'9') || (value >= L'a' && value <= L'f');
}

bool ValidToken(std::wstring_view token)
{
    return token.size() == 32 && std::all_of(token.begin(), token.end(), Hex);
}

Handle OpenHandle(const fs::path& path, DWORD access, DWORD share, DWORD mode,
                  DWORD flags, SECURITY_ATTRIBUTES* security = nullptr)
{
    Handle handle(CreateFileW(path.c_str(), access, share, security, mode,
                             flags | FILE_FLAG_OPEN_REPARSE_POINT, nullptr));
    Check(handle.value != INVALID_HANDLE_VALUE, "Open fixture handle");
    return handle;
}

struct Metadata {
    Identity id;
    uint64_t volume;
    uint64_t length;
};

Metadata Inspect(HANDLE handle, bool directory)
{
    Require(GetFileType(handle) == FILE_TYPE_DISK, "Fixture handle is not a disk file");
    BY_HANDLE_FILE_INFORMATION info{};
    Check(GetFileInformationByHandle(handle, &info), "Inspect fixture file attributes");
    Require(!(info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT), "Fixture refuses reparse points");
    Require(((info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0) == directory,
            "Fixture file kind differs");
    Require(directory || info.nNumberOfLinks == 1, "Fixture refuses hard-linked files");

    FILE_ID_INFO id{};
    Check(GetFileInformationByHandleEx(handle, FileIdInfo, &id, sizeof(id)), "Read stable file identity");
    Metadata result{};
    result.volume = id.VolumeSerialNumber;
    result.length = (static_cast<uint64_t>(info.nFileSizeHigh) << 32) | info.nFileSizeLow;
    for (size_t i = 0; i < 8; ++i) {
        result.id[i] = static_cast<uint8_t>(result.volume >> (i * 8));
    }
    std::copy_n(id.FileId.Identifier, 16, result.id.begin() + 8);
    return result;
}

class PrivateSecurity {
public:
    PrivateSecurity()
    {
        HANDLE raw{};
        Check(OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw), "Open fixture owner token");
        Handle token(raw);
        DWORD length{};
        GetTokenInformation(token.value, TokenUser, nullptr, 0, &length);
        Require(length > 0 && length <= 65536, "Invalid token user size");
        owner.resize(length);
        Check(GetTokenInformation(token.value, TokenUser, owner.data(), length, &length), "Read fixture owner SID");
        LPWSTR rawSid{};
        Check(ConvertSidToStringSidW(Owner(), &rawSid), "Format fixture owner SID");
        std::unique_ptr<wchar_t, LocalDelete> sid(rawSid);
        const std::wstring text = std::wstring(L"O:") + sid.get() + L"D:P(A;;FA;;;" + sid.get() + L")";
        PSECURITY_DESCRIPTOR rawDescriptor{};
        Check(ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text.c_str(), SDDL_REVISION_1, &rawDescriptor, nullptr), "Create private fixture ACL");
        descriptor.reset(rawDescriptor);
    }

    SECURITY_ATTRIBUTES Attributes() const
    {
        return {sizeof(SECURITY_ATTRIBUTES), descriptor.get(), FALSE};
    }

    void Verify(HANDLE handle) const
    {
        PSID actualOwner{};
        PACL acl{};
        PSECURITY_DESCRIPTOR raw{};
        const DWORD result = GetSecurityInfo(handle, SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION, &actualOwner, nullptr, &acl, nullptr, &raw);
        std::unique_ptr<void, LocalDelete> holder(raw);
        Require(result == ERROR_SUCCESS && actualOwner && acl && EqualSid(actualOwner, Owner()),
                "Fixture owner or DACL differs");
        SECURITY_DESCRIPTOR_CONTROL control{};
        DWORD revision{};
        Check(GetSecurityDescriptorControl(raw, &control, &revision), "Inspect fixture DACL protection");
        Require((control & SE_DACL_PROTECTED) && acl->AceCount == 1, "Fixture DACL is not owner-only");
        void* entry{};
        Check(GetAce(acl, 0, &entry), "Inspect fixture DACL entry");
        const auto* ace = static_cast<const ACCESS_ALLOWED_ACE*>(entry);
        Require(ace->Header.AceType == ACCESS_ALLOWED_ACE_TYPE && !ace->Header.AceFlags &&
                ace->Mask == FILE_ALL_ACCESS &&
                EqualSid(const_cast<DWORD*>(&ace->SidStart), Owner()), "Fixture DACL grants unexpected access");
    }

private:
    PSID Owner() const { return reinterpret_cast<const TOKEN_USER*>(owner.data())->User.Sid; }
    std::vector<uint8_t> owner;
    std::unique_ptr<void, LocalDelete> descriptor;
};

fs::path LocalParent()
{
    PWSTR path{};
    Require(SUCCEEDED(SHGetKnownFolderPath(FOLDERID_LocalAppData, KF_FLAG_DEFAULT, nullptr, &path)),
            "Resolve LocalAppData fixture root");
    std::unique_ptr<wchar_t, TaskDelete> value(path);
    Require(value != nullptr, "Missing LocalAppData fixture root");
    const fs::path root(value.get());
    const auto drive = root.root_name().native();
    Require(root.is_absolute() && drive.size() == 2 && drive[1] == L':' &&
            root.native().find(L':', 2) == std::wstring::npos &&
            GetDriveTypeW(root.root_path().c_str()) == DRIVE_FIXED,
            "Fixture requires a local fixed drive");
    return root;
}

std::wstring Name(uint32_t generation)
{
    return L"commit-" + std::to_wstring(generation) + L".record";
}

std::wstring StageName()
{
    GUID id{};
    Require(SUCCEEDED(CoCreateGuid(&id)), "Create fixture staging identifier");
    wchar_t text[39]{};
    Require(StringFromGUID2(id, text, 39) == 39, "Format fixture staging identifier");
    std::wstring result(text + 1, 36);
    for (auto& value : result) if (value >= L'A' && value <= L'F') value += L'a' - L'A';
    result.erase(std::remove(result.begin(), result.end(), L'-'), result.end());
    Require(ValidToken(result), "Invalid fixture staging identifier");
    return L"stage-" + result;
}

bool IsStage(std::wstring_view name)
{
    return name.size() == 38 && name.substr(0, 6) == L"stage-" && ValidToken(name.substr(6));
}

Bytes Read(HANDLE handle, const Metadata& file)
{
    Require(file.length > recordOverhead && file.length <= maxRecord, "Fixture record size is out of bounds");
    LARGE_INTEGER start{};
    Check(SetFilePointerEx(handle, start, nullptr, FILE_BEGIN), "Seek fixture record");
    Bytes bytes(static_cast<size_t>(file.length));
    DWORD got{};
    Check(ReadFile(handle, bytes.data(), static_cast<DWORD>(bytes.size()), &got, nullptr), "Read fixture record");
    Require(got == bytes.size(), "Fixture record read ended early");
    const auto after = Inspect(handle, false);
    Require(after.id == file.id && after.length == file.length, "Fixture record changed during read");
    return bytes;
}

void RenameNew(HANDLE handle, const fs::path& target)
{
    const auto& path = target.native();
    const auto size = offsetof(FILE_RENAME_INFO, FileName) + (path.size() + 1) * sizeof(wchar_t);
    std::unique_ptr<void, decltype(&std::free)> storage(std::malloc(size), std::free);
    if (!storage) throw std::bad_alloc();
    auto* info = new (storage.get()) FILE_RENAME_INFO{};
    info->ReplaceIfExists = FALSE;
    info->RootDirectory = nullptr;
    info->FileNameLength = static_cast<DWORD>(path.size() * sizeof(wchar_t));
    std::memcpy(info->FileName, path.c_str(), (path.size() + 1) * sizeof(wchar_t));
    Check(SetFileInformationByHandle(handle, FileRenameInfo, info, static_cast<DWORD>(size)),
          "Publish fixture without replacement");
}
}

struct Store::Impl {
    explicit Impl(std::wstring_view token, bool initialize, const Digest* origin)
    {
        if (origin) {
            genesis = *origin;
        } else {
            Require(ValidToken(token), "Fixture requires a 32-character lowercase hex token");
        }
        const auto parent = LocalParent();
        auto current = parent.root_path();
        auto drive = OpenHandle(current, FILE_READ_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_WRITE,
                                OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS);
        volume = Inspect(drive.value, true).volume;
        wchar_t format[16]{};
        DWORD flags{};
        Check(GetVolumeInformationByHandleW(drive.value, nullptr, 0, nullptr, nullptr, &flags, format, 16),
              "Read fixture filesystem type");
        Require(std::wstring_view(format) == L"NTFS" && (flags & FILE_PERSISTENT_ACLS),
                "Fixture requires local NTFS with persistent ACLs");
        pinned.push_back(std::move(drive));
        for (const auto& component : parent.relative_path()) {
            const auto& name = component.native();
            Require(!name.empty() && name.back() != L'.' && name.back() != L' ' &&
                    name.find_first_of(L":/") == std::wstring::npos, "Unexpected LocalAppData path");
            current /= component;
            auto next = OpenHandle(current, FILE_READ_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_WRITE,
                                   OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS);
            Require(Inspect(next.value, true).volume == volume, "Fixture refuses volume changes along its path");
            pinned.push_back(std::move(next));
        }
        path = parent / ((origin ? L"CommonSafe-App-Draft-" : L"CommonSafe-NTFS-Fixture-") + std::wstring(token));
        auto attributes = security.Attributes();
        bool created = false;
        if (initialize) {
            const BOOL result = CreateDirectoryW(path.c_str(), &attributes);
            if (!result && (!origin || GetLastError() != ERROR_ALREADY_EXISTS)) {
                Check(result, "Create fresh private draft directory");
            }
            created = result != FALSE;
        }
        auto root = OpenHandle(path, FILE_READ_ATTRIBUTES | READ_CONTROL, FILE_SHARE_READ | FILE_SHARE_WRITE,
                               OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS);
        const auto info = Inspect(root.value, true);
        security.Verify(root.value);
        Require(info.volume == volume, "Fixture directory is on an unexpected volume");
        directory = info.id;
        pinned.push_back(std::move(root));
        if (created) {
            auto lease = OpenHandle(path / L"lease", GENERIC_READ | GENERIC_WRITE, 0, CREATE_NEW,
                                    FILE_ATTRIBUTE_NORMAL, &attributes);
            Check(FlushFileBuffers(lease.value), "Flush fixture lease");
        }
    }

    Handle Lease()
    {
        security.Verify(pinned.back().value);
        Require(Inspect(pinned.back().value, true).id == directory, "Fixture directory identity changed");
        auto lock = OpenHandle(path / L"lease", GENERIC_READ, 0, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL);
        Require(InspectPrivate(lock.value).length == 0, "Fixture lease is not empty");
        return lock;
    }

    Metadata InspectPrivate(HANDLE file) const
    {
        const auto info = Inspect(file, false);
        security.Verify(file);
        Require(info.volume == volume, "Fixture file is on an unexpected volume");
        return info;
    }

    std::optional<Commit> ReadCommits()
    {
        std::array<bool, maxGeneration + 1> found{};
        WIN32_FIND_DATAW item{};
        Search search{FindFirstFileW((path / L"*").c_str(), &item)};
        Check(search.value != INVALID_HANDLE_VALUE, "Enumerate fixture directory");
        size_t count = 0;
        do {
            Require(++count <= 64, "Fixture directory contains too many records");
            const std::wstring_view name(item.cFileName);
            if (name == L"." || name == L".." || name == L"lease") continue;
            Require(!(item.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY)),
                    "Unexpected directory or reparse point in fixture storage");
            if (IsStage(name)) {
                auto stage = OpenHandle(path / std::wstring(name), GENERIC_READ, FILE_SHARE_READ,
                                        OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL);
                Require(InspectPrivate(stage.value).length <= maxRecord, "Abandoned fixture stage exceeds bounds");
                continue;
            }
            uint32_t generation = 1;
            while (generation <= maxGeneration && Name(generation) != name) ++generation;
            Require(generation <= maxGeneration, "Unknown entry in fixture directory");
            found[generation] = true;
        } while (FindNextFileW(search.value, &item));
        Require(GetLastError() == ERROR_NO_MORE_FILES, "Incomplete fixture directory listing");

        std::optional<Commit> last;
        bool gap = false;
        for (uint32_t generation = 1; generation <= maxGeneration; ++generation) {
            if (!found[generation]) { gap = true; continue; }
            Require(!gap, "Fixture history has a missing generation");
            auto file = OpenHandle(path / Name(generation), GENERIC_READ, FILE_SHARE_READ,
                                   OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL);
            const auto info = InspectPrivate(file.value);
            auto next = Decode(Read(file.value, info), generation, directory, info.id,
                               last ? last->digest : genesis);
            Require(next.has_value(), "Fixture commit integrity or identity differs");
            last = std::move(next);
        }
        return last;
    }

    PrivateSecurity security;
    fs::path path;
    std::vector<Handle> pinned;
    uint64_t volume{};
    Identity directory{};
    Digest genesis{};
    bool appOwned = false;
};

Store::Store(std::wstring_view token, bool initialize, const Digest* origin)
    : state(std::make_unique<Impl>(token, initialize, origin))
{
    state->appOwned = origin != nullptr;
}
Store::Store(Store&&) noexcept = default;
Store::~Store() = default;
Store Store::Initialize(std::wstring_view token) { return Store(token, true); }
Store Store::Open(std::wstring_view token) { return Store(token, false); }
Store Store::OpenApplication(std::wstring_view label, bool initialize)
{
    const auto name = SelectAppName(label);
    Require(name.has_value(), "Invalid synthetic test vault name");
    return Store(name->token, initialize, &name->origin);
}
const fs::path& Store::Path() const { return state->path; }

std::optional<Commit> Store::Load()
{
    auto lease = state->Lease();
    return state->ReadCommits();
}

std::optional<Commit> Store::LoadApplication()
{
    Require(state->appOwned, "Writable recovery requires an app-owned store");
    return Load();
}

void Store::WithLease(const std::function<void()>& action)
{
    auto lease = state->Lease();
    action();
}

Commit Store::Publish(const std::optional<Commit>& expected, const Bytes& snapshot,
                      const std::function<bool()>& cancelled,
                      const std::function<void(Checkpoint)>& checkpoint)
{
    auto lease = state->Lease();
    const auto previous = state->ReadCommits();
    Require(expected.has_value() == previous.has_value() &&
            (!previous || (expected->generation == previous->generation && expected->digest == previous->digest)),
            "Stale fixture generation");
    const uint32_t generation = previous ? previous->generation + 1 : 1;
    Require(generation <= maxGeneration && !cancelled(), "Test save cancelled or generation limit reached");
    const auto target = state->path / Name(generation);
    Identity published{};
    {
        auto attributes = state->security.Attributes();
        auto stage = OpenHandle(state->path / StageName(), GENERIC_READ | GENERIC_WRITE | DELETE,
                                0, CREATE_NEW, FILE_FLAG_WRITE_THROUGH, &attributes);
        published = state->InspectPrivate(stage.value).id;
        const auto bytes = Encode(generation, state->directory, published,
                                  previous ? previous->digest : state->genesis, snapshot);
        DWORD sent{};
        Check(WriteFile(stage.value, bytes.data(), static_cast<DWORD>(bytes.size()), &sent, nullptr),
              "Write encrypted fixture record");
        Require(sent == bytes.size(), "Short fixture record write");
        Check(FlushFileBuffers(stage.value), "Flush staged fixture record");
        Require(Read(stage.value, state->InspectPrivate(stage.value)) == bytes, "Staged fixture readback differed");
        checkpoint(Checkpoint::Staged);
        Require(!cancelled(), "Test save cancelled before publication");
        RenameNew(stage.value, target);
        checkpoint(Checkpoint::Published);
        Check(FlushFileBuffers(stage.value), "Flush published fixture record");
    }
    auto file = OpenHandle(target, GENERIC_READ, FILE_SHARE_READ, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL);
    const auto info = state->InspectPrivate(file.value);
    Require(info.id == published, "Published fixture identity differed");
    auto result = Decode(Read(file.value, info), generation, state->directory, published,
                         previous ? previous->digest : state->genesis);
    Require(result && result->snapshot == snapshot, "Published fixture verification failed");
    return std::move(*result);
}
}
