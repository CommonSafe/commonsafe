#include "vault-file-creation.h"
#include "vault-registration.h"
#include "../include/commonsafe.h"
#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <new>
#include <objbase.h>
#include <utility>
#include <Windows.h>

namespace creation {
namespace {
struct File {
    explicit File(HANDLE handle) : value(handle) {}
    ~File() { if (value != INVALID_HANDLE_VALUE) CloseHandle(value); }
    File(const File&) = delete;
    File& operator=(const File&) = delete;
    HANDLE value;
    bool valid() const { return value != INVALID_HANDLE_VALUE; }
};

struct Snapshot {
    std::vector<uint8_t> data;
    bool failed = false;
};

bool stopped(std::atomic_bool* cancelled) { return cancelled && cancelled->load(); }

void collect(auto* context, const uint8_t* bytes, size_t length) noexcept {
    auto& out = *static_cast<Snapshot*>(context);
    if (out.failed || !out.data.empty() || !bytes || length == 0 || length > commonsafe_max_database_bytes()) {
        out.failed = true;
        return;
    }
    try {
        out.data.assign(bytes,bytes+length);
    } catch (const std::bad_alloc&) {
        out.failed = true;
    } catch (const std::length_error&) {
        out.failed = true;
    }
}

std::optional<std::wstring> resolved(HANDLE handle) {
    constexpr DWORD flags = FILE_NAME_NORMALIZED | VOLUME_NAME_DOS;
    const DWORD count = GetFinalPathNameByHandleW(handle,nullptr,0,flags);
    if (count == 0 || count > 32767) return {};
    std::wstring result(count,L'\0');
    const auto actual = GetFinalPathNameByHandleW(handle,result.data(),count,flags);
    if (actual == 0 || actual >= count) return {};
    result.resize(actual);
    return result;
}

bool localDirectory(HANDLE handle, std::wstring_view path) {
    BY_HANDLE_FILE_INFORMATION info{};
    if (std::array<wchar_t,32> format{}; !GetFileInformationByHandle(handle,&info) ||
        !(info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) ||
        (info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) ||
        !GetVolumeInformationByHandleW(handle,nullptr,0,nullptr,nullptr,nullptr,format.data(),
                                      static_cast<DWORD>(format.size())) ||
        std::wstring_view(format.data()) != L"NTFS") return false;
    // Reject network filesystems, device names and non-DOS volume aliases.
    if (path.size() < 7 || !path.starts_with(LR"(\\?\)") ||
        path[5] != L':' || path[6] != L'\\') return false;
    const std::wstring drive(path.substr(4,3));
    return GetDriveTypeW(drive.c_str()) == DRIVE_FIXED;
}

bool pinAncestors(std::wstring_view path, std::vector<std::unique_ptr<File>>& pins) {
    // Hold the canonical fixed-drive ancestry without delete sharing so a full-path
    // rename cannot be redirected by swapping an intermediate local directory.
    for (size_t end = 7; end < path.size();) {
        const std::wstring prefix(path.substr(0,end));
        auto dir = std::make_unique<File>(CreateFileW(prefix.c_str(),FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE,nullptr,OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,nullptr));
        if (BY_HANDLE_FILE_INFORMATION details{}; !dir->valid() || !GetFileInformationByHandle(dir->value,&details) ||
            !(details.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) ||
            (details.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT)) return false;
        pins.push_back(std::move(dir));
        const auto next = path.find(L'\\',end+1);
        if (next == std::wstring_view::npos) break;
        end = next;
    }
    return true;
}
std::optional<std::wstring> stageName() {
    GUID id{};
    std::array<wchar_t,39> buffer{};
    if (FAILED(CoCreateGuid(&id)) || StringFromGUID2(id,buffer.data(),static_cast<int>(buffer.size())) != 39)
        return {};
    return L".commonsafe-creation-" + std::wstring(buffer.data(),38);
}

bool writeSnapshot(HANDLE file, const std::vector<uint8_t>& data, std::atomic_bool* cancelled) {
    for (size_t offset = 0; offset < data.size();) {
        if (stopped(cancelled)) return false;
        const auto amount = static_cast<DWORD>(std::min<size_t>(64*1024,data.size()-offset));
        DWORD written{};
        if (!WriteFile(file,data.data()+offset,amount,&written,nullptr) || written != amount) return false;
        offset += written;
    }
    return FlushFileBuffers(file) != 0;
}

bool eraseStage(HANDLE handle) {
    FILE_DISPOSITION_INFO info{TRUE};
    return SetFileInformationByHandle(handle,FileDispositionInfo,&info,sizeof(info)) != 0;
}

Result abortStage(HANDLE handle, Result reason) {
    return eraseStage(handle) ? reason : Result::uncertain;
}

Result renameNew(HANDLE stage, const std::wstring& name) {
    using enum Result;
    const auto size = offsetof(FILE_RENAME_INFO,FileName) + (name.size()+1)*sizeof(wchar_t);
    static_assert(alignof(std::max_align_t) >= alignof(FILE_RENAME_INFO));
    std::vector<std::max_align_t> storage;
    try {
        storage.resize((size + sizeof(std::max_align_t) - 1) / sizeof(std::max_align_t));
    } catch (const std::bad_alloc&) {
        return abortStage(stage,unavailable);
    } catch (const std::length_error&) {
        return abortStage(stage,unavailable);
    }
    auto* info = new (storage.data()) FILE_RENAME_INFO{};
    info->ReplaceIfExists = FALSE;
    info->RootDirectory = nullptr;
    info->FileNameLength = static_cast<DWORD>(name.size()*sizeof(wchar_t));
    std::memcpy(info->FileName,name.c_str(),(name.size()+1)*sizeof(wchar_t));
    if (!SetFileInformationByHandle(stage,FileRenameInfo,info,static_cast<DWORD>(size))) {
        const auto code = GetLastError();
        const auto reason = code == ERROR_ALREADY_EXISTS || code == ERROR_FILE_EXISTS
            ? collision : unavailable;
        return abortStage(stage,reason);
    }
    try {
        const auto published = resolved(stage);
        return published && _wcsicmp(published->c_str(),name.c_str()) == 0 && FlushFileBuffers(stage)
            ? created : uncertain;
    } catch (const std::bad_alloc&) { return uncertain; }
    catch (const std::length_error&) { return uncertain; }
}

Result publishPinned(const std::filesystem::path& parentPath, const std::wstring& filename,
                     const std::vector<uint8_t>& bytes, std::atomic_bool* cancelled) {
    if (stopped(cancelled)) return Result::cancelled;
    const auto stage = stageName();
    if (!stage) return Result::unavailable;
    const auto stagePath = parentPath / *stage;
    const auto target = parentPath / filename;
    File file(CreateFileW(stagePath.c_str(),GENERIC_WRITE | DELETE | FILE_READ_ATTRIBUTES,FILE_SHARE_READ,
        nullptr,CREATE_NEW,FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_WRITE_THROUGH,nullptr));
    if (!file.valid()) return Result::unavailable;
    if (BY_HANDLE_FILE_INFORMATION details{}; !GetFileInformationByHandle(file.value,&details) ||
        (details.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT)) ||
        details.nNumberOfLinks != 1) return abortStage(file.value,Result::unavailable);
    if (!writeSnapshot(file.value,bytes,cancelled) || stopped(cancelled)) {
        return abortStage(file.value,stopped(cancelled) ? Result::cancelled : Result::unavailable);
    }
    return renameNew(file.value,target.native());
}

Result publish(const std::filesystem::path& directory, const std::wstring& filename,
               const std::vector<uint8_t>& bytes, std::atomic_bool* cancelled) {
    File parent(CreateFileW(directory.c_str(),FILE_READ_ATTRIBUTES | FILE_LIST_DIRECTORY | FILE_TRAVERSE,
        FILE_SHARE_READ | FILE_SHARE_WRITE,nullptr,OPEN_EXISTING,
        FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,nullptr));
    if (!parent.valid()) return Result::unavailable;
    const auto parentPath = resolved(parent.value);
    if (!parentPath || !localDirectory(parent.value,*parentPath)) return Result::unavailable;
    if (std::vector<std::unique_ptr<File>> ancestry; pinAncestors(*parentPath,ancestry) &&
        resolved(parent.value) == parentPath) {
        return publishPinned(std::filesystem::path(*parentPath),filename,bytes,cancelled);
    }
    return Result::unavailable;
}
}

