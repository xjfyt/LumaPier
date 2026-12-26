// Windows low-latency H.264 sender. All calls on a context must run on
// its creating worker. A failed frame invalidates the prediction chain:
// callers must discard the encoder and fall back to independent pictures.
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#include <d3d10_1.h>
#include <d3d11.h>
#include <dxgi1_2.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mferror.h>
#include <mftransform.h>
#include <strmif.h>
#include <codecapi.h>
#include <wrl/client.h>
#include <chrono>
#include <cstdint>
#include <cstring>
#include <memory>
#include <vector>

namespace {
using Microsoft::WRL::ComPtr;
using Clock = std::chrono::steady_clock;

// Keep errors inside this translation unit. Only the Rust caller decides
// when to try a different format.
void check(HRESULT hr) {
    if (FAILED(hr)) throw hr;
}

struct Runtime {
    Runtime() {
        check(CoInitializeEx(nullptr, COINIT_MULTITHREADED));
        const auto hr = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET);
        if (FAILED(hr)) {
            CoUninitialize();
            throw hr;
        }
    }
    ~Runtime() {
        MFShutdown();
        CoUninitialize();
    }
};

struct Candidates {
    IMFActivate** items = nullptr;
    UINT32 count = 0;
    ~Candidates() {
        for (UINT32 i = 0; i < count; ++i) items[i]->Release();
        CoTaskMemFree(items);
    }
    HRESULT list(const LUID& gpu) {
        MFT_REGISTER_TYPE_INFO raw{MFMediaType_Video, MFVideoFormat_NV12};
        MFT_REGISTER_TYPE_INFO coded{MFMediaType_Video, MFVideoFormat_H264};
        ComPtr<IMFAttributes> filter;
        check(MFCreateAttributes(&filter, 1));
        check(filter->SetBlob(MFT_ENUM_ADAPTER_LUID,
            reinterpret_cast<const BYTE*>(&gpu), sizeof(gpu)));
        return MFTEnum2(MFT_CATEGORY_VIDEO_ENCODER,
            MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
            &raw, &coded, filter.Get(), &items, &count);
    }
};

// Only AllocateSample may hand a surface back for writing. An output event
// alone does not prove that the MFT released the previous input sample.
struct InputPool {
    ComPtr<IMFVideoSampleAllocatorEx> allocator;
    ComPtr<IMFVideoSampleAllocatorCallback> status;
    ComPtr<ID3D11DeviceContext> context;

    ~InputPool() {
        if (allocator) allocator->UninitializeSampleAllocator();
    }

    bool open(ID3D11Device* device, IMFDXGIDeviceManager* manager, IMFMediaType* type) {
        const auto module = GetModuleHandleW(L"mfplat.dll");
        if (!module || allocator) return false;
        const auto create = reinterpret_cast<decltype(&MFCreateVideoSampleAllocatorEx)>(
            GetProcAddress(module, "MFCreateVideoSampleAllocatorEx"));
        ComPtr<IMFVideoSampleAllocatorEx> pool;
        ComPtr<IMFVideoSampleAllocatorCallback> counts;
        ComPtr<IMFAttributes> attrs;
        if (!create || create(IID_PPV_ARGS(&pool)) != S_OK || !pool ||
            FAILED(pool.As(&counts)) ||
            FAILED(pool->SetDirectXManager(manager)) ||
            FAILED(MFCreateAttributes(&attrs, 2)) ||
            FAILED(attrs->SetUINT32(MF_SA_D3D11_USAGE, D3D11_USAGE_DEFAULT)) ||
            FAILED(attrs->SetUINT32(MF_SA_D3D11_BINDFLAGS, D3D11_BIND_SHADER_RESOURCE)) ||
            FAILED(pool->InitializeSampleAllocatorEx(2, 2, attrs.Get(), type))) return false;
        device->GetImmediateContext(&context);
        status.Swap(counts);
        allocator.Swap(pool);
        return context != nullptr;
    }

