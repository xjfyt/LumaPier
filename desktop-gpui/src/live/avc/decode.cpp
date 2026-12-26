// One synchronous system decoder per viewing session, confined to its
// decode thread. The sender supplies complete, ordered Annex B access units.
#include <windows.h>
#include <d3d10_1.h>
#include <d3d11.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mferror.h>
#include <mftransform.h>
#include <strmif.h>
#include <codecapi.h>
#include <wmcodecdsp.h>
#include <wrl/client.h>

#include <chrono>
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
    bool can_stage = false;
    int64_t readback_us = 0;
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> context;
    ComPtr<IMFDXGIDeviceManager> manager;
    ComPtr<ID3D11Texture2D> staging;
    ComPtr<IMFTransform> mft;
    ComPtr<IMFSample> sample;
    // Keep at most one validated output alive while checking whether a
    // newer P picture can replace it. A failed submit must leave it intact.
    ComPtr<IMFSample> pending;
    ComPtr<IMFMediaBuffer> pixels;

    Decoder(UINT32 w, UINT32 h) : width(w), height(h) {}

    ~Decoder() {
        close_transform();
        if (mf) MFShutdown();
        if (com) CoUninitialize();
    }

    void close_transform() {
        can_stage = false;
        readback_us = 0;
        pending.Reset();
        if (mft) {
            mft->ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            mft->ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
        }
        sample.Reset();
        pixels.Reset();
        mft.Reset();
        staging.Reset();
        manager.Reset();
        context.Reset();
        device.Reset();
        timestamp = 0;
    }

    // Negotiate DXVA before setting media types. Keep a separate
    // device per decoder so UI rendering cannot stall the MFT context.
    bool attach_device() {
        ComPtr<IMFAttributes> attrs;
        ComPtr<ID3D10Multithread> mt;
        UINT token = 0;
        if (FAILED(mft->GetAttributes(&attrs)) ||
            !MFGetAttributeUINT32(attrs.Get(), MF_SA_D3D11_AWARE, 0) ||
            FAILED(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr,
                D3D11_CREATE_DEVICE_VIDEO_SUPPORT, nullptr, 0, D3D11_SDK_VERSION,
                &device, nullptr, &context)) || FAILED(device.As(&mt))) return false;
        mt->SetMultithreadProtected(TRUE);
        // The latest sample stays alive until its replacement is validated.
        // Reserve two outstanding samples before negotiating media types.
        // Keep a transform advertising a smaller limit on single-frame reads.
        UINT32 count = 0;
        const auto limit = attrs->GetUINT32(MF_SA_MINIMUM_OUTPUT_SAMPLE_COUNT, &count);
        can_stage = SUCCEEDED(limit) ? count >= 2 :
            limit == MF_E_ATTRIBUTENOTFOUND &&
            SUCCEEDED(attrs->SetUINT32(MF_SA_MINIMUM_OUTPUT_SAMPLE_COUNT, 2));
        return SUCCEEDED(MFCreateDXGIDeviceManager(&token, &manager)) &&
            SUCCEEDED(manager->ResetDevice(device.Get(), token)) &&
            SUCCEEDED(mft->ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER,
                reinterpret_cast<ULONG_PTR>(manager.Get())));
    }

    bool start(bool gpu) {
        com = SUCCEEDED(CoInitializeEx(nullptr, COINIT_MULTITHREADED));
        if (!com) return false;
        mf = SUCCEEDED(MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET));
        if (!mf) return false;
        if (gpu && open_transform(true)) return true;
        close_transform();
        return open_transform(false, !gpu);
    }

    bool open_transform(bool gpu, bool repair = false) {
        if (FAILED(CoCreateInstance(__uuidof(CMSH264DecoderMFT), nullptr,
                CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&mft)))) return false;

        if (gpu && !attach_device()) return false;

        // The inbox H.264 decoder takes a DWORD here, unlike the encoder.
        ComPtr<ICodecAPI> api;
        VARIANT low{};
        low.vt = VT_UI4;
        low.ulVal = 1;
        if (FAILED(mft.As(&api)) || FAILED(api->SetValue(&CODECAPI_AVLowLatencyMode, &low)))
            return false;

        // Starting the default worker pool on a busy many-core PC can
        // consume most of the repair deadline. Leave normal startup and
        // the initial GPU-to-memory fallback under the decoder's control.
        if (repair && GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) > 4) {
            VARIANT workers{};
            workers.vt = VT_I4;
            workers.lVal = 4;
            (void)api->SetValue(&CODECAPI_AVDecNumWorkerThreads, &workers);
        }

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
                FAILED(mft->GetOutputStreamInfo(0, &info))) return false;
            if (device) {
                staging.Reset();
                return (info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES |
                    MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES)) != 0;
            }
            if ((info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES) ||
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

    void copy_planes(BYTE* dest, const BYTE* src, UINT pitch, UINT coded_rows) const {
        if (pitch == width && coded_rows == height) {
            std::memcpy(dest, src, width * height * 3 / 2);
            return;
        }
        for (UINT32 y = 0; y < height; ++y)
            std::memcpy(dest + y * width, src + y * pitch, width);
        for (UINT32 y = 0; y < height / 2; ++y)
            std::memcpy(dest + (height + y) * width, src + (coded_rows + y) * pitch, width);
    }

    // Hold the output sample until the copy completes. The decoder may
    // recycle its texture array slice as soon as the sample is released.
    bool read_texture(IMFSample* output, BYTE* dest) {
        ComPtr<IMFMediaBuffer> buf;
        ComPtr<IMFDXGIBuffer> surface;
        ComPtr<ID3D11Texture2D> texture;
        UINT index = 0;
        if (FAILED(output->GetBufferByIndex(0, &buf)) || FAILED(buf.As(&surface)) ||
            FAILED(surface->GetResource(IID_PPV_ARGS(&texture))) ||
            FAILED(surface->GetSubresourceIndex(&index))) return false;
        ComPtr<ID3D11Device> owner;
        texture->GetDevice(&owner);
        if (owner.Get() != device.Get()) return false;
        D3D11_TEXTURE2D_DESC d{};
        texture->GetDesc(&d);
        if (d.Format != DXGI_FORMAT_NV12 || d.MipLevels != 1 || index >= d.ArraySize ||
            d.SampleDesc.Count != 1 || d.Width < width || d.Height < rows ||
            ((d.Width | d.Height) & 1) || d.Width > 4096 || d.Height > 2304) return false;
        if (!dest) {
            pending = output;
            return true;
        }
        if (staging) {
            D3D11_TEXTURE2D_DESC prior{};
            staging->GetDesc(&prior);
            if (prior.Width != d.Width || prior.Height != d.Height) staging.Reset();
        }
        if (!staging) {
            d.ArraySize = 1;
            d.Usage = D3D11_USAGE_STAGING;
            d.BindFlags = d.MiscFlags = 0;
            d.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
            if (FAILED(device->CreateTexture2D(&d, nullptr, &staging))) return false;
        }
        // Time the copy and its synchronization, excluding device setup,
        // the CPU copy of the planes and the UI's upload of the result.
        using namespace std::chrono;
        const auto begin = steady_clock::now();
        context->CopySubresourceRegion(staging.Get(), 0, 0, 0, 0, texture.Get(), index, nullptr);
        D3D11_MAPPED_SUBRESOURCE map{};
        if (FAILED(context->Map(staging.Get(), 0, D3D11_MAP_READ, 0, &map))) return false;
        readback_us = duration_cast<microseconds>(steady_clock::now() - begin).count();
        // A decoder surface can have more rows than the negotiated
        // media type. Plane offsets must use the actual texture height.
        const bool ok = map.pData && map.RowPitch >= d.Width && map.RowPitch <= 65536;
        if (ok) copy_planes(dest, static_cast<const BYTE*>(map.pData), map.RowPitch, d.Height);
        context->Unmap(staging.Get(), 0);
        return ok;
    }

    bool read(BYTE* dest) {
        for (int pass = 0; pass < 3; ++pass) {
            if (pixels && FAILED(pixels->SetCurrentLength(0))) return false;
            MFT_OUTPUT_DATA_BUFFER result{};
            result.pSample = sample.Get();
            DWORD status = 0;
            const auto hr = mft->ProcessOutput(0, 1, &result, &status);
            ComPtr<IMFSample> provided;
            if (!sample) provided.Attach(result.pSample);
            if (result.pEvents) result.pEvents->Release();
            if (hr == MF_E_TRANSFORM_STREAM_CHANGE) {
                if (!configure()) return false;
                continue;
            }
            LONGLONG pts = 0;
            if (FAILED(hr) || result.dwStatus || !result.pSample ||
                FAILED(result.pSample->GetSampleTime(&pts)) || pts != timestamp) return false;
            if (device) return read_texture(provided.Get(), dest);
            if (!dest) return false;
            BYTE* src = nullptr;
            DWORD size = 0;
            if (FAILED(pixels->Lock(&src, nullptr, &size))) return false;
            const bool valid = size >= stride * rows * 3 / 2;
            if (valid) copy_planes(dest, src, stride, rows);
            return SUCCEEDED(pixels->Unlock()) && valid;
        }
        return false;
    }
};
} // namespace

