#include "vault.h"
#include <algorithm>
#include <fstream>
#include <new>
#include <utility>
#ifdef COMMONSAFE_PERSISTENT_DRAFT
#include "ntfs-fixture-record.h"
#endif

namespace {
struct BrowseResult {
    std::vector<EntrySummary>& entries;
    bool failed = false;
};

std::string CopyText(const uint8_t* bytes, size_t length)
{
    return length ? std::string(reinterpret_cast<const char*>(bytes), length) : std::string{};
}

void CollectEntry(void* context, const uint8_t* id, const uint8_t* path, size_t pathLength,
                  const uint8_t* title, size_t titleLength) noexcept
{
    auto& result = *static_cast<BrowseResult*>(context);
    if (result.failed) return;
    try {
        EntryId entryId;
        std::copy_n(id, entryId.size(), entryId.begin());
        result.entries.push_back({CopyText(path, pathLength), CopyText(title, titleLength), entryId});
    } catch (...) {
        // Keep C++ exceptions on this side of the ABI.
        result.failed = true;
    }
}

struct DetailsResult {
    EntryDetails details;
    bool failed = false;
};

void CollectDetails(void* context, const uint8_t* username, size_t usernameLength,
                    const uint8_t* url, size_t urlLength) noexcept
{
    auto& result = *static_cast<DetailsResult*>(context);
    try {
        result.details = {CopyText(username, usernameLength), CopyText(url, urlLength)};
    } catch (...) {
        result.failed = true;
    }
}
}

bool Vault::open(const std::filesystem::path& path, const uint8_t* password, size_t size,
                 std::atomic_bool* cancelled)
{
    if (active || (cancelled && cancelled->load())) return false;
    std::ifstream input(path, std::ios::binary | std::ios::ate);
    const std::streamoff length = input.tellg();
    if (length <= 0 || length > static_cast<std::streamoff>(commonsafe_max_database_bytes())) return false;
    try {
        std::vector<uint8_t> database(static_cast<size_t>(length));
        input.seekg(0);
        for (size_t offset = 0; offset < database.size();) {
            if (cancelled && cancelled->load()) return false;
            const auto count = std::min<size_t>(64 * 1024, database.size() - offset);
            if (!input.read(reinterpret_cast<char*>(database.data() + offset),
                            static_cast<std::streamsize>(count))) return false;
            offset += count;
        }
        if ((cancelled && cancelled->load()) ||
            input.peek() != std::char_traits<char>::eof() || input.bad()) return false;
        active = commonsafe_open_cancellable(database.data(), database.size(), password, size, cancelled,
            [](void* context) -> int32_t {
                return context && static_cast<std::atomic_bool*>(context)->load() ? 1 : 0;
            }, &session) == 0;
        if (active) captureCopySource(std::move(database));
        return active;
    } catch (const std::bad_alloc&) {
        return false;
    }
}

void Vault::captureCopySource(std::vector<uint8_t>&& database)
{
    if (!readOnlyRegistration()) return;
    if (constexpr std::array<uint8_t,12> kdbx41{3,217,162,154,103,251,75,181,1,0,4,0};
        database.size() < kdbx41.size() || !std::equal(kdbx41.begin(),kdbx41.end(),database.begin())) return;
    try { sourceCiphertext = std::make_shared<const std::vector<uint8_t>>(std::move(database)); }
    catch (const std::bad_alloc&) { sourceCiphertext.reset(); }
}

std::optional<VaultCopySource> Vault::copySource() const
{
    if (!readOnlyRegistration() || !sourceCiphertext) return {};
    return VaultCopySource{session,sourceCiphertext};
}

void Vault::lock()
{
    if (active) commonsafe_lock(session);
    active = false;
    session = 0;
    sourceCiphertext.reset();
#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
    draft.reset();
#ifdef COMMONSAFE_PERSISTENT_DRAFT
    recoveredDraft = false;
#endif
#endif
}

