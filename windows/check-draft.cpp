#include "vault.h"
#include <algorithm>
#include <iterator>
#include <fstream>
#include <iostream>
#include <stdexcept>
#ifdef COMMONSAFE_PERSISTENT_DRAFT
#include "ntfs-fixture-record.h"
#endif
#if defined(_WIN32) && defined(COMMONSAFE_PERSISTENT_DRAFT)
#include <windows.h>
#include <objbase.h>
#include "ntfs-fixture-store.h"
#endif

#ifdef COMMONSAFE_EXPERIMENTAL_DRAFT
namespace {
void Require(bool ok, const char* description)
{
    if (!ok) throw std::runtime_error(description);
}

void CheckDraftMetadata(const uint8_t* key, size_t size)
{
    Vault editor;
    Require(editor.createDraft(key, size) && editor.addDraftEntry("Email and favorite"), "create metadata entry");
    std::vector<EntrySummary> rows;
    Require(editor.browse("", rows) && rows.size() == 1, "select metadata entry");
    const auto id = rows[0].id;
    const auto empty = editor.draftEntryFields(id);
    Require(empty && empty->state.email_state == 0 && empty->state.favorite == 0, "initial metadata state");
    constexpr std::string_view oldEmail = "original@example.invalid";
    constexpr std::string_view newEmail = "updated@example.invalid";
    constexpr uint8_t emailKey[] = {'E', 'm', 'a', 'i', 'l'};
    const CommonsafeCustomEdit protectedEmail{
        COMMONSAFE_CUSTOM_INSERT, 1, emailKey, sizeof(emailKey),
        reinterpret_cast<const uint8_t*>(oldEmail.data()), oldEmail.size()
    };
    Require(commonsafe_draft_custom_apply(editor.draftSession().get(), id.data(), &protectedEmail, 1) == 0,
            "seed protected synthetic email");
    auto current = editor.draftEntryFields(id);
    Require(current && current->state.email_state == 2, "inspect protected email");
    Require(!editor.editDraftEntryFields(*empty, true, DraftEmailEdit::Keep), "stale metadata accepted");
    const auto original = Vault::sealDraft(editor.draftSession(), nullptr);
    Require(static_cast<bool>(original), "seal original metadata");
#ifdef COMMONSAFE_PERSISTENT_DRAFT
    const auto originalBytes = Vault::sealedTestBytes(original);
    Require(!originalBytes.empty(), "read original sealed metadata bytes");
#endif
    Require(editor.editDraftEntryFields(*current, true, DraftEmailEdit::Set, newEmail), "set favorite and replace email");
    const auto updated = editor.draftEntryFields(id);
    Require(updated && updated->state.email_state == 2 && updated->state.favorite == 1,
            "email protection and favorite should persist");
    Require(editor.editDraftEntryFields(*updated, true, DraftEmailEdit::Set, newEmail) &&
            editor.draftEntryFields(id)->state.revision == updated->state.revision, "metadata no-op changed revision");

    struct Capture {
        std::string_view expected;
        int calls = 0;
        bool matches = false;
    };
    const auto receive = [](void* context, const uint8_t* data, size_t length) noexcept {
        auto& result = *static_cast<Capture*>(context);
        ++result.calls;
        result.matches = length != 0 && std::string_view(reinterpret_cast<const char*>(data), length) == result.expected;
    };
    Capture values{newEmail};
    Require(!editor.revealDraftEmail(*current, &values, receive) && values.calls == 0, "stale email revealed");
    Require(editor.revealDraftEmail(*updated, &values, receive) && values.calls == 1 && values.matches,
            "selected replacement email not revealed");
    const auto saved = Vault::sealDraft(editor.draftSession(), nullptr);
    editor.lock();
    Require(!editor.draftEntryFields(id) && !editor.revealDraftEmail(*updated, &values, receive) &&
            !editor.editDraftEntryFields(*updated, false, DraftEmailEdit::Remove),
            "locked editor exposed metadata");
    Require(editor.openDraft(saved, key, size), "reopen edited metadata");
    current = editor.draftEntryFields(id);
    Require(current && current->state.favorite == 1 && current->state.email_state == 2,
            "reopened metadata missing or protection changed");
    Require(!editor.editDraftEntryFields(*updated, false, DraftEmailEdit::Remove), "prior session metadata accepted");
    values = Capture{newEmail};
    Require(editor.revealDraftEmail(*current, &values, receive) && values.matches, "replacement did not survive reopen");
    Require(editor.editDraftEntryFields(*current, false, DraftEmailEdit::Remove), "remove email and clear favorite");
    const auto removed = Vault::sealDraft(editor.draftSession(), nullptr);
    editor.lock();
    Require(editor.openDraft(removed, key, size), "reopen after email removal");
    current = editor.draftEntryFields(id);
    Require(current && current->state.favorite == 0 && current->state.email_state == 0 &&
            !editor.revealDraftEmail(*current, &values, receive), "removed metadata survived reopen");

    Vault prior;
    Require(prior.openDraft(original, key, size), "older snapshot can still open");
    current = prior.draftEntryFields(id);
    values = Capture{oldEmail};
    Require(current && current->state.favorite == 0 && current->state.email_state == 2 &&
            prior.revealDraftEmail(*current, &values, receive) && values.matches, "older metadata changed");
#ifdef COMMONSAFE_PERSISTENT_DRAFT
    Require(Vault::sealedTestBytes(original) == originalBytes, "older ciphertext changed");
    Vault reader;
    Require(reader.openSavedTestDraft(originalBytes, key, size) && !reader.draftEntryFields(id) &&
            !reader.revealDraftEmail(*current, &values, receive) &&
            !reader.editDraftEntryFields(*current, true, DraftEmailEdit::Keep),
            "read-only editor exposed metadata controls");
#endif
    std::cout << "PASS selected email and favorite, protection, stale and locked refusal, save and reopen\n";
}

void CheckDraftOrganization(const uint8_t* key, size_t size)
{
    Vault editor;
    Require(editor.createDraft(key, size) && editor.addDraftEntry("Organization entry"), "create organization entry");
    std::vector<EntrySummary> entries;
    Require(editor.browse("", entries) && entries.size() == 1, "browse organization entry");
    const auto id = entries[0].id;
    const auto read = [&] {
        const auto data = editor.draftOrganization(id);
        Require(data.has_value(), "inspect organization");
        return *data;
    };
    const auto initial = read();
    const auto root = initial.parent;
    const EntryId group{17}, sibling{29};
    Require(initial.groups.size() == 1 && initial.groups[0].root && initial.groups[0].id == root,
            "root hierarchy");
    const auto original = Vault::sealDraft(editor.draftSession(), nullptr);
    Require(static_cast<bool>(original), "seal original organization snapshot");
#ifdef COMMONSAFE_PERSISTENT_DRAFT
    const auto retained = Vault::sealedTestBytes(original);
    Require(!retained.empty(), "read original ciphertext");
#endif
    Require(editor.editDraftGroup(initial, COMMONSAFE_GROUP_CREATE, root, group, "Duplicate"),
            "create subgroup");
    Require(!editor.editDraftGroup(initial, COMMONSAFE_GROUP_CREATE, root, sibling, "Duplicate"),
            "old hierarchy accepted despite unchanged core revision");
    Require(editor.editDraftGroup(read(), COMMONSAFE_GROUP_CREATE, root, sibling, "Duplicate"),
            "create duplicate group label with distinct UUID");
    Require(!editor.editDraftGroup(read(), COMMONSAFE_GROUP_RENAME, root, {}, "Forbidden"),
            "root rename accepted");
    Require(editor.editDraftGroup(read(), COMMONSAFE_GROUP_RENAME, group, {}, "Renamed"),
            "rename selected group");
    Require(editor.editDraftGroup(read(), COMMONSAFE_GROUP_MOVE_ENTRY, group), "move to selected exact group");
    auto model = read();
    Require(model.parent == group && model.previousParent == root, "move or previous parent differs");

    const uint8_t tag[] = {'F','a','m','i','l','y'};
    const CommonsafeTagText item{tag, sizeof(tag)};
    const CommonsafeClassificationEdit groupTag{1, COMMONSAFE_EXPIRY_KEEP, 0, &item, 1};
    Require(commonsafe_draft_classification_apply(editor.draftSession().get(), COMMONSAFE_TAG_GROUP,
            group.data(), &groupTag) == 0, "seed group tag");
    Require(!editor.editDraftClassification(model, std::nullopt, COMMONSAFE_EXPIRY_DISABLE),
            "stale inherited inventory accepted");
    model = read();
    Require(model.direct.empty() && model.inherited == std::vector<DraftInheritedTag>{{group, "Family"}},
            "inherited tag source");
    Require(editor.editDraftEntryFields(model.target, true, DraftEmailEdit::Keep), "set dedicated Favorite");
    Require(!editor.editDraftClassification(model, std::nullopt, COMMONSAFE_EXPIRY_DISABLE),
            "stale revision accepted");
    model = read();
    constexpr int64_t instant = 1893499445;
    Require(!editor.editDraftClassification(model, std::vector<std::string>{"Favorite"}, COMMONSAFE_EXPIRY_KEEP),
            "generic Favorite tag accepted");
    Require(!editor.editDraftClassification(model, std::vector<std::string>{"duplicate", "duplicate"}, COMMONSAFE_EXPIRY_KEEP),
            "duplicate tag replacement accepted");
    Require(editor.editDraftClassification(model, std::vector<std::string>{"Inbox", "Family"},
            COMMONSAFE_EXPIRY_SET_ENABLED, instant), "set direct tags and UTC expiry");
    auto enabled = read();
    Require(enabled.expiry == COMMONSAFE_EXPIRY_ENABLED && enabled.expirySeconds == instant &&
            enabled.direct == std::vector<std::string>{"Favorite", "Inbox", "Family"} &&
            enabled.inherited == model.inherited, "classification did not retain Favorite or exact UTC instant");
    Require(editor.editDraftClassification(enabled, std::nullopt, COMMONSAFE_EXPIRY_DISABLE), "set Never");
    auto never = read();
    Require(never.expiry == COMMONSAFE_EXPIRY_DISABLED && never.expirySeconds == instant, "Never erased retained expiry");
    const auto saved = Vault::sealDraft(editor.draftSession(), nullptr);
    editor.lock();
    Require(!editor.draftOrganization(id) &&
            !editor.editDraftClassification(never, std::nullopt, COMMONSAFE_EXPIRY_DISABLE), "locked editor accepted");
    Require(editor.openDraft(saved, key, size), "encrypted reopen");
    const auto reopened = read();
    Require(reopened.expiry == never.expiry && reopened.expirySeconds == instant &&
            reopened.direct == never.direct && reopened.inherited == never.inherited &&
            reopened.groups == never.groups && reopened.parent == group && reopened.previousParent == root,
            "encrypted reopen lost organization");
    Require(!editor.editDraftGroup(never, COMMONSAFE_GROUP_MOVE_ENTRY, root), "stale session accepted");
#ifdef COMMONSAFE_PERSISTENT_DRAFT
    Require(Vault::sealedTestBytes(original) == retained, "original organization ciphertext changed");
    Vault reader;
    Require(reader.openSavedTestDraft(retained, key, size) && !reader.draftOrganization(id) &&
            !reader.editDraftClassification(initial, std::nullopt, COMMONSAFE_EXPIRY_DISABLE) &&
            !reader.editDraftGroup(initial, COMMONSAFE_GROUP_RENAME, root, {}, "Forbidden"),
            "read-only organization accepted");
#endif
    std::cout << "PASS draft hierarchy, exact UUIDs, direct and inherited tags, retained UTC expiry and encrypted reopen\n";
}

void CheckDraftCustomFields(const uint8_t* key, size_t size)
{
    Vault editor;
    Require(editor.createDraft(key, size) && editor.addDraftEntry("Custom field entry"), "create custom field entry");
    std::vector<EntrySummary> entries;
    Require(editor.browse("", entries) && entries.size() == 1, "select custom field entry");
    const auto id = entries[0].id;
    const auto read = [&] {
        auto fields = editor.draftCustomFields(id);
        Require(fields.has_value(), "inspect custom fields");
        return *fields;
    };
    constexpr std::string_view field = u8"Cafe\u0301 \u6771\u4EAC";
    constexpr std::string_view renamed = u8"\u9375 \U0001F512";
    constexpr std::string_view value = u8" \u4FDD\u8B77\n\U0001F512 ";
    auto initial = read();
    Require(initial.fields.empty(), "new entry has no custom fields");
    struct Received {
        std::string_view expected;
        int calls = 0;
        bool matches = false;
    };
    const auto receive = [](void* context, const uint8_t* bytes, size_t count) noexcept {
        auto& result = *static_cast<Received*>(context);
        ++result.calls;
        result.matches = count == 0 ? result.expected.empty() :
            std::string_view(reinterpret_cast<const char*>(bytes), count) == result.expected;
    };
    const auto edit = [&](const DraftCustomFields& expected, commonsafe_custom_operation operation,
                          std::string_view name, std::string_view argument, bool protect = false) {
        return editor.editDraftCustom(expected, operation, name, argument, protect);
    };

    constexpr std::string_view reserved[] = {"eMaIl", "TOTP Seed", "KeeAgent.settings", "Title",
        "TimeOtp-Secret", "KPEX_PASSKEY_PRIVATE_KEY", "kpex_passkey_future"};
    for (const auto name : reserved) {
        Require(!edit(initial, COMMONSAFE_CUSTOM_INSERT, name, "fictional marker", true),
                "accepted a reserved custom field");
    }
    Require(read().target.state.revision == initial.target.state.revision && read().fields.empty(),
            "reserved insertion changed the draft");
    Require(editor.editDraftEntryFields(initial.target, std::nullopt, DraftEmailEdit::Set, "dedicated@example.invalid"),
            "seed dedicated email");
    auto empty = read();
    Require(empty.fields.empty() && empty.target.state.email_state == 1, "dedicated email present in generic list");
    Require(edit(empty, COMMONSAFE_CUSTOM_INSERT, field, "", true), "add protected Unicode field with an empty value");
    auto inserted = read();
    Require(inserted.fields == std::vector<DraftCustomField>{{std::string(field), true}}, "name or protection changed");
    Received result{""};
    Require(!editor.revealDraftCustom(empty, field, &result, receive) && result.calls == 0, "stale metadata revealed");
    Require(!editor.revealDraftCustom(inserted, u8"Caf\u00E9 \u6771\u4EAC", &result, receive) && result.calls == 0,
            "normalized name aliased the exact selected key");
    Require(editor.revealDraftCustom(inserted, field, &result, receive) && result.calls == 1 && result.matches,
            "empty value was confused with absence");
    const auto original = Vault::sealDraft(editor.draftSession(), nullptr);
    Require(static_cast<bool>(original), "seal original custom fields");
#ifdef COMMONSAFE_PERSISTENT_DRAFT
    const auto originalBytes = Vault::sealedTestBytes(original);
    Require(!originalBytes.empty(), "read original encrypted snapshot");
#endif
    for (const auto name : reserved) {
        Require(!edit(inserted, COMMONSAFE_CUSTOM_RENAME, field, name), "renamed to a reserved custom field");
    }
    Require(!edit(empty, COMMONSAFE_CUSTOM_DELETE, field, ""), "stale removal accepted");
    Require(read().target.state.revision == inserted.target.state.revision && read().fields == inserted.fields,
            "invalid edits changed the draft");
    Require(edit(inserted, COMMONSAFE_CUSTOM_REPLACE, field, value, false), "replace value and set protection");
    auto updated = read();
    Require(updated.fields == std::vector<DraftCustomField>{{std::string(field), false}}, "protection choice lost");
    Require(edit(updated, COMMONSAFE_CUSTOM_REPLACE, field, value, false) &&
            read().target.state.revision == updated.target.state.revision, "no-op changed revision");
    Require(edit(updated, COMMONSAFE_CUSTOM_RENAME, field, renamed), "rename exact selected field");
    auto afterRename = read();
    Require(afterRename.fields == std::vector<DraftCustomField>{{std::string(renamed), false}}, "rename changed protection");
    const auto changed = Vault::sealDraft(editor.draftSession(), nullptr);
    editor.lock();
    Require(!editor.draftCustomFields(id) && !editor.revealDraftCustom(afterRename, renamed, &result, receive) &&
            !edit(afterRename, COMMONSAFE_CUSTOM_DELETE, renamed, ""), "locked session accepted");
    Require(editor.openDraft(changed, key, size), "encrypted reopen");
    auto reopened = read();
    result = Received{value};
    Require(reopened.fields == afterRename.fields &&
            editor.revealDraftCustom(reopened, renamed, &result, receive) && result.calls == 1 && result.matches,
            "Unicode or multiline value changed across rename and reopen");
    Require(!edit(afterRename, COMMONSAFE_CUSTOM_DELETE, renamed, ""), "previous session selection accepted");
    Require(edit(reopened, COMMONSAFE_CUSTOM_DELETE, renamed, ""), "remove exact selected field");
    auto afterRemove = read();
    Require(afterRemove.fields.empty() && !editor.revealDraftCustom(afterRemove, renamed, &result, receive),
            "removed field still exists");
    const auto removed = Vault::sealDraft(editor.draftSession(), nullptr);
    editor.lock();
    Require(editor.openDraft(removed, key, size) && read().fields.empty(), "removed field survived encrypted reopen");

    Vault earlier;
    Require(earlier.openDraft(original, key, size), "older encrypted copy still opens");
    auto prior = earlier.draftCustomFields(id);
    result = Received{""};
    Require(prior && prior->fields == inserted.fields &&
            earlier.revealDraftCustom(*prior, field, &result, receive) && result.calls == 1 && result.matches,
            "previous protected empty field changed");
#ifdef COMMONSAFE_PERSISTENT_DRAFT
    Require(Vault::sealedTestBytes(original) == originalBytes, "previous custom-field ciphertext changed");
    Vault readonly;
    Require(readonly.openSavedTestDraft(originalBytes, key, size) && !readonly.draftCustomFields(id) &&
            !readonly.revealDraftCustom(*prior, field, &result, receive) &&
            !readonly.editDraftCustom(*prior, COMMONSAFE_CUSTOM_DELETE, field, "", false),
            "read-only snapshot allowed custom field operations");
#endif
    std::cout << "PASS exact custom names and values, protection, reserved and stale refusal, encrypted reopen and backup\n";
}

void CheckDraftAttachments(const uint8_t* key, size_t size)
{
    Vault editor;
    Require(editor.createDraft(key, size) && editor.addDraftEntry("Attachment entry"), "create attachment entry");
    std::vector<EntrySummary> entries;
    Require(editor.browse("", entries) && entries.size() == 1, "select attachment entry");
    const auto id = entries[0].id;
    const auto read = [&] {
        const auto inventory = editor.draftAttachments(id);
        Require(inventory.has_value(), "inspect attachments");
        return *inventory;
    };
    const auto equalBytes = [&](Vault& vault, std::string_view name, const std::vector<uint8_t>& wanted) {
        struct Check { const std::vector<uint8_t>& expected; bool matched = false; } result{wanted};
        return commonsafe_draft_attachment_read(vault.draftSession().get(), id.data(),
            reinterpret_cast<const uint8_t*>(name.data()), name.size(), &result,
            [](void* context, const uint8_t* bytes, size_t length) noexcept {
                auto& check = *static_cast<Check*>(context);
                check.matched = length == check.expected.size() &&
                    (!length || std::equal(check.expected.begin(), check.expected.end(), bytes));
            }) == 0 && result.matched;
    };
    const auto edit = [&](const DraftAttachments& expected, commonsafe_attachment_operation operation,
                          std::string_view name, const std::vector<uint8_t>& bytes = {}) {
        return editor.editDraftAttachment(expected, operation, name,
            bytes.empty() ? nullptr : bytes.data(), bytes.size());
    };

    const std::vector<uint8_t> original{0, 255, 13, 0, 42}, replacement{255, 1, 0, 20, 19};
    const std::vector<uint8_t> extra(draftAttachmentLimit + 1);
    constexpr std::string_view name = u8"\u7D20\u6750.bin";
    constexpr std::string_view keep = "Other.bin";
    const auto empty = read();
    Require(empty.items.empty(), "new entry already has attachments");
    Require(!edit(empty, COMMONSAFE_ATTACHMENT_ADD, "oversized.bin", extra) &&
            !edit(empty, COMMONSAFE_ATTACHMENT_ADD, "bad/name", original) &&
            !edit(empty, COMMONSAFE_ATTACHMENT_REPLACE, name, original), "invalid attachment accepted");
    Require(read().target.state.revision == empty.target.state.revision, "rejected attachment changed revision");
    Require(edit(empty, COMMONSAFE_ATTACHMENT_ADD, name, original), "add first exact binary");
    Require(!edit(empty, COMMONSAFE_ATTACHMENT_ADD, keep, original), "stale attachment inventory accepted");
    Require(edit(read(), COMMONSAFE_ATTACHMENT_ADD, keep, original), "add separate named binary");
    auto priorMetadata = read();
    Require(priorMetadata.items == std::vector<DraftAttachment>{{std::string(keep), original.size(), true},
            {std::string(name), original.size(), true}}, "attachment metadata differs");
    Require(!edit(priorMetadata, COMMONSAFE_ATTACHMENT_ADD, "other.bin", original), "case duplicate accepted");
    Require(equalBytes(editor, name, original) && equalBytes(editor, keep, original), "first payload read differs");
    const auto first = Vault::sealDraft(editor.draftSession(), nullptr);
    Require(static_cast<bool>(first), "seal attachment original");
#ifdef COMMONSAFE_PERSISTENT_DRAFT
    const auto firstBytes = Vault::sealedTestBytes(first);
    Require(!firstBytes.empty(), "inspect encrypted attachment original");
#endif
    Require(edit(priorMetadata, COMMONSAFE_ATTACHMENT_REPLACE, name, original) &&
            read().target.state.revision == priorMetadata.target.state.revision, "identical replacement created edit");
    Require(edit(priorMetadata, COMMONSAFE_ATTACHMENT_REPLACE, name, replacement) &&
            equalBytes(editor, name, replacement) && equalBytes(editor, keep, original), "replacement changed unrelated bytes");
    auto latest = read();
    Require(latest.items[1].protectedValue &&
            !edit(priorMetadata, COMMONSAFE_ATTACHMENT_REMOVE, name), "protection lost or stale removal accepted");
    Require(edit(latest, COMMONSAFE_ATTACHMENT_REMOVE, name) && read().items.size() == 1 &&
            !equalBytes(editor, name, replacement), "selected removal failed");
    auto removed = read();
    const auto saved = Vault::sealDraft(editor.draftSession(), nullptr);
    editor.lock();
    Require(!editor.draftAttachments(id) && !edit(removed, COMMONSAFE_ATTACHMENT_ADD, name, original),
            "locked attachment edit accepted");
    Require(editor.openDraft(saved, key, size) && !edit(removed, COMMONSAFE_ATTACHMENT_ADD, name, original),
            "reopen failed or previous session accepted");
    Require(read().items == removed.items && equalBytes(editor, keep, original), "reopen changed retained attachment");

    CommonsafeHistoryUsage usage{};
    auto session = editor.draftSession();
    Require(commonsafe_draft_history_inventory(session.get(), id.data(), &usage,
        [](void* context, const CommonsafeHistoryUsage* source) noexcept {
            *static_cast<CommonsafeHistoryUsage*>(context) = *source;
        }, nullptr) == 0 && usage.entry_versions == 4, "attachment history inventory differs");
    CommonsafeHistorySelection selected{};
    std::copy(id.begin(), id.end(), selected.entry_id);
    selected.session = commonsafe_draft_session(session.get());
    selected.revision = usage.revision;
    selected.position = 1; // The retained version immediately before replacement.
    selected.count = usage.entry_versions;
    Require(commonsafe_draft_history_restore_selected(session.get(), &selected) == COMMONSAFE_HISTORY_RESTORED &&
            read().items == priorMetadata.items && equalBytes(editor, name, original) && equalBytes(editor, keep, original),
            "history restore lost protected or shared attachment bytes");
#ifdef COMMONSAFE_PERSISTENT_DRAFT
    Require(Vault::sealedTestBytes(first) == firstBytes, "prior attachment ciphertext changed");
    Vault reader;
    Require(reader.openSavedTestDraft(firstBytes, key, size) && !reader.draftAttachments(id) &&
            !reader.editDraftAttachment(priorMetadata, COMMONSAFE_ATTACHMENT_REMOVE, name),
            "read-only attachment access allowed");
#endif
    std::cout << "PASS selected attachments, exact bytes and history, stale and read-only refusal, encrypted reopen and backup\n";
}

void CheckDraftRecovery(const uint8_t* key, size_t size)
{
    Vault editor;
    Require(editor.createDraft(key, size) && editor.addDraftEntry("Synthetic recovery entry") &&
            editor.addDraftEntry("Other entry"), "create recovery fixture");
    std::vector<EntrySummary> rows;
    Require(editor.browse("Synthetic recovery entry", rows) && rows.size() == 1, "select recovery entry");
    const auto id = rows[0].id;
    const EntryId parent{19};
    auto groups = editor.draftOrganization(id);
    Require(groups && editor.editDraftGroup(*groups, COMMONSAFE_GROUP_CREATE, groups->parent, parent, "Original group"),
            "create original group");
    groups = editor.draftOrganization(id);
    Require(groups && editor.editDraftGroup(*groups, COMMONSAFE_GROUP_MOVE_ENTRY, parent), "assign original group");

    constexpr auto codeSetup = "otpauth://totp/Synthetic?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&digits=8";
    constexpr std::string_view marker = "fictional protected history marker";
    constexpr std::string_view name = "Protected synthetic field";
    const uint8_t attachment[] = {0, 255, 19, 0};
    auto customs = editor.draftCustomFields(id);
    Require(customs && editor.editDraftCustom(*customs, COMMONSAFE_CUSTOM_INSERT, name, marker, true) &&
            editor.editDraftTotp(id, codeSetup), "seed protected recovery fields");
    const auto files = editor.draftAttachments(id);
    Require(files && editor.editDraftAttachment(*files, COMMONSAFE_ATTACHMENT_ADD, "History.bin", attachment,
            sizeof(attachment)), "seed recovery attachment");
    const auto original = Vault::sealDraft(editor.draftSession(), nullptr);
    Require(static_cast<bool>(original), "seal original recovery state");
#ifdef COMMONSAFE_PERSISTENT_DRAFT
    const auto originalBytes = Vault::sealedTestBytes(original);
    Require(!originalBytes.empty(), "original recovery ciphertext");
#endif
    const auto readHistory = [&] {
        auto history = editor.draftHistory(id);
        Require(history.has_value(), "load recovery version inventory");
        return *history;
    };
    const auto checkFields = [&] {
        auto found = editor.draftCustomFields(id);
        Require(found && found->fields == std::vector<DraftCustomField>{{std::string(name), true}},
                "protection changed in recovery");
        bool matches = false;
        Require(editor.revealDraftCustom(*found, name, &matches,
            [](void* output, const uint8_t* bytes, size_t count) noexcept {
                *static_cast<bool*>(output) =
                    std::string_view(reinterpret_cast<const char*>(bytes), count) == "fictional protected history marker";
            }) && matches, "restored protected field differs");
        matches = false;
        Require(commonsafe_draft_attachment_read(editor.draftSession().get(), id.data(),
            reinterpret_cast<const uint8_t*>("History.bin"), 11, &matches,
            [](void* output, const uint8_t* bytes, size_t count) noexcept {
                const uint8_t expected[] = {0, 255, 19, 0};
                *static_cast<bool*>(output) = count == sizeof(expected) &&
                    std::equal(std::begin(expected), std::end(expected), bytes);
            }) == 0 && matches, "restored shared attachment differs");
    };
    Require(commonsafe_draft_history_snapshot(editor.draftSession().get(), id.data()) == 0, "seed identical version");
    const auto matching = readHistory();
    Require(matching.versions.size() == 4 &&
            editor.editDraftHistory(matching, 0, false) == COMMONSAFE_HISTORY_UNCHANGED &&
            readHistory().target.state.revision == matching.target.state.revision,
            "identical restore mutated history");

    customs = editor.draftCustomFields(id);
    Require(customs && editor.editDraftCustom(*customs, COMMONSAFE_CUSTOM_REPLACE, name, "fictional newer marker", false),
            "change current custom field");
    Require(editor.editDraftHistory(matching, 0, true) == COMMONSAFE_HISTORY_REFUSED, "stale version removal accepted");
    const auto beforeRestore = readHistory();
    Require(editor.editDraftHistory(beforeRestore, 99, true) == COMMONSAFE_HISTORY_REFUSED &&
            editor.editDraftHistory(beforeRestore, 0, false) == COMMONSAFE_HISTORY_RESTORED,
            "selected version could not be restored");
    const auto beforeRemove = readHistory();
    Require(beforeRemove.versions.size() == beforeRestore.versions.size() + 1, "restore failed to retain displaced version");
    checkFields();
    Require(editor.editDraftHistory(beforeRemove, 0, true) == COMMONSAFE_HISTORY_RESTORED &&
            readHistory().versions.size() == beforeRestore.versions.size() &&
            editor.editDraftHistory(beforeRestore, 0, true) == COMMONSAFE_HISTORY_REFUSED,
            "removal was not exact or accepted stale equal-count selection");

    const auto target = editor.draftEntryFields(id);
    Require(target && editor.recycleDraftEntry(*target) && !editor.recycleDraftEntry(*target), "entry recycle not bound");
    const auto bin = editor.draftRecycleBin();
    Require(bin && bin->entries == std::vector<DraftRecycledEntry>{{id, parent, "Synthetic recovery entry"}},
            "recycle title, UUID or original group lost");
    EntryDetails details;
    OneTimeCode code;
    Require(editor.browse("Synthetic recovery entry", rows) && rows.empty() && !editor.details(id, details) &&
            !editor.draftCustomFields(id) && !editor.draftAttachments(id) && !editor.draftHistory(id) &&
            editor.totp(id, 59, code) != COMMONSAFE_TOTP_OK, "recycled entry exposed through live lookup");
    size_t secretCalls = 0;
    Require(commonsafe_reveal(commonsafe_draft_session(editor.draftSession().get()), id.data(), &secretCalls,
        [](void* context, const uint8_t*, size_t) noexcept { ++*static_cast<size_t*>(context); }) != 0 &&
        secretCalls == 0, "recycled entry password reached callback");
    Require(editor.browse("Other entry", rows) && rows.size() == 1, "locate independent edit target");
    auto other = editor.draftOrganization(rows[0].id);
    Require(other && editor.editDraftGroup(*other, COMMONSAFE_GROUP_RENAME, parent, {}, "Renamed original group") &&
            !editor.restoreDraftRecycled(*bin, id), "stale original group accepted");
    const auto currentBin = editor.draftRecycleBin();
    const auto sealed = Vault::sealDraft(editor.draftSession(), nullptr);
    editor.lock();
    Require(!editor.draftRecycleBin() && !editor.restoreDraftRecycled(*currentBin, id) &&
            editor.editDraftHistory(beforeRemove, 0, true) == COMMONSAFE_HISTORY_REFUSED,
            "locked recovery accepted");
    Require(editor.openDraft(sealed, key, size) && !editor.restoreDraftRecycled(*currentBin, id),
            "encrypted reopen failed or prior session accepted");
    const auto recovered = editor.draftRecycleBin();
    Require(recovered && recovered->entries == bin->entries && editor.restoreDraftRecycled(*recovered, id) &&
            !editor.restoreDraftRecycled(*recovered, id), "restore exact recycled row or stale refusal failed");
    groups = editor.draftOrganization(id);
    Require(groups && groups->parent == parent && editor.draftRecycleBin()->entries.empty(),
            "restored to the wrong group");
    const auto restored = Vault::sealDraft(editor.draftSession(), nullptr);
    editor.lock();
    Require(editor.openDraft(restored, key, size), "open saved recovery");
    checkFields();
    Require(editor.totp(id, 59, code) == COMMONSAFE_TOTP_OK &&
            std::wstring_view(code.digits.data()) == L"94287082", "restored TOTP did not survive reopen");
#ifdef COMMONSAFE_PERSISTENT_DRAFT
    Require(Vault::sealedTestBytes(original) == originalBytes, "prior recovery ciphertext changed");
    Vault reader;
    Require(reader.openSavedTestDraft(originalBytes, key, size) && !reader.draftHistory(id) &&
            !reader.draftRecycleBin() && !reader.restoreDraftRecycled(*bin, id) &&
            reader.editDraftHistory(beforeRemove, 0, true) == COMMONSAFE_HISTORY_REFUSED,
            "read-only editor accepted recovery");
#endif
    std::cout << "PASS history restore and removal, protected fields and attachments, Recycle Bin and encrypted recovery\n";
}

void CheckDraftIcons(const uint8_t* key, size_t size)
{
    Vault editor;
    Require(editor.createDraft(key, size) && editor.addDraftEntry("Icon target"), "create icon target");
    std::vector<EntrySummary> entries;
    Require(editor.browse("", entries) && entries.size() == 1, "select icon target");
    const auto id = entries[0].id;
    const auto read = [&] {
        auto icons = editor.draftIcons(id);
        Require(icons.has_value(), "inspect icons");
        return *icons;
    };
    const DraftIconChoice clear{}, last{COMMONSAFE_ICON_BUILT_IN, 68, {}};
    const auto initial = read();
    Require(initial.current == clear && initial.custom.empty(), "empty icon state");
    Require(!editor.editDraftIcon(initial, {COMMONSAFE_ICON_BUILT_IN, 69, {}}) &&
            !editor.editDraftIcon(initial, {COMMONSAFE_ICON_CUSTOM, 0, EntryId{1}}),
            "invalid built-in or unknown custom ID accepted");
    const auto first = Vault::sealDraft(editor.draftSession(), nullptr);
    Require(static_cast<bool>(first), "seal original icon state");
#ifdef COMMONSAFE_PERSISTENT_DRAFT
    const auto before = Vault::sealedTestBytes(first);
    Require(!before.empty(), "get original icon ciphertext");
#endif
    Require(editor.editDraftIcon(initial, last) && !editor.editDraftIcon(initial, clear), "stale edit accepted");
    const auto builtIn = read();
    Require(builtIn.current == last && editor.editDraftIcon(builtIn, last) &&
            read().target.state.revision == builtIn.target.state.revision, "built-in no-op advanced revision");
    Require(editor.editDraftIcon(builtIn, clear) && read().current == clear, "clear icon selection");
    const auto saved = Vault::sealDraft(editor.draftSession(), nullptr);
    const auto cleared = read();
    editor.lock();
    Require(!editor.draftIcons(id) && !editor.editDraftIcon(cleared, last), "locked icon edit accepted");
    Require(editor.openDraft(saved, key, size) && read().current == clear &&
            !editor.editDraftIcon(cleared, last), "clear not persisted or previous session accepted");
    auto versions = editor.draftHistory(id);
    Require(versions && versions->versions.size() == 2 &&
            editor.editDraftHistory(*versions, 0, false) == COMMONSAFE_HISTORY_RESTORED &&
            read().current == last, "previous icon missing from retained history");
#ifdef COMMONSAFE_PERSISTENT_DRAFT
    Require(Vault::sealedTestBytes(first) == before, "prior icon ciphertext changed");
    Vault reader;
    Require(reader.openSavedTestDraft(before, key, size) && !reader.draftIcons(id) &&
            !reader.editDraftIcon(initial, last), "read-only editor accepted icon mutation");
#endif
    std::cout << "PASS selected built-in icon, clear, history, stale and read-only refusal and encrypted backup\n";
}

#ifdef COMMONSAFE_PERSISTENT_DRAFT
std::vector<uint8_t> ReadFixedIconFixture(const std::filesystem::path& path, size_t size)
{
    std::ifstream file(path, std::ios::binary);
    std::vector<uint8_t> bytes(size);
    Require(static_cast<bool>(file.read(reinterpret_cast<char*>(bytes.data()), static_cast<std::streamsize>(size))) &&
            file.peek() == EOF && !file.bad(), "could not read exact icon fixture size");
    return bytes;
}

void CheckAuthoredIconFixture(const std::filesystem::path& path)
{
    constexpr std::string_view password = "commonsafe-corpus";
    const auto* key = reinterpret_cast<const uint8_t*>(password.data());
    const auto original = ReadFixedIconFixture(path, 1297);
    const fixture::Digest expectedHash{0x05, 0x51, 0x44, 0x27, 0xab, 0x4f, 0x91, 0xbd, 0xab, 0x50, 0x1c, 0xcd, 0x85, 0xf9, 0x55, 0xd8, 0x5a, 0x7f, 0x30, 0x11, 0x06, 0x74, 0x07, 0x89, 0x45, 0x42, 0x8a, 0xff, 0x19, 0xc3, 0x4d, 0x4a};
    fixture::Digest actualHash{};
    Require(commonsafe_ntfs_fixture_digest(original.data(), original.size(), actualHash.data()) == 0 &&
            actualHash == expectedHash, "custom icon fixture does not match the pinned synthetic bytes");
    Vault reader;
    std::vector<EntrySummary> rows;
    Require(reader.openSavedTestDraft(original, key, password.size()) &&
            reader.browse("Synthetic icon entry", rows) && rows.size() == 1 &&
            !reader.draftIcons(rows[0].id), "ordinary icon fixture was not read-only");
#if defined(_WIN32)
    GUID uid{};
    wchar_t text[39]{};
    Require(SUCCEEDED(CoCreateGuid(&uid)) && StringFromGUID2(uid, text, 39) == 39, "create synthetic store name");
    auto store = fixture::Store::OpenApplication(L"Native synthetic icons " + std::wstring(text + 1, 36), true);
    const auto initial = store.Publish({}, original, [] { return false; }, [](fixture::Checkpoint) {});
    const auto record = store.Path() / L"commit-1.record";
    const auto before = ReadFixedIconFixture(record, original.size() + fixture::recordOverhead);
    const auto id = rows[0].id;
    Require(reader.browse("Synthetic sibling", rows) && rows.size() == 1, "locate unrelated icon entry");
    const auto sibling = rows[0].id;
    Vault writable;
    std::optional<fixture::Commit> commit;
    Require(writable.openOwnedDraft(store, commit, key, password.size()) && commit &&
            commit->digest == initial.digest, "reopen pinned app-authored icon fixture");
    const auto expected = writable.draftIcons(id);
    const auto other = writable.draftIcons(sibling);
    Require(expected && other && expected->custom.size() == 2 && expected->current.kind == COMMONSAFE_ICON_CUSTOM &&
            other->current.kind == COMMONSAFE_ICON_CUSTOM && !(expected->current == other->current),
            "inspect two distinct custom icon IDs");
    Require(writable.editDraftIcon(*expected, other->current) &&
            !writable.editDraftIcon(*expected, expected->current), "assign by exact UUID or refuse stale inventory");
    const auto assigned = writable.draftIcons(id);
    Require(assigned && assigned->current == other->current && assigned->custom == expected->custom,
            "assignment changed the custom icon pool");
    Require(writable.editDraftIcon(*assigned, {}), "clear assigned custom icon");
    auto snapshot = Vault::sealedTestBytes(Vault::sealDraft(writable.draftSession(), nullptr));
    const auto cleared = store.Publish(commit, snapshot, [] { return false; }, [](fixture::Checkpoint) {});
    writable.lock();
    Require(writable.openOwnedDraft(store, commit, key, password.size()) &&
            commit && commit->digest == cleared.digest, "durably reopen icon state");
    const auto reopened = writable.draftIcons(id);
    const auto siblingIcon = writable.draftIcons(sibling);
    Require(reopened && reopened->current == DraftIconChoice{} && reopened->custom == expected->custom &&
            siblingIcon && siblingIcon->current == other->current, "clear affected pool or unrelated entry");
    const auto history = writable.draftHistory(id);
    Require(history && history->versions.size() == 3 &&
            writable.editDraftHistory(*history, 0, false) == COMMONSAFE_HISTORY_RESTORED,
            "restore custom icon from history");
    const auto restored = writable.draftIcons(id);
    Require(restored && restored->current == other->current && restored->custom == expected->custom,
            "historic custom icon or retained pool changed");
    Require(ReadFixedIconFixture(record, before.size()) == before, "prior NTFS icon generation changed");
    std::cout << "PASS custom icon UUID assignment, saved clear, history, pool and exact prior NTFS generation\n";
#else
    std::cout << "PASS pinned synthetic custom-icon fixture stays read-only on the portable adapter\n";
#endif
}
#endif
}

