// SPDX-License-Identifier: Apache-2.0
// Windows 11 measurement only. Never writes pixels or reads window titles.
#define NOMINMAX
#include <windows.h>
#include <pdh.h>
#include <pdhmsg.h>
#include <d3d11.h>
#include <dxgi1_2.h>
#include <windows.graphics.capture.interop.h>
#include <windows.graphics.directx.direct3d11.interop.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Graphics.Capture.h>
#include <winrt/Windows.Graphics.DirectX.Direct3D11.h>
#include <algorithm>
#include <chrono>
#include <iostream>
#include <map>
#include <thread>
#include <vector>
#include <atomic>
#include <numeric>
#include <iomanip>
#include <memory>
#pragma comment(lib,"windowsapp")
#pragma comment(lib,"user32")
#pragma comment(lib,"gdi32")
#pragma comment(lib,"d3d11")
#pragma comment(lib,"pdh")
using namespace winrt;
using namespace winrt::Windows::Graphics::Capture;
using namespace winrt::Windows::Graphics::DirectX;
using namespace std;
using Timer=chrono::steady_clock;
double ms(Timer::time_point start){return chrono::duration<double,milli>(Timer::now()-start).count();}
constexpr int X=100,Y=310,W=1000,H=600,Steps=24,Gap=270;
using Pixels=vector<unsigned>;
using Values=vector<double>;
void stats(string name,Values v){
    cout<<" "<<name<<"_n="<<v.size();
    if(v.empty())return;
    sort(v.begin(),v.end());
    cout<<" mean="<<accumulate(v.begin(),v.end(),0.)/v.size()
        <<" p95="<<v[(95*v.size()-1)/100]<<" max="<<v.back();
}
void require(bool condition,const char* msg){if(!condition)throw runtime_error(msg);}
HWND target;
POINT center{X+W/2,Y+H/2};
void guard(){
    MSG msg;
    while(PeekMessage(&msg,nullptr,0,0,PM_REMOVE)){TranslateMessage(&msg);DispatchMessage(&msg);}
    require(!GetAsyncKeyState(VK_ESCAPE),"Escape");
    for(POINT p: {POINT{X,Y},POINT{X+W-1,Y},POINT{X,Y+H-1},POINT{X+W-1,Y+H-1},center})
        require(GetAncestor(WindowFromPoint(p),GA_ROOT)==target,"target covered");
}
struct Capture{
    string kind;
    HDC screen=GetDC(nullptr), mem=CreateCompatibleDC(screen);
    HBITMAP bmp{};
    HGDIOBJ old{};
    void* bits{};
    com_ptr<ID3D11Device> device;
    com_ptr<ID3D11DeviceContext> context;
    com_ptr<ID3D11Texture2D> staging;
    com_ptr<IDXGIOutputDuplication> dup;
    Direct3D11CaptureFramePool pool{nullptr};
    GraphicsCaptureSession session{nullptr};
    shared_ptr<void> ready{CreateEvent(nullptr,FALSE,FALSE,nullptr),CloseHandle};
    event_token token{};
    double wait=0,transfer=0,copy=0;
    int misses=0;
    Capture(string method):kind(method){
        if(kind=="gdi"||kind=="cap"){
            BITMAPINFO info{};
            info.bmiHeader={sizeof(BITMAPINFOHEADER),W,-H,1,32,BI_RGB};
            bmp=CreateDIBSection(screen,&info,DIB_RGB_COLORS,&bits,nullptr,0);
            require(bmp&&bits,"DIB");old=SelectObject(mem,bmp);return;
        }
        check_hresult(D3D11CreateDevice(nullptr,D3D_DRIVER_TYPE_HARDWARE,nullptr,
          D3D11_CREATE_DEVICE_BGRA_SUPPORT,nullptr,0,D3D11_SDK_VERSION,device.put(),nullptr,context.put()));
        D3D11_TEXTURE2D_DESC desc{W,H,1,1,DXGI_FORMAT_B8G8R8A8_UNORM,{1,0},D3D11_USAGE_STAGING,0,D3D11_CPU_ACCESS_READ,0};
        check_hresult(device->CreateTexture2D(&desc,nullptr,staging.put()));
        auto dx=device.as<IDXGIDevice>();
        auto monitor=MonitorFromPoint(center,MONITOR_DEFAULTTONULL);
        if(kind=="dxgi"){
            com_ptr<IDXGIAdapter> adapter;check_hresult(dx->GetAdapter(adapter.put()));
            for(UINT i=0;;++i){
                com_ptr<IDXGIOutput> output;
                check_hresult(adapter->EnumOutputs(i,output.put()));
                DXGI_OUTPUT_DESC od{};check_hresult(output->GetDesc(&od));
                if(od.Monitor==monitor){
                    check_hresult(output.as<IDXGIOutput1>()->DuplicateOutput(device.get(),dup.put()));break;
                }
            }
        }else{
            require(kind=="wgc"||kind=="off","unknown method");
            auto interop=get_activation_factory<GraphicsCaptureItem,IGraphicsCaptureItemInterop>();
            GraphicsCaptureItem item{nullptr};
            check_hresult(interop->CreateForMonitor(monitor,guid_of<GraphicsCaptureItem>(),put_abi(item)));
            Direct3D11::IDirect3DDevice runtime{nullptr};
            check_hresult(CreateDirect3D11DeviceFromDXGIDevice(dx.get(),reinterpret_cast<IInspectable**>(put_abi(runtime))));
            pool=Direct3D11CaptureFramePool::CreateFreeThreaded(runtime,DirectXPixelFormat::B8G8R8A8UIntNormalized,2,item.Size());
            token=pool.FrameArrived([handle=ready](auto const&,auto const&){SetEvent(handle.get());});
            session=pool.CreateCaptureSession(item);
            session.IsCursorCaptureEnabled(false);
            cout<<"border_default="<<session.IsBorderRequired();
            if(kind=="off"){
                try {session.IsBorderRequired(false);cout<<" setter=ok";}
                catch(hresult_error const& e){cout<<" setter="<<hex<<e.code().value<<dec;}
            }
            session.StartCapture();
            cout<<" readback="<<session.IsBorderRequired()<<endl;
        }
    }
    ~Capture(){
        if(session){pool.FrameArrived(token);session.Close();pool.Close();}
        if(bmp){SelectObject(mem,old);DeleteObject(bmp);}
        DeleteDC(mem);ReleaseDC(nullptr,screen);
    }
    bool frame(Pixels& pixels){
        auto begin=Timer::now();
        if(bmp){
            require(BitBlt(mem,0,0,W,H,screen,X,Y,SRCCOPY|(kind=="cap"?CAPTUREBLT:0)),"blit");
            auto blit=Timer::now();
            require(GdiFlush(),"flush");
            transfer=ms(blit);wait=ms(begin)-transfer;
            auto cpu=Timer::now();
            memcpy(pixels.data(),bits,W*H*4);
            copy=ms(cpu);return true;
        }
        com_ptr<ID3D11Texture2D> tex;
        Direct3D11CaptureFrame frame{nullptr};
        if(dup){
            DXGI_OUTDUPL_FRAME_INFO info{};com_ptr<IDXGIResource> r;
            HRESULT hr=dup->AcquireNextFrame(50,&info,r.put());
            if(hr==DXGI_ERROR_WAIT_TIMEOUT){++misses;return false;}
            check_hresult(hr);tex=r.as<ID3D11Texture2D>();
        }else{
            frame=pool.TryGetNextFrame();
            if(!frame){WaitForSingleObject(ready.get(),50);frame=pool.TryGetNextFrame();}
            if(!frame){++misses;return false;}
            auto access=frame.Surface().as<::Windows::Graphics::DirectX::Direct3D11::IDirect3DDxgiInterfaceAccess>();
            check_hresult(access->GetInterface(IID_PPV_ARGS(tex.put())));
        }
        wait=ms(begin);
        auto gpu=Timer::now();
        D3D11_BOX box{X,Y,0,X+W,Y+H,1};
        context->CopySubresourceRegion(staging.get(),0,0,0,0,tex.get(),0,&box);
        D3D11_MAPPED_SUBRESOURCE mapped{};
        check_hresult(context->Map(staging.get(),0,D3D11_MAP_READ,0,&mapped));
        transfer=ms(gpu);
        auto cpu=Timer::now();
        for(int y=0;y<H;y++)memcpy(&pixels[y*W],static_cast<unsigned char*>(mapped.pData)+y*mapped.RowPitch,W*4);
        context->Unmap(staging.get(),0);copy=ms(cpu);
        if(dup)check_hresult(dup->ReleaseFrame());else frame.Close();
        return true;
    }
};