bool Vault::browse(std::string_view query, std::vector<EntrySummary>& entries) const
{
    entries.clear();
    if (!active) return false;
    BrowseResult result{entries};
    const auto* bytes = reinterpret_cast<const uint8_t*>(query.empty() ? "" : query.data());
    if (commonsafe_visit_entries(session, bytes, query.size(), &result, CollectEntry) == 0 &&
        !result.failed) return true;
    entries.clear();
    return false;
}

bool Vault::details(const EntryId& id, EntryDetails& details) const
{
    details = {};
    if (!active) return false;
    DetailsResult provisional;
    if (commonsafe_details(session, id.data(), &provisional, CollectDetails) != 0 ||
        provisional.failed) return false;
    details = std::move(provisional.details);
    return true;
}

bool Vault::reveal(const EntryId& id, void* context,
                   void (*visit)(void*, const uint8_t*, size_t) noexcept) const
{
#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
    if (syntheticDraft()) return false;
#endif
    return active && commonsafe_reveal(session, id.data(), context, visit) == 0;
}

int32_t Vault::totp(const EntryId& id, uint64_t time, OneTimeCode& code) const
{
    code = {};
#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
    if (!canShowTotp()) return COMMONSAFE_TOTP_ERROR;
#endif
    if (!active) return COMMONSAFE_TOTP_ERROR;
    const auto status = commonsafe_totp(session, id.data(), time, &code,
        [](void* context, const uint8_t* digits, size_t length, uint64_t expiry) noexcept {
            auto& result = *static_cast<OneTimeCode*>(context);
            for (size_t index = 0; index < length; ++index) {
                result.digits[index] = digits[index];
            }
            result.expires = expiry;
        });
    if (status != COMMONSAFE_TOTP_OK) code = {};
    return status;
}


#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
namespace {
int32_t DraftCancelled(void* context)
{
    return context && static_cast<std::atomic_bool*>(context)->load() ? 1 : 0;
}
}

bool Vault::syntheticDraft() const
{
#ifdef COMMONSAFE_PERSISTENT_DRAFT
    if (recoveredDraft) return true;
#endif
    return static_cast<bool>(draft);
}

#ifdef COMMONSAFE_PERSISTENT_DRAFT
#ifdef _WIN32
bool Vault::openOwnedDraft(fixture::Store& store, std::optional<fixture::Commit>& commit,
                           const uint8_t* password, size_t length, std::atomic_bool* cancelled)
{
    if (active || DraftCancelled(cancelled)) return false;
    auto verified = store.LoadApplication();
    if (!verified || !adoptDraft(commonsafe_ntfs_fixture_open_authored(
            verified->snapshot.data(), verified->snapshot.size(), password, length,
            cancelled, DraftCancelled))) return false;
    if (DraftCancelled(cancelled)) {
        lock();
        return false;
    }
    commit = std::move(verified);
    return true;
}
#endif

std::vector<uint8_t> Vault::sealedTestBytes(const DraftSnapshot& snapshot)
{
    std::vector<uint8_t> bytes;
    if (snapshot) {
        if (commonsafe_ntfs_fixture_snapshot(snapshot.get(), &bytes,
                [](void* output, const uint8_t* data, size_t size) noexcept {
                    try {
                        static_cast<std::vector<uint8_t>*>(output)->assign(data, data + size);
                    } catch (...) {
                        // An empty result is never published.
                    }
                }) != 0) bytes.clear();
    }
    return bytes;
}

bool Vault::openSavedTestDraft(const std::vector<uint8_t>& bytes, const uint8_t* password,
                             size_t length, std::atomic_bool* cancelled)
{
    if (active || bytes.empty() || DraftCancelled(cancelled)) return false;
    if (commonsafe_open_cancellable(bytes.data(), bytes.size(), password, length,
                                    cancelled, DraftCancelled, &session) != 0) return false;
    if (commonsafe_can_edit(session) || DraftCancelled(cancelled)) {
        commonsafe_lock(session);
        session = 0;
        return false;
    }
    recoveredDraft = true;
    active = true;
    return true;
}
#endif