int main(int argc, char** argv)
{
    try {
        Require(argc == 1 || argc == 2, "expected an optional synthetic icon fixture path");
        constexpr std::string_view password = "Generated temporary fixture password";
        const auto* key = reinterpret_cast<const uint8_t*>(password.data());
        CheckDraftMetadata(key, password.size());
        CheckDraftOrganization(key, password.size());
        CheckDraftCustomFields(key, password.size());
        CheckDraftAttachments(key, password.size());
        CheckDraftRecovery(key, password.size());
        CheckDraftIcons(key, password.size());
#ifdef COMMONSAFE_PERSISTENT_DRAFT
        if (argc == 2) CheckAuthoredIconFixture(argv[1]);
#else
        (void)argv;
#endif
        const std::wstring name = L"Disposable vault";
        DraftLibrary library;
        Vault editor;
        Require(library.canCreate(name), "new name available");
        Require(!library.canCreate(L"") && !library.canCreate(L"invalid\nname"), "invalid labels refused");
        Require(editor.createDraft(key, password.size()), "create");
        Require(editor.addDraftEntry("Retain") && editor.addDraftEntry("Remove"), "add entries");
        std::vector<EntrySummary> entries;
        Require(editor.browse("", entries) && entries.size() == 2, "browse initial entries");
        int revealCalls = 0;
        Require(!editor.reveal(entries[0].id, &revealCalls,
            [](void* context, const uint8_t*, size_t) noexcept { ++*static_cast<int*>(context); }) &&
            revealCalls == 0, "draft reveal denied without invoking the callback");
        OneTimeCode code;
        Require(editor.totp(entries[0].id, 0, code) == COMMONSAFE_TOTP_ABSENT, "new entry has no TOTP");
        auto previousSession = editor.draftSession();
        auto first = Vault::sealDraft(previousSession, nullptr);
        Require(library.save(name, first), "save encrypted snapshot");
        Require(library.names() == std::vector<std::wstring>{name}, "list committed name");
        Require(!library.canCreate(name), "duplicate name refused");
        editor.lock();
        Require(!editor.browse("", entries), "lock clears editor");
        Require(!Vault::sealDraft(previousSession, nullptr), "old editor is invalid");
        const uint8_t wrong[] = {'w','r','o','n','g'};
        Require(!editor.openDraft(library.snapshot(0), wrong, sizeof(wrong)), "wrong password rejected");
        std::atomic_bool cancelled{true};
        Require(!editor.openDraft(library.snapshot(0), key, password.size(), &cancelled), "cancelled reopen rejected");
        Require(editor.openDraft(library.snapshot(0), key, password.size()), "reopen from named snapshot");
        Require(editor.browse("Retain", entries) && entries.size() == 1, "select for rename");
        const auto retained = entries[0].id;
        constexpr auto setup = "otpauth://totp/Synthetic?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&digits=8";
        constexpr auto replacement = "otpauth://totp/Synthetic?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        Require(editor.editDraftTotp(retained, setup) &&
                editor.totp(retained, 59, code) == COMMONSAFE_TOTP_OK &&
                std::wstring_view(code.digits.data()) == L"94287082" && code.expires == 60,
                "TOTP did not match RFC 6238 time and expiry");
        Require(!editor.editDraftTotp(retained, "otpauth://totp/Synthetic?secret=MZ") &&
                editor.totp(retained, 59, code) == COMMONSAFE_TOTP_OK &&
                std::wstring_view(code.digits.data()) == L"94287082", "invalid replacement changed enrolled setup");
        Require(editor.editDraftTotp(retained, replacement) &&
                editor.totp(retained, 59, code) == COMMONSAFE_TOTP_OK &&
                std::wstring_view(code.digits.data()) == L"287082", "valid replacement did not take effect");
        Require(editor.renameDraftEntry(entries[0].id, "Renamed"), "rename");
        Require(editor.browse("Remove", entries) && entries.size() == 1, "select for deletion");
        Require(editor.deleteDraftEntry(entries[0].id), "delete");
        Require(!library.save(name, Vault::sealDraft(editor.draftSession(), &cancelled)), "cancelled save rejected");
        Require(library.snapshot(0) == first, "last encrypted snapshot survives cancelled save");
        Require(library.save(name, Vault::sealDraft(editor.draftSession(), nullptr)), "save edited version");
        editor.lock();
        Require(editor.openDraft(library.snapshot(0), key, password.size()), "reopen edited version");
        Require(editor.browse("", entries) && entries.size() == 1 && entries[0].title == "Renamed",
                "renamed entry saved and deletion persisted in memory");
        Require(editor.totp(retained, 59, code) == COMMONSAFE_TOTP_OK &&
                std::wstring_view(code.digits.data()) == L"287082", "replacement did not survive encrypted reopen");
        Vault older;
        Require(older.openDraft(first, key, password.size()), "previous snapshot still readable");
        Require(older.browse("", entries) && entries.size() == 2, "previous snapshot unaffected");
        Require(DraftLibrary{}.names().empty(), "a new library starts empty");
#ifdef COMMONSAFE_PERSISTENT_DRAFT
        const auto ciphertext = Vault::sealedTestBytes(library.snapshot(0));
        Require(!ciphertext.empty(), "collect sealed app candidate");
        Vault recovered;
        Require(!recovered.openSavedTestDraft(ciphertext, wrong, sizeof(wrong)), "wrong saved-draft key refused");
        Require(!recovered.openSavedTestDraft(ciphertext, key, password.size(), &cancelled),
                "cancelled saved-draft reopen refused");
        Require(recovered.openSavedTestDraft(ciphertext, key, password.size()) && recovered.syntheticDraft(),
                "verified app snapshot reopened in restricted view");
        Require(recovered.browse("", entries) && entries.size() == 1 && entries[0].title == "Renamed",
                "app snapshot recovered the saved entry");
        Require(!recovered.draftSession() && !recovered.addDraftEntry("Forbidden") &&
                !recovered.renameDraftEntry(entries[0].id, "Forbidden") &&
                !recovered.deleteDraftEntry(entries[0].id), "recovered app snapshot accepted a mutation");
        Require(!recovered.reveal(entries[0].id, &revealCalls,
            [](void* context, const uint8_t*, size_t) noexcept { ++*static_cast<int*>(context); }) &&
            revealCalls == 0 && recovered.totp(entries[0].id, 0, code) != COMMONSAFE_TOTP_OK,
            "recovered app snapshot exposed reveal or TOTP");
        recovered.lock();
        Require(!recovered.browse("", entries), "lock clears recovered app snapshot");
        std::cout << "PASS sealed app snapshot rejects bad or cancelled unlock, then reopens read-only with reveal disabled\n";
#ifdef _WIN32
        GUID id{};
        wchar_t idText[39]{};
        Require(SUCCEEDED(CoCreateGuid(&id)) && StringFromGUID2(id, idText, 39) == 39,
                "could not generate synthetic app name");
        std::wstring label = L"Native synthetic restart ";
        label.append(idText + 1, 36);
        {
            auto storage = fixture::Store::OpenApplication(label, true);
            const auto committed = storage.Publish({}, ciphertext, [] { return false; }, [](fixture::Checkpoint) {});
            Require(committed.generation == 1 && committed.snapshot == ciphertext,
                    "app-owned store did not publish the expected snapshot");
        }
        auto storage = fixture::Store::OpenApplication(label, false);
        auto contender = fixture::Store::OpenApplication(label, false);
        std::optional<fixture::Commit> reopened, competing;
        Require(!recovered.openOwnedDraft(storage, reopened, wrong, sizeof(wrong)) && !reopened,
                "wrong password published an app-owned edit session");
        Require(!recovered.openOwnedDraft(storage, reopened, key, password.size(), &cancelled) && !reopened,
                "cancelled app-owned unlock published a session");
        storage.WithLease([&] {
            bool denied = false;
            try {
                recovered.openOwnedDraft(contender, competing, key, password.size());
            } catch (const std::exception&) { denied = true; }
            Require(denied && !competing && !recovered.unlocked(), "contended lease allowed an unlock");
        });
        Require(recovered.openOwnedDraft(storage, reopened, key, password.size()) &&
                reopened->snapshot == ciphertext && recovered.browse("", entries) &&
                entries.size() == 1 && entries[0].title == "Renamed",
                "app-owned store did not reopen its saved entry");
        Vault competingVault;
        Require(competingVault.openOwnedDraft(contender, competing, key, password.size()),
                "second editor could not open the committed snapshot");
        Require(recovered.totp(retained, 59, code) == COMMONSAFE_TOTP_OK &&
                std::wstring_view(code.digits.data()) == L"287082", "native app-owned reopen lost setup");
        Require(recovered.editDraftTotp(retained, std::nullopt), "verified editor could not remove its setup");
        Require(recovered.renameDraftEntry(entries[0].id, "Edited after restart"),
                "verified app-owned snapshot did not permit edit");
        auto edited = Vault::sealedTestBytes(Vault::sealDraft(recovered.draftSession(), nullptr));
        auto winner = storage.Publish(reopened, edited, [] { return false; }, [](fixture::Checkpoint) {});
        Require(winner.generation == 2 && winner.snapshot == edited, "edit was not durably committed");
        Require(competingVault.addDraftEntry("Stale sibling"), "could not stage competing synthetic edit");
        auto stale = Vault::sealedTestBytes(Vault::sealDraft(competingVault.draftSession(), nullptr));
        Require(!stale.empty(), "could not seal competing synthetic edit");
        bool rejected = false;
        try {
            contender.Publish(competing, stale, [] { return false; }, [](fixture::Checkpoint) {});
        } catch (const std::exception&) { rejected = true; }
        Require(rejected && storage.Load()->digest == winner.digest, "stale save replaced the newer snapshot");
        recovered.lock();
        competingVault.lock();
        Require(recovered.openOwnedDraft(storage, reopened, key, password.size()) &&
                recovered.browse("", entries) && entries.size() == 1 &&
                entries[0].title == "Edited after restart", "restart did not recover the durable edit");
        Require(recovered.totp(retained, 59, code) == COMMONSAFE_TOTP_ABSENT && code.digits[0] == L'\0',
                "TOTP removal did not survive native reopen");
        std::cout << "PASS draft TOTP fixed vector, setup, invalid and valid replacement, restart and removal\n";
        std::cout << "PASS proven native app snapshot reopens writable; wrong key, cancellation, lease contention and stale saves fail closed\n";
#endif
#endif
        std::cout << "PASS named synthetic draft create, list, add, rename, delete, save, lock and reopen; cancellation preserves prior snapshot\n";
        return 0;
    } catch (const std::exception& error) {
        std::cerr << error.what() << '\n';
        return 1;
    }
}
#else
int main() { return 1; }
#endif
