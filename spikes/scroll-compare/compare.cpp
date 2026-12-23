// SPDX-License-Identifier: Apache-2.0
#include "capture.h"
#include "load.h"

// Only aggregate edge colors and the presence of capture-border windows.
// This probe cannot see protected overlays hidden from the screen DC.
void border(const char* phase){
    const int w=GetSystemMetrics(SM_CXSCREEN),h=GetSystemMetrics(SM_CYSCREEN);
    HDC dc=GetDC(nullptr),mem=CreateCompatibleDC(dc);
    BITMAPINFO info{};
    info.bmiHeader={sizeof(BITMAPINFOHEADER),w,-h,1,32,BI_RGB};
    void* data=nullptr;
    auto dib=CreateDIBSection(dc,&info,DIB_RGB_COLORS,&data,nullptr,0);
    require(dib!=nullptr,"border DIB");
    auto old=SelectObject(mem,dib);
    // Just the four outer strips of the monitor.
    for(RECT r:{RECT{0,0,w,6},RECT{0,h-6,w,h},RECT{0,0,6,h},RECT{w-6,0,w,h}})
        require(BitBlt(mem,r.left,r.top,r.right-r.left,r.bottom-r.top,dc,r.left,r.top,SRCCOPY|CAPTUREBLT),"border");
    GdiFlush();
    int yellow=0;
    map<unsigned,int> rings[6];
    for(int y=0;y<h;y++)for(int x=0;x<w;x++){
        if(min({y,h-1-y,x,w-1-x})>=6)continue;
        auto c=static_cast<unsigned*>(data)[y*w+x];
        rings[min({y,h-1-y,x,w-1-x})][c&0xffffff]++;
        yellow+=((c>>16)&255)>180 && ((c>>8)&255)>130 && (c&255)<90;
    }
    SelectObject(mem,old);DeleteObject(dib);DeleteDC(mem);ReleaseDC(nullptr,dc);
    cout<<phase<<" yellow="<<yellow<<" rings=";
    for(auto &r:rings){
        auto dominant=max_element(r.begin(),r.end(),[](auto a,auto b){return a.second<b.second;});
        cout<<hex<<dominant->first<<dec<<"x"<<dominant->second<<",";
    }
    cout<<" fullsize_classes=";
    EnumWindows([](HWND hwnd,LPARAM)->BOOL{
        RECT r{};
        if(IsWindowVisible(hwnd)&&GetWindowRect(hwnd,&r)&&abs(r.left)<=12&&abs(r.top)<=12&&
          abs(r.right-GetSystemMetrics(SM_CXSCREEN))<=12&&abs(r.bottom-GetSystemMetrics(SM_CYSCREEN))<=12){
            char name[128]{};GetClassNameA(hwnd,name,128);cout<<name<<",";
        }
        return TRUE;
    },0);
    cout<<endl;
}
void exclusion(Capture& src){
    Pixels img(W*H);
    HWND marker=CreateWindowExW(WS_EX_TOOLWINDOW|WS_EX_TOPMOST|WS_EX_NOACTIVATE,
        L"STATIC",L"",WS_POPUP|WS_VISIBLE|SS_BLACKRECT,X+40,Y-50,160,48,nullptr,nullptr,nullptr,nullptr);
    require(marker!=nullptr,"marker");
    auto read=[&](int y){
        SetWindowPos(marker,HWND_TOPMOST,X+40,y,160,48,SWP_NOACTIVATE|SWP_SHOWWINDOW);
        UpdateWindow(marker);
        auto start=Timer::now();bool seen=false;
        do{
            guard();
            if(src.frame(img))seen=true;
            Sleep(10);
        }while(ms(start)<1000 || (!seen&&ms(start)<3000));
        require(seen,"no sample");
        int black=0;
        for(int j=60;j<100;j++)for(int i=50;i<190;i++)
            black+=(img[j*W+i]&0xffffff)==0;
        cout<<" black="<<black;
        return img;
    };
    cout<<"marker";
    auto base=read(Y-50);
    auto control=read(Y+56);
    cout<<" affinity="<<SetWindowDisplayAffinity(marker,WDA_EXCLUDEFROMCAPTURE);
    auto test=read(Y+58);
    int diff=0,positive=0;
    for(int j=60;j<100;j++)for(int i=50;i<190;i++){
        positive+=((control[j*W+i]^base[j*W+i])&0xffffff)!=0;
        diff+=((test[j*W+i]^base[j*W+i])&0xffffff)!=0;
    }
    cout<<" control="<<positive<<" mismatch="<<diff<<"/5600"<<endl;
    DestroyWindow(marker);
}
void trial(Capture& src){
    Load gpu;
    Values times,first,transfer,copy,changed,interval,steps;
    Pixels img(W*H),previous(W*H);
    auto start=Timer::now();
    guard();
    while(!src.frame(previous))if(ms(start)>1500)break;
    src.misses=0;
    std::atomic<bool> done=false;
    auto load=jthread([&]{
        PdhCollectQueryData(gpu.query);
        while(!done){Sleep(600);if(!done)gpu.sample();}
    });
    CPU before;
    auto begin=Timer::now();
    auto wheel=jthread([&](stop_token stop){
        for(int i=0;i<Steps;i++){
            this_thread::sleep_until(begin+chrono::milliseconds(i*Gap));
            POINT p{};
            GetCursorPos(&p);
            if(stop.stop_requested()||p.x!=center.x||p.y!=center.y ||
                GetAncestor(WindowFromPoint(p),GA_ROOT)!=target||GetAsyncKeyState(VK_ESCAPE)){
                done=true;return;
            }
            for(int key:{VK_CONTROL,VK_MENU,VK_SHIFT,VK_LWIN,VK_RWIN,VK_LBUTTON,VK_RBUTTON})
                if(GetAsyncKeyState(key)&0x8000){done=true;return;}
            INPUT input{};input.type=INPUT_MOUSE;input.mi.dwFlags=MOUSEEVENTF_WHEEL;
            input.mi.mouseData=DWORD(-WHEEL_DELTA);
            if(SendInput(1,&input,sizeof(input))!=1){done=true;return;}
            steps.push_back(ms(begin));
        }
    });
    try{
        auto request=begin;
        double last=-1,prior=-1;
        while(!done && ms(begin)<Steps*Gap){
            guard();
            if(!src.frame(img))continue;
            double time=ms(begin),elapsed=ms(request);
            times.push_back(elapsed);first.push_back(elapsed-src.transfer-src.copy);
            transfer.push_back(src.transfer);copy.push_back(src.copy);
            if(prior>=0)interval.push_back(time-prior);
            prior=time;
            int delta=0;
            for(int y=0;y<H;y+=4)for(int x=0;x<W;x+=4)
                delta+=((img[y*W+x]^previous[y*W+x])&0xffffff)!=0;
            if(delta>=200){
                if(last>=0)changed.push_back(time-last);
                last=time;
            }
            previous.swap(img);
            request=Timer::now();
        }
    }catch(...){done=true;throw;}
    CPU after;
    double duration=ms(begin);
    done=true;wheel.join();load.join();
    require(steps.size()==Steps,"wheel cancelled");
    cout<<"elapsed="<<duration<<" misses="<<src.misses<<" send_ms=";
    for(auto s:steps)cout<<int(s)<<",";
    cout<<endl;
    stats("frame",times);stats("delivery",interval);stats("update",changed);cout<<endl;
    stats("first",first);stats("transfer",transfer);stats("copy",copy);cout<<endl;
    cout<<"cpu_pc="<<100.*(after.all-before.all-after.idle+before.idle)/(after.all-before.all)
        <<" cpu_proc="<<100.*(after.proc-before.proc)/(after.all-before.all);
    stats("gpu_pc",gpu.machine);stats("gpu_proc",gpu.process);cout<<endl;
    cout<<"latencies=";
    for(double t:times)cout<<t<<",";
    cout<<endl;
    require(!times.empty()&&!gpu.machine.empty(),"missing measurement");
}
int main(int argc,char**argv){
    try{
        require(argc==4&&string(argv[1])=="--consent-17-2","run via harness");
        init_apartment(apartment_type::multi_threaded);
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        target=reinterpret_cast<HWND>(stoull(argv[2]));
        cout<<fixed<<setprecision(3)<<"kind="<<argv[3]<<endl;
        guard();
        border("before");
        auto start=Timer::now();
        Capture cap(argv[3]);
        cout<<"setup="<<ms(start)<<endl;
        exclusion(cap);
        border("during");
        trial(cap);
        return 0;
    }catch(hresult_error const& e){cerr<<"HRESULT "<<hex<<e.code().value<<endl;}
    catch(exception const& e){cerr<<e.what()<<endl;}
    return 1;
}