bool Vault::adoptDraft(CommonsafeDraftEditor* editor)
{
    if (!editor) return false;
    draft = DraftSession(editor, commonsafe_draft_close);
    session = commonsafe_draft_session(draft.get());
    active = session != 0;
    return active;
}

bool Vault::createDraft(const uint8_t* password, size_t length)
{
    return !active && adoptDraft(commonsafe_draft_create(password, length));
}

bool Vault::openDraft(const DraftSnapshot& snapshot, const uint8_t* password, size_t length,
                      std::atomic_bool* cancelled)
{
    return !active && snapshot &&
        adoptDraft(commonsafe_draft_open(snapshot.get(), password, length, cancelled, DraftCancelled));
}

std::optional<DraftEntryFields> Vault::draftEntryFields(const EntryId& id) const
{
    DraftEntryFields fields{id, session, {}};
    if (!active || !draft ||
        commonsafe_draft_entry_fields(draft.get(), id.data(), &fields.state) != 0) return std::nullopt;
    return fields;
}

bool Vault::revealDraftEmail(const DraftEntryFields& fields, void* context,
                             commonsafe_email_visitor visit) const
{
    return active && draft && fields.session == session && fields.state.email_state != 0 &&
        commonsafe_draft_email_reveal(draft.get(), fields.entry.data(), fields.state.revision,
                                      context, visit) == 0;
}

bool Vault::editDraftEntryFields(const DraftEntryFields& fields, std::optional<bool> favorite,
                                 DraftEmailEdit operation, std::string_view email)
{
    if (!active || !draft || fields.session != session ||
        (operation == DraftEmailEdit::Set ? email.empty() : !email.empty())) return false;
    const CommonsafeEntryFieldEdit edit{
        fields.state.revision, favorite ? (*favorite ? 2u : 1u) : 0u,
        static_cast<uint32_t>(operation),
        email.empty() ? nullptr : reinterpret_cast<const uint8_t*>(email.data()), email.size()
    };
    return commonsafe_draft_entry_fields_apply(draft.get(), fields.entry.data(), &edit) == 0;
}

namespace {
bool DedicatedCustomName(std::string_view name)
{
    // The core owns the standard and passkey reservations. Keep the fields
    // served by dedicated native controls out of this editor as well.
    for (const std::string_view reserved : {"email", "totp seed", "totp settings", "keeagent.settings"}) {
        if (name.size() == reserved.size() &&
            std::equal(name.begin(), name.end(), reserved.begin(), [](char left, char right) {
                return (left >= 'A' && left <= 'Z' ? left + ('a' - 'A') : left) == right;
            })) return true;
    }
    return false;
}
}

std::optional<DraftCustomFields> Vault::draftCustomFields(const EntryId& id) const
{
    const auto target = draftEntryFields(id);
    if (!target) return std::nullopt;
    DraftCustomFields result{*target, {}};
    struct Collection {
        std::vector<DraftCustomField>& fields;
        bool failed = false;
    } output{result.fields};
    const int status = commonsafe_draft_custom_visit(draft.get(), id.data(), &output,
        [](void* context, const uint8_t* name, size_t size, uint32_t protectedValue) noexcept {
            auto& out = *static_cast<Collection*>(context);
            const std::string_view key(reinterpret_cast<const char*>(name), size);
            if (DedicatedCustomName(key)) return;
            try {
                out.fields.push_back({std::string(key), protectedValue != 0});
            } catch (...) { out.failed = true; }
        });
    if (status != 0 || output.failed) return std::nullopt;
    return result;
}

bool Vault::customFieldsCurrent(const DraftCustomFields& expected) const
{
    const auto current = draftCustomFields(expected.target.entry);
    return current && current->target.session == expected.target.session &&
        current->target.state.revision == expected.target.state.revision &&
        current->fields == expected.fields;
}

