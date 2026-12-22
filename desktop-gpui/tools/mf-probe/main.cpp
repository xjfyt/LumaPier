// Offline synthetic NV12 -> hardware H.264 MFT -> software decoder.
// Nothing is captured, sent or written. Times exclude synthetic image creation.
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

#include <algorithm>
#include <chrono>
#include <charconv>
#include <cstdio>
#include <cstdint>
#include <cstring>
#include <vector>
#include <cmath>
#include <stdexcept>

using Microsoft::WRL::ComPtr;
using Clock = std::chrono::steady_clock;
constexpr int W = 1920, H = 1080, FPS = 60, Frames = 180;
constexpr DWORD RawSize = W * H * 3 / 2;
constexpr LONGLONG pts(int frame) { return 10000000LL * frame / FPS; }

static void check(HRESULT hr, const char* step) {
    if (FAILED(hr)) {
        char desc[160];
        std::snprintf(desc, sizeof desc, "%s failed: 0x%08lx", step, static_cast<unsigned long>(hr));
        throw std::runtime_error(desc);
    }
}

struct Candidates {
    IMFActivate** items = nullptr;
    UINT32 count = 0;
    explicit Candidates(const LUID* gpu = nullptr) {
        MFT_REGISTER_TYPE_INFO raw{MFMediaType_Video, MFVideoFormat_NV12};
        MFT_REGISTER_TYPE_INFO coded{MFMediaType_Video, MFVideoFormat_H264};
        if (gpu) {
            ComPtr<IMFAttributes> filter;
            check(MFCreateAttributes(&filter, 1), "adapter filter");
            check(filter->SetBlob(MFT_ENUM_ADAPTER_LUID,
                reinterpret_cast<const BYTE*>(gpu), sizeof(*gpu)), "adapter LUID");
            check(MFTEnum2(MFT_CATEGORY_VIDEO_ENCODER,
                MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER, &raw, &coded,
                filter.Get(), &items, &count), "MFTEnum2");
        } else {
            check(MFTEnumEx(MFT_CATEGORY_VIDEO_DECODER,
                MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER,
                &coded, nullptr, &items, &count), "decoder enumeration");
        }
    }
    ~Candidates() {
        for (UINT32 i = 0; i < count; ++i) items[i]->Release();
        CoTaskMemFree(items);
    }
};

struct Upload {
    ComPtr<ID3D11Device> device;
    ComPtr<IMFDXGIDeviceManager> manager;
    explicit Upload(IDXGIAdapter* adapter) {
        check(D3D11CreateDevice(adapter, D3D_DRIVER_TYPE_UNKNOWN, nullptr,
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT, nullptr, 0, D3D11_SDK_VERSION,
            &device, nullptr, nullptr), "D3D11 video device");
        ComPtr<ID3D10Multithread> worker;
        check(device.As(&worker), "D3D11 multithreading");
        worker->SetMultithreadProtected(TRUE);
        UINT token = 0;
        check(MFCreateDXGIDeviceManager(&token, &manager), "DXGI manager");
        check(manager->ResetDevice(device.Get(), token), "DXGI reset");
    }
    ComPtr<IMFSample> frame(const BYTE* pixels) {
        D3D11_TEXTURE2D_DESC desc{};
        desc.Width = W;
        desc.Height = H;
        desc.MipLevels = desc.ArraySize = desc.SampleDesc.Count = 1;
        desc.Format = DXGI_FORMAT_NV12;
        desc.BindFlags = D3D11_BIND_SHADER_RESOURCE;
        D3D11_SUBRESOURCE_DATA data{pixels, W, RawSize};
        ComPtr<ID3D11Texture2D> texture;
        check(device->CreateTexture2D(&desc, &data, &texture), "upload NV12");
        ComPtr<IMFMediaBuffer> buffer;
        check(MFCreateDXGISurfaceBuffer(__uuidof(ID3D11Texture2D), texture.Get(),
            0, FALSE, &buffer), "DXGI input");
        check(buffer->SetCurrentLength(RawSize), "NV12 length");
        ComPtr<IMFSample> s;
        check(MFCreateSample(&s), "texture sample");
        check(s->AddBuffer(buffer.Get()), "add texture");
        return s;
    }
};

