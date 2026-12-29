#include "vault.h"
#include <cstdio>
#include <cwchar>

static bool CheckDuplicates(const std::filesystem::path& path)
{
    constexpr uint8_t master[] = "commonsafe-test";
    Vault vault;
    std::vector<EntrySummary> entries;
    if (!vault.open(path, master, sizeof(master) - 1) ||
        !vault.browse("sHaReD lOgIn", entries) || entries.size() != 2 ||
        entries[0].title != "Shared login" || entries[1].title != entries[0].title ||
        entries[0].path.empty() || entries[0].path != entries[1].path ||
        entries[0].id == entries[1].id) {
        std::fputs("Expected two same-group, same-title rows with distinct IDs\n", stderr);
        return false;
    }

    struct RevealCheck {
        std::string_view expected;
        bool matched = false;
        unsigned calls = 0;
    };
    const auto compare = [](void* context, const uint8_t* password, size_t length) noexcept {
        auto& check = *static_cast<RevealCheck*>(context);
        ++check.calls;
        check.matched = length == check.expected.size() &&
                        check.expected == std::string_view(reinterpret_cast<const char*>(password), length);
    };
    EntryDetails details;
    bool foundFirst = false;
    bool foundSecond = false;
    for (const auto& entry : entries) {
        if (!vault.details(entry.id, details)) return false;
        if (details.username == "first-user") {
            RevealCheck check{"synthetic-first"};
            if (details.url != "https://first.example" ||
                !vault.reveal(entry.id, &check, compare) || !check.matched || check.calls != 1) return false;
            foundFirst = true;
        } else if (details.username == "second-user") {
            RevealCheck check{"synthetic-second"};
            if (details.url != "https://second.example" ||
                !vault.reveal(entry.id, &check, compare) || !check.matched || check.calls != 1) return false;
            foundSecond = true;
        }
    }
    if (!foundFirst || !foundSecond) return false;

    EntryId unknown = entries[0].id;
    ++unknown[0];
    if (unknown == entries[1].id) ++unknown[0];
    RevealCheck check{"synthetic-first"};
    if (vault.details(unknown, details) || !details.username.empty() || !details.url.empty() ||
        vault.reveal(unknown, &check, compare)) return false;

    if (!vault.details(entries[0].id, details)) return false;
    vault.lock();
    if (vault.details(entries[0].id, details) || !details.username.empty() || !details.url.empty() ||
        vault.reveal(entries[0].id, &check, compare) || check.calls != 0) return false;

    // Reopening starts with a fresh session. An explicit lookup by the same saved UUID still works.
    return vault.open(path, master, sizeof(master) - 1) &&
           vault.details(entries[0].id, details) && !details.username.empty();
}

int main(int argc, char** argv)
{
    if (argc == 3 && std::string_view(argv[2]) == "--duplicates") {
        if (CheckDuplicates(argv[1])) return 0;
        std::fputs("UUID details/reveal fixture check failed\n", stderr);
        return 1;
    }
    if (argc != 3) return 1;
    const uint8_t correct[] = "commonsafe-test";
    const uint8_t wrong[] = "invalid";
    constexpr std::string_view nestedPath = "Synthetic / Nested";
    Vault vault;
    std::atomic_bool cancelled{true};
    if (vault.open(argv[1], correct, sizeof(correct) - 1, &cancelled) || vault.unlocked()) {
        std::fputs("Cancelled open created a session\n", stderr);
        return 1;
    }
    cancelled.store(false);
    if (vault.open(argv[1], wrong, sizeof(wrong) - 1)) {
        std::fputs("Wrong password accepted\n", stderr);
        return 1;
    }
    for (int attempt = 0; attempt < 2; ++attempt) {
        if (!vault.open(argv[1], correct, sizeof(correct) - 1, &cancelled)) {
            std::fputs("Fixture unlock failed\n", stderr);
            return 1;
        }
        std::vector<EntrySummary> entries;
        if (!vault.browse({}, entries) || entries.size() != 1 ||
            entries.front().title != "Interop" ||
            entries.front().path.size() < nestedPath.size() ||
            std::string_view(entries.front().path).substr(
                entries.front().path.size() - nestedPath.size()) != nestedPath) {
            std::fputs("Expected Interop under Synthetic / Nested\n", stderr);
            return 1;
        }
        const auto path = entries.front().path;
        if (!vault.browse("nTeR", entries) || entries.size() != 1 ||
            entries.front().path != path || entries.front().title != "Interop") {
            std::fputs("Mixed-case title search did not return Interop\n", stderr);
            return 1;
        }
        if (!vault.browse("Nested", entries) || !entries.empty()) {
            std::fputs("A group name incorrectly matched a title search\n", stderr);
            return 1;
        }
        if (vault.browse(std::string(257, 'x'), entries) || !entries.empty()) {
            std::fputs("Oversized search retained previous entries\n", stderr);
            return 1;
        }
        if (!vault.browse({}, entries) || entries.size() != 1) {
            std::fputs("Clearing search did not restore the entry\n", stderr);
            return 1;
        }
        vault.lock();
        if (vault.unlocked() || vault.browse({}, entries) || !entries.empty()) {
            std::fputs("Locked vault retained browse results\n", stderr);
            return 1;
        }
    }
    if (!vault.open(argv[2], correct, sizeof(correct) - 1)) return 1;
    std::vector<EntrySummary> entries;
    if (!vault.browse("Authenticator", entries) || entries.size() != 2) return 1;
    OneTimeCode code;
    for (const auto& entry : entries) {
        const auto status = vault.totp(entry.id, 59, code);
        if (entry.title == "Authenticator") {
            if (status != COMMONSAFE_TOTP_OK || std::wcscmp(code.digits.data(), L"94287082") ||
                code.expires != 60) return 1;
        } else if (entry.title != "Without authenticator" || status != COMMONSAFE_TOTP_ABSENT ||
                   code.digits[0] || code.expires) return 1;
    }
    vault.lock();
    if (vault.totp(entries.front().id, 59, code) != COMMONSAFE_TOTP_ERROR ||
        code.digits[0] || code.expires) return 1;
    return 0;
}
