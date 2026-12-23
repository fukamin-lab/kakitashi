// SPDX-License-Identifier: Apache-2.0
// PDH GPU Engine samples: sum instances sharing one physical engine,
// then take the busiest engine at each sample, separately for the probe and PC.
struct Load{
    PDH_HQUERY query{};
    PDH_HCOUNTER counter{};
    Values machine,process;
    string pid="pid_"+to_string(GetCurrentProcessId())+"_";
    Load(){
        require(PdhOpenQueryW(nullptr,0,&query)==ERROR_SUCCESS,"PdhOpenQuery");
        require(PdhAddEnglishCounterW(query,L"\\GPU Engine(*)\\Utilization Percentage",0,&counter)==ERROR_SUCCESS,"GPU Engine");
        PdhCollectQueryData(query);
    }
    ~Load(){PdhCloseQuery(query);}
    void sample(){
        if(PdhCollectQueryData(query)!=ERROR_SUCCESS)return;
        DWORD size=0,n=0;
        if(PdhGetFormattedCounterArrayA(counter,PDH_FMT_DOUBLE,&size,&n,nullptr)!=PDH_MORE_DATA)return;
        vector<unsigned char> buf(size);
        auto items=reinterpret_cast<PDH_FMT_COUNTERVALUE_ITEM_A*>(buf.data());
        if(PdhGetFormattedCounterArrayA(counter,PDH_FMT_DOUBLE,&size,&n,items)!=ERROR_SUCCESS)return;
        map<string,double> total,own;
        double peak=0,local=0;
        for(DWORD i=0;i<n;i++){
            auto &v=items[i].FmtValue;
            if(v.CStatus!=PDH_CSTATUS_VALID_DATA && v.CStatus!=PDH_CSTATUS_NEW_DATA)continue;
            string key=items[i].szName;
            auto at=key.find("luid_");
            if(at==string::npos)continue;
            auto engine=key.substr(at,key.find("_engtype_")-at);
            peak=max(peak,total[engine]+=v.doubleValue);
            if(key.starts_with(pid))local=max(local,own[engine]+=v.doubleValue);
        }
        if(!total.empty()){machine.push_back(peak);process.push_back(local);}
    }
};
struct CPU{
    uint64_t idle,all,proc;
    CPU(){
        auto ticks=[](FILETIME t){return (uint64_t(t.dwHighDateTime)<<32)+t.dwLowDateTime;};
        FILETIME i,k,u,c;
        require(GetSystemTimes(&i,&k,&u),"system CPU");
        idle=ticks(i);all=ticks(k)+ticks(u);
        require(GetProcessTimes(GetCurrentProcess(),&c,&i,&k,&u),"process CPU");
        proc=ticks(k)+ticks(u);
    }
};