// Thread-local timing only. Do not change the system timer period.
struct Timer {
    HANDLE handle = CreateWaitableTimerExW(nullptr, nullptr,
        CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS);
    ~Timer() { if (handle) CloseHandle(handle); }
    void pause() {
        LARGE_INTEGER due;
        due.QuadPart = -2500;
        if (!handle || !SetWaitableTimer(handle, &due, 0, nullptr, nullptr, FALSE) ||
            WaitForSingleObject(handle, 1000) != WAIT_OBJECT_0)
            throw std::runtime_error("high resolution timer unavailable");
    }
};

struct Transform {
    IMFActivate* activation;
    ComPtr<IMFTransform> mft;
    explicit Transform(IMFActivate* a) : activation(a) {
        check(a->ActivateObject(IID_PPV_ARGS(&mft)), "ActivateObject");
    }
    void start() {
        check(mft->ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0), "begin streaming");
        check(mft->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0), "start stream");
    }
    void drain() {
        check(mft->ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0), "end stream");
        check(mft->ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0), "drain");
    }
    ~Transform() {
        mft->ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
        mft->ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
        activation->ShutdownObject();
    }
};

static ComPtr<IMFMediaType> format(const GUID& subtype) {
    ComPtr<IMFMediaType> t;
    check(MFCreateMediaType(&t), "media type");
    check(t->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video), "major type");
    check(t->SetGUID(MF_MT_SUBTYPE, subtype), "subtype");
    check(MFSetAttributeSize(t.Get(), MF_MT_FRAME_SIZE, W, H), "size");
    check(MFSetAttributeRatio(t.Get(), MF_MT_FRAME_RATE, FPS, 1), "fps");
    check(MFSetAttributeRatio(t.Get(), MF_MT_PIXEL_ASPECT_RATIO, 1, 1), "pixel aspect");
    check(t->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive), "progressive");
    return t;
}

static ComPtr<IMFSample> sample(DWORD n, const BYTE* data = nullptr) {
    ComPtr<IMFSample> s;
    ComPtr<IMFMediaBuffer> buf;
    check(MFCreateSample(&s), "sample");
    check(MFCreateMemoryBuffer(n, &buf), "memory buffer");
    if (data) {
        BYTE* dest = nullptr;
        check(buf->Lock(&dest, nullptr, nullptr), "lock");
        std::memcpy(dest, data, n);
        check(buf->Unlock(), "unlock");
        check(buf->SetCurrentLength(n), "set length");
    }
    check(s->AddBuffer(buf.Get()), "attach buffer");
    return s;
}

// Validate NV12 output types, allowing macroblock-aligned coded heights.
static void decodeType(IMFTransform* mft) {
    for (DWORD i = 0;; ++i) {
        ComPtr<IMFMediaType> t;
        check(mft->GetOutputAvailableType(0, i, &t), "decoder output type");
        GUID subtype{};
        check(t->GetGUID(MF_MT_SUBTYPE, &subtype), "decoder subtype");
        if (subtype != MFVideoFormat_NV12) continue;
        UINT32 w = 0, h = 0;
        check(MFGetAttributeSize(t.Get(), MF_MT_FRAME_SIZE, &w, &h), "decoder size");
        if (w != W || h < H || h > (H + 15) / 16 * 16) throw std::runtime_error("invalid decoded size");
        check(mft->SetOutputType(0, t.Get(), 0), "set NV12 output");
        return;
    }
}

