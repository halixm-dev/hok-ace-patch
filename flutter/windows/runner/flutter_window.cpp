#include "flutter_window.h"

#include <flutter/standard_method_codec.h>
#include <shobjidl.h>
#include <shellapi.h>
#include <windows.h>

#include <optional>
#include <string>

#include "flutter/generated_plugin_registrant.h"
#include "utils.h"

namespace {

std::wstring Utf16FromUtf8(const std::string& utf8) {
  if (utf8.empty()) {
    return std::wstring();
  }
  int target_length = ::MultiByteToWideChar(
      CP_UTF8, MB_ERR_INVALID_CHARS, utf8.data(),
      static_cast<int>(utf8.size()), nullptr, 0);
  if (target_length <= 0) {
    return std::wstring();
  }
  std::wstring utf16(static_cast<size_t>(target_length), L'\0');
  int converted = ::MultiByteToWideChar(
      CP_UTF8, MB_ERR_INVALID_CHARS, utf8.data(),
      static_cast<int>(utf8.size()), utf16.data(), target_length);
  if (converted <= 0) {
    return std::wstring();
  }
  return utf16;
}

std::string LookupStringArg(const flutter::EncodableMap& args, const char* key) {
  auto it = args.find(flutter::EncodableValue(key));
  if (it == args.end()) {
    return std::string();
  }
  if (const auto* value = std::get_if<std::string>(&it->second)) {
    return *value;
  }
  return std::string();
}

std::optional<std::string> PickDirectoryDialog(HWND owner,
                                               const std::wstring& title,
                                               const std::wstring& initial_dir) {
  IFileOpenDialog* dialog = nullptr;
  HRESULT hr = ::CoCreateInstance(CLSID_FileOpenDialog, nullptr,
                                  CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&dialog));
  if (FAILED(hr) || dialog == nullptr) {
    return std::nullopt;
  }

  DWORD options = 0;
  if (SUCCEEDED(dialog->GetOptions(&options))) {
    dialog->SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM |
                       FOS_PATHMUSTEXIST);
  }
  if (!title.empty()) {
    dialog->SetTitle(title.c_str());
  }
  if (!initial_dir.empty() &&
      ::GetFileAttributesW(initial_dir.c_str()) != INVALID_FILE_ATTRIBUTES) {
    IShellItem* folder_item = nullptr;
    if (SUCCEEDED(::SHCreateItemFromParsingName(initial_dir.c_str(), nullptr,
                                                IID_PPV_ARGS(&folder_item))) &&
        folder_item != nullptr) {
      dialog->SetFolder(folder_item);
      folder_item->Release();
    }
  }

  std::optional<std::string> result;
  if (SUCCEEDED(dialog->Show(owner))) {
    IShellItem* item = nullptr;
    if (SUCCEEDED(dialog->GetResult(&item)) && item != nullptr) {
      PWSTR psz_path = nullptr;
      if (SUCCEEDED(item->GetDisplayName(SIGDN_FILESYSPATH, &psz_path)) &&
          psz_path != nullptr) {
        result = Utf8FromUtf16(psz_path);
        ::CoTaskMemFree(psz_path);
      }
      item->Release();
    }
  }
  dialog->Release();
  return result;
}

