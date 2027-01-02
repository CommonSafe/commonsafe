#include "vault-registration.h"
#include "resource.h"
#include <algorithm>
#include <array>
#include <bit>
#include <memory>
#include <objbase.h>
#include <ShlObj.h>
#include <utility>

namespace registration {
namespace {
constexpr std::wstring_view format = L"CS-NAMES-1\n";
constexpr wchar_t metadata[] = L"VaultDisplayNames.v1";
constexpr wchar_t lockName[] = L"VaultDisplayNames.lock";

bool idValid(std::wstring_view id) {
    if (id.size() != 38 || id.front() != L'{' || id.back() != L'}') return false;
    for (size_t i = 1; i + 1 < id.size(); ++i) {
        const auto ch = id[i];
        if (i == 9 || i == 14 || i == 19 || i == 24) {
            if (ch != L'-') return false;
        } else if (!((ch >= L'0' && ch <= L'9') || (ch >= L'A' && ch <= L'F'))) {
            return false;
        }
    }
    return true;
}

std::optional<std::wstring> newId() {
    GUID id{};
    std::array<wchar_t,39> buffer{};
    if (FAILED(CoCreateGuid(&id)) || StringFromGUID2(id,buffer.data(),static_cast<int>(buffer.size())) != 39)
        return {};
    return std::wstring(buffer.data(),38);
}

std::optional<std::string> utf8(std::wstring_view value) {
    if (value.empty() || value.size() > Catalog::maximumBytes) return {};
    const int length = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, value.data(),
        static_cast<int>(value.size()), nullptr, 0, nullptr, nullptr);
    if (length <= 0 || static_cast<size_t>(length) > Catalog::maximumBytes) return {};
    std::string bytes(static_cast<size_t>(length),'\0');
    if (WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, value.data(),
            static_cast<int>(value.size()), bytes.data(), length, nullptr, nullptr) != length) return {};
    return bytes;
}

std::optional<std::wstring> fromUtf8(std::string_view bytes) {
    if (bytes.empty() || bytes.size() > Catalog::maximumBytes) return {};
    const int length = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, bytes.data(),
        static_cast<int>(bytes.size()), nullptr, 0);
    if (length <= 0) return {};
    std::wstring value(static_cast<size_t>(length),L'\0');
    if (MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, bytes.data(),
            static_cast<int>(bytes.size()), value.data(), length) != length) return {};
    return value;
}

struct File {
    explicit File(HANDLE handle) : value(handle) {}
    ~File() { close(); }
    File(const File&) = delete;
    File& operator=(const File&) = delete;
    HANDLE value = INVALID_HANDLE_VALUE;
    void close() {
        if (value != INVALID_HANDLE_VALUE) CloseHandle(std::exchange(value,INVALID_HANDLE_VALUE));
    }
    bool regular() const {
        BY_HANDLE_FILE_INFORMATION info{};
        return value != INVALID_HANDLE_VALUE && GetFileInformationByHandle(value,&info) &&
            !(info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT)) &&
            info.nNumberOfLinks == 1;
    }
};

File acquireLock(const std::filesystem::path& root) {
    return File(CreateFileW((root / lockName).c_str(),GENERIC_READ | GENERIC_WRITE,0,nullptr,
        OPEN_ALWAYS,FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT,nullptr));
}
}

std::optional<std::wstring> Catalog::normalized(std::wstring_view name) {
    if (name.empty() || name.size() > 128) return {};
    for (wchar_t ch : name) {
        if (ch < 32 || (ch >= 127 && ch <= 159) || ch == L'/' || ch == L'\\' ||
            ch == L':' || ch == 0x2028 || ch == 0x2029) return {};
    }
    const auto start = name.find_first_not_of(L' ');
    const auto end = name.find_last_not_of(L' ');
    if (start == std::wstring_view::npos) return {};
    std::wstring result(name.substr(start,end-start+1));
    if (!utf8(result)) return {};
    return result;
}

bool Catalog::add(Row row) {
    const auto name = normalized(row.name);
    if (!name || !idValid(row.id) || entries.size() >= capacity || contains(row.id)) return false;
    row.name = *name;
    entries.push_back(std::move(row));
    return true;
}

bool Catalog::contains(std::wstring_view id) const {
    return std::any_of(entries.begin(),entries.end(),[id](const Row& row){ return row.id == id; });
}

bool Catalog::forget(std::wstring_view id) {
    const auto found = std::find_if(entries.begin(),entries.end(),[id](const Row& row){ return row.id == id; });
    if (found == entries.end()) return false;
    entries.erase(found);
    return true;
}

