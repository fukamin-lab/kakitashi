// SPDX-License-Identifier: Apache-2.0
#pragma once
#include "encoder.h"
#include <d3d11.h>
#include <dxgi1_2.h>
#include <memory>
#pragma comment(lib, "d3d11")
namespace recording {
struct Desktop {
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> context;
    ComPtr<IDXGIOutputDuplication> output;
    ComPtr<ID3D11Texture2D> stage;
    D3D11_BOX box{};
    std::unique_ptr<BYTE[]> clean;
    bool init(RECT r, Format f) {
        ComPtr<IDXGIDevice> dx;
        ComPtr<IDXGIAdapter> adapter;
        if (FAILED(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, 0, nullptr, 0,
                                     D3D11_SDK_VERSION, &device, nullptr, &context)) ||
            FAILED(device.As(&dx)) || FAILED(dx->GetAdapter(&adapter)))
            return false;
        for (UINT i = 0;; i++) {
            ComPtr<IDXGIOutput> monitor;
            DXGI_OUTPUT_DESC d;
            if (FAILED(adapter->EnumOutputs(i, &monitor)) || FAILED(monitor->GetDesc(&d)))
                return false;
            auto m = d.DesktopCoordinates;
            if (!d.AttachedToDesktop || d.Rotation != DXGI_MODE_ROTATION_IDENTITY || r.left < m.left ||
                r.right > m.right || r.top < m.top || r.bottom > m.bottom)
                continue;
            box = {UINT(r.left - m.left),  UINT(r.top - m.top),    0,
                   UINT(r.right - m.left), UINT(r.bottom - m.top), 1};
            ComPtr<IDXGIOutput1> out;
            if (FAILED(monitor.As(&out)) || FAILED(out->DuplicateOutput(device.Get(), &output)))
                return false;
            D3D11_TEXTURE2D_DESC desc{f.w,
                                      f.h,
                                      1,
                                      1,
                                      DXGI_FORMAT_B8G8R8A8_UNORM,
                                      {1, 0},
                                      D3D11_USAGE_STAGING,
                                      0,
                                      D3D11_CPU_ACCESS_READ,
                                      0};
            return SUCCEEDED(device->CreateTexture2D(&desc, nullptr, &stage));
        }
    }
    bool grab(BYTE *dst, Format f) {
        DXGI_OUTDUPL_FRAME_INFO info{};
        ComPtr<IDXGIResource> resource;
        HRESULT hr = output->AcquireNextFrame(8, &info, &resource);
        if (hr == DXGI_ERROR_WAIT_TIMEOUT) {
            if (!clean)
                return false;
        } else {
            if (FAILED(hr))
                return false;
            ComPtr<ID3D11Texture2D> src;
            hr = resource.As(&src);
            if (SUCCEEDED(hr))
                context->CopySubresourceRegion(stage.Get(), 0, 0, 0, 0, src.Get(), 0, &box);
            output->ReleaseFrame();
            if (FAILED(hr))
                return false;
            if (!clean)
                clean = std::make_unique<BYTE[]>(size_t(f.w) * f.h * 4);
            D3D11_MAPPED_SUBRESOURCE map{};
            if (FAILED(context->Map(stage.Get(), 0, D3D11_MAP_READ, 0, &map)))
                return false;
            for (UINT y = 0; y < f.h; y++)
                memcpy(clean.get() + y * f.w * 4, static_cast<BYTE *>(map.pData) + map.RowPitch * y,
                       f.w * 4);
            context->Unmap(stage.Get(), 0);
        }
        memcpy(dst, clean.get(), size_t(f.w) * f.h * 4);
        return true;
    }
};
} // namespace recording