bool Vault::revealDraftCustom(const DraftCustomFields& expected, std::string_view name,
                              void* context, commonsafe_custom_value_visitor visit) const
{
    return customFieldsCurrent(expected) &&
        std::any_of(expected.fields.begin(), expected.fields.end(),
                    [&](const auto& field) { return field.name == name; }) &&
        commonsafe_draft_custom_reveal(draft.get(), expected.target.entry.data(),
            reinterpret_cast<const uint8_t*>(name.data()), name.size(), context, visit) == 0;
}

bool Vault::editDraftCustom(const DraftCustomFields& expected, commonsafe_custom_operation operation,
                            std::string_view name, std::string_view argument, bool protectedValue)
{
    if (!customFieldsCurrent(expected) || DedicatedCustomName(name) ||
        (operation == COMMONSAFE_CUSTOM_RENAME && DedicatedCustomName(argument))) return false;
    const bool listed = std::any_of(expected.fields.begin(), expected.fields.end(),
                                    [&](const auto& field) { return field.name == name; });
    if (operation == COMMONSAFE_CUSTOM_INSERT ? listed : !listed) return false;
    const CommonsafeCustomEdit edit{
        static_cast<uint32_t>(operation), protectedValue ? 1u : 0u,
        reinterpret_cast<const uint8_t*>(name.data()), name.size(),
        argument.empty() ? nullptr : reinterpret_cast<const uint8_t*>(argument.data()), argument.size()
    };
    return commonsafe_draft_custom_apply(draft.get(), expected.target.entry.data(), &edit, 1) == 0;
}

std::optional<DraftAttachments> Vault::draftAttachments(const EntryId& id) const
{
    const auto target = draftEntryFields(id);
    if (!target) return std::nullopt;
    DraftAttachments result{*target, {}};
    struct Collection {
        std::vector<DraftAttachment>& items;
        bool failed = false;
    } output{result.items};
    const int status = commonsafe_draft_attachment_visit(draft.get(), id.data(), &output,
        [](void* context, const uint8_t* name, size_t size, size_t bytes, uint32_t protectedValue) noexcept {
            auto& out = *static_cast<Collection*>(context);
            try {
                out.items.push_back({CopyText(name, size), bytes, protectedValue != 0});
            } catch (...) { out.failed = true; }
        });
    if (status != 0 || output.failed) return std::nullopt;
    return result;
}

bool Vault::attachmentsCurrent(const DraftAttachments& expected) const
{
    const auto current = draftAttachments(expected.target.entry);
    return current && current->target.session == expected.target.session &&
        current->target.state.revision == expected.target.state.revision &&
        current->items == expected.items;
}

bool Vault::editDraftAttachment(const DraftAttachments& expected, commonsafe_attachment_operation operation,
                                std::string_view name, const uint8_t* data, size_t size)
{
    if (size > draftAttachmentLimit || (size != 0 && !data) ||
        (operation != COMMONSAFE_ATTACHMENT_ADD && operation != COMMONSAFE_ATTACHMENT_REPLACE &&
         operation != COMMONSAFE_ATTACHMENT_REMOVE) ||
        (operation == COMMONSAFE_ATTACHMENT_REMOVE && (data || size)) ||
        !attachmentsCurrent(expected)) return false;
    const auto selected = std::find_if(expected.items.begin(), expected.items.end(),
        [&](const auto& item) { return item.name == name; });
    const bool exists = selected != expected.items.end();
    if ((operation == COMMONSAFE_ATTACHMENT_ADD) == exists) return false;
    const bool protect = operation == COMMONSAFE_ATTACHMENT_ADD ||
        (operation == COMMONSAFE_ATTACHMENT_REPLACE && selected->protectedValue);
    const CommonsafeAttachmentEdit edit{
        static_cast<uint32_t>(operation), protect ? 1u : 0u,
        reinterpret_cast<const uint8_t*>(name.data()), name.size(), data, size
    };
    return commonsafe_draft_attachment_apply(draft.get(), expected.target.entry.data(), &edit, 1) == 0;
}

