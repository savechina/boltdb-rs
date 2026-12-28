package main

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"syscall"
	"time"

	bolt "go.etcd.io/bbolt"
	be "go.etcd.io/bbolt/errors"
)

func openCase(path, name string) {
	open := func(opts *bolt.Options) *bolt.DB { db, err := bolt.Open(path, 0600, opts); must(err); return db }
	size := func() int64 { st, err := os.Stat(path); must(err); return st.Size() }
	out := map[string]any{}
	bad := func(err error, expected error, class string) {
		if !errors.Is(err, expected) {
			panic(fmt.Sprintf("%s unexpected open result %v", name, err))
		}
		out["status"] = "error"
		out["class"] = class
	}
	// bbolt v1.4.0 page header followed by the meta version or high water mark.
	corrupt := func(offset int64) {
		f, err := os.OpenFile(path, os.O_RDWR, 0)
		must(err)
		var b [1]byte
		_, err = f.ReadAt(b[:], offset)
		must(err)
		b[0]++
		_, err = f.WriteAt(b[:], offset)
		must(err)
		must(f.Close())
	}
	page := os.Getpagesize()
	switch name {
	case "TestOpen":
		db := open(nil)
		out["same_path"] = db.Path() == path
		must(db.Close())
	case "TestOpen_ErrPathRequired", "TestOpen_ErrNotExists", "TestDB_Open_ReadOnly_NoCreate":
		target := path
		if name == "TestOpen_ErrPathRequired" {
			target = ""
		}
		if name == "TestOpen_ErrNotExists" {
			target = filepath.Join(path, "bad-path")
		}
		_, err := bolt.Open(target, 0600, &bolt.Options{ReadOnly: name == "TestDB_Open_ReadOnly_NoCreate"})
		bad(err, os.ErrNotExist, "Io")
		if _, err = os.Stat(path); !errors.Is(err, os.ErrNotExist) {
			panic("unexpected file")
		}
	case "TestOpen_ErrInvalid":
		must(os.WriteFile(path, []byte("this is not a bolt database\n"), 0600))
		_, err := bolt.Open(path, 0600, nil)
		bad(err, be.ErrInvalid, "Invalid")
	case "TestOpen_ErrVersionMismatch", "TestOpen_ErrChecksum":
		must(open(nil).Close())
		offset := int64(48)
		expected := be.ErrChecksum
		class := "Checksum"
		if name == "TestOpen_ErrVersionMismatch" {
			offset = 20
			expected = be.ErrVersionMismatch
			class = "VersionMismatch"
		}
		corrupt(offset)
		corrupt(int64(page) + offset)
		_, err := bolt.Open(path, 0600, nil)
		bad(err, expected, class)
	case "TestOpen_ReadPageSize_FromMeta1_OS", "TestOpen_ReadPageSize_FromMeta1_Given":
		sizes := []int{}
		for i := 0; i <= 14; i++ {
			n := 1024 << i
			if name == "TestOpen_ReadPageSize_FromMeta1_OS" {
				n = page
			}
			must(open(&bolt.Options{PageSize: n}).Close())
			if i%3 == 0 {
				corrupt(48)
			}
			db := open(nil)
			sizes = append(sizes, db.Info().PageSize)
			must(db.Close())
			must(os.Remove(path))
			if name == "TestOpen_ReadPageSize_FromMeta1_OS" {
				break
			}
		}
		out["pages"] = sizes
	case "TestOpen_Check":
		var counts []int
		for i := 0; i < 2; i++ {
			db := open(nil)
			must(db.View(func(tx *bolt.Tx) error {
				n := 0
				for range tx.Check() {
					n++
				}
				counts = append(counts, n)
				return nil
			}))
			must(db.Close())
		}
		out["checks"] = counts
	case "TestOpen_FileTooSmall":
		must(open(nil).Close())
		must(os.Truncate(path, int64(page)))
		_, err := bolt.Open(path, 0600, nil)
		if err == nil || !strings.Contains(err.Error(), "file size too small") {
			panic("wrong truncation result")
		}
		must(os.Rename(path, path+".copy"))
		out["length"] = page
	case "TestOpen_BigPage":
		var lengths []int64
		for _, n := range []int{2 * page, 4 * page} {
			must(open(&bolt.Options{PageSize: n}).Close())
			lengths = append(lengths, size())
			must(os.Remove(path))
		}
		out["sizes"] = lengths
	case "TestOpen_Size":
		db := open(nil)
		must(db.Update(func(tx *bolt.Tx) error {
			b, err := tx.CreateBucket([]byte("data"))
			must(err)
			for i := 0; i < 10000; i++ {
				must(b.Put([]byte(fmt.Sprintf("%04d", i)), make([]byte, 1000)))
			}
			return nil
		}))
		must(db.Close())
		before := size()
		db = open(nil)
		must(db.Update(func(tx *bolt.Tx) error { return tx.Bucket([]byte("data")).Put([]byte{0}, []byte{0}) }))
		must(db.Close())
		out["bounded"] = before > 0 && size() > 0 && size()-before <= int64(5*page)
	case "TestOpen_RecoverFreeList":
		opts := &bolt.Options{NoFreelistSync: true}
		db := open(opts)
		must(db.Update(func(tx *bolt.Tx) error {
			for i := 0; i < 100; i++ {
				k := []byte(fmt.Sprint(i))
				b, err := tx.CreateBucket(k)
				must(err)
				must(b.Put(k, make([]byte, 8192)))
			}
			return nil
		}))
		must(db.Update(func(tx *bolt.Tx) error {
			for i := 0; i < 50; i++ {
				k := []byte(fmt.Sprint(i))
				must(tx.Bucket(k).Delete(k))
			}
			return nil
		}))
		must(db.Close())
		db = open(opts)
		before := db.Stats().FreePageN
		must(db.Close())
		db = open(nil)
		out["recovered"] = before > 0 && db.Stats().FreePageN >= before-1
		must(db.Close())
	default:
		panic(name)
	}
	must(json.NewEncoder(os.Stdout).Encode(out))
}

