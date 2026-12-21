#include <windows.h>
#include <msi.h>
#include <shlobj.h>

#include <cstring>
#include <string>

namespace {
constexpr wchar_t title[] = L"LumaPier 安装程序";

// Keep a single installer identity. Windows Installer owns the wizard,
// elevation, service installation, rollback, upgrades and uninstall entry.
struct StagedPackage {
    std::wstring directory;
    std::wstring path;
    HANDLE folderLock = INVALID_HANDLE_VALUE;
    HANDLE reader = INVALID_HANDLE_VALUE;

    ~StagedPackage() {
        if (reader != INVALID_HANDLE_VALUE) CloseHandle(reader);
        if (!path.empty()) DeleteFileW(path.c_str());
        if (folderLock != INVALID_HANDLE_VALUE) CloseHandle(folderLock);
        if (!directory.empty()) RemoveDirectoryW(directory.c_str());
    }

    UINT prepare(HINSTANCE instance) {
        HRSRC resource = FindResourceW(instance, MAKEINTRESOURCEW(101), RT_RCDATA);
        if (!resource) return ERROR_RESOURCE_DATA_NOT_FOUND;
        const DWORD size = SizeofResource(instance, resource);
        const auto data = static_cast<const BYTE*>(LockResource(LoadResource(instance, resource)));
        if (!size || !data) return ERROR_INSTALL_PACKAGE_INVALID;

        // Stage only in the current user's profile, independent of the working
        // directory and TEMP overrides. Never reuse an existing directory.
        GUID guid{};
        wchar_t id[40]{};
        if (FAILED(CoCreateGuid(&guid)) || !StringFromGUID2(guid, id, ARRAYSIZE(id)))
            return ERROR_INSTALL_TEMP_UNWRITABLE;
        PWSTR profile = nullptr;
        if (FAILED(SHGetKnownFolderPath(FOLDERID_LocalAppData, 0, nullptr, &profile)))
            return ERROR_INSTALL_TEMP_UNWRITABLE;
        std::wstring folder = std::wstring(profile) + L"\\LumaPierSetup-" + id;
        CoTaskMemFree(profile);
        if (!CreateDirectoryW(folder.c_str(), nullptr)) return GetLastError();
        directory.swap(folder);
        folderLock = CreateFileW(directory.c_str(), FILE_READ_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_WRITE,
                                 nullptr, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                                 nullptr);
        if (folderLock == INVALID_HANDLE_VALUE) return GetLastError();
        BY_HANDLE_FILE_INFORMATION info{};
        if (!GetFileInformationByHandle(folderLock, &info) ||
            (info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT))
            return ERROR_INSTALL_TEMP_UNWRITABLE;
        std::wstring package = directory + L"\\LumaPier.msi";
        HANDLE writer = CreateFileW(package.c_str(), GENERIC_WRITE, 0, nullptr,
                                    CREATE_NEW, FILE_ATTRIBUTE_TEMPORARY, nullptr);
        if (writer == INVALID_HANDLE_VALUE) return GetLastError();
        path.swap(package);
        DWORD written = 0;
        const BOOL saved = WriteFile(writer, data, size, &written, nullptr);
        CloseHandle(writer);
        if (!saved || written != size) return ERROR_WRITE_FAULT;

        // Verify the file after reopening and deny writes/deletes until MSI
        // returns, including while its UAC prompt is pending.
        reader = CreateFileW(path.c_str(), GENERIC_READ, FILE_SHARE_READ, nullptr,
                             OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT, nullptr);
        if (reader == INVALID_HANDLE_VALUE) return GetLastError();
        LARGE_INTEGER length{};
        if (!GetFileSizeEx(reader, &length) || length.QuadPart != size)
            return ERROR_INSTALL_PACKAGE_INVALID;
        BYTE buffer[16384];
        for (DWORD offset = 0; offset < size;) {
            DWORD count = 0;
            if (!ReadFile(reader, buffer, sizeof(buffer), &count, nullptr) ||
                !count || count > size - offset || std::memcmp(buffer, data + offset, count))
                return ERROR_INSTALL_PACKAGE_INVALID;
            offset += count;
        }
        return ERROR_SUCCESS;
    }
};
} // namespace

int WINAPI wWinMain(HINSTANCE instance, HINSTANCE, PWSTR arguments, int) {
    const bool quiet = lstrcmpiW(arguments, L"/quiet /norestart") == 0;
    if (*arguments && !quiet) return ERROR_INVALID_COMMAND_LINE;
    if (quiet && !IsUserAnAdmin()) return ERROR_ELEVATION_REQUIRED;

    StagedPackage package;
    const UINT result = package.prepare(instance);
    if (result != ERROR_SUCCESS) {
        if (!quiet) {
            const auto message = L"无法准备安装文件，请检查磁盘空间或重新下载安装包。\n错误代码：" +
                                 std::to_wstring(result);
            MessageBoxW(nullptr, message.c_str(), title, MB_OK | MB_ICONERROR);
        }
        return static_cast<int>(result);
    }
    MsiSetInternalUI(quiet ? INSTALLUILEVEL_NONE : INSTALLUILEVEL_FULL, nullptr);
    const auto options = quiet ? L"REBOOT=ReallySuppress LAUNCH_TRAY_APP=0" : L"";
    return static_cast<int>(MsiInstallProductW(package.path.c_str(), options));
}
