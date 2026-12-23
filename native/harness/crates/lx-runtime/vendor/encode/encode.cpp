// Writes FLAC, ALAC, MP3 and AAC with the encoders that come with Windows 10 and later (Media
// Foundation). The libraries are loaded on first use: most sessions never convert anything.
#include <initguid.h>
#include <windows.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mfreadwrite.h>
#include <mftransform.h>
#include <mferror.h>
#include <stdlib.h>
#include <string.h>

namespace {
DEFINE_MEDIATYPE_GUID(FormatFlac, 0xF1AC);
DEFINE_MEDIATYPE_GUID(FormatAlac, 0x6C61);

struct Library {
    decltype(&MFStartup) startup;
    decltype(&MFShutdown) shutdown;
    decltype(&MFCreateMediaType) media_type;
    decltype(&MFCreateSample) sample;
    decltype(&MFCreateMemoryBuffer) buffer;
    decltype(&MFCreateSinkWriterFromURL) writer;
    decltype(&MFTranscodeGetAudioOutputAvailableTypes) types;
    bool ready;
};

template <class T> void find(HMODULE from, const char *name, T &to) {
    to = from ? reinterpret_cast<T>(reinterpret_cast<void *>(GetProcAddress(from, name))) : nullptr;
}

Library load() {
    Library l = {};
    HMODULE plat = LoadLibraryExW(L"mfplat.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
    HMODULE rw = LoadLibraryExW(L"mfreadwrite.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
    HMODULE mf = LoadLibraryExW(L"mf.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
    find(plat, "MFStartup", l.startup);
    find(plat, "MFShutdown", l.shutdown);
    find(plat, "MFCreateMediaType", l.media_type);
    find(plat, "MFCreateSample", l.sample);
    find(plat, "MFCreateMemoryBuffer", l.buffer);
    find(rw, "MFCreateSinkWriterFromURL", l.writer);
    find(mf, "MFTranscodeGetAudioOutputAvailableTypes", l.types);
    l.ready = l.startup && l.shutdown && l.media_type && l.sample && l.buffer && l.writer && l.types;
    return l;
}

template <class T> void drop(T *&p) {
    if (p) p->Release();
    p = nullptr;
}

struct Encoder {
    Library lib;
    IMFSinkWriter *writer;
    DWORD stream;
    UINT32 frame, rate;
    UINT64 done;
    bool com, started;
};

// The best variant the encoder offers for this many channels at this rate.
HRESULT choose(const Library &lib, REFGUID format, UINT32 channels, UINT32 rate, UINT32 bits, IMFMediaType **out) {
    IMFCollection *all = nullptr;
    HRESULT hr = lib.types(format, MFT_ENUM_FLAG_ALL, nullptr, &all);
    if (FAILED(hr)) return hr;
    DWORD count = 0;
    all->GetElementCount(&count);
    UINT32 best = 0;
    for (DWORD i = 0; i < count; i++) {
        IUnknown *raw = nullptr;
        IMFMediaType *type = nullptr;
        if (SUCCEEDED(all->GetElement(i, &raw)) && raw) raw->QueryInterface(IID_PPV_ARGS(&type));
        drop(raw);
        if (!type) continue;
        UINT32 c = 0, r = 0, b = 0, speed = 0;
        type->GetUINT32(MF_MT_AUDIO_NUM_CHANNELS, &c);
        type->GetUINT32(MF_MT_AUDIO_SAMPLES_PER_SECOND, &r);
        type->GetUINT32(MF_MT_AUDIO_BITS_PER_SAMPLE, &b);
        type->GetUINT32(MF_MT_AUDIO_AVG_BYTES_PER_SECOND, &speed);
        if (c == channels && r == rate && (!bits || b == bits) && (!*out || speed > best)) {
            drop(*out);
            *out = type;
            best = speed;
        } else {
            drop(type);
        }
    }
    drop(all);
    return *out ? S_OK : MF_E_INVALIDMEDIATYPE;
}

void close(Encoder *e) {
    drop(e->writer);
    if (e->started) e->lib.shutdown();
    if (e->com) CoUninitialize();
    free(e);
}

HRESULT open(Encoder *e, const wchar_t *path, int kind, UINT32 channels, UINT32 rate, UINT32 bits) {
    e->com = SUCCEEDED(CoInitializeEx(nullptr, COINIT_MULTITHREADED));
    e->lib = load();
    if (!e->lib.ready) return HRESULT_FROM_WIN32(ERROR_MOD_NOT_FOUND);
    HRESULT hr = e->lib.startup(MF_VERSION, MFSTARTUP_LITE);
    if (FAILED(hr)) return hr;
    e->started = true;
    const GUID formats[] = {FormatFlac, FormatAlac, MFAudioFormat_MP3, MFAudioFormat_AAC};
    IMFMediaType *out = nullptr, *in = nullptr;
    // The lossy encoders have no depth of their own.
    hr = choose(e->lib, formats[kind], channels, rate, kind < 2 ? bits : 0, &out);
    if (SUCCEEDED(hr)) hr = e->lib.writer(path, nullptr, nullptr, &e->writer);
    if (SUCCEEDED(hr)) hr = e->writer->AddStream(out, &e->stream);
    if (SUCCEEDED(hr)) hr = e->lib.media_type(&in);
    if (SUCCEEDED(hr)) {
        e->frame = channels * bits / 8;
        e->rate = rate;
        in->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Audio);
        in->SetGUID(MF_MT_SUBTYPE, MFAudioFormat_PCM);
        in->SetUINT32(MF_MT_AUDIO_NUM_CHANNELS, channels);
        in->SetUINT32(MF_MT_AUDIO_SAMPLES_PER_SECOND, rate);
        in->SetUINT32(MF_MT_AUDIO_BITS_PER_SAMPLE, bits);
        in->SetUINT32(MF_MT_AUDIO_BLOCK_ALIGNMENT, e->frame);
        in->SetUINT32(MF_MT_AUDIO_AVG_BYTES_PER_SECOND, e->frame * rate);
        in->SetUINT32(MF_MT_ALL_SAMPLES_INDEPENDENT, TRUE);
        hr = e->writer->SetInputMediaType(e->stream, in, nullptr);
    }
    if (SUCCEEDED(hr)) hr = e->writer->BeginWriting();
    drop(in);
    drop(out);
    return hr;
}
}

// kind: 0 FLAC, 1 ALAC, 2 MP3, 3 AAC. Use one encoder on one thread only.
extern "C" Encoder *lx_encode_open(const wchar_t *path, int kind, UINT32 channels, UINT32 rate, UINT32 bits, HRESULT *error) {
    Encoder *e = static_cast<Encoder *>(calloc(1, sizeof(Encoder)));
    if (!e || kind < 0 || kind > 3) {
        free(e);
        *error = E_INVALIDARG;
        return nullptr;
    }
    *error = open(e, path, kind, channels, rate, bits);
    if (SUCCEEDED(*error)) return e;
    close(e);
    return nullptr;
}

extern "C" HRESULT lx_encode_write(Encoder *e, const void *pcm, UINT32 frames) {
    IMFMediaBuffer *buffer = nullptr;
    IMFSample *sample = nullptr;
    BYTE *to = nullptr;
    DWORD bytes = frames * e->frame;
    HRESULT hr = e->lib.buffer(bytes, &buffer);
    if (SUCCEEDED(hr)) hr = buffer->Lock(&to, nullptr, nullptr);
    if (SUCCEEDED(hr)) {
        memcpy(to, pcm, bytes);
        buffer->Unlock();
        buffer->SetCurrentLength(bytes);
        hr = e->lib.sample(&sample);
    }
    if (SUCCEEDED(hr)) {
        LONGLONG from = static_cast<LONGLONG>(e->done * 10000000 / e->rate);
        e->done += frames;
        sample->AddBuffer(buffer);
        sample->SetSampleTime(from);
        sample->SetSampleDuration(static_cast<LONGLONG>(e->done * 10000000 / e->rate) - from);
        hr = e->writer->WriteSample(e->stream, sample);
    }
    drop(sample);
    drop(buffer);
    return hr;
}

extern "C" HRESULT lx_encode_close(Encoder *e, int whole) {
    // Also for a file nobody wants: released half way, the writer and the thread of the FLAC encoder
    // can wait for each other forever.
    HRESULT hr = e->writer->Finalize();
    close(e);
    return whole ? hr : S_OK;
}