    bool upload(IMFSample* sample, ID3D11Device* device, const uint8_t* pixels,
                UINT width, UINT height, UINT size) {
        ComPtr<IMFMediaBuffer> buffer;
        ComPtr<IMFDXGIBuffer> surface;
        ComPtr<ID3D11Texture2D> texture;
        DWORD count = 0, capacity = 0;
        UINT index = 0;
        if (size != width * height * 3 / 2 ||
            FAILED(sample->GetBufferCount(&count)) || count != 1 ||
            FAILED(sample->GetBufferByIndex(0, &buffer)) ||
            FAILED(buffer->GetMaxLength(&capacity)) || capacity < size ||
            FAILED(buffer.As(&surface)) || FAILED(surface->GetResource(IID_PPV_ARGS(&texture))) ||
            FAILED(surface->GetSubresourceIndex(&index))) return false;

        ComPtr<ID3D11Device> owner;
        texture->GetDevice(&owner);
        D3D11_TEXTURE2D_DESC desc{};
        texture->GetDesc(&desc);
        if (owner.Get() != device || desc.Format != DXGI_FORMAT_NV12 ||
            desc.Width != width || desc.Height != height || desc.MipLevels != 1 ||
            index >= desc.ArraySize || desc.SampleDesc.Count != 1 ||
            desc.Usage != D3D11_USAGE_DEFAULT || desc.CPUAccessFlags != 0 ||
            !(desc.BindFlags & D3D11_BIND_SHADER_RESOURCE) ||
            FAILED(buffer->SetCurrentLength(size))) return false;

        context->UpdateSubresource(texture.Get(), index, nullptr, pixels, width, size);
        return true;
    }

    ComPtr<IMFSample> acquire(ID3D11Device* device, const uint8_t* pixels,
                             UINT width, UINT height, UINT size) {
        if (!context) return {};
        // AllocateSample can wait a second on an empty pool. This worker
        // alone takes samples, so concurrent returns can only add capacity.
        LONG available = 0;
        if (status->GetFreeSampleCount(&available) != S_OK) {
            context.Reset();
            return {};
        }
        if (available <= 0) return {};
        ComPtr<IMFSample> sample;
        const auto hr = allocator->AllocateSample(&sample);
        if (hr == MF_E_SAMPLEALLOCATOR_EMPTY) return {};
        if (hr == S_OK && sample && upload(sample.Get(), device, pixels, width, height, size))
            return sample;
        // Keep the allocator alive for outstanding samples but stop using it.
        context.Reset();
        return {};
    }
};

struct Backend {
    ComPtr<ID3D11Device> device;
    ComPtr<IMFDXGIDeviceManager> manager;
    InputPool pool; // Destroy after the MFT, before the manager and device.
    ComPtr<IMFActivate> factory;
    ComPtr<IMFTransform> mft;
    ComPtr<IMFMediaEventGenerator> events;
    HANDLE timer = nullptr;

    ~Backend() {
        if (mft) {
            mft->ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            mft->ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
            factory->ShutdownObject();
        }
        if (timer) CloseHandle(timer);
    }