std::optional<DraftIcons> Vault::draftIcons(const EntryId& id) const
{
    const auto target = draftEntryFields(id);
    if (!target) return std::nullopt;
    CommonsafeIconState selected{};
    if (commonsafe_draft_entry_icon(draft.get(), id.data(), &selected) != 0 ||
        selected.session != target->session || selected.revision != target->state.revision ||
        selected.kind > COMMONSAFE_ICON_CUSTOM) return std::nullopt;
    DraftIcons result{*target, {static_cast<commonsafe_icon_kind>(selected.kind), selected.built_in, {}}, {}};
    std::copy_n(selected.custom, result.current.custom.size(), result.current.custom.begin());
    struct Collection {
        std::vector<EntryId>& ids;
        bool failed = false;
    } output{result.custom};
    if (commonsafe_draft_custom_icon_visit(draft.get(), &output,
        [](void* context, const uint8_t* id) noexcept {
            auto& out = *static_cast<Collection*>(context);
            try {
                EntryId custom{};
                std::copy_n(id, custom.size(), custom.begin());
                out.ids.push_back(custom);
            } catch (...) { out.failed = true; }
        }) != 0 || output.failed) return std::nullopt;
    return result;
}

bool Vault::editDraftIcon(const DraftIcons& expected, const DraftIconChoice& choice)
{
    const auto current = draftIcons(expected.target.entry);
    if (!current || current->target.session != expected.target.session ||
        current->target.state.revision != expected.target.state.revision ||
        !(current->current == expected.current) || current->custom != expected.custom ||
        (choice.kind == COMMONSAFE_ICON_CUSTOM &&
         std::find(current->custom.begin(), current->custom.end(), choice.custom) == current->custom.end())) return false;
    CommonsafeIconState edit{};
    edit.session = current->target.session;
    edit.revision = current->target.state.revision;
    edit.kind = choice.kind;
    edit.built_in = choice.builtIn;
    std::copy(choice.custom.begin(), choice.custom.end(), edit.custom);
    return commonsafe_draft_entry_icon_apply(draft.get(), expected.target.entry.data(), &edit) == 0;
}

namespace {
bool ReadDraftHierarchy(const CommonsafeDraftEditor* draft, DraftOrganization& result)
{
    struct Collection {
        DraftOrganization& data;
        bool failed = false;
    } output{result};
    return commonsafe_draft_hierarchy_visit(draft, &output,
        [](void* context, uint32_t kind, const uint8_t* id, const uint8_t* parent,
           const uint8_t* previous, const uint8_t* name, size_t size) noexcept {
            auto& out = *static_cast<Collection*>(context);
            auto& data = out.data;
            EntryId uuid{};
            std::copy_n(id, uuid.size(), uuid.begin());
            try {
                if (kind == COMMONSAFE_HIERARCHY_GROUP) {
                    DraftGroup group{uuid, {}, CopyText(name, size), parent == nullptr};
                    if (parent) std::copy_n(parent, group.parent.size(), group.parent.begin());
                    data.groups.push_back(std::move(group));
                } else if (uuid == data.target.entry && parent) {
                    std::copy_n(parent, data.parent.size(), data.parent.begin());
                    if (previous) std::copy_n(previous, data.previousParent.size(), data.previousParent.begin());
                }
            } catch (...) { out.failed = true; }
        }) == 0 && !output.failed;
}
}

std::optional<DraftOrganization> Vault::draftOrganization(const EntryId& id) const
{
    const auto target = draftEntryFields(id);
    if (!target) return std::nullopt;
    DraftOrganization result{};
    result.target = *target;
    struct Collection {
        DraftOrganization& data;
        bool failed = false;
    } output{result};
    if (!ReadDraftHierarchy(draft.get(), result) ||
        commonsafe_draft_classification_visit(draft.get(), COMMONSAFE_TAG_ENTRY, id.data(), &output,
        [](void* context, const uint8_t* source, const uint8_t* name, size_t size) noexcept {
            auto& out = *static_cast<Collection*>(context);
            EntryId uuid{};
            std::copy_n(source, uuid.size(), uuid.begin());
            try {
                if (uuid == out.data.target.entry) out.data.direct.push_back(CopyText(name, size));
                else out.data.inherited.push_back({uuid, CopyText(name, size)});
            } catch (...) { out.failed = true; }
        },
        [](void* context, uint32_t state, int64_t seconds) noexcept {
            auto& data = static_cast<Collection*>(context)->data;
            data.expiry = state;
            data.expirySeconds = seconds;
        }) != 0 || output.failed ||
        result.parent == EntryId{}) return std::nullopt;
    return result;
}