static ComPtr<IMFSample> output(IMFTransform* mft, bool decode) {
    for (int pass = 0; pass < 3; ++pass) {
        MFT_OUTPUT_STREAM_INFO info{};
        check(mft->GetOutputStreamInfo(0, &info), "output info");
        const bool own = !(info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES);
        ComPtr<IMFSample> s;
        if (own) s = sample(std::max(info.cbSize, RawSize));
        MFT_OUTPUT_DATA_BUFFER out{};
        out.pSample = s.Get();
        DWORD status = 0;
        auto hr = mft->ProcessOutput(0, 1, &out, &status);
        if (out.pEvents) out.pEvents->Release();
        if (!own) s.Attach(out.pSample);
        if (hr == MF_E_TRANSFORM_NEED_MORE_INPUT) return {};
        if (hr == MF_E_TRANSFORM_STREAM_CHANGE) {
            if (decode) {
                decodeType(mft);
            } else {
                ComPtr<IMFMediaType> type;
                check(mft->GetOutputAvailableType(0, 0, &type), "changed H264 type");
                check(mft->SetOutputType(0, type.Get(), 0), "apply changed H264 type");
                return {}; // Wait for the next async METransformHaveOutput.
            }
            continue;
        }
        check(hr, "process output");
        if (!s) throw std::runtime_error("missing sample");
        return s;
    }
    throw std::runtime_error("unstable decoder format");
}

// Text-like luma glyphs scroll inside a stationary viewport. A moving color
// block tests chroma and horizontal movement. All positions are deterministic.
static std::vector<BYTE> document() {
    std::vector<BYTE> page(W * H);
    for (int y = 0; y < H; ++y) {
        for (int x = 0; x < W; ++x) {
            const auto glyph = static_cast<uint32_t>(x / 15 + y / 31 * 997) * 0x9e3779b9u;
            bool ink = x % 15 < 12 && y % 31 < 20 && x % 660 < 600
                && ((glyph >> ((x % 15 + y % 31) % 32)) & 1u);
            page[y * W + x] = ink ? 42 : 232;
        }
    }
    return page;
}

static void draw(std::vector<BYTE>& pixels, const std::vector<BYTE>& page, int i) {
    for (int y = 96; y < H - 64; ++y)
        std::memcpy(&pixels[y * W + 256], &page[((y + i * 5) % H) * W + 256], W - 320);
    const int left = 260 + (10 * i) % (W - 560);
    for (int y = 400; y < 560; ++y)
        std::memset(&pixels[y * W + left], 100, 224);
    std::fill(pixels.begin() + W * H, pixels.end(), BYTE{128});
    for (int y = 200; y < 280; ++y)
        for (int x = left; x < left + 224; x += 2) {
            pixels[W * H + y * W + x] = 205;
            pixels[W * H + y * W + x + 1] = 70;
        }
}

struct Packet {
    LONGLONG stamp;
    std::vector<BYTE> bytes;
};