    void open(IDXGIAdapter* adapter, IMFActivate* candidate) {
        check(D3D11CreateDevice(adapter, D3D_DRIVER_TYPE_UNKNOWN, nullptr,
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT, nullptr, 0, D3D11_SDK_VERSION,
            &device, nullptr, nullptr));
        ComPtr<ID3D10Multithread> worker;
        check(device.As(&worker));
        worker->SetMultithreadProtected(TRUE);
        UINT token = 0;
        check(MFCreateDXGIDeviceManager(&token, &manager));
        check(manager->ResetDevice(device.Get(), token));

        factory = candidate;
        check(factory->ActivateObject(IID_PPV_ARGS(&mft)));
        ComPtr<IMFAttributes> attrs;
        check(mft->GetAttributes(&attrs));
        check(attrs->SetUINT32(MF_TRANSFORM_ASYNC_UNLOCK, TRUE));
        check(mft.As(&events));
        check(mft->ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER,
            reinterpret_cast<ULONG_PTR>(manager.Get())));
        ComPtr<ICodecAPI> api;
        check(mft.As(&api));
        VARIANT value{};
        value.vt = VT_BOOL;
        value.boolVal = VARIANT_TRUE;
        check(api->SetValue(&CODECAPI_AVLowLatencyMode, &value));
        value.vt = VT_UI4;
        value.ulVal = 0;
        // Some low-latency encoders omit this option. The single outstanding
        // input and PTS check below reject actual frame reordering.
        api->SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &value);
        timer = CreateWaitableTimerExW(nullptr, nullptr,
            CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS);
    }

    // Poll only during submission. Do not change timer resolution globally.
    MediaEventType event(Clock::time_point limit, unsigned& ready_polls) {
        for (;;) {
            const bool expired = Clock::now() >= limit;
            if (expired) {
                if (!ready_polls) throw MF_E_NOTACCEPTING;
                --ready_polls;
            }
            ComPtr<IMFMediaEvent> e;
            HRESULT hr = events->GetEvent(MF_EVENT_FLAG_NO_WAIT, &e);
            if (hr == MF_E_NO_EVENTS_AVAILABLE) {
                if (expired) throw MF_E_NOTACCEPTING;
                if (Clock::now() >= limit) continue;
                LARGE_INTEGER due;
                due.QuadPart = -2500;
                if (timer && SetWaitableTimer(timer, &due, 0, nullptr, nullptr, FALSE))
                    WaitForSingleObject(timer, 2);
                else
                    Sleep(1);
                continue;
            }
            check(hr);
            HRESULT status = S_OK;
            check(e->GetStatus(&status));
            check(status);
            MediaEventType type{};
            check(e->GetType(&type));
            if (type == MEError) throw E_FAIL;
            return type;
        }
    }

    ComPtr<IMFSample> output() {
        MFT_OUTPUT_STREAM_INFO info{};
        check(mft->GetOutputStreamInfo(0, &info));
        const bool own = !(info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES);
        ComPtr<IMFSample> sample;
        if (own) {
            ComPtr<IMFMediaBuffer> buf;
            check(MFCreateSample(&sample));
            check(MFCreateMemoryBuffer(info.cbSize, &buf));
            check(sample->AddBuffer(buf.Get()));
        }
        MFT_OUTPUT_DATA_BUFFER out{};
        out.pSample = sample.Get();
        DWORD status = 0;
        HRESULT hr = mft->ProcessOutput(0, 1, &out, &status);
        if (out.pEvents) out.pEvents->Release();
        if (!own) sample.Attach(out.pSample);
        if (hr == MF_E_TRANSFORM_STREAM_CHANGE) {
            ComPtr<IMFMediaType> type;
            check(mft->GetOutputAvailableType(0, 0, &type));
            GUID subtype{};
            check(type->GetGUID(MF_MT_SUBTYPE, &subtype));
            if (subtype != MFVideoFormat_H264) throw E_FAIL;
            check(mft->SetOutputType(0, type.Get(), 0));
            return {};
        }
        check(hr);
        if (!sample || (out.dwStatus & MFT_OUTPUT_DATA_BUFFER_INCOMPLETE))
            throw E_FAIL;
        return sample;
    }
};

using PeekCut = uint32_t (__cdecl *)(const void*, uint32_t);

struct Encoder {
    Runtime runtime;
    std::unique_ptr<Backend> hw;
    const UINT32 width, height, fps, size;
    UINT32 credit = 0;
    int64_t index = 0;
    bool failed = false;
    bool need_idr = false;
    std::vector<uint8_t> sps, pps;

