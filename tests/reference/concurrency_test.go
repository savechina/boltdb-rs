package bbolt

import (
	"bytes"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"reflect"
	"sync"
	"testing"
	"time"
)

func concurrentMust(err error) {
	if err != nil {
		panic(err)
	}
}
func concurrentOpen(path string, opts *Options) *DB {
	db, err := Open(path, 0600, opts)
	concurrentMust(err)
	return db
}

func mixedWorkers(t *testing.T, n int) [][]int {
	db := concurrentOpen(filepath.Join(t.TempDir(), "mixed"), &Options{PageSize: 4096, InitialMmapSize: 32 << 20})
	concurrentMust(db.Update(func(tx *Tx) error {
		for i := 0; i < 5; i++ {
			_, err := tx.CreateBucket([]byte{byte(i)})
			concurrentMust(err)
		}
		return nil
	}))
	results := make([][]int, n)
	var wg sync.WaitGroup
	start := make(chan struct{})
	for i := 0; i < n; i++ {
		wg.Add(1)
		go func(i int) {
			defer wg.Done()
			<-start
			bucket := []byte{byte(i % 5)}
			key := []byte(fmt.Sprintf("key_%d", i*47%10000))
			last := 0
			var expected []byte
			for round := 0; round < 5; round++ {
				for step := 0; step < 5; step++ {
					tx, err := db.Begin(step == 0 || step == 3)
					concurrentMust(err)
					if tx.ID() < last {
						panic("transaction moved backwards")
					}
					last = tx.ID()
					b := tx.Bucket(bucket)
					switch step {
					case 0:
						if (i+round)%5 != 0 {
							expected = bytes.Repeat([]byte{byte(round + 1)}, 200+(i*97+round*53)%15800)
							concurrentMust(b.Put(key, expected))
						}
						concurrentMust(tx.Commit())
					case 3:
						concurrentMust(b.Delete(key))
						expected = nil
						concurrentMust(tx.Commit())
					default:
						before := bytes.Clone(b.Get(key))
						time.Sleep(time.Duration(50+i%50) * time.Millisecond)
						after := b.Get(key)
						if !bytes.Equal(before, after) || !bytes.Equal(after, expected) {
							panic("visibility")
						}
						results[i] = append(results[i], len(after))
						concurrentMust(tx.Rollback())
					}
				}
			}
		}(i)
	}
	close(start)
	wg.Wait()
	concurrentMust(db.Close())
	return results
}

func repeatReaders(t *testing.T, kind FreelistType, skip bool) []string {
	opts := &Options{PageSize: 4096, FreelistType: kind, NoFreelistSync: skip}
	path := filepath.Join(t.TempDir(), "readers")
	db := concurrentOpen(path, opts)
	name, key := []byte("data"), []byte("mykey")
	concurrentMust(db.Update(func(tx *Tx) error {
		b, err := tx.CreateBucket(name)
		concurrentMust(err)
		for i := 0; i < 1000; i++ {
			concurrentMust(b.Put([]byte(fmt.Sprintf("key_%d", i)), make([]byte, 1024)))
		}
		return nil
	}))
	concurrentMust(db.Update(func(tx *Tx) error {
		b := tx.Bucket(name)
		for i := 0; i < 1000; i++ {
			concurrentMust(b.Delete([]byte(fmt.Sprintf("key_%d", i))))
		}
		return b.Put(key, []byte("randomValue"))
	}))
	concurrentMust(db.Close())
	db = concurrentOpen(path, opts)
	var wg sync.WaitGroup
	out := make([]string, 10)
	stop := make(chan struct{})
	for i := 0; i < 100; i++ {
		if i < 50 && i%5 == 0 {
			tx, err := db.Begin(false)
			concurrentMust(err)
			wg.Add(1)
			go func(index int, tx *Tx) {
				defer wg.Done()
				b := tx.Bucket(name)
				first := string(b.Get(key))
				for {
					select {
					case <-stop:
						out[index] = string(b.Get(key))
						if out[index] != first {
							panic("snapshot changed")
						}
						concurrentMust(tx.Rollback())
						return
					case <-time.After(5 * time.Millisecond):
						if string(b.Get(key)) != first {
							panic("dirty read")
						}
					}
				}
			}(i/5, tx)
		}
		concurrentMust(db.Update(func(tx *Tx) error { return tx.Bucket(name).Put(key, []byte(fmt.Sprintf("value_%06d", i))) }))
	}
	close(stop)
	wg.Wait()
	concurrentMust(db.Close())
	return out
}

func visibleRecords(tx *Tx) map[string]string {
	data := map[string]string{}
	concurrentMust(tx.Bucket([]byte("data")).ForEach(func(k, v []byte) error { data[string(k)] = string(v); return nil }))
	return data
}

func concurrentCopies(t *testing.T) [][]map[string]string {
	dir := t.TempDir()
	db := concurrentOpen(filepath.Join(dir, "source"), &Options{PageSize: 4096, InitialMmapSize: 4 << 20})
	concurrentMust(db.Update(func(tx *Tx) error { _, err := tx.CreateBucket([]byte("data")); return err }))
	results := make([][]map[string]string, 50)
	var wg sync.WaitGroup
	for i := 0; i < 50; i++ {
		results[i] = make([]map[string]string, 5)
		w, err := db.Begin(true)
		concurrentMust(err)
		for j := 0; j < 5; j++ {
			tx, err := db.Begin(false)
			concurrentMust(err)
			wg.Add(1)
			go func(i, j int, tx *Tx) {
				defer wg.Done()
				time.Sleep(time.Duration(10+(i*31+j*73)%200) * time.Millisecond)
				path := filepath.Join(dir, fmt.Sprintf("%d-%d", i, j))
				concurrentMust(tx.CopyFile(path, 0600))
				data := visibleRecords(tx)
				concurrentMust(tx.Rollback())
				copy := concurrentOpen(path, nil)
				concurrentMust(copy.View(func(tx *Tx) error {
					for err := range tx.Check() {
						concurrentMust(err)
					}
					results[i][j] = visibleRecords(tx)
					if !reflect.DeepEqual(results[i][j], data) {
						panic("snapshot mismatch")
					}
					return nil
				}))
				concurrentMust(copy.Close())
			}(i, j, tx)
			for k := 0; k < 10; k++ {
				x := i*50 + j*10 + k
				concurrentMust(w.Bucket([]byte("data")).Put([]byte(fmt.Sprintf("key_%d", (x*x+3*x+i)%10)), []byte(fmt.Sprintf("value_%d", (x*71+3)%100))))
			}
		}
		concurrentMust(w.Commit())
	}
	wg.Wait()
	concurrentMust(db.Close())
	return results
}

func TestConcurrencyObservations(t *testing.T) {
	var mixed [][][]int
	for _, n := range []int{1, 10, 50, 100, 200} {
		mixed = append(mixed, mixedWorkers(t, n))
	}
	var pinned [][]string
	for _, kind := range []FreelistType{FreelistArrayType, FreelistMapType} {
		for _, skip := range []bool{false, true} {
			pinned = append(pinned, repeatReaders(t, kind, skip))
		}
	}
	out, err := json.Marshal(map[string]any{"TestConcurrentGenericReadAndWrite": mixed, "TestConcurrentRepeatableRead": pinned, "TestDB_Concurrent_WriteTo_and_ConsistentRead": concurrentCopies(t)})
	concurrentMust(err)
	concurrentMust(os.WriteFile(os.Getenv("BOLTDB_CONCURRENCY_OUTPUT"), out, 0600))
}
