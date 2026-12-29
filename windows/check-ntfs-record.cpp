#include "ntfs-fixture-record.h"
#include <iostream>
#include <stdexcept>

using namespace fixture;

static void Require(bool condition, const char* message)
{
    if (!condition) throw std::runtime_error(message);
}

int main()
{
    try {
        Identity directory{};
        Identity firstFile{};
        Identity secondFile{};
        directory[0] = 3;
        firstFile[0] = 7;
        secondFile[0] = 8;
        const auto first = Encode(1, directory, firstFile, {}, Bytes{1, 2, 3});
        auto previous = Decode(first, 1, directory, firstFile, {});
        Require(previous && previous->snapshot == Bytes{1, 2, 3}, "first commit must round trip");
        const auto next = Encode(2, directory, secondFile, previous->digest, Bytes{4, 5, 6});
        auto recovered = Decode(next, 2, directory, secondFile, previous->digest);
        Require(recovered && recovered->snapshot == Bytes{4, 5, 6}, "second commit must round trip");
        Require(!Decode(next, 2, directory, secondFile, {}), "broken generation chain accepted");
        Require(!Decode(next, 1, directory, secondFile, previous->digest), "wrong generation accepted");
        Require(!Decode(next, 2, firstFile, secondFile, previous->digest), "foreign directory accepted");
        Require(!Decode(next, 2, directory, firstFile, previous->digest), "substituted file accepted");
        auto changed = next;
        changed[changed.size() - 33] ^= 1;
        Require(!Decode(changed, 2, directory, secondFile, previous->digest), "changed snapshot accepted");
        changed = next;
        changed.pop_back();
        Require(!Decode(changed, 2, directory, secondFile, previous->digest), "truncated snapshot accepted");
        Require(!Decode(Bytes(maxRecord + 1), 2, directory, secondFile, previous->digest), "oversized record accepted");
        const auto largest = Encode(maxGeneration, directory, secondFile, previous->digest, Bytes(maxSnapshot, 42));
        Require(largest.size() == maxRecord && Decode(largest, maxGeneration, directory, secondFile, previous->digest),
                "maximum bounded record did not round trip");
        const auto app = SelectAppName(L"Family synthetic test");
        const auto other = SelectAppName(L"Family synthetic Test");
        Require(app && other && app->token.size() == 64 && app->token != other->token &&
                app->token == SelectAppName(L"Family synthetic test")->token, "app names are not stable and distinct");
        Require(!SelectAppName(L"") && !SelectAppName(L" leading") && !SelectAppName(L"trailing ") &&
                !SelectAppName(L"file/name") && !SelectAppName(LR"(C:\file)"), "invalid app name accepted");
        const auto appRecord = Encode(1, directory, firstFile, app->origin, Bytes{1, 2, 3});
        Require(Decode(appRecord, 1, directory, firstFile, app->origin).has_value(),
                "same-name app origin was rejected");
        Require(!Decode(appRecord, 1, directory, firstFile, other->origin) &&
                !Decode(appRecord, 1, directory, firstFile, {}), "renamed or fixture origin was accepted");
        std::cout << "PASS app labels bind a stable, isolated origin without accepting paths\n";
        std::cout << "PASS fixture records reject stale history, identity changes, corruption and oversized input\n";
        return 0;
    } catch (const std::exception& error) {
        std::cerr << error.what() << '\n';
        return 1;
    }
}
