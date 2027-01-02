#include "vault-registration.h"
#include "vault-file-creation.h"
#include "vault.h"
#include <array>
#include <fstream>
#include <iostream>
#include <iterator>
#include <objbase.h>
#include <ShlObj.h>
#include <memory>
#include <stdexcept>

namespace {
class TestFailure final : public std::runtime_error {
public:
    using std::runtime_error::runtime_error;
};

void require(bool yes, const char* message) {
    if (!yes) throw TestFailure(message);
}

struct TaskMemory {
    void operator()(wchar_t* value) const { CoTaskMemFree(value); }
};

struct Scratch {
    std::filesystem::path root;
    Scratch() {
        GUID id{};
        std::array<wchar_t,39> text{};
        require(SUCCEEDED(CoCreateGuid(&id)) && StringFromGUID2(id,text.data(),39) == 39,"scratch ID");
        PWSTR local = nullptr;
        require(SUCCEEDED(SHGetKnownFolderPath(FOLDERID_LocalAppData,0,nullptr,&local)) && local,
                "private per-user scratch parent");
        const std::unique_ptr<wchar_t,TaskMemory> parent(local);
        const auto attributes = GetFileAttributesW(parent.get());
        require(attributes != INVALID_FILE_ATTRIBUTES && (attributes & FILE_ATTRIBUTE_DIRECTORY) &&
                !(attributes & FILE_ATTRIBUTE_REPARSE_POINT),"ordinary private scratch parent");
        root = std::filesystem::path(parent.get()) / (std::wstring(L"CommonSafe-names-test-") + text.data());
        require(std::filesystem::create_directory(root),"scratch directory");
    }
    Scratch(const Scratch&) = delete;
    Scratch& operator=(const Scratch&) = delete;
    Scratch(Scratch&&) = delete;
    Scratch& operator=(Scratch&&) = delete;
    ~Scratch() {
        std::error_code error;
        std::filesystem::remove(root / L"VaultDisplayNames.v1",error);
        std::filesystem::remove(root / L"VaultDisplayNames.lock",error);
        std::filesystem::remove(root / L"Garden.kdbx",error);
        std::filesystem::remove(root / L"Edited.kdbx",error);
        std::filesystem::remove(root / L"Populated.kdbx",error);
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
    const auto source=reader.copySource();
    require(source.has_value(),"empty ordinary source retained");
    constexpr std::string_view titleText="First fictional entry";
    constexpr std::string_view userText="fictional-user";
    const std::vector<uint8_t> title(titleText.begin(),titleText.end());
    const std::vector<uint8_t> user(userText.begin(),userText.end());
    const commonsafe_ordinary_entry_draft draft{{title.data(),title.size()},{user.data(),user.size()},{}, {}};
    const auto populated=scratch.root / L"Populated.kdbx";
    require(creation::addEntryCopy(scratch.root,L"Populated",{*source,draft,key.data(),key.size()},&cancelled)==
        creation::Result::cancelled,"cancelled add refused");
    require(!std::filesystem::exists(populated),"cancel leaves no output");
    require(creation::addEntryCopy(scratch.root,L"Populated",{*source,draft,key.data(),key.size()},nullptr)==
        creation::Result::created,"first ordinary entry added to separate copy");
    const auto encrypted=bytes(populated);
    require(creation::addEntryCopy(scratch.root,L"Populated",{*source,draft,key.data(),key.size()},nullptr)==
        creation::Result::collision,"add collision refused");
    require(bytes(populated)==encrypted && bytes(output)==before,"add collision preserved both encrypted files");
    Vault reopened;
    require(reopened.open(populated,key.data(),key.size()) && reopened.readOnlyRegistration(),"populated read-only reopen");
    require(reopened.browse("",entries) && entries.size()==1 && entries.front().title==titleText,"new title persisted");
    EntryDetails details;
    require(reopened.details(entries.front().id,details) && details.username==userText,"new username persisted");
    require(reader.browse("",entries) && entries.empty(),"original remains empty");
    reader.lock();
    require(creation::addEntryCopy(scratch.root,L"Stale",{*source,draft,key.data(),key.size()},nullptr)!=
        creation::Result::created,"locked add refused");
    require(!std::filesystem::exists(scratch.root / L"Stale.kdbx"),"no locked output");
    require(bytes(output) == before,"ordinary reopen unchanged");
    require(std::distance(std::filesystem::directory_iterator(scratch.root),
                          std::filesystem::directory_iterator{}) == 2,"no staging debris");
}
void checkCopyEdit(const std::filesystem::path& ordinary) {
    Scratch scratch;
    constexpr std::string_view publicCorpusKey = "commonsafe-corpus";
    constexpr std::string_view changedTitle = "Garden updated";
    const std::vector<uint8_t> key(publicCorpusKey.begin(),publicCorpusKey.end());
    const std::vector<uint8_t> title(changedTitle.begin(),changedTitle.end());
    const auto original = bytes(ordinary);
    Vault reader;
    require(reader.open(ordinary,key.data(),key.size()),"read first");
    const auto input = reader.copySource();
    require(input.has_value(),"ordinary exact source selection");
    EntryId id{};
    id.back() = 11;
    const auto output = scratch.root / L"Edited.kdbx";
    std::atomic_bool cancelled(true);
    require(creation::editCopy(scratch.root,L"Cancelled",{*input,id,COMMONSAFE_FIELD_TITLE,
        title.data(),title.size(),key.data(),key.size()},&cancelled) == creation::Result::cancelled,
        "cancelled copy refuses output");
    require(!std::filesystem::exists(scratch.root / L"Cancelled.kdbx"),"no cancelled file");
    require(creation::editCopy(scratch.root,L"Edited",{*input,id,COMMONSAFE_FIELD_TITLE,
        title.data(),title.size(),key.data(),key.size()},nullptr) == creation::Result::created,
        "explicit separate copy saved");
    const auto copy = bytes(output);
    require(creation::editCopy(scratch.root,L"Edited",{*input,id,COMMONSAFE_FIELD_TITLE,
        title.data(),title.size(),key.data(),key.size()},nullptr) == creation::Result::collision,
        "cannot replace existing copy");
    require(bytes(output)==copy && bytes(ordinary)==original,"source and existing copy unchanged");
    Vault reopened;
    require(reopened.open(output,key.data(),key.size()) && reopened.readOnlyRegistration(),"ordinary copy reopened");
    std::vector<EntrySummary> entries;
    require(reopened.browse(changedTitle,entries) && entries.size()==1 && entries.front().id==id,"intended entry changed");
    require(reader.readOnlyRegistration() && reader.browse(changedTitle,entries) && entries.empty(),"reader unchanged");
    reader.lock();
    require(creation::editCopy(scratch.root,L"Stale",{*input,id,COMMONSAFE_FIELD_TITLE,
        title.data(),title.size(),key.data(),key.size()},nullptr)!=creation::Result::created,
        "locked source cannot write a copy");
    require(!std::filesystem::exists(scratch.root / L"Stale.kdbx"),"stale file absent");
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
    require(Catalog::normalized(std::wstring(L"Garden ") + static_cast<wchar_t>(0x96EA)).has_value(),"Unicode name");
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
        checkCopyEdit(argv[1]);
        checkOrdinary(argv[1],argv[2]);
        std::cout << "PASS ordinary name-only catalog, read-only acceptance, authored refusal, fresh metadata reopen and Forget\n";
        return 0;
    } catch (const std::exception& error) {
        std::cerr << error.what() << '\n';
        return 1;
    }
}
