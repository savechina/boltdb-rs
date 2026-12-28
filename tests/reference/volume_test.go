package bbolt

import (
	"encoding/binary"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"testing"
)

func TestVolumeObservations(t *testing.T) {
	check := func(err error) {
		t.Helper()
		if err != nil {
			t.Fatal(err)
		}
	}
	dir := t.TempDir()
	open := func(path string) *DB {
		db, err := Open(path, 0600, &Options{PageSize: 4096, NoSync: true, FreelistType: FreelistArrayType})
		check(err)
		return db
	}
	for _, name := range []string{"size", "overflow", "buckets"} {
		path := filepath.Join(dir, name)
		db := open(path)
		var trace any
		switch name {
		case "size":
			for i := 0; i < 10000; i++ {
				check(db.Update(func(tx *Tx) error {
					b, err := tx.CreateBucketIfNotExists([]byte("data"))
					check(err)
					for j := 0; j < 1000; j++ {
						k := make([]byte, 8)
						binary.BigEndian.PutUint64(k, uint64(i*1000+j))
						check(b.Put(k, make([]byte, 50)))
					}
					return nil
				}))
			}
			check(db.Close())
			before, err := os.Stat(path)
			check(err)
			db = open(path)
			check(db.Update(func(tx *Tx) error { return tx.Bucket([]byte("data")).Put([]byte{0}, []byte{0}) }))
			check(db.Close())
			after, err := os.Stat(path)
			check(err)
			t.Log(before.Size(), after.Size())
			trace = []int64{before.Size(), after.Size()}
		case "overflow":
			dump := func() {
				check(db.View(func(tx *Tx) error {
					t.Log("overflow", tx.ID(), tx.Size(), tx.Bucket([]byte("0")).Stats(), db.Stats().FreePageN, db.Stats().PendingPageN)
					return nil
				}))
			}
			for i := 0; i < 8192; i++ {
				check(db.Update(func(tx *Tx) error {
					b, err := tx.CreateBucketIfNotExists([]byte("0"))
					check(err)
					for j := 0; j < 1000; j++ {
						k := make([]byte, 16)
						binary.BigEndian.PutUint64(k, uint64(i))
						binary.BigEndian.PutUint64(k[8:], uint64(j))
						check(b.Put(k, nil))
					}
					return nil
				}))
			}
			dump()
			check(db.Update(func(tx *Tx) error {
				c := tx.Bucket([]byte("0")).Cursor()
				for k, _ := c.First(); k != nil; k, _ = c.Next() {
					check(c.Delete())
				}
				return nil
			}))
			dump()
			s := db.Stats()
			check(db.Close())
			db = open(path)
			re := db.Stats()
			trace = []int{s.FreePageN + s.PendingPageN, re.FreePageN, re.PendingPageN}
			check(db.Close())
		case "buckets":
			check(db.Update(func(tx *Tx) error {
				for i := 0; i < 1000000; i++ {
					_, err := tx.CreateBucket([]byte(fmt.Sprintf("bucket_%d", i)))
					check(err)
				}
				return nil
			}))
			check(db.Update(func(tx *Tx) error { _, err := tx.CreateBucketIfNotExists([]byte("bucket_100")); return err }))
			count := 0
			check(db.View(func(tx *Tx) error {
				c := tx.Cursor()
				for k, _ := c.First(); k != nil; k, _ = c.Next() {
					count++
				}
				if tx.Bucket([]byte("bucket_100")) == nil {
					t.Fatal("missing bucket")
				}
				return nil
			}))
			trace = []int{count}
			check(db.Close())
		}
		check(os.Remove(path))
		data, err := json.Marshal(trace)
		check(err)
		check(os.WriteFile(filepath.Join(os.Getenv("BOLTDB_VOLUME_DIR"), name+".go.json"), data, 0600))
		t.Log(name, trace)
	}
}
