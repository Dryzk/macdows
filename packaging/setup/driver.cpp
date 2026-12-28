// Temporary x64 helper for the optional display component. Never run by the client.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <bcrypt.h>
#include <wincrypt.h>
#include <cryptuiapi.h>
#include <devguid.h>
#include <setupapi.h>
#include <newdev.h>
#include <algorithm>
#include <array>
#include <cwchar>
#include <string>
#include <vector>

namespace {
enum Result {
    Present = 0, Missing = 1, Unknown = 2, InvalidFiles = 3, Declined = 4,
    Failed = 5, Restart = 6, Installed = 7
};
constexpr wchar_t hardware[] = L"Root\\ZakoVDD\0"; // REG_MULTI_SZ

struct Devices {
    HDEVINFO set;
    ~Devices() {
        if (set != INVALID_HANDLE_VALUE)
            SetupDiDestroyDeviceInfoList(set);
    }
};

bool matches(const wchar_t *ids) {
    for (; *ids; ids += wcslen(ids) + 1)
        if (!_wcsicmp(ids, hardware) || !_wcsicmp(ids, L"ZakoVDD"))
            return true;
    return false;
}

Result probe() {
    // Include disabled and disconnected nodes. A missing live interface alone
    // does not establish that the device needs to be installed.
    Devices list{SetupDiGetClassDevsW(nullptr, nullptr, nullptr, DIGCF_ALLCLASSES)};
    if (list.set == INVALID_HANDLE_VALUE)
        return Unknown;
    SP_DEVINFO_DATA node{sizeof(SP_DEVINFO_DATA)};
    Result result = Missing;
    for (DWORD i = 0;; ++i) {
        if (!SetupDiEnumDeviceInfo(list.set, i, &node))
            return GetLastError() == ERROR_NO_MORE_ITEMS ? result : Unknown;
        wchar_t ids[4098]{};
        DWORD type{};
        if (SetupDiGetDeviceRegistryPropertyW(list.set, &node, SPDRP_HARDWAREID, &type,
                                              reinterpret_cast<BYTE *>(ids), sizeof(ids) - 4, nullptr)) {
            if (type == REG_MULTI_SZ && matches(ids))
                return Present;
        } else if (GetLastError() != ERROR_INVALID_DATA) {
            result = Unknown;
        }
        // Older packages can use a different enumerator with the same service.
        if (IsEqualGUID(node.ClassGuid, GUID_DEVCLASS_DISPLAY)) {
            wchar_t service[258]{};
            if (SetupDiGetDeviceRegistryPropertyW(list.set, &node, SPDRP_SERVICE, nullptr,
                                                   reinterpret_cast<BYTE *>(service), sizeof(service) - 2,
                                                   nullptr) && !_wcsicmp(service, L"ZakoVDD"))
                return Present;
        }
    }
}

struct Payload {
    const wchar_t *name;
    const char *digest;
    HANDLE file{INVALID_HANDLE_VALUE};
    std::vector<BYTE> bytes;

    ~Payload() {
        if (file != INVALID_HANDLE_VALUE)
            CloseHandle(file);
    }

