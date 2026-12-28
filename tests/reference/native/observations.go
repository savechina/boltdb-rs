// Overlay helper for the pinned Linux dmflakey tests.
package dmflakey

import (
	"errors"
	"fmt"
	"os"
	"os/exec"
	"strconv"
	"syscall"
)

func rustOp(args ...string) ([]byte, error) {
	out, err := exec.Command("/rs/linux_io", args...).Output()
	var failure *exec.ExitError
	if errors.As(err, &failure) && failure.ExitCode() > 0 {
		return nil, syscall.Errno(failure.ExitCode())
	}
	return out, err
}

func observedWrite(path string, data []byte, perm os.FileMode, sync bool) error {
	if os.Getenv("ENGINE") == "rust" {
		_, err := rustOp("write", path, string(data), strconv.FormatBool(sync))
		return err
	}
	return writeFile(path, data, perm, sync)
}

func observedRead(path string) ([]byte, error) {
	if os.Getenv("ENGINE") == "rust" {
		return rustOp("read", path)
	}
	return os.ReadFile(path)
}

func observation(name string, value []byte, err error) {
	code := 0
	if err != nil {
		var errno syscall.Errno
		if !errors.As(err, &errno) {
			panic(err)
		}
		code = int(errno)
	}
	fmt.Printf("OBS %s %x:%d\n", name, value, code)
}
