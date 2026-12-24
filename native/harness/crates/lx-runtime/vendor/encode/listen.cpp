// What one program and the programs it started play, and nothing else: the process loopback of
// Windows 10 2004 and later. Looked up while running, because older systems do not have it.
#include <windows.h>
#include <audioclient.h>
#include <mmdeviceapi.h>
#include <stdlib.h>
#include <string.h>

namespace {
const GUID AUDIO_CLIENT = {0x1CB9AD4C, 0xDBFA, 0x4C32, {0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2}};
const GUID CAPTURE_CLIENT = {0xC8ADBD64, 0xE71E, 0x48A0, {0xA4, 0xDE, 0x18, 0x5C, 0x39, 0x5C, 0xD3, 0x17}};
const GUID HANDLER = {0x41D949AB, 0x9862, 0x444A, {0x80, 0xF6, 0xC2, 0x61, 0x33, 0x4D, 0xA5, 0xEB}};
const GUID AGILE = {0x94EA2B94, 0xE9CC, 0x49E0, {0xC0, 0xFF, 0xEE, 0x64, 0xCA, 0x8F, 0x5B, 0x90}};
const GUID UNKNOWN = {0, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};

// Told when the device is there. A COM object written out by hand.
struct Handler {
    const void *const *table;
    LONG refs;
    HANDLE done;
};
HRESULT STDMETHODCALLTYPE query(Handler *h, REFIID id, void **out) {
    if (!out) return E_POINTER;
    *out = nullptr;
    if (id != UNKNOWN && id != HANDLER && id != AGILE) return E_NOINTERFACE;
    InterlockedIncrement(&h->refs);
    *out = h;
    return S_OK;
}
ULONG STDMETHODCALLTYPE add(Handler *h) { return InterlockedIncrement(&h->refs); }
ULONG STDMETHODCALLTYPE release(Handler *h) {
    LONG left = InterlockedDecrement(&h->refs);
    if (!left) {
        CloseHandle(h->done);
        free(h);
    }
    return left;
}
HRESULT STDMETHODCALLTYPE completed(Handler *h, IActivateAudioInterfaceAsyncOperation *) {
    SetEvent(h->done);
    return S_OK;
}
const void *const TABLE[] = {reinterpret_cast<const void *>(&query), reinterpret_cast<const void *>(&add), reinterpret_cast<const void *>(&release), reinterpret_cast<const void *>(&completed)};

// AUDIOCLIENT_ACTIVATION_PARAMS, which not every set of headers has.
struct Wanted {
    DWORD kind; // 1: process loopback
    DWORD process;
    DWORD mode; // 0: with the processes it started
};
struct Listener {
    IAudioClient *client;
    IAudioCaptureClient *capture;
    HANDLE ready;
    bool com;
};
template <class T> void drop(T *&p) {
    if (p) p->Release();
    p = nullptr;
}

HRESULT activate(DWORD process, IAudioClient **out) {
    HMODULE lib = LoadLibraryExW(L"mmdevapi.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
    auto begin = lib ? reinterpret_cast<HRESULT(STDAPICALLTYPE *)(LPCWSTR, REFIID, PROPVARIANT *, Handler *, IActivateAudioInterfaceAsyncOperation **)>(
                           reinterpret_cast<void *>(GetProcAddress(lib, "ActivateAudioInterfaceAsync")))
                     : nullptr;
    if (!begin) return E_NOTIMPL;
    Handler *handler = static_cast<Handler *>(calloc(1, sizeof(Handler)));
    if (!handler) return E_OUTOFMEMORY;
    handler->table = TABLE;
    handler->refs = 1;
    handler->done = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    Wanted wanted = {1, process, 0};
    PROPVARIANT how = {};
    how.vt = VT_BLOB;
    how.blob.cbSize = sizeof(wanted);
    how.blob.pBlobData = reinterpret_cast<BYTE *>(&wanted);
    IActivateAudioInterfaceAsyncOperation *work = nullptr;
    HRESULT hr = begin(L"VAD\\Process_Loopback", AUDIO_CLIENT, &how, handler, &work);
    if (SUCCEEDED(hr)) hr = WaitForSingleObject(handler->done, 5000) == WAIT_OBJECT_0 ? S_OK : HRESULT_FROM_WIN32(ERROR_TIMEOUT);
    IUnknown *found = nullptr;
    HRESULT result = hr;
    if (SUCCEEDED(hr)) hr = work->GetActivateResult(&result, &found);
    if (SUCCEEDED(hr)) hr = result;
    if (SUCCEEDED(hr) && !found) hr = E_FAIL;
    if (SUCCEEDED(hr)) hr = found->QueryInterface(AUDIO_CLIENT, reinterpret_cast<void **>(out));
    drop(found);
    drop(work);
    release(handler);
    return hr;
}
} // namespace

extern "C" {
void lx_listen_close(Listener *l) {
    if (!l) return;
    if (l->client) l->client->Stop();
    drop(l->capture);
    drop(l->client);
    if (l->ready) CloseHandle(l->ready);
    if (l->com) CoUninitialize();
    free(l);
}

// Two channels of 32 bit floats. All three functions belong on the same thread.
Listener *lx_listen_open(DWORD process, DWORD rate, HRESULT *why) {
    Listener *l = static_cast<Listener *>(calloc(1, sizeof(Listener)));
    if (!l) return nullptr;
    l->com = SUCCEEDED(CoInitializeEx(nullptr, COINIT_MULTITHREADED));
    l->ready = CreateEventW(nullptr, FALSE, FALSE, nullptr);
    WAVEFORMATEX format = {3 /* float */, 2, rate, rate * 8, 8, 32, 0};
    HRESULT hr = activate(process, &l->client);
    // Loopback, told by an event, converted to the format above.
    if (SUCCEEDED(hr)) hr = l->client->Initialize(AUDCLNT_SHAREMODE_SHARED, 0x00020000 | 0x00040000 | 0x80000000 | 0x08000000, 2000000, 0, &format, nullptr);
    if (SUCCEEDED(hr)) hr = l->client->SetEventHandle(l->ready);
    if (SUCCEEDED(hr)) hr = l->client->GetService(CAPTURE_CLIENT, reinterpret_cast<void **>(&l->capture));
    if (SUCCEEDED(hr)) hr = l->client->Start();
    *why = hr;
    if (FAILED(hr)) {
        lx_listen_close(l);
        return nullptr;
    }
    return l;
}

// Waits a little for the next piece and copies it. The number of frames, 0 when none came, negative
// when the device is gone. `ago` says how long ago the first of them was played, in 100 ns.
int lx_listen_read(Listener *l, DWORD wait, float *out, DWORD room, UINT64 *ago) {
    UINT32 frames = 0;
    if (FAILED(l->capture->GetNextPacketSize(&frames))) return -1;
    if (!frames) {
        WaitForSingleObject(l->ready, wait);
        if (FAILED(l->capture->GetNextPacketSize(&frames))) return -1;
        if (!frames) return 0;
    }
    BYTE *data = nullptr;
    DWORD flags = 0;
    UINT64 at = 0;
    HRESULT hr = l->capture->GetBuffer(&data, &frames, &flags, nullptr, &at);
    if (FAILED(hr)) return -1;
    if (hr != S_OK) return 0;
    UINT32 n = frames < room ? frames : room;
    if (flags & AUDCLNT_BUFFERFLAGS_SILENT) memset(out, 0, n * 8);
    else memcpy(out, data, n * 8);
    l->capture->ReleaseBuffer(frames);
    LARGE_INTEGER now, second;
    QueryPerformanceCounter(&now);
    QueryPerformanceFrequency(&second);
    UINT64 clock = UINT64(now.QuadPart / second.QuadPart) * 10000000 + UINT64(now.QuadPart % second.QuadPart) * 10000000 / second.QuadPart;
    *ago = at && !(flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR) && clock > at ? clock - at : 0;
    return int(n);
}
}
