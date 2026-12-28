package bbolt_test

import (
	"encoding/hex"
	"encoding/json"
	"fmt"
	bolt "go.etcd.io/bbolt"
	"os"
	"path/filepath"
	"testing"
	"time"
)

func TestHarnessObservations(t *testing.T) {
	dir := os.Getenv("BOLTDB_HARNESS_DIR")
	must := func(err error) {
		t.Helper()
		if err != nil {
			t.Fatal(err)
		}
	}
	write := func(name string, v any) {
		data, e := json.Marshal(v)
		must(e)
		must(os.WriteFile(filepath.Join(dir, name), data, 0600))
	}
	open := func(name string) *bolt.DB {
		db, e := bolt.Open(filepath.Join(t.TempDir(), name), 0600, &bolt.Options{PageSize: 4096})
		must(e)
		return db
	}
	cfg := qconfig()
	var inputs, actual [][][2]string
	for i := 0; i < cfg.MaxCount; i++ {
		db := open(fmt.Sprintf("quick-%d", i))
		generated := testdata{}.Generate(cfg.Rand, 0).Interface().(testdata)
		var input, output [][2]string
		must(db.Update(func(tx *bolt.Tx) error {
			b, err := tx.CreateBucket([]byte("quick"))
			must(err)
			for _, v := range generated {
				input = append(input, [2]string{hex.EncodeToString(v.Key), hex.EncodeToString(v.Value)})
				must(b.Put(v.Key, v.Value))
			}
			return nil
		}))
		must(db.View(func(tx *bolt.Tx) error {
			return tx.Bucket([]byte("quick")).ForEach(func(k, v []byte) error {
				output = append(output, [2]string{hex.EncodeToString(k), hex.EncodeToString(v)})
				return nil
			})
		}))
		must(db.Close())
		inputs = append(inputs, input)
		actual = append(actual, output)
	}
	write("quick.input", inputs)
	write("quick.go", []any{[]int{qcount, qseed, qmaxitems, qmaxksize, qmaxvsize}, actual})

	db := open("reader")
	must(db.Update(func(tx *bolt.Tx) error {
		b, e := tx.CreateBucket([]byte("data"))
		must(e)
		return b.Put([]byte("k"), []byte("old"))
	}))
	reader, e := db.Begin(false)
	must(e)
	ready := make(chan struct{})
	done := make(chan error, 1)
	go func() {
		w, e := db.Begin(true)
		if e != nil {
			done <- e
			close(ready)
			return
		}
		e = w.Bucket([]byte("data")).Put([]byte("k"), make([]byte, 1<<20))
		close(ready)
		if e != nil {
			done <- e
			return
		}
		done <- w.Commit()
	}()
	<-ready
	early := false
	select {
	case e := <-done:
		must(e)
		early = true
	case <-time.After(2 * time.Second):
	}
	value := string(reader.Bucket([]byte("data")).Get([]byte("k")))
	must(reader.Rollback())
	if !early {
		select {
		case e := <-done:
			must(e)
		case <-time.After(10 * time.Second):
			t.Fatal("writer stuck")
		}
	}
	must(db.View(func(tx *bolt.Tx) error {
		write("remap.go", []any{early, value, len(tx.Bucket([]byte("data")).Get([]byte("k")))})
		return nil
	}))
	must(db.Close())
}