    ComPtr<IMFMediaType> format(const GUID& subtype) const {
        ComPtr<IMFMediaType> t;
        check(MFCreateMediaType(&t));
        check(t->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video));
        check(t->SetGUID(MF_MT_SUBTYPE, subtype));
        check(MFSetAttributeSize(t.Get(), MF_MT_FRAME_SIZE, width, height));
        check(MFSetAttributeRatio(t.Get(), MF_MT_FRAME_RATE, fps, 1));
        check(MFSetAttributeRatio(t.Get(), MF_MT_PIXEL_ASPECT_RATIO, 1, 1));
        check(t->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive));
        return t;
    }

    Encoder(UINT32 w, UINT32 h, UINT32 rate, uint32_t& bps, const void* slot, PeekCut peek)
        : width(w), height(h), fps(rate), size(w * h * 3 / 2) {
        ComPtr<IDXGIFactory1> factory;
        check(CreateDXGIFactory1(IID_PPV_ARGS(&factory)));
        for (UINT id = 0;; ++id) {
            ComPtr<IDXGIAdapter1> adapter;
            check(factory->EnumAdapters1(id, &adapter));
            DXGI_ADAPTER_DESC1 desc{};
            check(adapter->GetDesc1(&desc));
            if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE) continue;
            Candidates encoders;
            if (FAILED(encoders.list(desc.AdapterLuid))) continue;
            for (UINT32 i = 0; i < encoders.count; ++i) {
                try {
                    auto backend = std::make_unique<Backend>();
                    backend->open(adapter.Get(), encoders.items[i]);
                    auto mft = backend->mft.Get();
                    // This transport is ordered. Recovery explicitly requests
                    // an IDR after a missing reference. Avoid a large periodic
                    // burst every 128 pictures on drivers with a short default.
                    // A finite GOP still bounds the lifetime of a reference.
                    ComPtr<ICodecAPI> api;
                    if (SUCCEEDED(backend->mft.As(&api))) {
                        VARIANT gop{};
                        gop.vt = VT_UI4;
                        gop.ulVal = fps * 30;
                        // Optional. Some MFTs only expose the driver default.
                        api->SetValue(&CODECAPI_AVEncMPVGOPSize, &gop);
                    }
                    auto coded = format(MFVideoFormat_H264);
                    // Activation can take most of a second. Sample as late as
                    // possible for each candidate, without retaining the slot.
                    const auto requested = peek ? peek(slot, bps) : bps;
                    const auto selected = requested >= 100000 && requested <= bps ? requested : bps;
                    check(coded->SetUINT32(MF_MT_AVG_BITRATE, selected));
                    check(mft->SetOutputType(0, coded.Get(), 0));
                    check(mft->SetInputType(0, format(MFVideoFormat_NV12).Get(), 0));
                    check(mft->ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0));
                    check(mft->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0));
                    hw = std::move(backend);
                    bps = selected;
                    return;
                } catch (HRESULT) {
                    // Bad candidate or unsupported format, try the next one.
                }
            }
        }
    }

    ComPtr<IMFSample> fresh(const uint8_t* pixels) {
        D3D11_TEXTURE2D_DESC desc{};
        desc.Width = width;
        desc.Height = height;
        desc.MipLevels = desc.ArraySize = desc.SampleDesc.Count = 1;
        desc.Format = DXGI_FORMAT_NV12;
        desc.BindFlags = D3D11_BIND_SHADER_RESOURCE;
        D3D11_SUBRESOURCE_DATA data{pixels, width, size};
        ComPtr<ID3D11Texture2D> texture;
        check(hw->device->CreateTexture2D(&desc, &data, &texture));
        ComPtr<IMFMediaBuffer> buffer;
        check(MFCreateDXGISurfaceBuffer(__uuidof(ID3D11Texture2D), texture.Get(),
            0, FALSE, &buffer));
        check(buffer->SetCurrentLength(size));
        ComPtr<IMFSample> s;
        check(MFCreateSample(&s));
        check(s->AddBuffer(buffer.Get()));
        return s;
    }

    void submit(const uint8_t* pixels, int64_t pts) {
        auto s = hw->pool.acquire(hw->device.Get(), pixels, width, height, size);
        const auto duration = (index + 1) * 10000000 / fps - pts;
        if (s && (FAILED(s->SetSampleTime(pts)) || FAILED(s->SetSampleDuration(duration)))) {
            hw->pool.context.Reset();
            s.Reset();
        }
        if (!s) {
            s = fresh(pixels);
            check(s->SetSampleTime(pts));
            check(s->SetSampleDuration(duration));
        }
        // Once submitted, never retry the same PTS on this transform.
        check(hw->mft->ProcessInput(0, s.Get(), 0));
    }

    // Require Annex B access units. Retain the two parameter sets when
    // the driver emits them only at the beginning of the stream.
    int32_t publish(uint8_t* data, uint32_t n, uint32_t cap) {
        bool idr = false, slice = false;
        uint32_t after_aud = 0, after_sps = 0;
        unsigned flags = 0;
        uint32_t start = 0;
        unsigned type = 0;
        for (uint32_t i = 2; i <= n; ++i) {
            if (i != n && (data[i] != 1 || data[i-1] || data[i-2])) continue;
            const auto end = i == n ? n : (i >= 3 && !data[i-3] ? i-3 : i-2);
            if (type == 9) after_aud = end;
            if (type == 7 || type == 8) {
                if (end <= start || end - start > 65536) throw E_FAIL;
                if (type == 7) after_sps = end;
                auto& cache = type == 7 ? sps : pps;
                cache.assign(data + start, data + end);
                flags |= type == 7 ? 1 : 2;
            }
            if (i + 1 >= n) break;
            start = end;
            type = data[i + 1] & 31;
            idr |= type == 5;
            slice |= type == 1;
        }
        if (!idr && (!index || need_idr || !slice)) throw E_FAIL;
        need_idr = false;
        if (idr && flags != 3) {
            auto insert = [&](uint32_t pos, const std::vector<uint8_t>& set) {
                if (set.empty() || set.size() > cap - n) throw E_FAIL;
                std::memmove(data + pos + set.size(), data + pos, n - pos);
                std::memcpy(data + pos, set.data(), set.size());
                n += static_cast<uint32_t>(set.size());
            };
            if (!(flags & 2)) insert(after_sps ? after_sps : after_aud, pps);
            if (!(flags & 1)) insert(after_aud, sps);
        }
        ++index;
        return static_cast<int32_t>(n);
    }

    int32_t frame(const uint8_t* pixels, uint8_t* out, uint32_t cap) {
        const auto deadline = Clock::now() + std::chrono::milliseconds(index ? 100 : 350);
        const auto pts = index * 10000000 / fps;
        bool submitted = false;
        unsigned ready_polls = 0;
        for (;;) {
            if (!submitted && credit) {
                if (Clock::now() >= deadline) throw MF_E_NOTACCEPTING;
                submit(pixels, pts);
                --credit;
                submitted = true;
                // A delayed worker may already have HaveOutput queued, possibly
                // behind NeedInput. Never wait again or submit a second picture.
                if (index && !need_idr) ready_polls = 2;
            }
            const auto type = hw->event(deadline, ready_polls);
            if (type == METransformNeedInput) {
                ++credit;
            } else if (type == METransformHaveOutput) {
                auto s = hw->output();
                if (!s) continue;
                LONGLONG stamp = 0;
                check(s->GetSampleTime(&stamp));
                if (!submitted || stamp != pts) throw E_FAIL;
                ComPtr<IMFMediaBuffer> buf;
                check(s->ConvertToContiguousBuffer(&buf));
                BYTE* bytes = nullptr;
                DWORD n = 0;
                check(buf->Lock(&bytes, nullptr, &n));
                if (n && n <= cap) std::memcpy(out, bytes, n);
                check(buf->Unlock());
                if (!n || n > cap) throw E_FAIL;
                return publish(out, n, cap);
            }
        }
    }
};
} // namespace

