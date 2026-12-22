// One synchronous system decoder per viewing session, confined to its
// decode thread. The sender supplies complete, ordered Annex B access units.
#include <windows.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mferror.h>
#include <mftransform.h>
#include <strmif.h>
#include <codecapi.h>
#include <wmcodecdsp.h>
#include <wrl/client.h>

#include <cstdint>
#include <cstring>
#include <new>

namespace {
using Microsoft::WRL::ComPtr;

struct Decoder {
    const UINT32 width, height;
    UINT32 stride = 0, rows = 0;
    LONGLONG timestamp = 0;
    bool com = false, mf = false;
    ComPtr<IMFTransform> mft;
    ComPtr<IMFSample> sample;
    ComPtr<IMFMediaBuffer> pixels;

    Decoder(UINT32 w, UINT32 h) : width(w), height(h) {}

    ~Decoder() {
        if (mft) {
            mft->ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            mft->ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
        }
        sample.Reset();
        pixels.Reset();
        mft.Reset();
        if (mf) MFShutdown();
        if (com) CoUninitialize();
    }

    bool start() {
        com = SUCCEEDED(CoInitializeEx(nullptr, COINIT_MULTITHREADED));
        if (!com) return false;
        mf = SUCCEEDED(MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET));
        if (!mf || FAILED(CoCreateInstance(__uuidof(CMSH264DecoderMFT), nullptr,
                CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&mft)))) return false;

        // The inbox H.264 decoder takes a DWORD here, unlike the encoder.
        ComPtr<ICodecAPI> api;
        VARIANT low{};
        low.vt = VT_UI4;
        low.ulVal = 1;
        if (FAILED(mft.As(&api)) || FAILED(api->SetValue(&CODECAPI_AVLowLatencyMode, &low)))
            return false;

