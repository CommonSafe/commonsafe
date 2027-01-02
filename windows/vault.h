#pragma once
#include <array>
#include <atomic>
#include <filesystem>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <vector>
#include "../include/commonsafe.h"

#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
#include <memory>
#include <optional>
#include "../include/commonsafe_draft.h"

using DraftSession = std::shared_ptr<CommonsafeDraftEditor>;
using DraftSnapshot = std::shared_ptr<CommonsafeDraftSnapshot>;
#endif

#if defined(COMMONSAFE_PERSISTENT_DRAFT) && defined(_WIN32)
#include "ntfs-fixture-store.h"
#endif

using EntryId = std::array<uint8_t, 16>;

#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
enum class DraftEmailEdit : uint32_t { Keep, Set, Remove };

struct DraftEntryFields {
    EntryId entry{};
    uint64_t session = 0;
    CommonsafeEntryFieldState state{};
};
struct DraftCustomField {
    std::string name;
    bool protectedValue = false;

    bool operator==(const DraftCustomField& other) const
    {
        return name == other.name && protectedValue == other.protectedValue;
    }
};

struct DraftCustomFields {
    DraftEntryFields target;
    std::vector<DraftCustomField> fields;
};

inline constexpr size_t draftAttachmentLimit = 128 * 1024;

struct DraftAttachment {
    std::string name;
    size_t bytes = 0;
    bool protectedValue = false;

    bool operator==(const DraftAttachment& other) const
    {
        return name == other.name && bytes == other.bytes && protectedValue == other.protectedValue;
    }
};

struct DraftAttachments {
    DraftEntryFields target;
    std::vector<DraftAttachment> items;
};

inline constexpr uint32_t draftBuiltInIconCount = 69;

struct DraftIconChoice {
    commonsafe_icon_kind kind = COMMONSAFE_ICON_CLEAR;
    uint32_t builtIn = 0;
    EntryId custom{};

    bool operator==(const DraftIconChoice& other) const
    {
        return kind == other.kind && builtIn == other.builtIn && custom == other.custom;
    }
};

struct DraftIcons {
    DraftEntryFields target;
    DraftIconChoice current;
    std::vector<EntryId> custom;
};

struct DraftGroup {
    EntryId id{};
    EntryId parent{};
    std::string name;
    bool root = false;

    bool operator==(const DraftGroup& other) const
    {
        return id == other.id && parent == other.parent && name == other.name && root == other.root;
    }
};

struct DraftInheritedTag {
    EntryId source{};
    std::string name;

    bool operator==(const DraftInheritedTag& other) const
    {
        return source == other.source && name == other.name;
    }
};

struct DraftOrganization {
    DraftEntryFields target;
    EntryId parent{};
    EntryId previousParent{};
    std::vector<DraftGroup> groups;
    std::vector<std::string> direct;
    std::vector<DraftInheritedTag> inherited;
    uint32_t expiry = COMMONSAFE_EXPIRY_UNSPECIFIED;
    int64_t expirySeconds = 0;
};

struct DraftHistoryVersion {
    size_t position;
    std::optional<int64_t> modified;

    bool operator==(const DraftHistoryVersion& other) const
    {
        return position == other.position && modified == other.modified;
    }
};

struct DraftHistory {
    DraftEntryFields target;
    std::vector<DraftHistoryVersion> versions;
    size_t entryLimit = 0;
    size_t vaultCount = 0;
    size_t vaultLimit = 0;
    bool captureAvailable = false;
};

struct DraftRecycledEntry {
    EntryId id{};
    EntryId previousParent{};
    std::string title;

    bool operator==(const DraftRecycledEntry& other) const
    {
        return id == other.id && previousParent == other.previousParent && title == other.title;
    }
};

struct DraftRecycleBin {
    uint64_t session = 0;
    std::optional<uint64_t> revision;
    std::vector<DraftRecycledEntry> entries;
    std::vector<DraftGroup> groups;
};

#endif

struct EntrySummary {
    std::string path;
    std::string title;
    EntryId id;
};

struct EntryDetails {
    std::string username;
    std::string url;
};

struct OneTimeCode {
    std::array<wchar_t, 9> digits{};
    uint64_t expires = 0;
};

struct VaultCopySource {
    uint64_t session;
    std::shared_ptr<const std::vector<uint8_t>> ciphertext;
};