extern "C" void* lp_enc_new_cut(uint32_t w, uint32_t h, uint32_t fps,
    uint32_t* bps, const void* slot, PeekCut peek) noexcept {
    if (!bps || (peek && !slot) || w < 16 || h < 16 || w > 4096 || h > 4096 ||
        ((w | h) & 1) || !fps || fps > 120 || *bps < 100000 || *bps > 100000000)
        return nullptr;
    try { return new Encoder(w, h, fps, *bps, slot, peek); }
    catch (...) { return nullptr; }
}

extern "C" void* lp_enc_new(uint32_t w, uint32_t h, uint32_t fps, uint32_t bps) noexcept {
    return lp_enc_new_cut(w, h, fps, &bps, nullptr, nullptr);
}

// Optional setup on the encoder's own worker, before announcing readiness.
// The two textures cost about 6 MiB at 1080p, excluding driver padding.
extern "C" int32_t lp_enc_prepare_inputs(void* ctx) noexcept {
    auto enc = static_cast<Encoder*>(ctx);
    if (!enc || enc->failed || enc->index || enc->width * enc->height > 1920u * 1080u)
        return 0;
    auto& hw = *enc->hw;
    ComPtr<IMFMediaType> type;
    if (FAILED(hw.mft->GetInputCurrentType(0, &type)) || !type) return 0;
    return hw.pool.open(hw.device.Get(), hw.manager.Get(), type.Get()) ? 1 : 0;
}

