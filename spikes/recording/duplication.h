// SPDX-License-Identifier: Apache-2.0
#pragma once
#include <d3d11.h>
#include <dxgi1_2.h>
#pragma comment(lib, "d3d11")
struct Duplication {
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> context;
    ComPtr<IDXGIOutputDuplication> output;
    ComPtr<ID3D11Texture2D> stage;
    bool init() {
        ComPtr<IDXGIDevice> dx;
        ComPtr<IDXGIAdapter> adapter;
        if (FAILED(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, 0, nullptr, 0,
                                     D3D11_SDK_VERSION, &device, nullptr, &context)) ||
            FAILED(device.As(&dx)) || FAILED(dx->GetAdapter(&adapter)))
            return false;
        for (UINT n = 0;; n++) {
            ComPtr<IDXGIOutput> screen;
            DXGI_OUTPUT_DESC desc;
            if (FAILED(adapter->EnumOutputs(n, &screen)) || FAILED(screen->GetDesc(&desc)))
                return false;
            auto r = desc.DesktopCoordinates;
            if (r.left || r.top || r.right != W || r.bottom != H)
                continue;
            ComPtr<IDXGIOutput1> out;
            if (FAILED(screen.As(&out)) || FAILED(out->DuplicateOutput(device.Get(), &output)))
                return false;
            D3D11_TEXTURE2D_DESC d{W,
                                   H,
                                   1,
                                   1,
                                   DXGI_FORMAT_B8G8R8A8_UNORM,
                                   {1, 0},
                                   D3D11_USAGE_STAGING,
                                   0,
                                   D3D11_CPU_ACCESS_READ,
                                   0};
            return SUCCEEDED(device->CreateTexture2D(&d, nullptr, &stage));
        }
    }
    bool grab(BYTE *pixels) {
        DXGI_OUTDUPL_FRAME_INFO info{};
        ComPtr<IDXGIResource> res;
        HRESULT hr = output->AcquireNextFrame(16, &info, &res);
        if (hr == DXGI_ERROR_WAIT_TIMEOUT)
            return true; // desktop has no new frame
        if (FAILED(hr))
            return false;
        ComPtr<ID3D11Texture2D> image;
        if (FAILED(res.As(&image)))
            return false;
        context->CopyResource(stage.Get(), image.Get());
        output->ReleaseFrame();
        D3D11_MAPPED_SUBRESOURCE map{};
        if (FAILED(context->Map(stage.Get(), 0, D3D11_MAP_READ, 0, &map)))
            return false;
        for (int y = 0; y < H; y++)
            memcpy(pixels + W * 4 * y, static_cast<BYTE *>(map.pData) + map.RowPitch * y, W * 4);
        context->Unmap(stage.Get(), 0);
        return true;
    }
};