static void* new_decoder(uint32_t w, uint32_t h, bool gpu) noexcept {
    if (!w || !h || ((w | h) & 1) || w > 3840 || h > 2160) return nullptr;
    auto* ctx = new (std::nothrow) Decoder(w, h);
    if (ctx && ctx->start(gpu)) return ctx;
    delete ctx;
    return nullptr;
}

extern "C" void* lp_dec_new(uint32_t w, uint32_t h) noexcept {
    return new_decoder(w, h, true);
}

extern "C" void* lp_dec_memory(uint32_t w, uint32_t h) noexcept {
    return new_decoder(w, h, false);
}

extern "C" int64_t lp_dec_readback_us(const void* ctx) noexcept {
    const auto* dec = static_cast<const Decoder*>(ctx);
    return dec && dec->device ? dec->readback_us : -1;
}

extern "C" int32_t lp_dec_frame(void* ctx, const uint8_t* data, uint32_t size,
                                uint8_t* out, uint32_t cap) noexcept {
    auto* dec = static_cast<Decoder*>(ctx);
    if (!dec || !data || !out || !size || size > 4 * 1024 * 1024) return 0;
    const auto n = dec->width * dec->height * 3 / 2;
    if (cap < n) return 0;
    const bool first_gpu = dec->device && dec->timestamp == 0;
    if (!dec->submit(data, size) || !dec->read(out)) {
        // The first access unit is independent. If SPS negotiation or
        // readback fails, retry it with a clean memory-backed decoder.
        if (!first_gpu) return 0;
        dec->close_transform();
        if (!dec->open_transform(false) || !dec->submit(data, size) || !dec->read(out)) return 0;
    }
    return static_cast<int32_t>(n);
}

// No input is consumed on the software path (0). Only non-initial
// GPU pictures may defer readback, never the independent retry above.
extern "C" int32_t lp_dec_stage(void* ctx, const uint8_t* data, uint32_t size) noexcept {
    auto* dec = static_cast<Decoder*>(ctx);
    if (!dec || !data || !size || size > 4 * 1024 * 1024) return -1;
    if (!dec->device || !dec->timestamp || !dec->can_stage) return 0;
    return dec->submit(data, size) && dec->read(nullptr) ? 1 : -1;
}

extern "C" int32_t lp_dec_present(void* ctx, uint8_t* out, uint32_t cap) noexcept {
    auto* dec = static_cast<Decoder*>(ctx);
    if (!dec || !dec->pending || !out || !dec->device) return 0;
    const auto n = dec->width * dec->height * 3 / 2;
    const bool ok = cap >= n && dec->read_texture(dec->pending.Get(), out);
    dec->pending.Reset();
    return ok ? static_cast<int32_t>(n) : 0;
}

extern "C" void lp_dec_free(void* ctx) noexcept {
    delete static_cast<Decoder*>(ctx);
}
