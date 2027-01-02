#include "vault-registration.h"
#include "vault-file-creation.h"
#include "vault.h"
#include <array>
#include <fstream>
#include <iostream>
#include <iterator>
#include <objbase.h>
#include <stdexcept>

namespace {
void require(bool yes, const char* message) {
    if (!yes) throw std::runtime_error(message);
}

struct Scratch {
    std::filesystem::path root;
    Scratch() {
        GUID id{};
        std::array<wchar_t,39> text{};
        require(SUCCEEDED(CoCreateGuid(&id)) && StringFromGUID2(id,text.data(),39) == 39,"scratch ID");
        root = std::filesystem::temp_directory_path() / (std::wstring(L"CommonSafe-names-test-") + text.data());
        require(std::filesystem::create_directory(root),"scratch directory");
    }
    ~Scratch() {
        std::error_code error;
        std::filesystem::remove(root / L"VaultDisplayNames.v1",error);
        std::filesystem::remove(root / L"VaultDisplayNames.lock",error);
        std::filesystem::remove(root / L"Garden.kdbx",error);
        std::filesystem::remove(root,error);
    }
};

std::string bytes(const std::filesystem::path& path) {
    std::ifstream input(path,std::ios::binary);
    require(input.good(),"fixed fixture read");
    return std::string(std::istreambuf_iterator<char>(input),{});
}

void checkCreation() {
    Scratch scratch;
    constexpr std::string_view publicCorpusKey = "commonsafe-corpus";
    const std::vector<uint8_t> key(publicCorpusKey.begin(),publicCorpusKey.end());
    const auto output = scratch.root / L"Garden.kdbx";
    const auto initial = creation::createNew(scratch.root,L"Garden",key.data(),key.size(),nullptr);
    require(initial == creation::Result::created,
            "new ordinary vault created");
    const auto before = bytes(output);
    require(creation::createNew(scratch.root,L"Garden",key.data(),key.size(),nullptr) == creation::Result::collision,
            "existing vault refused");
    require(bytes(output) == before,"collision leaves existing ciphertext unchanged");
    std::atomic_bool cancelled(true);
    require(creation::createNew(scratch.root,L"Other",key.data(),key.size(),&cancelled) == creation::Result::cancelled,
            "cancelled creation");
    require(!std::filesystem::exists(scratch.root / L"Other.kdbx"),"cancelled file absent");
    require(!creation::validName(L"CON") && !creation::validName(L"COM1.txt") &&
            !creation::validName(L"..") && !creation::validName(L"bad?name"),"invalid native names refused");
    require(creation::createNew(scratch.root,L"..\\escape",key.data(),key.size(),nullptr) == creation::Result::invalid,
            "path refused");
    Vault reader;
    require(reader.open(output,key.data(),key.size()),"ordinary creation can reopen");
    require(reader.readOnlyRegistration(),"ordinary creation does not grant writer");
    std::vector<EntrySummary> entries;
    require(reader.browse("",entries) && entries.empty(),"new vault empty");
    reader.lock();
    require(bytes(output) == before,"ordinary reopen unchanged");
    require(std::distance(std::filesystem::directory_iterator(scratch.root),
                          std::filesystem::directory_iterator{}) == 1,"no staging debris");
}
void checkCatalog() {
    using registration::Catalog;
    Catalog catalog;
    require(catalog.add({L"{11111111-1111-4111-8111-111111111111}",L" Garden "}),"valid name");
    require(catalog.add({L"{22222222-2222-4222-8222-222222222222}",L"Garden"}),"duplicate display name");
    require(!catalog.add({L"{22222222-2222-4222-8222-222222222222}",L"Other"}),"duplicate identity");
    require(!Catalog::normalized(L"C:\\not-a-name"),"path refused");
    require(!Catalog::normalized(L"bad\nname"),"newline refused");
    require(!Catalog::normalized(L"   "),"blank refused");
    require(!Catalog::normalized(std::wstring(129,L'x')),"length limit");
    require(Catalog::normalized(L"Garden \u96EA").has_value(),"Unicode name");
    const auto encoded = catalog.encode();
    require(encoded.has_value(),"serialize");
    const auto decoded = Catalog::decode(*encoded);
    require(decoded && decoded->rows().size() == 2 && decoded->rows().front().name == L"Garden","round trip");
    require(!Catalog::decode(*encoded + "invalid\n"),"unknown row refused");
    require(!Catalog::decode("CS-NAMES-2\n"),"unknown version refused");
}

void checkOrdinary(const std::filesystem::path& ordinary, const std::filesystem::path& authored) {
    Scratch scratch;
    registration::Store store(scratch.root);
    const auto before = bytes(ordinary);
    const auto sampleBefore = bytes(authored);
    const auto initial = store.load();
    require(initial && initial->rows().empty(),"initial names");
    require(!store.finish({registration::Kind::create,L"Uncreated"},true),"creation intent alone never registers");
    const registration::Intent garden{registration::Kind::add,L"Garden"};
    Vault rejected;
    constexpr std::string_view publicSampleKey = "commonsafe-test";
    const std::vector<uint8_t> sampleKey(publicSampleKey.begin(),publicSampleKey.end());
    require(rejected.open(authored,sampleKey.data(),sampleKey.size()),"authored fixture unlock");
    require(!rejected.readOnlyRegistration(),"authored session is write capable");
    require(!store.finish(garden,rejected.readOnlyRegistration()),"write capable session refused");
    rejected.lock();
    require(store.load() && store.load()->rows().empty(),"no rejected registration");
    Vault reader;
    constexpr std::string_view publicCorpusKey = "commonsafe-corpus";
    const std::vector<uint8_t> corpusKey(publicCorpusKey.begin(),publicCorpusKey.end());
    require(reader.open(ordinary,corpusKey.data(),corpusKey.size()),"ordinary read-only unlock");
    require(reader.readOnlyRegistration(),"ordinary read-only");
    require(store.finish(garden,reader.readOnlyRegistration()),"explicit name saved after read-only unlock");
    reader.lock();
    require(store.finish(garden,true),"same display name independent identity");
    const auto restored = registration::Store(scratch.root).load();
    require(restored && restored->rows().size() == 2,"fresh handle restores metadata");
    const auto first = restored->rows().front().id;
    const auto second = restored->rows().back().id;
    require(first != second,"stable distinct ID");
    require(store.finish({registration::Kind::reopen,first},true),"explicit existing ID");
    require(store.forget(first),"forget metadata only");
    require(!store.finish({registration::Kind::reopen,first},true),"stale ID refused");
    require(store.finish({registration::Kind::reopen,second},true),"other name retained");
    require(store.forget(second),"forget second");
    require(store.load() && store.load()->rows().empty(),"no saved names");
    require(bytes(ordinary) == before && bytes(authored) == sampleBefore,"both source files unchanged");
}
}

int wmain(int argc, wchar_t** argv) {
    try {
        require(argc == 3,"two repository fictional fixtures");
        checkCatalog();
        checkCreation();
        checkOrdinary(argv[1],argv[2]);
        std::cout << "PASS ordinary name-only catalog, read-only acceptance, authored refusal, fresh metadata reopen and Forget\n";
        return 0;
    } catch (const std::exception& error) {
        std::cerr << error.what() << '\n';
        return 1;
    }
}
