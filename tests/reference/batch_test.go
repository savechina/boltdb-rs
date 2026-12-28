// Run with go test -overlay against the pinned bbolt package.
package bbolt

import (
	"encoding/binary"
	"encoding/json"
	"errors"
	"hash/fnv"
	"os"
	"path/filepath"
	"testing"
	"time"
)

func batchDB(t *testing.T, name string) *DB {
	t.Helper()
	db, err := Open(filepath.Join(t.TempDir(), "batch.db"), 0600, &Options{PageSize: 4096})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := db.Close(); err != nil {
			t.Error(err)
		}
	})
	if name != "" {
		if err = db.Update(func(tx *Tx) error { _, err := tx.CreateBucket([]byte(name)); return err }); err != nil {
			t.Fatal(err)
		}
	}
	return db
}

func batchWidgets(t *testing.T, first, count int) any {
	db := batchDB(t, "widgets")
	if count == 3 {
		db.MaxBatchSize = 3
		db.MaxBatchDelay = time.Hour
	}
	if count == 1 {
		db.MaxBatchSize = 1000
		db.MaxBatchDelay = 0
	}
	done := make(chan error, count)
	early := false
	key := func(id int) []byte { return binary.BigEndian.AppendUint64(nil, uint64(id)) }
	for i := first; i < first+count; i++ {
		if count == 3 && i == first+2 {
			time.Sleep(10 * time.Millisecond)
			early = len(done) > 0
		}
		go func(id int) {
			done <- db.Batch(func(tx *Tx) error { return tx.Bucket([]byte("widgets")).Put(key(id), []byte{}) })
		}(i)
	}
	for i := 0; i < count; i++ {
		if err := <-done; err != nil {
			t.Fatal(err)
		}
	}
	var found []bool
	if err := db.View(func(tx *Tx) error {
		b := tx.Bucket([]byte("widgets"))
		for i := first; i < first+count; i++ {
			v := b.Get(key(i))
			found = append(found, v != nil && len(v) == 0)
		}
		return nil
	}); err != nil {
		t.Fatal(err)
	}
	return map[string]any{"early": early, "found": found}
}

func batchPanic(t *testing.T) (caught bool) {
	db := batchDB(t, "")
	token := new(int)
	defer func() { caught = recover() == token }()
	if err := db.Batch(func(*Tx) error { panic(token) }); err != nil {
		t.Error(err)
	}
	return
}

func batchKey(id int) []byte {
	h := fnv.New32a()
	h.Write(binary.LittleEndian.AppendUint32(nil, uint32(id)))
	return h.Sum(nil)
}

func batchWorkload(t *testing.T, automatic bool, width int) any {
	db := batchDB(t, "bench")
	apply := db.Update
	if automatic {
		apply = db.Batch
	}
	workers := 1000 / width
	start := make(chan struct{})
	done := make(chan error, workers)
	for major := 0; major < workers; major++ {
		go func(id int) {
			<-start
			done <- apply(func(tx *Tx) error {
				b := tx.Bucket([]byte("bench"))
				for i := 0; i < width; i++ {
					if err := b.Put(batchKey(id*width+i), []byte("filler")); err != nil {
						return err
					}
				}
				return nil
			})
		}(major)
	}
	close(start)
	for i := 0; i < workers; i++ {
		if err := <-done; err != nil {
			t.Fatal(err)
		}
	}
	rollback := errors.New("rollback")
	var rows []any
	empty := false
	err := db.Update(func(tx *Tx) error {
		b := tx.Bucket([]byte("bench"))
		for i := 0; i < 1000; i++ {
			k := batchKey(i)
			rows = append(rows, []any{binary.BigEndian.Uint32(k), string(b.Get(k))})
			if err := b.Delete(k); err != nil {
				return err
			}
		}
		k, _ := b.Cursor().First()
		empty = k == nil
		return rollback
	})
	if err != rollback {
		t.Fatalf("expected rollback, got %v", err)
	}
	restored := 0
	if err = db.View(func(tx *Tx) error {
		b := tx.Bucket([]byte("bench"))
		for i := 0; i < 1000; i++ {
			if string(b.Get(batchKey(i))) == "filler" {
				restored++
			}
		}
		return nil
	}); err != nil {
		t.Fatal(err)
	}
	return map[string]any{"rows": rows, "empty": empty, "restored": restored}
}

func TestBoltBatchObservations(t *testing.T) {
	data, err := json.Marshal(map[string]any{
		"TestDB_Batch":                 batchWidgets(t, 0, 2),
		"TestDB_Batch_Panic":           batchPanic(t),
		"TestDB_BatchFull":             batchWidgets(t, 1, 3),
		"TestDB_BatchTime":             batchWidgets(t, 1, 1),
		"BenchmarkDBBatchAutomatic":    batchWorkload(t, true, 1),
		"BenchmarkDBBatchSingle":       batchWorkload(t, false, 1),
		"BenchmarkDBBatchManual10x100": batchWorkload(t, false, 100),
	})
	if err != nil {
		t.Fatal(err)
	}
	if err = os.WriteFile(os.Getenv("BOLTDB_BATCH_OUTPUT"), data, 0600); err != nil {
		t.Fatal(err)
	}
}