static std::vector<Packet> encode(IDXGIAdapter* gpu, IMFActivate* a, UINT32 bitrate) {
    UINT32 linkLength = 0;
    check(a->GetStringLength(MFT_ENUM_HARDWARE_URL_Attribute, &linkLength), "hardware MFT attribute");
    if (!linkLength) throw std::runtime_error("empty hardware MFT attribute");
    Upload upload(gpu);
    Timer timer;
    Transform encoder(a);
    auto mft = encoder.mft.Get();
    ComPtr<IMFAttributes> attrs;
    check(mft->GetAttributes(&attrs), "MFT attributes");
    check(attrs->SetUINT32(MF_TRANSFORM_ASYNC_UNLOCK, TRUE), "unlock asynchronous MFT");
    ComPtr<IMFMediaEventGenerator> events;
    check(encoder.mft.As(&events), "async events");
    check(mft->ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER,
        reinterpret_cast<ULONG_PTR>(upload.manager.Get())), "bind DXGI manager");
    ComPtr<ICodecAPI> api;
    check(encoder.mft.As(&api), "encoder codec API");
    VARIANT low{};
    low.vt = VT_BOOL;
    low.boolVal = VARIANT_TRUE;
    check(api->SetValue(&CODECAPI_AVLowLatencyMode, &low), "request low latency");
    VARIANT noB{};
    noB.vt = VT_UI4;
    noB.ulVal = 0;
    const bool bDisabled = SUCCEEDED(api->SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &noB));
    auto coded = format(MFVideoFormat_H264);
    check(coded->SetUINT32(MF_MT_AVG_BITRATE, bitrate), "bitrate");
    check(mft->SetOutputType(0, coded.Get(), 0), "H264 output");
    check(mft->SetInputType(0, format(MFVideoFormat_NV12).Get(), 0), "NV12 input");
    encoder.start();

    std::vector<Packet> packets;
    std::vector<Clock::time_point> submitted;
    std::vector<double> latency;
    std::vector<BYTE> pixels(RawSize, 194);
    const auto page = document();
    bool draining = false, drained = false;
    int credit = 0;
    const auto start = Clock::now();
    const auto deadline = start + std::chrono::seconds(12);
    while (Clock::now() < deadline) {
        ComPtr<IMFMediaEvent> event;
        const auto hr = events->GetEvent(MF_EVENT_FLAG_NO_WAIT, &event);
        if (hr != MF_E_NO_EVENTS_AVAILABLE) {
            check(hr, "read event");
            HRESULT status = S_OK;
            check(event->GetStatus(&status), "event status");
            check(status, "async encoder");
            MediaEventType type{};
            check(event->GetType(&type), "event type");
            if (type == METransformNeedInput) ++credit;
            if (type == METransformDrainComplete) {
                drained = true;
                break;
            }
            if (type == METransformHaveOutput) {
                auto s = output(mft, false);
                if (!s) continue;
                const auto now = Clock::now();
                LONGLONG stamp = 0;
                check(s->GetSampleTime(&stamp), "output PTS");
                if (stamp < 0 || stamp >= pts(Frames))
                    throw std::runtime_error("out of range PTS");
                const auto index = (stamp * FPS + 5000000) / 10000000;
                if (size_t(index) != packets.size() || size_t(index) >= submitted.size())
                    throw std::runtime_error("unmatched/non-monotonic PTS");
                latency.push_back(std::chrono::duration<double, std::milli>(now - submitted[size_t(index)]).count());
                ComPtr<IMFMediaBuffer> buf;
                check(s->ConvertToContiguousBuffer(&buf), "output buffer");
                BYTE* bytes = nullptr;
                DWORD n = 0;
                check(buf->Lock(&bytes, nullptr, &n), "read access unit");
                packets.push_back({stamp, {bytes, bytes + n}});
                check(buf->Unlock(), "unlock access unit");
            }
            continue;
        }
        const int i = int(submitted.size());
        if (!draining && credit > 0 && Clock::now() >= start + std::chrono::nanoseconds(pts(i) * 100)) {
            draw(pixels, page, i);
            auto s = upload.frame(pixels.data());
            check(s->SetSampleTime(pts(i)), "input PTS");
            check(s->SetSampleDuration(pts(i + 1) - pts(i)), "frame duration");
            submitted.push_back(Clock::now());
            check(mft->ProcessInput(0, s.Get(), 0), "process input");
            --credit;
            if (i + 1 == Frames) {
                encoder.drain();
                draining = true;
            }
        } else {
            timer.pause();
        }
    }
    if (!drained || packets.size() != Frames)
        throw std::runtime_error("timeout or incomplete hardware output");
    const auto elapsed = std::chrono::duration<double>(Clock::now() - start).count();
    std::sort(latency.begin(), latency.end());
    uint64_t total = 0;
    for (auto& p : packets) total += p.bytes.size();
    std::printf("low_latency=accepted no_b_request=%s input=%zu output=%zu wall_fps=%.2f "
        "payload_Mbps=%.3f p50_ms=%.2f p95_ms=%.2f max_ms=%.2f\n",
        bDisabled ? "accepted" : "unsupported", submitted.size(), packets.size(),
        packets.size() / elapsed, total * 8.0 * FPS / (Frames * 1000000.0),
        latency[(latency.size() - 1) / 2], latency[(latency.size() * 95 - 1) / 100], latency.back());
    return packets;
}