    bool verify(const std::wstring &base) {
        // Keep files open for reading only through the Windows setup operation.
        file = CreateFileW((base + name).c_str(), GENERIC_READ, FILE_SHARE_READ, nullptr,
                           OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT, nullptr);
        LARGE_INTEGER length{};
        if (file == INVALID_HANDLE_VALUE || !GetFileSizeEx(file, &length) ||
            length.QuadPart < 1 || length.QuadPart > 4 * 1024 * 1024)
            return false;
        bytes.resize(static_cast<size_t>(length.QuadPart));
        DWORD n{};
        if (!ReadFile(file, bytes.data(), static_cast<DWORD>(bytes.size()), &n, nullptr) || n != bytes.size())
            return false;
        BYTE hash[32];
        DWORD size = sizeof(hash);
        if (!CryptHashCertificate2(BCRYPT_SHA256_ALGORITHM, 0, nullptr, bytes.data(), n, hash, &size) ||
            size != sizeof(hash))
            return false;
        constexpr char hex[] = "0123456789abcdef";
        for (size_t i = 0; i < sizeof(hash); ++i)
            if (digest[2 * i] != hex[hash[i] >> 4] || digest[2 * i + 1] != hex[hash[i] & 15])
                return false;
        return true;
    }
};

bool approveCatalogCertificate(const std::vector<BYTE> &bytes) {
    // This is the upstream catalog certificate. Only the interactive Windows
    // wizard can import it. Never opt in silently or add a trusted publisher.
    auto cert = CertCreateCertificateContext(X509_ASN_ENCODING, bytes.data(), static_cast<DWORD>(bytes.size()));
    if (!cert)
        return false;
    auto store = CertOpenStore(CERT_STORE_PROV_SYSTEM_W, 0, 0,
                               CERT_SYSTEM_STORE_LOCAL_MACHINE | CERT_STORE_OPEN_EXISTING_FLAG, L"ROOT");
    bool trusted = false;
    if (store) {
        auto find = [&]() {
            auto found = CertFindCertificateInStore(store, X509_ASN_ENCODING, 0, CERT_FIND_EXISTING, cert, nullptr);
            if (!found)
                return false;
            bool exact = found->cbCertEncoded == bytes.size() &&
                         std::equal(bytes.begin(), bytes.end(), found->pbCertEncoded);
            CertFreeCertificateContext(found);
            return exact;
        };
        trusted = find();
        if (!trusted) {
            CRYPTUI_WIZ_IMPORT_SRC_INFO source{};
            source.dwSize = sizeof(source);
            source.dwSubjectChoice = CRYPTUI_WIZ_IMPORT_SUBJECT_CERT_CONTEXT;
            source.pCertContext = cert;
            constexpr DWORD fixedStore = 0x00010000, certificatesOnly = 0x00020000;
            trusted = CryptUIWizImport(fixedStore | certificatesOnly, nullptr, L"ZakoVDD", &source, store) &&
                      find();
        }
        CertCloseStore(store, 0);
    }
    CertFreeCertificateContext(cert);
    return trusted;
}

Result install(const std::wstring &inf) {
    Devices list{SetupDiCreateDeviceInfoList(&GUID_DEVCLASS_DISPLAY, nullptr)};
    SP_DEVINFO_DATA node{sizeof(SP_DEVINFO_DATA)};
    if (list.set == INVALID_HANDLE_VALUE ||
        !SetupDiCreateDeviceInfoW(list.set, L"Display", &GUID_DEVCLASS_DISPLAY, nullptr, nullptr,
                                  DICD_GENERATE_ID, &node) ||
        !SetupDiSetDeviceRegistryPropertyW(list.set, &node, SPDRP_HARDWAREID,
                                           reinterpret_cast<const BYTE *>(hardware), sizeof(hardware)))
        return Failed;
    if (!SetupDiCallClassInstaller(DIF_REGISTERDEVICE, list.set, &node))
        return Failed;

    BOOL reboot = FALSE;
    if (!UpdateDriverForPlugAndPlayDevicesW(nullptr, hardware, inf.c_str(), 0, &reboot)) {
        // Roll back only the instance registered above, never an existing adapter.
        SetupDiCallClassInstaller(DIF_REMOVE, list.set, &node);
        return Failed;
    }
    return reboot ? Restart : Installed;
}

Result run(const wchar_t *mode) {
    if (!wcscmp(mode, L"--probe"))
        return probe();
    if (!wcscmp(mode, L"--test"))
        return matches(L"other\0ROOT\\ZAKOVDD\0") && matches(L"ZakoVDD\0") &&
                       !matches(L"Root\\ZakoVDD2\0") && !matches(L"\0")
                   ? Present : Failed;
    bool check = !wcscmp(mode, L"--verify");
    if (!check && wcscmp(mode, L"--install"))
        return Failed;

    HANDLE mutex = CreateMutexW(nullptr, TRUE, L"Global\\Macdows-ZakoVDD-Setup");
    if (!mutex || GetLastError() == ERROR_ALREADY_EXISTS)
        return Unknown;
    if (!check) {
        auto state = probe();
        if (state != Missing)
            return state;
    }
    wchar_t path[MAX_PATH]{};
    DWORD length = GetModuleFileNameW(nullptr, path, MAX_PATH);
    if (!length || length >= MAX_PATH || !wcsrchr(path, L'\\'))
        return InvalidFiles;
    std::wstring base(path, wcsrchr(path, L'\\') + 1);
    // Only these four files from qiin2333/zako-vdd v0.18.4 are used.
    Payload inf{L"ZakoVDD.inf", "f136b0319b353c2da13a69b0c87462ab056a36d0f2f622f12c3d315ecf1c8c9c"};
    Payload cat{L"zakovdd.cat", "30d08bda75f6075879bc99543fc6319d3592d93da56609851da9865f7b88c94b"};
    Payload dll{L"ZakoVDD.dll", "9f13f03b6525a7c9ee3a6d005ae4faa8ea397e00fdcfc329a954e33ae98a08a3"};
    Payload cer{L"ZakoVDD.cer", "2868b93cef7a36889acee210ceeec48fa2e874d8f209dd666b74b78208bcce8b"};
    if (!inf.verify(base) || !cat.verify(base) || !dll.verify(base) || !cer.verify(base))
        return InvalidFiles;
    if (check)
        return Present;
    if (!approveCatalogCertificate(cer.bytes))
        return Declined;
    // Another installer may have finished while the user reviewed the wizard.
    auto state = probe();
    return state == Missing ? install(base + inf.name) : state;
}
} // namespace

int WINAPI wWinMain(HINSTANCE, HINSTANCE, PWSTR mode, int) {
    SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
    return run(mode);
}