// Between complete access units only. Keep the existing MFT, reference
// chain and timestamps. A false result lets the caller rebuild at this rate.
extern "C" int32_t lp_enc_set_bitrate(void* ctx, uint32_t bps) noexcept {
    auto* encoder = static_cast<Encoder*>(ctx);
    if (!encoder || encoder->failed || bps < 100000 || bps > 100000000) return 0;
    ComPtr<ICodecAPI> api;
    if (FAILED(encoder->hw->mft.As(&api))) return 0;
    const auto matches = [&](const GUID& key, UINT32 expected) {
        VARIANT v{};
        const bool ok = api->GetValue(&key, &v) == S_OK &&
            v.vt == VT_UI4 && v.ulVal == expected;
        VariantClear(&v);
        return ok;
    };
    const auto& rate = CODECAPI_AVEncCommonMeanBitRate;
    if (!matches(CODECAPI_AVEncCommonRateControlMode, eAVEncCommonRateControlMode_CBR))
        return 0;
    // IsModifiable itself can be unimplemented even on writable encoders.
    if (api->IsModifiable(&rate) == S_FALSE) return 0;
    VARIANT value{};
    value.vt = VT_UI4;
    value.ulVal = bps;
    // S_FALSE means read-only. Some MFTs also accept but ignore writes.
    return api->SetValue(&rate, &value) == S_OK && matches(rate, bps) ? 1 : 0;
}

// The MFT clears the property after its next ProcessInput. Coalesce
// duplicate requests and verify that the actual output is an IDR in publish.
extern "C" int32_t lp_enc_request_idr(void* ctx) noexcept {
    auto encoder = static_cast<Encoder*>(ctx);
    if (!encoder || encoder->failed) return 0;
    if (!encoder->index || encoder->need_idr) return 1;
    ComPtr<ICodecAPI> api;
    if (FAILED(encoder->hw->mft.As(&api))) return 0;
    VARIANT value{};
    value.vt = VT_UI4;
    value.ulVal = 1;
    if (api->SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &value) != S_OK) return 0;
    encoder->need_idr = true;
    return 1;
}

extern "C" int32_t lp_enc_frame(void* ctx, const uint8_t* nv12, uint32_t size,
                                uint8_t* out, uint32_t cap) noexcept {
    auto encoder = static_cast<Encoder*>(ctx);
    if (!encoder || encoder->failed || !nv12 || size != encoder->size ||
        !out || !cap || cap > INT32_MAX) return -1;
    try { return encoder->frame(nv12, out, cap); }
    catch (...) {
        encoder->failed = true;
        return -1;
    }
}

extern "C" void lp_enc_free(void* ctx) noexcept {
    delete static_cast<Encoder*>(ctx);
}