        ComPtr<IMFMediaType> type;
        return SUCCEEDED(MFCreateMediaType(&type)) &&
            SUCCEEDED(type->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video)) &&
            SUCCEEDED(type->SetGUID(MF_MT_SUBTYPE, MFVideoFormat_H264)) &&
            SUCCEEDED(MFSetAttributeSize(type.Get(), MF_MT_FRAME_SIZE, width, height)) &&
            SUCCEEDED(type->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive)) &&
            SUCCEEDED(mft->SetInputType(0, type.Get(), 0)) && configure() &&
            SUCCEEDED(mft->ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)) &&
            SUCCEEDED(mft->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0));
    }

    // SPS discovery can change 1920x1080 to 1920x1088. The UV plane starts
    // after all coded rows, not after the visible luma.
    bool layout(IMFMediaType* type) {
        GUID fmt{};
        UINT32 cols = 0;
        if (FAILED(type->GetGUID(MF_MT_SUBTYPE, &fmt)) || fmt != MFVideoFormat_NV12 ||
            FAILED(MFGetAttributeSize(type, MF_MT_FRAME_SIZE, &cols, &rows)) ||
            (cols | rows) & 1 || cols < width || cols > ((width + 15) & ~15u) ||
            rows < height || rows > ((height + 15) & ~15u)) return false;
        stride = MFGetAttributeUINT32(type, MF_MT_DEFAULT_STRIDE, cols);
        if (stride < cols || stride > 4096 || (stride & 1)) return false;

        MFVideoArea area{};
        const auto hr = type->GetBlob(MF_MT_MINIMUM_DISPLAY_APERTURE,
            reinterpret_cast<BYTE*>(&area), sizeof(area), nullptr);
        if (hr == MF_E_ATTRIBUTENOTFOUND) return cols == width && rows == height;
        return SUCCEEDED(hr) && area.OffsetX.value == 0 && area.OffsetX.fract == 0 &&
            area.OffsetY.value == 0 && area.OffsetY.fract == 0 &&
            area.Area.cx == static_cast<LONG>(width) && area.Area.cy == static_cast<LONG>(height);
    }

    bool configure() {
        for (DWORD i = 0; i < 16; ++i) {
            ComPtr<IMFMediaType> type;
            if (FAILED(mft->GetOutputAvailableType(0, i, &type))) return false;
            if (!layout(type.Get())) continue;
            if (FAILED(mft->SetOutputType(0, type.Get(), 0))) return false;
            ComPtr<IMFMediaType> actual;
            MFT_OUTPUT_STREAM_INFO info{};
            if (FAILED(mft->GetOutputCurrentType(0, &actual)) || !layout(actual.Get()) ||
                FAILED(mft->GetOutputStreamInfo(0, &info)) ||
                (info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES) ||
                info.cbSize < stride * rows * 3 / 2 || info.cbSize > 32 * 1024 * 1024)
                return false;
            sample.Reset();
            pixels.Reset();
            return SUCCEEDED(MFCreateSample(&sample)) &&
                SUCCEEDED(MFCreateMemoryBuffer(info.cbSize, &pixels)) &&
                SUCCEEDED(sample->AddBuffer(pixels.Get()));
        }
        return false;
    }

    bool submit(const BYTE* data, DWORD size) {
        ComPtr<IMFSample> packet;
        ComPtr<IMFMediaBuffer> bytes;
        BYTE* p = nullptr;
        if (FAILED(MFCreateSample(&packet)) || FAILED(MFCreateMemoryBuffer(size, &bytes)) ||
            FAILED(bytes->Lock(&p, nullptr, nullptr))) return false;
        std::memcpy(p, data, size);
        // Synthetic timestamps check one-in/one-out ordering, not playback time.
        constexpr LONGLONG step = 10000000 / 60;
        timestamp += step;
        return SUCCEEDED(bytes->Unlock()) && SUCCEEDED(bytes->SetCurrentLength(size)) &&
            SUCCEEDED(packet->AddBuffer(bytes.Get())) &&
            SUCCEEDED(packet->SetSampleTime(timestamp)) &&
            SUCCEEDED(packet->SetSampleDuration(step)) &&
            SUCCEEDED(mft->ProcessInput(0, packet.Get(), 0));
    }

    bool read(BYTE* dest) {
        for (int pass = 0; pass < 3; ++pass) {
            if (FAILED(pixels->SetCurrentLength(0))) return false;
            MFT_OUTPUT_DATA_BUFFER result{};
            result.pSample = sample.Get();
            DWORD status = 0;
            const auto hr = mft->ProcessOutput(0, 1, &result, &status);
            if (result.pEvents) result.pEvents->Release();
            if (hr == MF_E_TRANSFORM_STREAM_CHANGE) {
                if (!configure()) return false;
                continue;
            }
            LONGLONG pts = 0;
            if (FAILED(hr) || result.dwStatus || FAILED(sample->GetSampleTime(&pts)) ||
                pts != timestamp) return false;
            BYTE* src = nullptr;
            DWORD size = 0;
            if (FAILED(pixels->Lock(&src, nullptr, &size))) return false;
            const bool valid = size >= stride * rows * 3 / 2;
            if (valid) {
                for (UINT32 y = 0; y < height; ++y)
                    std::memcpy(dest + y * width, src + y * stride, width);
                for (UINT32 y = 0; y < height / 2; ++y)
                    std::memcpy(dest + (height + y) * width, src + (rows + y) * stride, width);
            }
            return SUCCEEDED(pixels->Unlock()) && valid;
        }
        return false;
    }
};
} // namespace

extern "C" void* lp_dec_new(uint32_t w, uint32_t h) noexcept {
    if (!w || !h || ((w | h) & 1) || w > 3840 || h > 2160) return nullptr;
    auto* ctx = new (std::nothrow) Decoder(w, h);
    if (ctx && ctx->start()) return ctx;
    delete ctx;
    return nullptr;
}

extern "C" int32_t lp_dec_frame(void* ctx, const uint8_t* data, uint32_t size,
                                uint8_t* out, uint32_t cap) noexcept {
    auto* dec = static_cast<Decoder*>(ctx);
    if (!dec || !data || !out || !size || size > 4 * 1024 * 1024) return 0;
    const auto n = dec->width * dec->height * 3 / 2;
    if (cap < n || !dec->submit(data, size) || !dec->read(out)) return 0;
    return static_cast<int32_t>(n);
}

extern "C" void lp_dec_free(void* ctx) noexcept {
    delete static_cast<Decoder*>(ctx);
}
