"""Build Linux-only paired controllers from a disposable pinned bbolt tree."""
import json
import os
import subprocess
import sys
from pathlib import Path

def replace(source, marker, change):
    if source.count(marker) != 1:
        raise ValueError(f"pinned test changed: {marker}")
    return source.replace(marker, change)

def dm(source):
    tests, helpers = source.split("func writeFile(")
    tests = tests.replace("writeFile(", "observedWrite(").replace("os.ReadFile(", "observedRead(")
    tests = replace(tests, "assert.NoError(t, unmount(target))\n\n", """
            got, err := observedRead(file)
            require.NoError(t, err)
            observation(t.Name(), got, err)
            assert.NoError(t, unmount(target))

""")
    tests = replace(tests, "_, err = observedRead(f2)", """observation(t.Name()+"/durable",data,err)
    _, err = observedRead(f2)
    observation(t.Name()+"/lost",nil,err)""")
    tests = replace(tests, 'assert.ErrorContains(t, err, "input/output error")',
                    'observation(t.Name()+"/failure",nil,err)\nassert.ErrorContains(t, err, "input/output error")')
    tests = replace(tests, 'assert.Equal(t, "hello, world", string(data))',
                    'observation(t.Name()+"/retry",data,err)\nassert.Equal(t, "hello, world", string(data))')
    return tests + "func writeFile(" + helpers

def restart(source):
    source = replace(source, "\"math\"", "")
    source = replace(source, 'if useFailpoint {', 'stage := "kill"\n if useFailpoint {')
    source = replace(source, 'panicFailpoints[randomInt(t, math.MaxInt32)%len(panicFailpoints)]',
                     'panicFailpoints[len(t.Name())%2]')
    source = replace(source, 'activeFailpoint(t, fpURL, targetFp, "panic")', '''
        stage = targetFp
        if os.Getenv("ENGINE")=="rust" {
          marker:=filepath.Join("/tmp",stage)
          require.NoError(t,os.WriteFile(marker,nil,0600))
          defer os.Remove(marker)
        } else {
          activeFailpoint(t, fpURL, targetFp, fmt.Sprintf("panic(%q)", targetFp))
        }''')
    source = replace(source, 'require.NoError(t, flakey.PowerFailure(""))', '''
    if useFailpoint {
        data, err := os.ReadFile(logPath)
        require.NoError(t,err)
        prefix:="failpoint panic: "
        if os.Getenv("ENGINE")=="rust" {prefix="FAULT "}
        require.True(t,bytes.Contains(data,[]byte(prefix+stage)), "missing armed fault %s",stage)
    }
    require.NoError(t, flakey.PowerFailure(""))''')
    marker = 'require.NoError(t, err, "bbolt check output: %s", string(output))'
    return replace(source, marker, marker+'''
    require.Greater(t,st.Size(),int64(16384))
    require.Equal(t,"OK",strings.TrimSpace(string(output)))
    fmt.Printf("OBS %s %s:%s\\n",t.Name(),stage,strings.TrimSpace(string(output)))''')

if __name__ == "__main__":
    root, out = map(lambda x: Path(x).resolve(), sys.argv[1:])
    for package, file, transform in [("dmflakey","dmflakey_test.go",dm),
                                     ("robustness","powerfailure_test.go",restart)]:
        original = root / "tests" / package / file
        copy = out / file
        copy.write_text(transform(original.read_text()))
        mapping = {str(original): str(copy)}
        if package == "dmflakey":
            mapping[str(original.with_name("observations_test.go"))] = str(Path(__file__).with_name("observations.go").resolve())
        overlay = out / (package + ".json")
        overlay.write_text(json.dumps({"Replace":mapping}))
        subprocess.run(["go","test","-overlay",overlay,"-c","-o",out/"payload/bin"/package,
                        "./tests/"+package], cwd=root, check=True,
                       env={**os.environ,"GOOS":"linux","GOARCH":os.environ["GOARCH"],"CGO_ENABLED":"0"})