bool Vault::organizationCurrent(const DraftOrganization& expected) const
{
    const auto current = draftOrganization(expected.target.entry);
    // Hierarchy edits do not increment the entry revision. Compare the actual
    // hierarchy and inherited tags as well as the session and entry revision.
    return current && current->target.session == expected.target.session &&
        current->target.state.revision == expected.target.state.revision &&
        current->parent == expected.parent && current->previousParent == expected.previousParent &&
        current->groups == expected.groups && current->direct == expected.direct &&
        current->inherited == expected.inherited && current->expiry == expected.expiry &&
        current->expirySeconds == expected.expirySeconds;
}

bool Vault::editDraftClassification(const DraftOrganization& expected,
                                     std::optional<std::vector<std::string>> tags,
                                     commonsafe_expiry_operation expiry, int64_t seconds)
{
    if (!organizationCurrent(expected)) return false;
    std::vector<CommonsafeTagText> values;
    if (tags) {
        if (tags->size() > 32 || std::any_of(tags->begin(), tags->end(), [](const auto& value) {
                return value.empty() || value.size() > 128 || value == "Favorite";
            })) return false;
        const auto favorite = std::find(expected.direct.begin(), expected.direct.end(), "Favorite");
        if (favorite != expected.direct.end()) {
            if (tags->size() == 32 || std::find(favorite + 1, expected.direct.end(), "Favorite") != expected.direct.end())
                return false;
            const auto position = static_cast<size_t>(favorite - expected.direct.begin());
            tags->insert(tags->begin() + std::min<size_t>(position, tags->size()), "Favorite");
        }
        for (const auto& value : *tags) {
            values.push_back({reinterpret_cast<const uint8_t*>(value.data()), value.size()});
        }
    }
    const CommonsafeClassificationEdit edit{
        tags ? 1u : 0u, static_cast<uint32_t>(expiry), seconds, values.data(), values.size()
    };
    return commonsafe_draft_classification_apply(draft.get(), COMMONSAFE_TAG_ENTRY,
        expected.target.entry.data(), &edit) == 0;
}

bool Vault::editDraftGroup(const DraftOrganization& expected, commonsafe_group_operation operation,
                           const EntryId& group, const EntryId& newId, std::string_view name)
{
    if (!organizationCurrent(expected) ||
        (operation != COMMONSAFE_GROUP_CREATE && operation != COMMONSAFE_GROUP_RENAME &&
         operation != COMMONSAFE_GROUP_MOVE_ENTRY) ||
        std::none_of(expected.groups.begin(), expected.groups.end(),
                     [&](const auto& item) { return item.id == group; })) return false;
    const auto& id = operation == COMMONSAFE_GROUP_MOVE_ENTRY ? expected.target.entry :
        operation == COMMONSAFE_GROUP_CREATE ? newId : group;
    CommonsafeGroupEdit edit{};
    edit.operation = operation;
    std::copy(id.begin(), id.end(), edit.id);
    if (operation != COMMONSAFE_GROUP_RENAME) std::copy(group.begin(), group.end(), edit.parent);
    edit.name = reinterpret_cast<const uint8_t*>(name.data());
    edit.name_len = name.size();
    return commonsafe_draft_hierarchy_apply(draft.get(), &edit, 1) == 0;
}