bool validName(std::wstring_view name) {
    if (const auto normalized = registration::Catalog::normalized(name); !normalized || *normalized != name || name.front() == L'.' || name.back() == L'.' ||
        name.find_first_of(L"<>\"|?*") != std::wstring_view::npos) return false;
    std::wstring base(name.substr(0,name.find(L'.')));
    std::transform(base.begin(),base.end(),base.begin(),[](wchar_t ch) {
        return ch >= L'a' && ch <= L'z' ? static_cast<wchar_t>(ch-L'a'+L'A') : ch;
    });
    if (base == L"CON" || base == L"PRN" || base == L"AUX" || base == L"NUL") return false;
    if (base.size() == 4 && (base.starts_with(L"COM") || base.starts_with(L"LPT"))) {
        if (base.back() >= L'1' && base.back() <= L'9') return false;
        if (base.back() == 0x00B9 || base.back() == 0x00B2 || base.back() == 0x00B3) return false;
    }
    return true;
}

Result createNew(const std::filesystem::path& directory, std::wstring_view name,
                 const uint8_t* password, size_t length, std::atomic_bool* cancelled) {
    if (!validName(name) || !password || length == 0 || length > 4096) return Result::invalid;
    if (stopped(cancelled)) return Result::cancelled;
    try {
        Snapshot snapshot;
        const auto status = commonsafe_create_empty(password,length,cancelled,
            [](auto* context) { return stopped(static_cast<std::atomic_bool*>(context)) ? 1 : 0; },
            &snapshot,collect);
        if (stopped(cancelled)) return Result::cancelled;
        if (status != 0 || snapshot.failed || snapshot.data.empty()) return Result::unavailable;
        return publish(directory,std::wstring(name)+L".kdbx",snapshot.data,cancelled);
    } catch (const std::bad_alloc&) {
        return Result::unavailable;
    } catch (const std::filesystem::filesystem_error&) {
        return Result::unavailable;
    } catch (const std::length_error&) {
        return Result::unavailable;
    }
}
namespace {
template<typename Mutation>
Result verifiedCopy(const std::filesystem::path& directory, std::wstring_view name,
                    const VaultCopySource& source, const uint8_t* password, size_t length,
                    std::atomic_bool* cancelled, Mutation mutate) {
    if (!validName(name) || !source.ciphertext || !password || length == 0 || length > 4096)
        return Result::invalid;
    if (stopped(cancelled)) return Result::cancelled;
    try {
        Snapshot snapshot;
        const auto status = mutate(*source.ciphertext,snapshot);
        if (stopped(cancelled)) return Result::cancelled;
        if (status != 0 || snapshot.failed || snapshot.data.empty()) return Result::unavailable;
        return publish(directory,std::wstring(name)+L".kdbx",snapshot.data,cancelled);
    } catch (const std::bad_alloc&) {
        return Result::unavailable;
    } catch (const std::filesystem::filesystem_error&) {
        return Result::unavailable;
    } catch (const std::length_error&) {
        return Result::unavailable;
    }
}
int32_t cancellationCheck(void* context) { return stopped(static_cast<std::atomic_bool*>(context)) ? 1 : 0; }
}
Result editCopy(const std::filesystem::path& directory, std::wstring_view name,
                const CopyEditRequest& request, std::atomic_bool* cancelled) {
    return verifiedCopy(directory,name,request.source,request.password,request.passwordLength,cancelled,
        [&request,cancelled](const auto& original,Snapshot& snapshot) {
            return commonsafe_edit_copy(request.source.session,original.data(),original.size(),request.password,
                request.passwordLength,request.id.data(),request.field,request.value,request.valueLength,
                cancelled,cancellationCheck,&snapshot,collect);
        });
}
Result addEntryCopy(const std::filesystem::path& directory, std::wstring_view name,
                    const AddEntryRequest& request,std::atomic_bool* cancelled) {
    return verifiedCopy(directory,name,request.source,request.password,request.passwordLength,cancelled,
        [&request,cancelled](const auto& original,Snapshot& snapshot) {
            return commonsafe_add_entry_copy(request.source.session,original.data(),original.size(),
                request.password,request.passwordLength,&request.draft,cancelled,cancellationCheck,&snapshot,collect);
        });
}
}