std::optional<std::string> SaveFileDialog(HWND owner,
                                          const std::wstring& title,
                                          const std::wstring& initial_file,
                                          const std::wstring& default_ext) {
  IFileSaveDialog* dialog = nullptr;
  HRESULT hr = ::CoCreateInstance(CLSID_FileSaveDialog, nullptr,
                                  CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&dialog));
  if (FAILED(hr) || dialog == nullptr) {
    return std::nullopt;
  }

  const COMDLG_FILTERSPEC filters[] = {{L"Text files (*.txt)", L"*.txt"}};
  dialog->SetFileTypes(1, filters);
  if (!title.empty()) {
    dialog->SetTitle(title.c_str());
  }
  if (!initial_file.empty()) {
    dialog->SetFileName(initial_file.c_str());
  }
  if (!default_ext.empty()) {
    dialog->SetDefaultExtension(default_ext.c_str());
  }

  std::optional<std::string> result;
  if (SUCCEEDED(dialog->Show(owner))) {
    IShellItem* item = nullptr;
    if (SUCCEEDED(dialog->GetResult(&item)) && item != nullptr) {
      PWSTR psz_path = nullptr;
      if (SUCCEEDED(item->GetDisplayName(SIGDN_FILESYSPATH, &psz_path)) &&
          psz_path != nullptr) {
        result = Utf8FromUtf16(psz_path);
        ::CoTaskMemFree(psz_path);
      }
      item->Release();
    }
  }
  dialog->Release();
  return result;
}

std::optional<int64_t> FreeSpaceBytes(const std::wstring& raw_path) {
  if (raw_path.empty()) {
    return std::nullopt;
  }
  std::wstring probe = raw_path;
  while (probe.size() > 3 &&
         (probe.back() == L'\\' || probe.back() == L'/')) {
    probe.pop_back();
  }
  while (!probe.empty() &&
         ::GetFileAttributesW(probe.c_str()) == INVALID_FILE_ATTRIBUTES) {
    size_t sep = probe.find_last_of(L"\\/");
    if (sep == std::wstring::npos) {
      return std::nullopt;
    }
    if (sep == 2 && probe.size() >= 3 && probe[1] == L':') {
      probe = probe.substr(0, 3);
      break;
    }
    if (sep == 0) {
      return std::nullopt;
    }
    probe = probe.substr(0, sep);
  }
  ULARGE_INTEGER available{};
  if (!::GetDiskFreeSpaceExW(probe.c_str(), &available, nullptr, nullptr)) {
    return std::nullopt;
  }
  return static_cast<int64_t>(available.QuadPart);
}

bool OpenHttpsUrl(HWND owner, const std::string& raw_url) {
  if (raw_url.size() <= 8 || raw_url.rfind("https://", 0) != 0) {
    return false;
  }
  for (unsigned char ch : raw_url) {
    if (ch <= 0x20 || ch == 0x7f) {
      return false;
    }
  }
  std::wstring wide_url = Utf16FromUtf8(raw_url);
  if (wide_url.empty()) {
    return false;
  }
  HINSTANCE handle = ::ShellExecuteW(owner, L"open", wide_url.c_str(), nullptr,
                                     nullptr, SW_SHOWNORMAL);
  return reinterpret_cast<intptr_t>(handle) > 32;
}

}  // namespace

FlutterWindow::FlutterWindow(const flutter::DartProject& project)
    : project_(project) {}

FlutterWindow::~FlutterWindow() {}

