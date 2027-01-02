// Deterministic stand-in for a Rust callback delivered before lock returns error.
#include "vault.h"

namespace {
bool failAfterDetails = false;
bool failAfterBrowse = false;
unsigned detailCalls = 0;
const EntryId first{1};
const EntryId second{2};
const uint8_t fixtureUser[] = "fictional-user";
const uint8_t fixtureURL[] = "https://fixture.invalid";
}

extern "C" size_t commonsafe_max_database_bytes() { return 16 * 1024 * 1024; }
extern "C" void commonsafe_lock(uint64_t) {}
extern "C" int32_t commonsafe_can_edit(uint64_t) { return 0; }
extern "C" int32_t commonsafe_open_cancellable(
    const uint8_t*, size_t, const uint8_t*, size_t, void*, commonsafe_cancel_check, uint64_t* session)
{
    *session = 1;
    return 0;
}
extern "C" int32_t commonsafe_visit_entries(uint64_t, const uint8_t*, size_t, void* context,
    void (*visit)(void*, const uint8_t*, const uint8_t*, size_t, const uint8_t*, size_t))
{
    visit(context, first.data(), fixtureUser, 0, fixtureUser, sizeof(fixtureUser) - 1);
    return failAfterBrowse ? 1 : 0;
}
extern "C" int32_t commonsafe_details(uint64_t, const uint8_t* id, void* context,
    void (*visit)(void*, const uint8_t*, size_t, const uint8_t*, size_t))
{
    ++detailCalls;
    const bool empty = *id == second.front();
    visit(context, fixtureUser, empty ? 0 : sizeof(fixtureUser) - 1,
          fixtureURL, empty ? 0 : sizeof(fixtureURL) - 1);
    return failAfterDetails ? 1 : 0;
}
extern "C" int32_t commonsafe_reveal(uint64_t, const uint8_t*, void*,
    void (*)(void*, const uint8_t*, size_t)) { return 1; }
extern "C" int32_t commonsafe_totp(uint64_t, const uint8_t*, uint64_t, void* context,
    void (*visit)(void*, const uint8_t*, size_t, uint64_t))
{
    const uint8_t provisional[] = "123456";
    visit(context, provisional, sizeof(provisional) - 1, 40);
    return COMMONSAFE_TOTP_ERROR;
}

int main(int argc, char** argv)
{
    if (argc != 2) return 1;
    Vault vault;
    const uint8_t key[] = "fictional";
    if (!vault.open(argv[1], key, sizeof(key) - 1)) return 2;
    EntryDetails details;
    if (!vault.details(first, details) || details.username != "fictional-user" ||
        details.url != "https://fixture.invalid") return 3;
    failAfterDetails = true;
    if (vault.details(first, details) || !details.username.empty() || !details.url.empty()) return 4;
    failAfterDetails = false;
    if (!vault.details(second, details) || !details.username.empty() || !details.url.empty()) return 5;
    std::vector<EntrySummary> rows;
    if (!vault.browse("", rows) || rows.size() != 1) return 6;
    failAfterBrowse = true;
    if (vault.browse("", rows) || !rows.empty()) return 7;
    OneTimeCode code;
    if (vault.totp(first, 30, code) != COMMONSAFE_TOTP_ERROR || code.expires != 0 ||
        code.digits[0] != 0) return 8;
    vault.lock();
    details = {"old user", "old URL"};
    if (vault.details(first, details) || detailCalls != 3 ||
        !details.username.empty() || !details.url.empty()) return 9;
}
