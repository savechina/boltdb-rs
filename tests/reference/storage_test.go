package bbolt

import (
	"encoding/binary"
	"encoding/json"
	"fmt"
	"math/rand"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"testing"

	"go.etcd.io/bbolt/internal/common"
	"go.etcd.io/bbolt/internal/freelist"
)

func storageMust(err error) {
	if err != nil {
		panic(err)
	}
}
func storageDB(t *testing.T, locked bool) *DB {
	db, err := Open(filepath.Join(t.TempDir(), "db"), 0600, &Options{PageSize: 4096, NoSync: true, Mlock: locked, FreelistType: FreelistArrayType})
	storageMust(err)
	return db
}

func storageReaders(t *testing.T) []string {
	db, err := Open(filepath.Join(t.TempDir(), "db"), 0600, &Options{PageSize: 4096, InitialMmapSize: 409600})
	storageMust(err)
	write := func(i int) {
		storageMust(db.Update(func(tx *Tx) error {
			b, err := tx.CreateBucketIfNotExists([]byte("bucket"))
			storageMust(err)
			if i < 0 {
				return b.Delete([]byte(fmt.Sprintf("k%d", -i)))
			}
			return b.Put([]byte(fmt.Sprintf("k%d", i)), []byte(fmt.Sprintf("v%d", i)))
		}))
	}
	var readers []*Tx
	for _, i := range []int{1, 2, 3, -3, -1, -2, 4} {
		write(i)
		tx, err := db.Begin(false)
		storageMust(err)
		readers = append(readers, tx)
	}
	for _, i := range []int{1, 2, 4, 5, 6} {
		storageMust(readers[i].Rollback())
	}
	write(4)
	get := func(tx *Tx, key string) string {
		v := tx.Bucket([]byte("bucket")).Get([]byte(key))
		if v == nil {
			return "absent"
		}
		return string(v)
	}
	result := []string{get(readers[0], "k1"), get(readers[3], "k2")}
	storageMust(readers[0].Rollback())
	storageMust(readers[3].Rollback())
	storageMust(db.View(func(tx *Tx) error {
		for _, k := range []string{"k1", "k2", "k3", "k4"} {
			result = append(result, get(tx, k))
		}
		return nil
	}))
	storageMust(db.Close())
	return result
}

func bucketLayout(t *testing.T, mode string) []int {
	db := storageDB(t, false)
	name := []byte("woojits")
	rounds := 501
	if mode == "large" {
		rounds = 100
		name = []byte("widgets")
	}
	var keys []int
	if mode == "random" {
		rounds = 1000
		r := rand.New(rand.NewSource(42))
		for _, i := range r.Perm(1000) {
			for _, j := range r.Perm(100) {
				keys = append(keys, j*10000+i)
			}
		}
		data, err := json.Marshal(keys)
		storageMust(err)
		storageMust(os.WriteFile(os.Getenv("BOLTDB_STORAGE_KEYS"), data, 0600))
	}
	for i := 0; i < rounds; i++ {
		storageMust(db.Update(func(tx *Tx) error {
			b, err := tx.CreateBucketIfNotExists(name)
			storageMust(err)
			switch mode {
			case "large":
				for j := 0; j < 1000; j++ {
					k := []byte(strconv.Itoa(i*1000 + j))
					storageMust(b.Put(k, k))
				}
			case "random":
				b.FillPercent = 0.9
				for _, v := range keys[i*100 : (i+1)*100] {
					storageMust(b.Put([]byte(fmt.Sprintf("%d000000000000000", v)), []byte("0000000000")))
				}
			default:
				if i == 500 {
					return b.Put([]byte("really-big-value"), []byte(strings.Repeat("*", 40977)))
				}
				return b.Put([]byte(fmt.Sprintf("%03d", i)), []byte(strconv.Itoa(i)))
			}
			return nil
		}))
	}
	var s BucketStats
	storageMust(db.View(func(tx *Tx) error {
		for err := range tx.Check() {
			storageMust(err)
		}
		s = tx.Bucket(name).Stats()
		return nil
	}))
	storageMust(db.Close())
	return []int{s.BranchPageN, s.BranchOverflowN, s.LeafPageN, s.LeafOverflowN, s.KeyN, s.Depth, s.BranchAlloc, s.BranchInuse, s.LeafAlloc, s.LeafInuse, s.BucketN, s.InlineBucketN, s.InlineBucketInuse}
}