std::optional<DraftHistory> Vault::draftHistory(const EntryId& id) const
{
    const auto target = draftEntryFields(id);
    if (!target) return std::nullopt;
    DraftHistory result{*target, {}};
    struct Collection {
        DraftHistory& history;
        CommonsafeHistoryUsage usage{};
        bool failed = false;
    } output{result};
    const auto status = commonsafe_draft_history_inventory(draft.get(), id.data(), &output,
        [](void* context, const CommonsafeHistoryUsage* usage) noexcept {
            static_cast<Collection*>(context)->usage = *usage;
        },
        [](void* context, size_t position, uint32_t hasDate, int64_t timestamp) noexcept {
            auto& out = *static_cast<Collection*>(context);
            try {
                out.history.versions.push_back({position, hasDate ? std::optional<int64_t>(timestamp) : std::nullopt});
            } catch (...) { out.failed = true; }
        });
    const auto& usage = output.usage;
    if (status != 0 || output.failed || usage.revision != target->state.revision ||
        !std::equal(id.begin(), id.end(), usage.entry_id) ||
        usage.entry_versions != result.versions.size()) return std::nullopt;
    result.entryLimit = usage.entry_limit;
    result.vaultCount = usage.vault_versions;
    result.vaultLimit = usage.vault_limit;
    result.captureAvailable = usage.next_capture_fits != 0;
    return result;
}

int32_t Vault::editDraftHistory(const DraftHistory& expected, size_t position, bool remove)
{
    const auto current = draftHistory(expected.target.entry);
    if (!current || current->target.session != expected.target.session ||
        current->target.state.revision != expected.target.state.revision ||
        current->versions != expected.versions ||
        std::none_of(current->versions.begin(), current->versions.end(),
                     [&](const auto& row) { return row.position == position; })) return COMMONSAFE_HISTORY_REFUSED;
    CommonsafeHistorySelection selection{};
    std::copy(expected.target.entry.begin(), expected.target.entry.end(), selection.entry_id);
    selection.session = expected.target.session;
    selection.revision = expected.target.state.revision;
    selection.position = position;
    selection.count = expected.versions.size();
    return remove ? commonsafe_draft_history_remove_selected(draft.get(), &selection)
                  : commonsafe_draft_history_restore_selected(draft.get(), &selection);
}

std::optional<DraftRecycleBin> Vault::draftRecycleBin() const
{
    if (!active || !draft) return std::nullopt;
    DraftRecycleBin result{session, {}, {}, {}};
    struct Collection {
        DraftRecycleBin& bin;
        bool failed = false;
    } output{result};
    if (commonsafe_draft_recycle_visit(draft.get(), &output,
        [](void* context, uint64_t revision, const uint8_t* id, const uint8_t* previous,
           const uint8_t* title, size_t length) noexcept {
            auto& out = *static_cast<Collection*>(context);
            if (out.bin.revision && *out.bin.revision != revision) {
                out.failed = true;
                return;
            }
            out.bin.revision = revision;
            try {
                DraftRecycledEntry entry{};
                std::copy_n(id, entry.id.size(), entry.id.begin());
                if (previous) std::copy_n(previous, entry.previousParent.size(), entry.previousParent.begin());
                entry.title = CopyText(title, length);
                out.bin.entries.push_back(std::move(entry));
            } catch (...) { out.failed = true; }
        }) != 0 || output.failed) return std::nullopt;
    DraftOrganization hierarchy{};
    if (!ReadDraftHierarchy(draft.get(), hierarchy)) return std::nullopt;
    result.groups = std::move(hierarchy.groups);
    return result;
}

bool Vault::restoreDraftRecycled(const DraftRecycleBin& expected, const EntryId& id)
{
    const auto current = draftRecycleBin();
    if (!current || current->session != expected.session || !current->revision ||
        current->revision != expected.revision || current->entries != expected.entries ||
        current->groups != expected.groups) return false;
    const auto entry = std::find_if(current->entries.begin(), current->entries.end(),
        [&](const auto& row) { return row.id == id; });
    if (entry == current->entries.end() ||
        std::none_of(current->groups.begin(), current->groups.end(),
                     [&](const auto& group) { return group.id == entry->previousParent; })) return false;
    return commonsafe_draft_recycle_restore(draft.get(), expected.session, *expected.revision, id.data()) == 0;
}