static void decode(const std::vector<Packet>& packets) {
    Candidates decoders;
    if (!decoders.count) throw std::runtime_error("missing synchronous H.264 decoder");
    Transform decoder(decoders.items[0]);
    auto mft = decoder.mft.Get();
    auto coded = format(MFVideoFormat_H264);
    check(mft->SetInputType(0, coded.Get(), 0), "decoder input");
    decodeType(mft);
    decoder.start();
    const auto page = document();
    std::vector<BYTE> pixels(RawSize, 194);
    uint64_t sse = 0;
    int n = 0;
    auto read = [&]() {
        while (auto decoded = output(mft, true)) {
            DWORD bytes = 0;
            check(decoded->GetTotalLength(&bytes), "decoded size");
            if (bytes < RawSize) throw std::runtime_error("short decoded sample");
            LONGLONG stamp = 0;
            check(decoded->GetSampleTime(&stamp), "decoded PTS");
            if (n >= Frames || stamp != packets[n].stamp)
                throw std::runtime_error("incorrect decoder order");
            ComPtr<IMFMediaType> type;
            check(mft->GetOutputCurrentType(0, &type), "decoded type");
            const UINT32 stride = MFGetAttributeUINT32(type.Get(), MF_MT_DEFAULT_STRIDE, W);
            ComPtr<IMFMediaBuffer> buf;
            check(decoded->ConvertToContiguousBuffer(&buf), "decoded frame");
            draw(pixels, page, n);
            BYTE* y = nullptr;
            check(buf->Lock(&y, nullptr, &bytes), "decoded luma");
            const bool valid = stride >= W && stride <= bytes / H;
            if (valid) {
                for (int row = 0; row < H; ++row) {
                    for (int col = 0; col < W; ++col) {
                        const int d = pixels[row * W + col] - y[row * stride + col];
                        sse += d * d;
                    }
                }
            }
            check(buf->Unlock(), "unlock decoded frame");
            if (!valid) throw std::runtime_error("invalid NV12 stride");
            ++n;
        }
    };
    for (const auto& p : packets) {
        auto s = sample(DWORD(p.bytes.size()), p.bytes.data());
        check(s->SetSampleTime(p.stamp), "decoder timestamp");
        check(s->SetSampleDuration(pts(1)), "decoder duration");
        check(mft->ProcessInput(0, s.Get(), 0), "decode input");
        read();
    }
    decoder.drain();
    read();
    if (n != Frames) throw std::runtime_error("decode count mismatch");
    std::printf("decoded=%d luma_psnr_db=%.2f\n", n, 10.0 * std::log10(255.0 * 255.0 * W * H * n / sse));
}

static int run(UINT32 mbps) {
    ComPtr<IDXGIFactory1> factory;
    check(CreateDXGIFactory1(IID_PPV_ARGS(&factory)), "DXGI factory");
    std::printf("1920x1080@60 D3D11 NV12 -> H264 target=%uMbps\n", mbps);
    for (UINT id = 0;; ++id) {
        ComPtr<IDXGIAdapter1> adapter;
        const auto hr = factory->EnumAdapters1(id, &adapter);
        if (hr == DXGI_ERROR_NOT_FOUND) break;
        check(hr, "DXGI adapter");
        DXGI_ADAPTER_DESC1 desc{};
        check(adapter->GetDesc1(&desc), "adapter description");
        if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE) continue;
        Candidates encoders(&desc.AdapterLuid);
        for (UINT32 i = 0; i < encoders.count; ++i) {
            std::printf("gpu=%u candidate=%u ", id, i);
            std::fflush(stdout);
            try {
                decode(encode(adapter.Get(), encoders.items[i], mbps * 1000000));
                return 0;
            } catch (const std::exception& e) {
                std::printf("FAILED %s\n", e.what());
            }
        }
    }
    std::puts("No hardware encoder completed the round trip.");
    return 1;
}

int main(int argc, char** argv) {
    UINT32 mbps = 8;
    if (argc > 1) {
        const auto end = argv[1] + std::strlen(argv[1]);
        const auto parsed = std::from_chars(argv[1], end, mbps);
        if (argc != 2 || parsed.ec != std::errc{} || parsed.ptr != end || mbps < 1 || mbps > 100) {
            std::puts("Usage: mf-probe.exe [1..100 target Mbps]");
            return 2;
        }
    }
    if (FAILED(CoInitializeEx(nullptr, COINIT_MULTITHREADED))) return 1;
    if (FAILED(MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET))) {
        CoUninitialize();
        return 1;
    }
    int rc = 1;
    try { rc = run(mbps); }
    catch (const std::exception& e) { std::printf("FAILED %s\n", e.what()); }
    MFShutdown();
    CoUninitialize();
    return rc;
}