std::optional<std::string> Catalog::encode() const {
    std::wstring result(format);
    for (const auto& row : entries) {
        result += row.id;
        result += L'\t';
        result += row.name;
        result += L'\n';
    }
    return utf8(result);
}

std::optional<Catalog> Catalog::decode(std::string_view bytes) {
    const auto text = fromUtf8(bytes);
    if (!text || text->compare(0,format.size(),format) != 0) return {};
    std::wstring_view rest(*text);
    rest.remove_prefix(format.size());
    Catalog catalog;
    while (!rest.empty()) {
        const auto end = rest.find(L'\n');
        if (end == std::wstring_view::npos) return {};
        const auto line = rest.substr(0,end);
        const auto tab = line.find(L'\t');
        if (tab == std::wstring_view::npos) return {};
        const auto name = line.substr(tab+1);
        if (const auto normalizedName = normalized(name); !normalizedName || *normalizedName != name ||
            !catalog.add({std::wstring(line.substr(0,tab)),std::wstring(name)})) return {};
        rest.remove_prefix(end+1);
    }
    return catalog;
}

std::optional<Store> Store::appData() {
    PWSTR directory = nullptr;
    if (FAILED(SHGetKnownFolderPath(FOLDERID_LocalAppData,0,nullptr,&directory))) return {};
    const auto release = [](wchar_t* value) { CoTaskMemFree(value); };
    const std::unique_ptr<wchar_t,decltype(release)> owner(directory,release);
    return Store(std::filesystem::path(owner.get()) / L"CommonSafe");
}

bool Store::ensureDirectory() const {
    if (!CreateDirectoryW(root.c_str(),nullptr) && GetLastError() != ERROR_ALREADY_EXISTS) return false;
    const auto attributes = GetFileAttributesW(root.c_str());
    return attributes != INVALID_FILE_ATTRIBUTES && (attributes & FILE_ATTRIBUTE_DIRECTORY) &&
        !(attributes & FILE_ATTRIBUTE_REPARSE_POINT);
}

std::optional<Catalog> Store::load() const {
    if (!ensureDirectory()) return {};
    File file(CreateFileW((root / metadata).c_str(),GENERIC_READ,FILE_SHARE_READ | FILE_SHARE_DELETE,
        nullptr,OPEN_EXISTING,FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT,nullptr));
    if (file.value == INVALID_HANDLE_VALUE && GetLastError() == ERROR_FILE_NOT_FOUND) return Catalog{};
    LARGE_INTEGER size{};
    if (!file.regular() || !GetFileSizeEx(file.value,&size)) return {};
    const auto length = std::bit_cast<LONGLONG>(size);
    if (length <= 0 || length > static_cast<LONGLONG>(Catalog::maximumBytes)) return {};
    std::string bytes(static_cast<size_t>(length),'\0');
    if (DWORD count{}; !ReadFile(file.value,bytes.data(),static_cast<DWORD>(bytes.size()),&count,nullptr) ||
        count != bytes.size()) return {};
    return Catalog::decode(bytes);
}

bool Store::publish(const Catalog& catalog) const {
    const auto id = newId();
    const auto bytes = catalog.encode();
    if (!id || !bytes || !ensureDirectory()) return false;
    const auto staging = root / (*id + L".names.tmp");
    File file(CreateFileW(staging.c_str(),GENERIC_WRITE,0,nullptr,CREATE_NEW,
        FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT,nullptr));
    if (file.value == INVALID_HANDLE_VALUE) return false;
    DWORD count{};
    const bool written = file.regular() &&
        WriteFile(file.value,bytes->data(),static_cast<DWORD>(bytes->size()),&count,nullptr) &&
        count == bytes->size() && FlushFileBuffers(file.value);
    file.close();
    if (written && MoveFileExW(staging.c_str(),(root / metadata).c_str(),
        MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)) return true;
    DeleteFileW(staging.c_str());
    return false;
}

bool Store::finish(const Intent& intent, bool readOnly) const {
    using enum Kind;
    if (intent.kind == once) return true;
    if (intent.kind == create || !readOnly || !ensureDirectory()) return false;
    // Keep the exclusive metadata lock alive throughout read-modify-publish.
    if (auto lock = acquireLock(root); lock.regular()) {
        auto catalog = load();
        if (!catalog) return false;
        if (intent.kind == reopen) return catalog->contains(intent.value);
        const auto id = newId();
        return id && catalog->add({*id,intent.value}) && publish(*catalog);
    }
    return false;
}

bool Store::forget(std::wstring_view id) const {
    if (!ensureDirectory()) return false;
    if (auto lock = acquireLock(root); lock.regular()) {
        auto catalog = load();
        return catalog && catalog->forget(id) && publish(*catalog);
    }
    return false;
}
}
