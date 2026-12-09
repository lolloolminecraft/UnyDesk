import pathlib, tempfile, shutil, subprocess, json, time, os
src=pathlib.Path(__file__).resolve().parents[1]/"target"/"release"/"unydesk.exe"
with tempfile.TemporaryDirectory(prefix="unydesk-test-") as d:
    root=pathlib.Path(d)
    exe=root/"unydesk.exe"
    shutil.copy2(src,exe)
    (root/"portable.flag").touch()
    proc=subprocess.Popen([str(exe),"--stdio"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,encoding="utf-8",bufsize=1)
    seq=0
    def rpc(method,params=None):
        global seq
        seq+=1
        proc.stdin.write(json.dumps({"jsonrpc":"2.0","id":seq,"method":method,"params":params or {}})+"\n")
        proc.stdin.flush()
        line=proc.stdout.readline()
        if not line: raise RuntimeError("No response")
        r=json.loads(line)
        assert r.get("id")==seq,r
        return r["result"]
    def call(name,args={},err=False):
        r=rpc("tools/call",{"name":name,"arguments":args})
        assert bool(r.get("isError",False))==err,(name,r)
        t=r["content"][0]["text"]
        return t
    try:
        print("version",rpc("initialize")["serverInfo"])
        names={x["name"] for x in rpc("tools/list")["tools"]}
        assert {"fs_mkdir","fs_delete","cli_start","cli_status"}<=names
        print("tools",len(names))
        p=root/"new"/"text.txt"
        call("fs_mkdir",{"path":str(p.parent)})
        p.write_text("first\nsecond\nthird",encoding="utf-8-sig")
        assert call("fs_read",{"path":str(p),"start_line":2,"end_line":2})=="second"
        p.write_text("first\nsecond\nthird",encoding="utf-16")
        assert call("fs_read",{"path":str(p)}).replace("\r\n","\n")=="first\nsecond\nthird"
        call("fs_read",{"path":str(p),"start_line":3,"end_line":1},True)
        call("fs_delete",{"path":str(p.parent)},True)
        call("fs_delete",{"path":str(p)})
        call("fs_delete",{"path":str(p.parent)})
        assert not p.parent.exists()
        print("FS UTF-8 BOM, UTF-16, ranges, mkdir, delete and nonempty protection PASS")
        r=json.loads(call("cli_run",{"shell":"cmd","command":"echo TESTOUT & echo TESTERR 1>&2"}))
        assert "TESTOUT" in r["stdout"] and "TESTERR" in r["stderr"]
        print("stdout/stderr PASS")
        sid=json.loads(call("cli_start",{"shell":"powershell","command":"Start-Sleep -Seconds 20","timeout_secs":30}))["session_id"]
        s=json.loads(call("cli_status",{"session_id":sid}))
        assert s["status"]=="running",s
        call("cli_cancel",{"session_id":sid})
        for _ in range(40):
            s=json.loads(call("cli_status",{"session_id":sid}))
            if s["status"]!="running": break
            time.sleep(.15)
        assert s["status"]=="cancelled",s
        print("CLI asynchronous start/status/cancel PASS")
    finally:
        proc.stdin.close()
        try: proc.wait(timeout=5)
        except subprocess.TimeoutExpired: proc.kill();proc.wait()
