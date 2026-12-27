import zipfile,io,os,time,statistics,ctypes as c
from pathlib import Path as P
import subprocess
from bench import Counters
# Two separate scratch source copies, never install or start either as the user's resident.
def compile_probe(label,rev):
    dst=P("target")/("pp-idle-"+label)
    dst.mkdir(exist_ok=True)
    archive=zipfile.ZipFile(io.BytesIO(subprocess.check_output(["git","archive","--format=zip",rev])))
    for f in archive.namelist():
        if f.startswith(("crates/","assets/","xtask/","provenance/")) or "/" not in f:
            archive.extract(f,dst)
    host=dst/"crates/platform/src/host.rs"
    s=host.read_text(encoding="utf8").replace("Kakitashi.Region","Kakitashi.Test.PpIdle."+label)
    assert '|| !host.tray(NIM_ADD)' in s
    host.write_text(s.replace('|| !host.tray(NIM_ADD)',''),encoding="utf8")
    app=dst/"crates/app/src/main.rs"
    s=app.read_text(encoding="utf8").replace('match resident::start() {','match Host::start(1) {')
    assert 'fn run(&mut self) {' in s and 'match Host::start(1) {' in s
    s=s.replace('fn run(&mut self) {','''fn run(&mut self) {
        if std::env::var_os("PP_IDLE").is_some(){
            use std::io::{Read,Write};
            std::hint::black_box(&self);
            std::io::stdout().write_all(b"1").unwrap();
            std::io::stdout().flush().unwrap();
            std::io::stdin().read_exact(&mut [0]).unwrap();
            std::process::exit(0);
        }''')
    app.write_text(s,encoding="utf8")
    out=P("target")/("pp-isolated-"+label)
    subprocess.run(["cargo","build","--quiet","--offline","--locked","--release","--target-dir",out,
                    "--manifest-path",dst/"Cargo.toml","-p","kakitashi","-j","2"],check=True)
    return out/"release/kakitashi.exe"

def run(exe):
    start=time.perf_counter()
    with subprocess.Popen([exe],stdin=-1,stdout=-1,env=dict(os.environ,PP_IDLE="1"),
                          creationflags=subprocess.CREATE_NO_WINDOW) as p:
        assert p.stdout.read(1)==b"1"
        t=time.perf_counter()-start
        time.sleep(.25)
        m=Counters()
        m.cb=c.sizeof(m)
        assert c.windll.psapi.GetProcessMemoryInfo(c.c_void_p(int(p._handle)),c.byref(m),m.cb)
        p.communicate(b"1",timeout=3)
        return round(1000*t,2),m.pagefile,m.ws

if __name__=="__main__":
    paths=[compile_probe("before","45c0f25"),compile_probe("after","367021b")]
    results=[[],[]]
    for k in range(11):
        for i in ([0,1] if k%2==0 else [1,0]):
            r=run(paths[i])
            if k:results[i].append(r)
    for rows in results:
        print(rows)
        print([(min(v),statistics.median(v),max(v)) for v in zip(*rows)])