func metadataMutations(dir string) {
	original, err := os.ReadFile(filepath.Join(dir, "1.db"))
	must(err)
	edits, err := os.ReadFile(filepath.Join(dir, "changes"))
	must(err)
	var cases [][][2]int
	must(json.Unmarshal(edits, &cases))
	path := filepath.Join(dir, "mutant.go")
	var events []any
	for _, changes := range cases {
		image := bytes.Clone(original)
		for _, change := range changes {
			image[change[0]] ^= byte(change[1])
		}
		must(os.WriteFile(path, image, 0600))
		db, err := bolt.Open(path, 0600, &bolt.Options{ReadOnly: true})
		if errors.Is(err, be.ErrInvalid) {
			events = append(events, "Invalid")
		} else {
			must(err)
			must(db.View(func(tx *bolt.Tx) error {
				events = append(events, []any{tx.ID(), string(tx.Bucket([]byte("users")).Get([]byte("alice")))})
				return nil
			}))
			must(db.Close())
		}
		after, err := os.ReadFile(path)
		must(err)
		if !bytes.Equal(image, after) {
			panic("read-only recovery mutated source")
		}
	}
	must(json.NewEncoder(os.Stdout).Encode(events))
}

func initWriteError(path string) {
	must(os.WriteFile(path, nil, 0600))
	_, err := bolt.Open(path, 0600, &bolt.Options{PageSize: 4096, OpenFile: func(p string, flags int, mode os.FileMode) (*os.File, error) { return os.Open(p) }})
	var code syscall.Errno
	if !errors.As(err, &code) || code != syscall.EBADF {
		panic(fmt.Sprintf("expected bad descriptor, got %v", err))
	}
	stat, e := os.Stat(path)
	must(e)
	initial := stat.Size()
	if initial != 0 {
		panic("initialization modified source")
	}
	db, e := bolt.Open(path, 0600, &bolt.Options{PageSize: 4096, Timeout: time.Second})
	must(e)
	must(db.Close())
	stat, e = os.Stat(path)
	must(e)
	must(json.NewEncoder(os.Stdout).Encode([]any{code, initial, stat.Size()}))
}