class Vault {
public:
    Vault() = default;
    Vault(const Vault&) = delete;
    Vault& operator=(const Vault&) = delete;
    ~Vault() { lock(); }
    bool open(const std::filesystem::path& path, const uint8_t* password, size_t size,
              std::atomic_bool* cancelled = nullptr);
    bool browse(std::string_view query, std::vector<EntrySummary>& entries) const;
    bool details(const EntryId& id, EntryDetails& details) const;
    // The visitor may use the password bytes only until it returns.
    bool reveal(const EntryId& id, void* context,
                void (*visit)(void*, const uint8_t*, size_t) noexcept) const;
    int32_t totp(const EntryId& id, uint64_t time, OneTimeCode& code) const;
    void lock();
    bool unlocked() const { return active; }
    // Named ordinary registrations must not accept a write-capable core session.
    bool readOnlyRegistration() const { return active && commonsafe_can_edit(session) == 0; }
    std::optional<VaultCopySource> copySource() const;

#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
    bool createDraft(const uint8_t* password, size_t length);
    bool openDraft(const DraftSnapshot& snapshot, const uint8_t* password, size_t length,
                   std::atomic_bool* cancelled = nullptr);
    DraftSession draftSession() const { return draft; }
    bool syntheticDraft() const;
#ifdef COMMONSAFE_PERSISTENT_DRAFT
#ifdef _WIN32
    bool openOwnedDraft(fixture::Store& store, std::optional<fixture::Commit>& commit,
                        const uint8_t* password, size_t length, std::atomic_bool* cancelled = nullptr);
#endif
    static std::vector<uint8_t> sealedTestBytes(const DraftSnapshot& snapshot);
    bool openSavedTestDraft(const std::vector<uint8_t>& bytes, const uint8_t* password,
                            size_t length, std::atomic_bool* cancelled = nullptr);
#endif
    bool editDraftFields(const EntryId& id, std::string_view username, std::string_view url,
                         std::string_view notes, std::optional<std::string_view> replacement);
    std::optional<DraftEntryFields> draftEntryFields(const EntryId& id) const;
    bool revealDraftEmail(const DraftEntryFields& fields, void* context,
                          commonsafe_email_visitor visit) const;
    bool editDraftEntryFields(const DraftEntryFields& fields, std::optional<bool> favorite,
                              DraftEmailEdit operation, std::string_view email = {});
    std::optional<DraftCustomFields> draftCustomFields(const EntryId& id) const;
    bool revealDraftCustom(const DraftCustomFields& expected, std::string_view name,
                           void* context, commonsafe_custom_value_visitor visit) const;
    bool editDraftCustom(const DraftCustomFields& expected, commonsafe_custom_operation operation,
                         std::string_view name, std::string_view argument, bool protectedValue);
    std::optional<DraftAttachments> draftAttachments(const EntryId& id) const;
    bool attachmentsCurrent(const DraftAttachments& expected) const;
    bool editDraftAttachment(const DraftAttachments& expected, commonsafe_attachment_operation operation,
                             std::string_view name, const uint8_t* data = nullptr, size_t size = 0);
    std::optional<DraftIcons> draftIcons(const EntryId& id) const;
    bool editDraftIcon(const DraftIcons& expected, const DraftIconChoice& choice);
    std::optional<DraftOrganization> draftOrganization(const EntryId& id) const;
    bool editDraftClassification(const DraftOrganization& expected,
                                 std::optional<std::vector<std::string>> tags,
                                 commonsafe_expiry_operation expiry, int64_t seconds = 0);
    bool editDraftGroup(const DraftOrganization& expected, commonsafe_group_operation operation,
                        const EntryId& group, const EntryId& newId = {}, std::string_view name = {});
    std::optional<DraftHistory> draftHistory(const EntryId& id) const;
    int32_t editDraftHistory(const DraftHistory& expected, size_t position, bool remove);
    std::optional<DraftRecycleBin> draftRecycleBin() const;
    bool restoreDraftRecycled(const DraftRecycleBin& expected, const EntryId& id);
    bool recycleDraftEntry(const DraftEntryFields& expected);
    bool editDraftTotp(const EntryId& id, std::optional<std::string_view> uri);
    bool canShowTotp() const;
    bool draftNotes(const EntryId& id, void* context,
                    void (*visit)(void*, const uint8_t*, size_t) noexcept) const;
    bool generateDraftPassword(void* context, void (*visit)(void*, const uint8_t*, size_t) noexcept) const;
    bool addDraftEntry(std::string_view title);
    bool renameDraftEntry(const EntryId& id, std::string_view title);
    bool deleteDraftEntry(const EntryId& id);
    static DraftSnapshot sealDraft(const DraftSession& draft, std::atomic_bool* cancelled);
#endif

private:
    uint64_t session = 0;
    bool active = false;
    std::shared_ptr<const std::vector<uint8_t>> sourceCiphertext;
    void captureCopySource(std::vector<uint8_t>&& database);
#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
    bool customFieldsCurrent(const DraftCustomFields& expected) const;
    bool organizationCurrent(const DraftOrganization& expected) const;
    bool adoptDraft(CommonsafeDraftEditor* editor);
    DraftSession draft;
#ifdef COMMONSAFE_PERSISTENT_DRAFT
    bool recoveredDraft = false;
#endif
#endif
};


#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
// Labels are nonsecret. Snapshots never leave the current process.
class DraftLibrary {
public:
    static constexpr size_t capacity = 16;
    bool canCreate(const std::wstring& label) const;
    const std::vector<std::wstring>& names() const { return labels; }
    DraftSnapshot snapshot(size_t index) const;
    bool save(const std::wstring& label, const DraftSnapshot& snapshot);

private:
    std::vector<std::wstring> labels;
    std::array<DraftSnapshot, capacity> snapshots;
};
#endif
