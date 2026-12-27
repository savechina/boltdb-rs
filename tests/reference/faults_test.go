package bbolt

import (
	"bytes"
	"encoding/json"
	"fmt"
	"go.etcd.io/bbolt/internal/common"
	gofail "go.etcd.io/gofail/runtime"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func faultFill(db *DB) error {
	return db.Update(func(tx *Tx) error {
		b, err := tx.CreateBucketIfNotExists([]byte("data"))
		if err != nil {
			return err
		}
		for i := 0; i < 10000; i++ {
			if err = b.Put([]byte(fmt.Sprintf("%04d", i)), make([]byte, 100)); err != nil {
				return err
			}
		}
		return nil
	})
}

func TestFaultObservation(t *testing.T) {
	check := func(err error) {
		t.Helper()
		if err != nil {
			t.Fatal(err)
		}
	}
	dir := os.Getenv("BOLTDB_FAULT_DIR")
	for _, name := range []string{"map", "lock", "remap", "resize", "space"} {
		hook := map[string]string{"map": "mapError", "lock": "mlockError", "remap": "mlockError", "resize": "resizeFileError", "space": "lackOfDiskSpace"}[name]
		path := filepath.Join(dir, name+".go.db")
		open := func() (*DB, error) {
			return Open(path, 0600, &Options{PageSize: 4096, Mlock: name == "lock" || name == "remap"})
		}
		var db *DB
		var err error
		if name != "map" && name != "lock" {
			db, err = open()
			check(err)
		}
		check(gofail.Enable(hook, `return("injected failure")`))
		switch name {
		case "map", "lock":
			_, err = open()
		case "space":
			tx, e := db.Begin(true)
			check(e)
			err = tx.Commit()
			if tx.Rollback() != ErrTxClosed {
				t.Fatal("failed transaction still open")
			}
		default:
			err = faultFill(db)
		}
		if err == nil || !strings.Contains(err.Error(), "injected failure") {
			t.Fatalf("%s: %v", name, err)
		}
		failed := err != nil
		check(gofail.Disable(hook))
		if db != nil {
			check(db.Close())
		}
		db, err = open()
		check(err)
		var result int
		switch name {
		case "remap", "resize":
			check(faultFill(db))
			check(db.View(func(tx *Tx) error { result = tx.Bucket([]byte("data")).Stats().KeyN; return nil }))
		case "space":
			tx, e := db.Begin(true)
			check(e)
			check(tx.Commit())
			if tx.Rollback() != ErrTxClosed {
				t.Fatal("transaction still open")
			}
			check(db.View(func(tx *Tx) error { result = tx.ID(); return nil }))
		default:
			result = db.Info().PageSize
		}
		check(db.Close())
		data, e := json.Marshal([]any{failed, result})
		check(e)
		check(os.WriteFile(filepath.Join(dir, name+".go.json"), data, 0600))
	}
}

func TestOwnershipObservations(t *testing.T) {
	check := func(err error) {
		t.Helper()
		if err != nil {
			t.Fatal(err)
		}
	}
	dir := os.Getenv("BOLTDB_FAULT_DIR")
	path := filepath.Join(dir, "rollback.go.db")
	open := func() *DB {
		db, err := Open(path, 0600, &Options{PageSize: 4096, FreelistType: FreelistArrayType, Timeout: time.Second})
		check(err)
		return db
	}
	db := open()
	name := []byte("data")
	key := func(i int) []byte { return []byte(fmt.Sprintf("t1_k%02d", i)) }
	check(db.Update(func(tx *Tx) error {
		b, e := tx.CreateBucket(name)
		check(e)
		for i := 0; i <= 10; i++ {
			check(b.Put(key(i), bytes.Repeat([]byte{byte(i)}, 1500)))
		}
		return nil
	}))
	check(db.Update(func(tx *Tx) error {
		b := tx.Bucket(name)
		for i := 0; i < 6; i++ {
			check(b.Delete(key(i)))
		}
		return nil
	}))
	check(db.Close())
	db = open()
	ids := func() []common.Pgid {
		return append([]common.Pgid{}, db.page(db.meta().Freelist()).FreelistPageIds()...)
	}
	before := ids()
	check(gofail.Enable("beforeWriteMetaError", `return("metadata failure")`))
	err := db.Update(func(tx *Tx) error {
		b := tx.Bucket(name)
		for i := 6; i <= 10; i++ {
			check(b.Put(key(i), bytes.Repeat([]byte{42}, 1500)))
		}
		return nil
	})
	if err == nil || !strings.Contains(err.Error(), "metadata failure") {
		t.Fatalf("missing failure: %v", err)
	}
	check(gofail.Disable("beforeWriteMetaError"))
	after := ids()
	check(db.Close())
	path = filepath.Join(dir, "ownership.go.db")
	db = open()
	check(db.Update(func(tx *Tx) error { _, err := tx.CreateBucket(name); return err }))
	put := func(keys []int, size int) {
		check(db.Update(func(tx *Tx) error {
			for _, i := range keys {
				check(tx.Bucket(name).Put([]byte(fmt.Sprintf("%010d", i)), make([]byte, size)))
			}
			return nil
		}))
	}
	put([]int{1, 2, 3, 4, 10, 11, 12}, 1000)
	original := []byte("0000000013")
	testBeforeBucketPut = func() { copy(original, []byte("0000000001")) }
	check(db.Update(func(tx *Tx) error { return tx.Bucket(name).Put(original, make([]byte, 100)) }))
	testBeforeBucketPut = nil
	if string(original) != "0000000001" {
		t.Fatal("key hook did not execute")
	}
	put([]int{100}, 100)
	put([]int{101, 102, 103, 104, 105}, 1000)
	var records [][]any
	check(db.View(func(tx *Tx) error {
		for err := range tx.Check() {
			check(err)
		}
		return tx.Bucket(name).ForEach(func(k, v []byte) error { records = append(records, []any{string(k), len(v)}); return nil })
	}))
	check(db.Close())
	path = filepath.Join(dir, "unmap.go.db")
	check(gofail.Enable("unmapError", `return("unmap failure")`))
	_, err = Open(path, 0600, &Options{PageSize: 4096})
	if err == nil || !strings.Contains(err.Error(), "unmap failure") {
		t.Fatalf("missing failure: %v", err)
	}
	check(gofail.Disable("unmapError"))
	db = open()
	size := db.Info().PageSize
	check(db.Close())
	data, err := json.Marshal(map[string]any{
		"TestTx_Rollback_Freelist": [][]common.Pgid{before, after},
		"TestIssue72":              records, "TestFailpoint_UnmapFail_DbClose": []any{"open", size},
	})
	check(err)
	check(os.WriteFile(filepath.Join(dir, "ownership.go.json"), data, 0600))
}