func TestStorageObservations(t *testing.T) {
	out := map[string]any{}
	var deltas []int64
	for _, f := range []freelist.Interface{freelist.NewArrayFreelist(), freelist.NewHashMapFreelist()} {
		f.Init([]common.Pgid{2, 3})
		tx := &Tx{db: &DB{freelist: f, pageSize: 4096}, meta: &common.Meta{}, pages: make(map[common.Pgid]*common.Page)}
		pre := tx.Stats()
		_, err := tx.allocate(f.FreeCount())
		storageMust(err)
		post := tx.Stats()
		deltas = append(deltas, post.GetPageCount()-pre.GetPageCount())
	}
	out["TestTx_allocatePageStats"] = deltas
	db := storageDB(t, false)
	name := []byte("widgets")
	storageMust(db.Update(func(tx *Tx) error { _, err := tx.CreateBucket(name); return err }))
	s := db.Stats()
	out["TestDB_Stats"] = []int64{s.TxStats.GetPageCount(), int64(s.FreePageN), int64(s.PendingPageN)}
	for i := 0; i < 10; i++ {
		storageMust(db.Update(func(tx *Tx) error { return tx.Bucket(name).Put([]byte("foo"), []byte("bar")) }))
	}
	var types []string
	storageMust(db.Update(func(tx *Tx) error {
		for i := 0; i <= 6; i++ {
			p, err := tx.Page(i)
			storageMust(err)
			if p == nil {
				types = append(types, "absent")
			} else {
				types = append(types, p.Type)
			}
		}
		return nil
	}))
	out["TestDB_Consistency"] = types
	storageMust(db.Close())
	out["TestTx_releaseRange"] = storageReaders(t)
	db = storageDB(t, true)
	out["TestMlock_DbOpen"] = []int{db.Info().PageSize}
	storageMust(db.Update(func(tx *Tx) error {
		b, err := tx.CreateBucket([]byte("bucket"))
		storageMust(err)
		return b.Put([]byte("key"), []byte("value"))
	}))
	storageMust(db.View(func(tx *Tx) error {
		out["TestMlock_DbCanGrow_Small"] = []string{string(tx.Bucket([]byte("bucket")).Get([]byte("key")))}
		return nil
	}))
	storageMust(db.Close())
	db = storageDB(t, true)
	var sizes []int64
	for i := 0; i < 128; i++ {
		storageMust(db.Update(func(tx *Tx) error {
			b, err := tx.CreateBucketIfNotExists([]byte("bucket"))
			storageMust(err)
			for j := 0; j < 1024; j++ {
				storageMust(b.Put([]byte(fmt.Sprintf("key-%d-%d", i, j)), []byte("value")))
			}
			return nil
		}))
		if i == 63 || i == 127 {
			info, err := os.Stat(db.Path())
			storageMust(err)
			sizes = append(sizes, info.Size())
		}
	}
	out["TestMlock_DbCanGrow_Big"] = []bool{sizes[1] > sizes[0]}
	storageMust(db.Close())
	out["TestBucket_Stats"] = bucketLayout(t, "overflow")
	out["TestBucket_Stats_Large"] = bucketLayout(t, "large")
	out["TestBucket_Stats_RandomFill"] = bucketLayout(t, "random")
	storageLimits(t, out)
	data, err := json.Marshal(out)
	storageMust(err)
	storageMust(os.WriteFile(os.Getenv("BOLTDB_STORAGE_OUTPUT"), data, 0600))
}

func storageLimits(t *testing.T, out map[string]any) {
	db := storageDB(t, false)
	storageMust(db.Update(func(tx *Tx) error {
		b, err := tx.CreateBucket([]byte("widgets"))
		storageMust(err)
		err = b.Put([]byte("foo"), make([]byte, MaxValueSize+1))
		if err == nil {
			t.Fatal("accepted oversized value")
		}
		out["TestBucket_Put_ValueTooLarge"] = []string{err.Error()}
		return nil
	}))
	storageMust(db.Close())
	db = storageDB(t, false)
	var counts []int
	for i := 0; i < 2; i++ {
		storageMust(db.Update(func(tx *Tx) error {
			b, err := tx.CreateBucketIfNotExists([]byte("widgets"))
			storageMust(err)
			for j := 0; j < 200000; j++ {
				key := make([]byte, 8)
				binary.BigEndian.PutUint32(key, uint32(i*200000+j))
				storageMust(b.Put(key, make([]byte, 500)))
			}
			return nil
		}))
		storageMust(db.View(func(tx *Tx) error { counts = append(counts, tx.Bucket([]byte("widgets")).Stats().KeyN); return nil }))
	}
	out["TestDB_Put_VeryLarge"] = counts
	storageMust(db.Close())
	var growth []bool
	for _, skip := range []bool{false, true} {
		db, err := Open(filepath.Join(t.TempDir(), "growth"), 0600, &Options{PageSize: 4096, NoFreelistSync: skip, NoSync: true})
		storageMust(err)
		value := make([]byte, db.AllocSize/100)
		for i := 1; i <= 255; i++ {
			storageMust(db.Update(func(tx *Tx) error {
				b, err := tx.CreateBucketIfNotExists([]byte("bucket"))
				storageMust(err)
				return b.Put([]byte{byte(i)}, value)
			}))
			info, err := os.Stat(db.Path())
			storageMust(err)
			if info.Size() > int64(db.AllocSize) {
				growth = append(growth, info.Size() >= 2*int64(db.AllocSize))
				break
			}
		}
		storageMust(db.Close())
	}
	out["TestTx_TruncateBeforeWrite"] = growth
}
