package main

import (
	"encoding/json"
	"fmt"
	"io"
	"os"
	"strings"
	"sync"

	bolt "go.etcd.io/bbolt"
	be "go.etcd.io/bbolt/errors"
)

// Only the two specific bbolt assertions correspond to Error::TxManaged.
// Unexpected panics must escape the adapter.
func denied(tx *bolt.Tx, action string) (rejected bool) {
	defer func() {
		if v := recover(); v != nil {
			if v != "assertion failed: managed tx "+action+" not allowed" {
				panic(v)
			}
			rejected = true
		}
	}()
	if action == "commit" {
		must(tx.Commit())
	} else {
		must(tx.Rollback())
	}
	return false
}

func callbackCase(path, name string, size int) {
	opts := &bolt.Options{PageSize: size}
	db, err := bolt.Open(path, 0600, opts)
	must(err)
	defer func() { must(db.Close()) }()
	bucket, key, value := []byte("widgets"), []byte("foo"), []byte("bar")
	sentinel := io.ErrUnexpectedEOF
	result := map[string]any{}
	seed := func(tx *bolt.Tx) error {
		b, err := tx.CreateBucket(bucket)
		must(err)
		return b.Put(key, value)
	}
	switch name {
	case "TestDB_Update_ManualCommit", "TestDB_View_ManualCommit", "TestDB_Update_ManualRollback", "TestDB_View_ManualRollback":
		run := db.View
		if strings.HasPrefix(name, "TestDB_Update") {
			run = db.Update
		}
		action := "commit"
		if strings.HasSuffix(name, "Rollback") {
			action = "rollback"
		}
		must(run(func(tx *bolt.Tx) error {
			result["denied"] = denied(tx, action)
			if tx.Writable() {
				return seed(tx)
			}
			result["readable"] = tx.DB() == db
			return nil
		}))
	case "TestDB_Update_Panic", "TestDB_View_Panic":
		run := db.Update
		if name == "TestDB_View_Panic" {
			must(db.Update(seed))
			run = db.View
		}
		func() {
			defer func() {
				v := recover()
				if v != "omg" {
					panic(fmt.Sprintf("unexpected panic: %v", v))
				}
				result["panic"] = v
			}()
			must(run(func(tx *bolt.Tx) error {
				if tx.Writable() {
					must(seed(tx))
				}
				panic("omg")
			}))
		}()
		must(db.Update(func(tx *bolt.Tx) error { return nil }))
	case "TestDB_View_Error", "TestTx_ForEach_WithError":
		if name == "TestDB_View_Error" {
			err = db.View(func(*bolt.Tx) error { return sentinel })
		} else {
			err = db.Update(func(tx *bolt.Tx) error {
				must(seed(tx))
				return tx.ForEach(func(k []byte, b *bolt.Bucket) error { return sentinel })
			})
		}
		if err != sentinel {
			panic("lost callback sentinel")
		}
		result["status"] = "error"
		result["class"] = "Io"
	case "TestTx_ForEach_NoError":
		var visited []string
		must(db.Update(func(tx *bolt.Tx) error {
			must(seed(tx))
			return tx.ForEach(func(k []byte, b *bolt.Bucket) error { visited = append(visited, string(k)); return nil })
		}))
		result["visited"] = visited
	case "TestTx_OnCommit", "TestTx_OnCommit_Rollback":
		order := []int{}
		err = db.Update(func(tx *bolt.Tx) error {
			tx.OnCommit(func() { order = append(order, 1) })
			tx.OnCommit(func() { order = append(order, 2) })
			must(seed(tx))
			if name == "TestTx_OnCommit_Rollback" {
				return sentinel
			}
			return nil
		})
		if err != nil && err != sentinel {
			panic(err)
		}
		result["rollback"] = err == sentinel
		result["order"] = order
	case "TestDB_BeginRW":
		tx, err := db.Begin(true)
		must(err)
		result["writable"] = tx.Writable()
		result["same_db"] = tx.DB() == db
		must(tx.Commit())
	case "TestDB_Update":
		must(db.Update(func(tx *bolt.Tx) error {
			must(seed(tx))
			b := tx.Bucket(bucket)
			must(b.Put([]byte("baz"), []byte("bat")))
			return b.Delete(key)
		}))
		must(db.View(func(tx *bolt.Tx) error {
			b := tx.Bucket(bucket)
			result["deleted"] = b.Get(key) == nil
			result["kept"] = string(b.Get([]byte("baz")))
			return nil
		}))
	case "TestTx_Check_ReadOnly", "TestDB_Open_ReadOnly":
		must(db.Update(seed))
		must(db.Close())
		opts.ReadOnly = true
		db, err = bolt.Open(path, 0600, opts)
		must(err)
		if !db.IsReadOnly() {
			panic("writable reopen")
		}
		must(db.View(func(tx *bolt.Tx) error {
			if string(tx.Bucket(bucket).Get(key)) != "bar" {
				panic("missing persisted record")
			}
			if name == "TestTx_Check_ReadOnly" {
				counts := make([]int, 2)
				var wg sync.WaitGroup
				for i := range counts {
					wg.Add(1)
					go func() {
						defer wg.Done()
						for range tx.Check() {
							counts[i]++
						}
					}()
				}
				wg.Wait()
				result["check_errors"] = counts
			}
			return nil
		}))
		if name == "TestDB_Open_ReadOnly" {
			if _, err = db.Begin(true); err != be.ErrDatabaseReadOnly {
				panic("unexpected writer result")
			}
			result["status"] = "error"
			result["class"] = "DatabaseReadOnly"
		}
	case "TestTx_Bucket", "TestCursor_Bucket", "TestBucket_Bucket_IncompatibleValue":
		must(db.Update(func(tx *bolt.Tx) error {
			must(seed(tx))
			b := tx.Bucket(bucket)
			switch name {
			case "TestTx_Bucket":
				result["found"] = b != nil
			case "TestCursor_Bucket":
				result["owner"] = b.Cursor().Bucket() == b
			default:
				result["missing"] = b.Bucket(key) == nil
			}
			return nil
		}))
	case "TestTx_Cursor":
		must(db.Update(func(tx *bolt.Tx) error {
			_, err := tx.CreateBucket(bucket)
			must(err)
			_, err = tx.CreateBucket([]byte("woojits"))
			must(err)
			c := tx.Cursor()
			var names []string
			for k, v := c.First(); k != nil; k, v = c.Next() {
				if v != nil {
					panic("root value")
				}
				names = append(names, string(k))
			}
			result["names"] = names
			return nil
		}))
	case "TestTx_CopyFile_Error_Meta", "TestTx_CopyFile_Error_Normal":
		result["accepted"] = failedExport(db, path, name)
	case "TestCursor_Delete", "TestCursor_Seek_Large", "TestCursor_RepeatOperations", "TestCursor_First_EmptyPages", "TestCursor_Last_EmptyPages":
		result["positions"] = cursorCase(db, name)
	case "TestBucket_Put_Single", "TestBucket_Put_Multiple", "TestBucket_Delete_Quick", "TestCursor_QuickCheck", "TestCursor_QuickCheck_Reverse":
		result["records"] = quickCase(path, name, size)
	case "TestTx_Rollback":
		var stored []bool
		for _, unsynced := range []bool{false, true} {
			d, err := bolt.Open(fmt.Sprintf("%s-%t", path, unsynced), 0600, &bolt.Options{PageSize: size, NoFreelistSync: unsynced})
			must(err)
			k := []byte("mybucket")
			must(d.Update(func(tx *bolt.Tx) error { _, err := tx.CreateBucket(k); return err }))
			tx, err := d.Begin(true)
			must(err)
			must(tx.Bucket(k).Put([]byte("k"), []byte("v")))
			must(tx.Rollback())
			must(d.View(func(tx *bolt.Tx) error { stored = append(stored, tx.Bucket(k).Get([]byte("k")) != nil); return nil }))
			must(d.Close())
		}
		result["stored"] = stored
	case "TestBucket_Sequence":
		numbers := []uint64{}
		must(db.Update(func(tx *bolt.Tx) error {
			b, err := tx.CreateBucket([]byte("0"))
			must(err)
			numbers = append(numbers, b.Sequence())
			must(b.SetSequence(1000))
			numbers = append(numbers, b.Sequence())
			return nil
		}))
		must(db.View(func(tx *bolt.Tx) error { numbers = append(numbers, tx.Bucket([]byte("0")).Sequence()); return nil }))
		result["numbers"] = numbers
	default:
		result["bucket_case"] = bucketCase(db, name)
	}
	if result["status"] != "error" {
		must(db.View(func(tx *bolt.Tx) error { result["visible"] = tx.Bucket(bucket) != nil; return nil }))
	}
	must(json.NewEncoder(os.Stdout).Encode(result))
}