bool FlutterWindow::OnCreate() {
  if (!Win32Window::OnCreate()) {
    return false;
  }

  RECT frame = GetClientArea();

  // The size here must match the window dimensions to avoid unnecessary surface
  // creation / destruction in the startup path.
  flutter_controller_ = std::make_unique<flutter::FlutterViewController>(
      frame.right - frame.left, frame.bottom - frame.top, project_);
  // Ensure that basic setup of the controller was successful.
  if (!flutter_controller_->engine() || !flutter_controller_->view()) {
    return false;
  }
  RegisterPlugins(flutter_controller_->engine());

  host_channel_ =
      std::make_unique<flutter::MethodChannel<flutter::EncodableValue>>(
          flutter_controller_->engine()->messenger(), "hokace/windows_host",
          &flutter::StandardMethodCodec::GetInstance());
  host_channel_->SetMethodCallHandler(
      [this](const flutter::MethodCall<flutter::EncodableValue>& call,
             std::unique_ptr<flutter::MethodResult<flutter::EncodableValue>>
                 result) {
        const auto* args =
            std::get_if<flutter::EncodableMap>(call.arguments());
        if (call.method_name() == "pickDirectory") {
          std::wstring title =
              args ? Utf16FromUtf8(LookupStringArg(*args, "title"))
                   : std::wstring();
          std::wstring initial_dir =
              args ? Utf16FromUtf8(LookupStringArg(*args, "initialDir"))
                   : std::wstring();
          auto picked =
              PickDirectoryDialog(GetHandle(), title, initial_dir);
          if (picked.has_value()) {
            result->Success(flutter::EncodableValue(*picked));
          } else {
            result->Success();
          }
        } else if (call.method_name() == "saveFile") {
          std::wstring title =
              args ? Utf16FromUtf8(LookupStringArg(*args, "title"))
                   : std::wstring();
          std::wstring initial_file =
              args ? Utf16FromUtf8(LookupStringArg(*args, "initialFile"))
                   : std::wstring();
          std::wstring default_ext =
              args ? Utf16FromUtf8(LookupStringArg(*args, "defaultExt"))
                   : std::wstring();
          auto saved = SaveFileDialog(GetHandle(), title, initial_file,
                                      default_ext);
          if (saved.has_value()) {
            result->Success(flutter::EncodableValue(*saved));
          } else {
            result->Success();
          }
        } else if (call.method_name() == "freeSpaceBytes") {
          std::wstring path =
              args ? Utf16FromUtf8(LookupStringArg(*args, "path"))
                   : std::wstring();
          auto bytes = FreeSpaceBytes(path);
          if (bytes.has_value()) {
            result->Success(flutter::EncodableValue(*bytes));
          } else {
            result->Success();
          }
        } else if (call.method_name() == "setPreventClose") {
          bool prevent = false;
          if (args != nullptr) {
            auto it = args->find(flutter::EncodableValue("prevent"));
            if (it != args->end()) {
              if (const auto* val = std::get_if<bool>(&it->second)) {
                prevent = *val;
              }
            }
          }
          prevent_close_ = prevent;
          result->Success(flutter::EncodableValue(true));
        } else if (call.method_name() == "openUrl") {
          std::string url =
              args ? LookupStringArg(*args, "url") : std::string();
          bool opened = OpenHttpsUrl(GetHandle(), url);
          result->Success(flutter::EncodableValue(opened));
        } else if (call.method_name() == "closeWindow") {
          prevent_close_ = false;
          ::PostMessageW(GetHandle(), WM_CLOSE, 0, 0);
          result->Success(flutter::EncodableValue(true));
        } else {
          result->NotImplemented();
        }
      });

  SetChildContent(flutter_controller_->view()->GetNativeWindow());

  flutter_controller_->engine()->SetNextFrameCallback([&]() {
    this->Show();
  });

  // Flutter can complete the first frame before the "show window" callback is
  // registered. The following call ensures a frame is pending to ensure the
  // window is shown. It is a no-op if the first frame hasn't completed yet.
  flutter_controller_->ForceRedraw();

  return true;
}

void FlutterWindow::OnDestroy() {
  if (flutter_controller_) {
    flutter_controller_ = nullptr;
  }

  Win32Window::OnDestroy();
}

LRESULT
FlutterWindow::MessageHandler(HWND hwnd, UINT const message,
                              WPARAM const wparam,
                              LPARAM const lparam) noexcept {
  // Give Flutter, including plugins, an opportunity to handle window messages.
  if (flutter_controller_) {
    std::optional<LRESULT> result =
        flutter_controller_->HandleTopLevelWindowProc(hwnd, message, wparam,
                                                      lparam);
    if (result) {
      return *result;
    }
  }

  switch (message) {
    case WM_CLOSE:
      if (prevent_close_ && host_channel_) {
        host_channel_->InvokeMethod("onCloseRequested", nullptr);
        return 0;
      }
      break;
    case WM_FONTCHANGE:
      flutter_controller_->engine()->ReloadSystemFonts();
      break;
  }

  return Win32Window::MessageHandler(hwnd, message, wparam, lparam);
}