bool Vault::recycleDraftEntry(const DraftEntryFields& expected)
{
    const auto current = draftEntryFields(expected.entry);
    return current && current->session == expected.session && current->state.revision == expected.state.revision &&
        deleteDraftEntry(expected.entry);
}

bool Vault::editDraftTotp(const EntryId& id, std::optional<std::string_view> uri)
{
    return draft && (!uri || !uri->empty()) && commonsafe_draft_edit_totp(draft.get(), id.data(),
        uri ? reinterpret_cast<const uint8_t*>(uri->data()) : nullptr, uri ? uri->size() : 0) == 0;
}

bool Vault::canShowTotp() const
{
    return active && (!syntheticDraft() || static_cast<bool>(draft));
}

bool Vault::editDraftFields(const EntryId& id, std::string_view username, std::string_view url,
                            std::string_view notes, std::optional<std::string_view> replacement)
{
    const auto bytes = [](std::string_view text) {
        return reinterpret_cast<const uint8_t*>(text.data());
    };
    return draft && commonsafe_draft_edit_fields(draft.get(), id.data(),
        bytes(username), username.size(), bytes(url), url.size(), bytes(notes), notes.size(),
        replacement ? bytes(*replacement) : nullptr, replacement ? replacement->size() : 0) == 0;
}

bool Vault::draftNotes(const EntryId& id, void* context,
                       void (*visit)(void*, const uint8_t*, size_t) noexcept) const
{
    return draft && commonsafe_draft_notes(draft.get(), id.data(), context, visit) == 0;
}

bool Vault::generateDraftPassword(void* context,
                                  void (*visit)(void*, const uint8_t*, size_t) noexcept) const
{
    return draft && commonsafe_generate_password(session, 24, context, visit) == 0;
}

bool Vault::addDraftEntry(std::string_view title)
{
    return draft && commonsafe_draft_add(draft.get(), reinterpret_cast<const uint8_t*>(title.data()),
                                       title.size()) == 0;
}

bool Vault::renameDraftEntry(const EntryId& id, std::string_view title)
{
    return draft && commonsafe_edit_entry(session, id.data(), COMMONSAFE_FIELD_TITLE,
        reinterpret_cast<const uint8_t*>(title.data()), title.size()) == 0;
}

bool Vault::deleteDraftEntry(const EntryId& id)
{
    return draft && commonsafe_draft_delete(draft.get(), id.data()) == 0;
}

DraftSnapshot Vault::sealDraft(const DraftSession& editor, std::atomic_bool* cancelled)
{
    if (!editor) return {};
    auto* snapshot = commonsafe_draft_save(editor.get(), cancelled, DraftCancelled);
    if (!snapshot) return {};
    return DraftSnapshot(snapshot, commonsafe_draft_snapshot_close);
}

bool DraftLibrary::canCreate(const std::wstring& label) const
{
    return labels.size() < capacity && !label.empty() && label.size() <= 64 &&
        label.front() != L' ' && label.back() != L' ' &&
        std::none_of(label.begin(), label.end(), [](wchar_t ch) { return ch < L' ' || ch == 127; }) &&
        std::find(labels.begin(), labels.end(), label) == labels.end();
}

DraftSnapshot DraftLibrary::snapshot(size_t index) const
{
    return index < labels.size() ? snapshots[index] : DraftSnapshot{};
}

bool DraftLibrary::save(const std::wstring& label, const DraftSnapshot& snapshot)
{
    if (!snapshot) return false;
    const auto found = std::find(labels.begin(), labels.end(), label);
    if (found != labels.end()) {
        snapshots[static_cast<size_t>(found - labels.begin())] = snapshot;
        return true;
    }
    if (!canCreate(label)) return false;
    labels.push_back(label);
    snapshots[labels.size() - 1] = snapshot;
    return true;
}
#endif
